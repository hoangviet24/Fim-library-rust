use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};

/// Zero-dependency native Windows recursive folder watcher using Win32
/// `FindFirstChangeNotificationW` + `WaitForMultipleObjects`.
/// Debounces rapid bursts (e.g. file downloads/copies) before signaling UI repaint.
pub struct FolderWatcher {
    watched_folders: Vec<PathBuf>,
    dirty: Arc<AtomicBool>,
    on_change: Arc<dyn Fn() + Send + Sync>,
    #[cfg(windows)]
    stop_event: isize,
    thread: Option<JoinHandle<()>>,
}

impl FolderWatcher {
    pub fn new(on_change: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self {
            watched_folders: Vec::new(),
            dirty: Arc::new(AtomicBool::new(false)),
            on_change,
            #[cfg(windows)]
            stop_event: 0,
            thread: None,
        }
    }

    /// Update the set of recursively watched folders; restarts background thread only if changed.
    pub fn set_folders(&mut self, folders: &[PathBuf]) {
        let mut normalized: Vec<PathBuf> = folders
            .iter()
            .filter(|p| p.is_dir())
            .cloned()
            .collect();
        normalized.sort();
        normalized.dedup();

        if normalized == self.watched_folders && self.thread.is_some() {
            return;
        }
        self.stop();
        self.watched_folders = normalized.clone();
        if normalized.is_empty() {
            return;
        }

        #[cfg(windows)]
        {
            use windows_sys::Win32::System::Threading::CreateEventW;
            // SAFETY: Manual-reset unnamed Win32 event owned by `FolderWatcher`.
            let ev = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
            if ev.is_null() {
                return;
            }
            self.stop_event = ev as isize;
            let stop_ev_isize = self.stop_event;
            let dirty = Arc::clone(&self.dirty);
            let on_change = Arc::clone(&self.on_change);
            self.thread = Some(thread::spawn(move || {
                watch_loop_win32(normalized, stop_ev_isize, dirty, on_change);
            }));
        }
    }

    /// Returns `true` once when a debounced filesystem change occurred in any watched folder.
    pub fn take_changed(&self) -> bool {
        self.dirty.swap(false, Ordering::AcqRel)
    }

    pub fn stop(&mut self) {
        #[cfg(windows)]
        {
            use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
            use windows_sys::Win32::System::Threading::SetEvent;
            if self.stop_event != 0 {
                // SAFETY: Valid Win32 event handle created in `set_folders`.
                unsafe {
                    let _ = SetEvent(self.stop_event as HANDLE);
                }
            }
            if let Some(handle) = self.thread.take() {
                let _ = handle.join();
            }
            if self.stop_event != 0 {
                unsafe {
                    let _ = CloseHandle(self.stop_event as HANDLE);
                }
                self.stop_event = 0;
            }
        }
        #[cfg(not(windows))]
        {
            if let Some(handle) = self.thread.take() {
                let _ = handle.join();
            }
        }
    }
}

impl Drop for FolderWatcher {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(windows)]
fn watch_loop_win32(
    folders: Vec<PathBuf>,
    stop_event_isize: isize,
    dirty: Arc<AtomicBool>,
    on_change: Arc<dyn Fn() + Send + Sync>,
) {
    use std::os::windows::ffi::OsStrExt;
    use std::time::Duration;
    use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0};
    use windows_sys::Win32::Storage::FileSystem::{
        FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
        FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
    };
    use windows_sys::Win32::System::Threading::{WaitForMultipleObjects, INFINITE};

    let flags =
        FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE;

    let mut handles: Vec<HANDLE> = Vec::with_capacity(folders.len().min(62) + 1);
    handles.push(stop_event_isize as HANDLE);

    for folder in folders.iter().take(62) {
        let wide: Vec<u16> = folder
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: Valid NUL-terminated UTF-16 directory path.
        let h = unsafe { FindFirstChangeNotificationW(wide.as_ptr(), 1, flags) };
        if !h.is_null() && h != INVALID_HANDLE_VALUE {
            handles.push(h);
        }
    }

    if handles.len() <= 1 {
        return;
    }

    loop {
        // SAFETY: `handles` contains valid Win32 event + change notification handles (<= 63).
        let wait_res = unsafe {
            WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, INFINITE)
        };
        if wait_res == WAIT_OBJECT_0 {
            // Stop event signaled
            break;
        }
        let idx = wait_res.wrapping_sub(WAIT_OBJECT_0) as usize;
        if idx >= 1 && idx < handles.len() {
            // Drain/debounce rapid burst events for 650ms so file copies settle before rescan
            unsafe {
                let _ = FindNextChangeNotification(handles[idx]);
            }
            let stop_h = handles[0];
            let settle = unsafe { WaitForMultipleObjects(1, &stop_h, 0, 650) };
            if settle == WAIT_OBJECT_0 {
                break;
            }
            // Re-arm any handles that fired during debounce window
            for &h in &handles[1..] {
                let check = unsafe { WaitForMultipleObjects(1, &h, 0, 0) };
                if check == WAIT_OBJECT_0 {
                    unsafe {
                        let _ = FindNextChangeNotification(h);
                    }
                }
            }
            dirty.store(true, Ordering::Release);
            on_change();
        } else {
            thread::sleep(Duration::from_millis(200));
        }
    }

    for &h in &handles[1..] {
        // SAFETY: Each notification handle was created by `FindFirstChangeNotificationW`.
        unsafe {
            let _ = FindCloseChangeNotification(h);
        }
    }
}
