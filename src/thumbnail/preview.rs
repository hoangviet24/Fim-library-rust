use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

use egui::ColorImage;

use crate::thumbnail::worker::capture_video_frame_rgba;
use crate::utils::normalize_path_key;

#[derive(Clone)]
pub struct PreviewEvent {
    pub norm_key: String,
    pub bucket_sec: u64,
    pub image: Arc<ColorImage>,
}

struct PreviewTaskState {
    pending: Option<(PathBuf, u64)>,
    running: bool,
}

/// Asynchronous seekbar hover thumbnail preview extractor (`160x90`, 2-second buckets)
/// with bounded LRU RAM cache (`300` frames) and instant cancellation when hovering rapidly or releasing files.
pub struct PreviewManager {
    cache: HashMap<(String, u64), Arc<ColorImage>>,
    lru_order: VecDeque<(String, u64)>,
    max_cache: usize,
    shared: Arc<(Mutex<PreviewTaskState>, Condvar)>,
    cancel_flag: Arc<AtomicBool>,
    in_flight: Option<(String, u64)>,
    rx: Receiver<PreviewEvent>,
    handle: Option<JoinHandle<()>>,
}

impl PreviewManager {
    pub fn new(vlc_dir: PathBuf, on_wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        let shared = Arc::new((
            Mutex::new(PreviewTaskState {
                pending: None,
                running: true,
            }),
            Condvar::new(),
        ));
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();

        let shared_bg = Arc::clone(&shared);
        let cancel_bg = Arc::clone(&cancel_flag);

        let handle = thread::Builder::new()
            .name("fmp-preview-worker".to_string())
            .spawn(move || loop {
                let req = {
                    let (lock, cv) = &*shared_bg;
                    let mut st = match lock.lock() {
                        Ok(g) => g,
                        Err(_) => break,
                    };
                    while st.running && st.pending.is_none() {
                        st = match cv.wait(st) {
                            Ok(g) => g,
                            Err(_) => return,
                        };
                    }
                    if !st.running {
                        break;
                    }
                    st.pending.take()
                };

                let Some((video_path, bucket_sec)) = req else {
                    continue;
                };
                cancel_bg.store(false, Ordering::Release);

                let w = 160u32;
                let h = 90u32;
                if let Some(rgba) = capture_video_frame_rgba(
                    &video_path,
                    &vlc_dir,
                    (bucket_sec * 1000) as i64,
                    w,
                    h,
                    Some(&cancel_bg),
                ) {
                    if !cancel_bg.load(Ordering::Acquire) {
                        let color_img =
                            ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
                        let _ = tx.send(PreviewEvent {
                            norm_key: normalize_path_key(&video_path),
                            bucket_sec,
                            image: Arc::new(color_img),
                        });
                        on_wake();
                    }
                }
            })
            .ok();

        Self {
            cache: HashMap::new(),
            lru_order: VecDeque::new(),
            max_cache: 300,
            shared,
            cancel_flag,
            in_flight: None,
            rx,
            handle,
        }
    }

    pub fn bucket_for_ms(ms: i64) -> u64 {
        let clamped = ms.max(0) as f64;
        ((clamped / 2000.0).round() as u64) * 2
    }

    pub fn poll_completed(&mut self) {
        while let Ok(ev) = self.rx.try_recv() {
            let key = (ev.norm_key, ev.bucket_sec);
            if self.in_flight.as_ref() == Some(&key) {
                self.in_flight = None;
            }
            if !self.cache.contains_key(&key) {
                self.lru_order.push_back(key.clone());
                while self.lru_order.len() > self.max_cache {
                    if let Some(evicted) = self.lru_order.pop_front() {
                        self.cache.remove(&evicted);
                    }
                }
            }
            self.cache.insert(key, ev.image);
        }
    }

    pub fn get_or_request(&mut self, video_path: &Path, hover_ms: i64) -> Option<Arc<ColorImage>> {
        self.poll_completed();
        let bucket = Self::bucket_for_ms(hover_ms);
        let norm = normalize_path_key(video_path);
        let key = (norm.clone(), bucket);

        if let Some(found) = self.cache.get(&key) {
            return Some(Arc::clone(found));
        }

        if self.in_flight.as_ref() != Some(&key) {
            self.in_flight = Some(key);
            let (lock, cv) = &*self.shared;
            if let Ok(mut st) = lock.lock() {
                st.pending = Some((video_path.to_path_buf(), bucket));
                cv.notify_one();
            }
        }
        None
    }

    pub fn release_video(&mut self, video_path: Option<&Path>) {
        self.cancel_flag.store(true, Ordering::Release);
        let (lock, _) = &*self.shared;
        if let Ok(mut st) = lock.lock() {
            st.pending = None;
        }
        self.in_flight = None;

        if let Some(p) = video_path {
            let target = normalize_path_key(p);
            self.cache.retain(|(k, _), _| k != &target);
            self.lru_order.retain(|(k, _)| k != &target);
        }
    }

    pub fn stop(&mut self) {
        self.release_video(None);
        let (lock, cv) = &*self.shared;
        if let Ok(mut st) = lock.lock() {
            st.running = false;
            cv.notify_all();
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for PreviewManager {
    fn drop(&mut self) {
        self.stop();
    }
}
