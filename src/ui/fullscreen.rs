use egui::{Context, ViewportCommand};

/// Saves exact pre-fullscreen Win32 window styles and placement so entering Fullscreen produces
/// true pixel-exact edge-to-edge borderless output on Windows 11 (`ClientRect == rcMonitor`,
/// zero `WS_THICKFRAME` 8px left/right/bottom non-client frame, `DWMWCP_DONOTROUND`, `DWMWA_COLOR_NONE`),
/// and exiting Fullscreen restores exact Normal or Maximized window geometry after `winit` completes its transition.
#[derive(Default)]
pub struct FullscreenController {
    active: bool,
    was_maximized: bool,
    dwm_hardened: bool,
    restore_countdown: u8,
    saved_style: isize,
    saved_ex_style: isize,
    #[cfg(windows)]
    saved_placement: Option<windows_sys::Win32::UI::WindowsAndMessaging::WINDOWPLACEMENT>,
}

impl FullscreenController {
    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn enter(&mut self, ctx: &Context, hwnd_opt: Option<isize>) {
        if self.active {
            return;
        }
        self.active = true;
        self.was_maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        self.dwm_hardened = false;
        self.restore_countdown = 0;

        #[cfg(windows)]
        if let Some(hwnd_val) = hwnd_opt.filter(|&h| h != 0) {
            use std::ffi::c_void;
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                GetWindowLongPtrW, GetWindowPlacement, IsZoomed, GWL_EXSTYLE, GWL_STYLE,
                SW_MAXIMIZE, WINDOWPLACEMENT,
            };

            let hwnd = hwnd_val as *mut c_void;
            // SAFETY: Valid Win32 `HWND` owned by the current thread; snapshots exact pre-fullscreen
            // placement and window styles BEFORE `winit` mutates them at the end of the frame.
            unsafe {
                let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
                wp.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
                if GetWindowPlacement(hwnd, &mut wp) != 0 {
                    if wp.showCmd == SW_MAXIMIZE as u32 || IsZoomed(hwnd) != 0 {
                        self.was_maximized = true;
                    }
                    self.saved_placement = Some(wp);
                } else if IsZoomed(hwnd) != 0 {
                    self.was_maximized = true;
                }
                self.saved_style = GetWindowLongPtrW(hwnd, GWL_STYLE);
                self.saved_ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            }
        }

        // Clear winit's `MAXIMIZED` flag first so winit never calls `ShowWindow(SW_MAXIMIZE)` or clamps
        // `WM_NCCALCSIZE` to `rcWork`, and do NOT send `ViewportCommand::Decorations(false)` because
        // `winit` on Windows re-adds `WS_THICKFRAME` / undecorated offsets.
        if self.was_maximized {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(false));
        }
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(true));
        self.enforce_borderless_monitor_rect(ctx, hwnd_opt);
        ctx.request_repaint();
    }

    pub fn exit(&mut self, ctx: &Context, _hwnd_opt: Option<isize>) {
        if !self.active {
            return;
        }
        self.active = false;
        self.dwm_hardened = false;
        // Allow `winit` to process `Fullscreen(false)` first, then restore exact Win32 styles & placement
        self.restore_countdown = 2;
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
        if self.was_maximized {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
        }
        ctx.request_repaint();
    }

    pub fn toggle(&mut self, ctx: &Context, hwnd_opt: Option<isize>) {
        if self.active {
            self.exit(ctx, hwnd_opt);
        } else {
            self.enter(ctx, hwnd_opt);
        }
    }

    /// Synchronize Win32 borderless fullscreen styles & physical monitor client bounds on each frame.
    pub fn sync(&mut self, ctx: &Context, hwnd_opt: Option<isize>) {
        if self.active {
            self.enforce_borderless_monitor_rect(ctx, hwnd_opt);
        } else if self.restore_countdown > 0 {
            self.restore_countdown -= 1;
            if self.restore_countdown == 0 {
                self.restore_saved_win32_window(hwnd_opt);
            } else {
                ctx.request_repaint();
            }
        }
    }

    fn enforce_borderless_monitor_rect(&mut self, ctx: &Context, hwnd_opt: Option<isize>) {
        #[cfg(windows)]
        if let Some(hwnd_val) = hwnd_opt.filter(|&h| h != 0) {
            use std::ffi::c_void;
            use windows_sys::Win32::Foundation::{POINT, RECT};
            use windows_sys::Win32::Graphics::Dwm::{
                DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMNCRP_DISABLED,
                DWMWCP_DONOTROUND, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE,
                DWMWA_NCRENDERING_POLICY, DWMWA_WINDOW_CORNER_PREFERENCE,
            };
            use windows_sys::Win32::Graphics::Gdi::{
                ClientToScreen, GetMonitorInfoW, MonitorFromWindow, MONITORINFO,
                MONITOR_DEFAULTTONEAREST,
            };
            use windows_sys::Win32::UI::Controls::MARGINS;
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                GetClientRect, GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE,
                GWL_STYLE, HWND_TOP, SWP_FRAMECHANGED, SWP_NOOWNERZORDER, SWP_SHOWWINDOW,
                WS_BORDER, WS_CAPTION, WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_DLGFRAME,
                WS_EX_CLIENTEDGE, WS_EX_DLGMODALFRAME, WS_EX_STATICEDGE, WS_EX_WINDOWEDGE,
                WS_MAXIMIZE, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
                WS_VISIBLE,
            };

            let hwnd = hwnd_val as *mut c_void;
            // SAFETY: Queries and enforces borderless `WS_POPUP` style and exact physical monitor `ClientRect`
            // so Left, Top, Right, and Bottom all have 0px non-client inset.
            unsafe {
                let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    rcMonitor: RECT {
                        left: 0,
                        top: 0,
                        right: 1920,
                        bottom: 1080,
                    },
                    rcWork: RECT {
                        left: 0,
                        top: 0,
                        right: 1920,
                        bottom: 1080,
                    },
                    dwFlags: 0,
                };
                if hmon.is_null() || GetMonitorInfoW(hmon, &mut mi) == 0 {
                    return;
                }

                let frame_mask = (WS_CAPTION
                    | WS_THICKFRAME
                    | WS_BORDER
                    | WS_DLGFRAME
                    | WS_SYSMENU
                    | WS_MAXIMIZEBOX
                    | WS_MINIMIZEBOX
                    | WS_MAXIMIZE) as isize;
                let ex_frame_mask = (WS_EX_WINDOWEDGE
                    | WS_EX_CLIENTEDGE
                    | WS_EX_DLGMODALFRAME
                    | WS_EX_STATICEDGE) as isize;

                let cur_style = GetWindowLongPtrW(hwnd, GWL_STYLE);
                let cur_ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);

                let mut client_rc = RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                let mut top_left = POINT { x: 0, y: 0 };
                let _ = GetClientRect(hwnd, &mut client_rc);
                let _ = ClientToScreen(hwnd, &mut top_left);

                let client_left = top_left.x;
                let client_top = top_left.y;
                let client_w = client_rc.right - client_rc.left;
                let client_h = client_rc.bottom - client_rc.top;

                let mon_x = mi.rcMonitor.left;
                let mon_y = mi.rcMonitor.top;
                let mon_w = mi.rcMonitor.right - mi.rcMonitor.left;
                let mon_h = mi.rcMonitor.bottom - mi.rcMonitor.top;

                let has_frame_bits = (cur_style & frame_mask) != 0 || (cur_ex & ex_frame_mask) != 0;
                let bounds_mismatch = client_left != mon_x
                    || client_top != mon_y
                    || client_w != mon_w
                    || client_h != mon_h;

                if self.dwm_hardened && !has_frame_bits && !bounds_mismatch {
                    return;
                }

                let ncrp: u32 = DWMNCRP_DISABLED as u32;
                let corner: u32 = DWMWCP_DONOTROUND as u32;
                let border: u32 = DWMWA_COLOR_NONE;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_NCRENDERING_POLICY as u32,
                    &ncrp as *const u32 as *const c_void,
                    4,
                );
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                    &corner as *const u32 as *const c_void,
                    4,
                );
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_BORDER_COLOR as u32,
                    &border as *const u32 as *const c_void,
                    4,
                );
                let zero_margins = MARGINS {
                    cxLeftWidth: 0,
                    cxRightWidth: 0,
                    cyTopHeight: 0,
                    cyBottomHeight: 0,
                };
                let _ = DwmExtendFrameIntoClientArea(hwnd, &zero_margins);

                let popup_bits =
                    (WS_POPUP | WS_VISIBLE | WS_CLIPSIBLINGS | WS_CLIPCHILDREN) as isize;
                let clean_style = (cur_style & !frame_mask) | popup_bits;
                let clean_ex = cur_ex & !ex_frame_mask;

                SetWindowLongPtrW(hwnd, GWL_STYLE, clean_style);
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, clean_ex);

                SetWindowPos(
                    hwnd,
                    HWND_TOP,
                    mon_x,
                    mon_y,
                    mon_w,
                    mon_h,
                    SWP_FRAMECHANGED | SWP_NOOWNERZORDER | SWP_SHOWWINDOW,
                );

                self.dwm_hardened = true;
                ctx.request_repaint();
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (ctx, hwnd_opt);
        }
    }

    fn restore_saved_win32_window(&self, hwnd_opt: Option<isize>) {
        #[cfg(windows)]
        if let Some(hwnd_val) = hwnd_opt.filter(|&h| h != 0) {
            use std::ffi::c_void;
            use windows_sys::Win32::Graphics::Dwm::{
                DwmSetWindowAttribute, DWMNCRP_USEWINDOWSTYLE, DWMWCP_DEFAULT, DWMWA_BORDER_COLOR,
                DWMWA_COLOR_DEFAULT, DWMWA_NCRENDERING_POLICY, DWMWA_WINDOW_CORNER_PREFERENCE,
            };
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                SetWindowLongPtrW, SetWindowPlacement, SetWindowPos, GWL_EXSTYLE, GWL_STYLE,
                SWP_FRAMECHANGED, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER,
                SWP_SHOWWINDOW,
            };

            let hwnd = hwnd_val as *mut c_void;
            // SAFETY: Restores saved Win32 style, DWM default corner/border attributes, and `WINDOWPLACEMENT`.
            unsafe {
                let ncrp: u32 = DWMNCRP_USEWINDOWSTYLE as u32;
                let corner: u32 = DWMWCP_DEFAULT as u32;
                let border: u32 = DWMWA_COLOR_DEFAULT;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_NCRENDERING_POLICY as u32,
                    &ncrp as *const u32 as *const c_void,
                    4,
                );
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                    &corner as *const u32 as *const c_void,
                    4,
                );
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_BORDER_COLOR as u32,
                    &border as *const u32 as *const c_void,
                    4,
                );

                if self.saved_style != 0 {
                    SetWindowLongPtrW(hwnd, GWL_STYLE, self.saved_style);
                }
                if self.saved_ex_style != 0 {
                    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, self.saved_ex_style);
                }

                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE
                        | SWP_NOSIZE
                        | SWP_NOZORDER
                        | SWP_NOOWNERZORDER
                        | SWP_FRAMECHANGED
                        | SWP_SHOWWINDOW,
                );

                if let Some(ref wp) = self.saved_placement {
                    let _ = SetWindowPlacement(hwnd, wp);
                }
            }
        }
        #[cfg(not(windows))]
        {
            let _ = hwnd_opt;
        }
    }
}

/// Check if the given Win32 `HWND` currently owns foreground focus (`GetForegroundWindow`).
pub fn is_hwnd_foreground(hwnd_opt: Option<isize>) -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsIconic};
        let Some(hwnd_val) = hwnd_opt.filter(|&h| h != 0) else {
            return true;
        };
        let hwnd = hwnd_val as *mut std::ffi::c_void;
        // SAFETY: Read-only Win32 window state queries.
        unsafe {
            if IsIconic(hwnd) != 0 {
                return false;
            }
            let fg = GetForegroundWindow();
            fg == hwnd
        }
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd_opt;
        true
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        ClientToScreen, GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GetClientRect, GetWindowLongPtrW, GetWindowRect,
        SetWindowLongPtrW, GWL_STYLE, WS_CAPTION, WS_OVERLAPPEDWINDOW, WS_THICKFRAME,
    };

    #[test]
    fn win32_fullscreen_client_rect_matches_monitor_on_all_four_edges_even_after_thickframe_overwrite() {
        let class_w: Vec<u16> = std::ffi::OsStr::new("STATIC")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let title_w: Vec<u16> = std::ffi::OsStr::new("FMPTestWin")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        unsafe {
            let hwnd = CreateWindowExW(
                0,
                class_w.as_ptr(),
                title_w.as_ptr(),
                WS_OVERLAPPEDWINDOW,
                100,
                80,
                960,
                600,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            assert!(!hwnd.is_null());

            let ctx = Context::default();
            let mut fs = FullscreenController::default();
            fs.enter(&ctx, Some(hwnd as isize));

            // Simulate `winit` re-adding WS_THICKFRAME at end of frame (which caused left/right/bottom 8px borders)
            let polluted = GetWindowLongPtrW(hwnd, GWL_STYLE) | (WS_THICKFRAME as isize);
            SetWindowLongPtrW(hwnd, GWL_STYLE, polluted);

            // Next-frame `sync()` must strip WS_THICKFRAME and restore exact 4-edge monitor ClientRect
            fs.sync(&ctx, Some(hwnd as isize));

            let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            assert_ne!(GetMonitorInfoW(hmon, &mut mi), 0);

            let mut client_rc: RECT = std::mem::zeroed();
            let mut pt = POINT { x: 0, y: 0 };
            GetClientRect(hwnd, &mut client_rc);
            ClientToScreen(hwnd, &mut pt);

            let cur_style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            assert_eq!(cur_style & (WS_THICKFRAME as isize), 0, "WS_THICKFRAME must be 0");
            assert_eq!(cur_style & (WS_CAPTION as isize), 0, "WS_CAPTION must be 0");
            assert_eq!(pt.x, mi.rcMonitor.left, "Left edge must have 0px border");
            assert_eq!(pt.y, mi.rcMonitor.top, "Top edge must have 0px border");
            assert_eq!(
                client_rc.right - client_rc.left,
                mi.rcMonitor.right - mi.rcMonitor.left,
                "Width must span 100% of monitor (no right border)"
            );
            assert_eq!(
                client_rc.bottom - client_rc.top,
                mi.rcMonitor.bottom - mi.rcMonitor.top,
                "Height must span 100% of monitor (no bottom border)"
            );

            // Exit fullscreen and verify normal window style & bounds are restored
            fs.exit(&ctx, Some(hwnd as isize));
            fs.sync(&ctx, Some(hwnd as isize));
            fs.sync(&ctx, Some(hwnd as isize));

            let restored_style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            assert_ne!(restored_style & (WS_CAPTION as isize), 0);
            assert_ne!(restored_style & (WS_THICKFRAME as isize), 0);

            let mut win_rc: RECT = std::mem::zeroed();
            GetWindowRect(hwnd, &mut win_rc);
            assert_eq!(win_rc.right - win_rc.left, 960);
            assert_eq!(win_rc.bottom - win_rc.top, 600);

            DestroyWindow(hwnd);
        }
    }
}
