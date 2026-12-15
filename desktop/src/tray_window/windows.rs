//! Windows platform boundary for the tray panel: cursor, monitor work area/DPI and window styles.
//!
//! Slint 1.18's `SystemTrayIcon` exposes no icon rectangle, so the click callback anchors the
//! panel at the cursor position. That position also works while the icon is in the overflow
//! flyout; the monitor is selected from the anchor, not from the main window. No Slint internals
//! are read and no second icon is registered.

use std::{ffi::c_void, mem::size_of};

use slint::{
    Window,
    winit_030::{
        WinitWindowAccessor,
        winit::{
            platform::windows::WindowExtWindows,
            raw_window_handle::{HasWindowHandle, RawWindowHandle},
        },
    },
};
use windows::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint},
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        WindowsAndMessaging::{
            GWL_EXSTYLE, GetCursorPos, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect,
            HWND_TOP, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetForegroundWindow,
            SetWindowLongPtrW, SetWindowPos, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
        },
    },
};

use super::{
    TrayAnchor, TrayMonitor, TrayPlacement, TrayPlatform, TrayPlatformError, TrayPoint, TrayRect,
    TrayWindowError,
};

pub(super) struct WindowsPlatform;

impl TrayPlatform for WindowsPlatform {
    fn cursor_anchor(&self) -> Result<TrayAnchor, TrayWindowError> {
        let mut point = POINT::default();
        // SAFETY: `point` is a valid output POINT for this calling thread.
        unsafe { GetCursorPos(&mut point) }
            .map_err(|_| platform_error(TrayPlatformError::CursorUnavailable))?;
        Ok(TrayAnchor::point(point.x, point.y))
    }

    fn monitor_for(&self, anchor: TrayAnchor) -> Result<TrayMonitor, TrayWindowError> {
        let probe = probe_point(anchor);
        // SAFETY: the point is plain data; MONITOR_DEFAULTTONEAREST returns the nearest monitor.
        let monitor = unsafe {
            MonitorFromPoint(
                POINT {
                    x: probe.x,
                    y: probe.y,
                },
                MONITOR_DEFAULTTONEAREST,
            )
        };
        if monitor.is_invalid() {
            return Err(platform_error(TrayPlatformError::MonitorUnavailable));
        }
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `info.cbSize` is set and the structure outlives the call.
        let has_info = unsafe { GetMonitorInfoW(monitor, &mut info) };
        if !has_info.as_bool() {
            return Err(platform_error(TrayPlatformError::MonitorUnavailable));
        }
        let mut dpi_x = 0;
        let mut dpi_y = 0;
        // SAFETY: both DPI outputs are valid local u32 values.
        unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) }
            .map_err(|_| platform_error(TrayPlatformError::MonitorUnavailable))?;
        if dpi_x == 0 {
            return Err(platform_error(TrayPlatformError::MonitorUnavailable));
        }
        Ok(TrayMonitor::new(
            TrayRect::new(
                info.rcWork.left,
                info.rcWork.top,
                info.rcWork.right,
                info.rcWork.bottom,
            ),
            dpi_x,
        ))
    }

    fn apply(&self, window: &Window, placement: &TrayPlacement) -> Result<(), TrayWindowError> {
        let hwnd = native_hwnd(window)?;
        if window
            .with_winit_window(|winit_window| winit_window.set_skip_taskbar(true))
            .is_none()
        {
            return Err(platform_error(TrayPlatformError::NoNativeWindow));
        }

        // SAFETY: the HWND is the current winit window on this UI thread; all calls below keep
        // their documented buffer and handle contracts.
        unsafe {
            let previous = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let mut style = (previous as u32) & !WS_EX_APPWINDOW.0;
            style |= WS_EX_TOOLWINDOW.0;
            if style as isize != previous {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style as isize);
            }
            let applied = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            if applied & WS_EX_TOOLWINDOW.0 == 0 || applied & WS_EX_APPWINDOW.0 != 0 {
                return Err(platform_error(TrayPlatformError::WindowStyleFailed));
            }

            SetWindowPos(
                hwnd,
                Some(HWND_TOP),
                placement.position.x,
                placement.position.y,
                placement.size.width as i32,
                placement.size.height as i32,
                SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
            )
            .map_err(|_| platform_error(TrayPlatformError::WindowPlacementFailed))?;

            let mut rect = RECT::default();
            GetWindowRect(hwnd, &mut rect)
                .map_err(|_| platform_error(TrayPlatformError::WindowPlacementFailed))?;
            let placed = (rect.right - rect.left, rect.bottom - rect.top);
            if rect.left != placement.position.x
                || rect.top != placement.position.y
                || placed != (placement.size.width as i32, placement.size.height as i32)
            {
                return Err(platform_error(TrayPlatformError::WindowPlacementFailed));
            }
        }
        window.request_redraw();
        Ok(())
    }

    fn activate(&self, window: &Window) -> Result<(), TrayWindowError> {
        let hwnd = native_hwnd(window)?;
        let activated = window.with_winit_window(|winit_window| {
            // winit handles the foreground lock with its documented focus_window() path. The
            // window is visible and has WS_EX_TOOLWINDOW, so it stays out of the taskbar and
            // Alt+Tab while still taking keyboard focus for Esc and child controls.
            winit_window.focus_window();
        });
        if activated.is_none() {
            return Err(platform_error(TrayPlatformError::NoNativeWindow));
        }
        // SAFETY: GetForegroundWindow and SetForegroundWindow take or return process-window handles.
        unsafe {
            if GetForegroundWindow() != hwnd {
                let _ = SetForegroundWindow(hwnd);
            }
            if GetForegroundWindow() != hwnd {
                return Err(platform_error(TrayPlatformError::WindowActivationFailed));
            }
        }
        window.request_redraw();
        Ok(())
    }
}

fn probe_point(anchor: TrayAnchor) -> TrayPoint {
    match anchor {
        TrayAnchor::Point(point) => point,
        TrayAnchor::Icon(rect) => TrayPoint::new(
            ((i64::from(rect.left) + i64::from(rect.right)) / 2) as i32,
            ((i64::from(rect.top) + i64::from(rect.bottom)) / 2) as i32,
        ),
    }
}

fn platform_error(error: TrayPlatformError) -> TrayWindowError {
    TrayWindowError::Platform(error)
}

fn native_hwnd(window: &Window) -> Result<HWND, TrayWindowError> {
    window
        .with_winit_window(|winit_window| {
            let handle = winit_window.window_handle().ok()?;
            match handle.as_raw() {
                RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut c_void)),
                _ => None,
            }
        })
        .flatten()
        .ok_or_else(|| platform_error(TrayPlatformError::NoNativeWindow))
}
