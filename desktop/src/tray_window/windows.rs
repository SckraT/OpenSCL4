//! Windows platform boundary for the tray panel: cursor, monitor work area/DPI and window styles.
//!
//! Slint 1.18's `SystemTrayIcon` exposes no icon rectangle, so the click callback anchors the
//! panel at the cursor position. That position also works while the icon is in the overflow
//! flyout; the monitor is selected from the anchor, not from the main window. No Slint internals
//! are read and no second icon is registered.
//!
//! `GetDpiForMonitor` is used only as the initial DPI hint for an anchor before a window has been
//! moved there. Once the native window exists, the controller uses `window_dpi` (the documented
//! `GetDpiForWindow` for per-monitor-DPI-aware callers and the value winit's scale factor follows)
//! and waits for Slint's scale and physical size to agree before showing the panel.

use std::{cell::RefCell, collections::HashMap, ffi::c_void, mem::size_of};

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
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, MonitorFromWindow,
    },
    UI::{
        HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI},
        WindowsAndMessaging::{
            CallWindowProcW, DefWindowProcW, GWL_EXSTYLE, GWLP_WNDPROC, GetCursorPos,
            GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, HWND_TOP, IsWindow, STYLESTRUCT,
            SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, SetForegroundWindow,
            SetWindowLongPtrW, SetWindowPos, WM_STYLECHANGING, WNDPROC, WS_EX_APPWINDOW,
            WS_EX_TOOLWINDOW,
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
        // SAFETY: both DPI outputs are valid local u32 values. This is the initial hint for an
        // anchor before a window exists; the controller reconciles it with GetDpiForWindow.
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

    fn native_window_ready(&self, window: &Window) -> bool {
        window.with_winit_window(|_| ()).is_some()
    }

    fn window_dpi(&self, window: &Window) -> Option<u32> {
        let hwnd = native_hwnd(window).ok()?;
        // SAFETY: the HWND is the live winit window on this UI thread. GetDpiForWindow is the
        // documented per-monitor-DPI-aware query (unlike GetDpiForMonitor's initial hint).
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        (dpi != 0).then_some(dpi)
    }

    fn window_on_anchor_monitor(&self, window: &Window, anchor: TrayAnchor) -> bool {
        let Ok(hwnd) = native_hwnd(window) else {
            return false;
        };
        let probe = probe_point(anchor);
        // SAFETY: both calls return monitor handles for live window/point data on this thread.
        let window_monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        let anchor_monitor = unsafe {
            MonitorFromPoint(
                POINT {
                    x: probe.x,
                    y: probe.y,
                },
                MONITOR_DEFAULTTONEAREST,
            )
        };
        !window_monitor.is_invalid()
            && !anchor_monitor.is_invalid()
            && window_monitor.0 == anchor_monitor.0
    }

    fn prepare_hidden(
        &self,
        window: &Window,
        placement: &TrayPlacement,
    ) -> Result<(), TrayWindowError> {
        let hwnd = native_hwnd(window)?;
        // Install the style guard and apply the tool-window style before ShowWindow. Winit
        // restores its cached EXSTYLE when visibility changes; WM_STYLECHANGING lets the guard
        // keep WS_EX_TOOLWINDOW and WS_EX_APPWINDOW clear without an app-window gap.
        ensure_style_guard(hwnd)?;
        if window
            .with_winit_window(|winit_window| winit_window.set_skip_taskbar(true))
            .is_none()
        {
            return Err(platform_error(TrayPlatformError::NoNativeWindow));
        }
        apply_tool_window_style(hwnd)?;

        // SAFETY: the handle and placement are valid; no SWP_SHOWWINDOW keeps the window hidden.
        unsafe {
            SetWindowPos(
                hwnd,
                None,
                placement.position.x,
                placement.position.y,
                placement.size.width as i32,
                placement.size.height as i32,
                SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_NOZORDER,
            )
            .map_err(|_| platform_error(TrayPlatformError::WindowPlacementFailed))?;
        }
        Ok(())
    }

    fn apply(&self, window: &Window, placement: &TrayPlacement) -> Result<(), TrayWindowError> {
        let hwnd = native_hwnd(window)?;
        ensure_style_guard(hwnd)?;
        if window
            .with_winit_window(|winit_window| winit_window.set_skip_taskbar(true))
            .is_none()
        {
            return Err(platform_error(TrayPlatformError::NoNativeWindow));
        }
        apply_tool_window_style(hwnd)?;

        // SAFETY: the HWND is the current winit window on this UI thread; all calls below keep
        // their documented buffer and handle contracts.
        unsafe {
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

    fn release_window(&self, window: &Window) {
        if let Ok(hwnd) = native_hwnd(window)
            && !release_style_guard(hwnd)
        {
            tracing::warn!(
                "could not verify restoration of the tray panel window procedure; keeping the original procedure for fallback"
            );
        }
    }
}

thread_local! {
    /// Original winit window procedures of panel windows whose EXSTYLE is guarded.
    static ORIGINAL_WNDPROCS: RefCell<HashMap<isize, WNDPROC>> = RefCell::new(HashMap::new());
}

/// Keeps the tool-window ex-style when winit rewrites GWL_EXSTYLE on show/hide.
unsafe extern "system" fn tray_panel_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_STYLECHANGING && wparam.0 == GWL_EXSTYLE.0 as usize {
        let styles = lparam.0 as *mut STYLESTRUCT;
        if !styles.is_null() {
            // SAFETY: WM_STYLECHANGING passes a writable STYLESTRUCT as lParam; modifying
            // styleNew is the documented way to adjust the style SetWindowLong is about to apply.
            unsafe {
                let new_style = ((*styles).styleNew & !WS_EX_APPWINDOW.0) | WS_EX_TOOLWINDOW.0;
                (*styles).styleNew = new_style;
            }
        }
    }
    let original = ORIGINAL_WNDPROCS.with(|procs| procs.borrow().get(&(hwnd.0 as isize)).copied());
    match original {
        Some(Some(original))
            if !std::ptr::eq(original as *const (), tray_panel_wnd_proc as *const ()) =>
        {
            // SAFETY: `original` was read from this window's GWLP_WNDPROC before installing the guard.
            unsafe { CallWindowProcW(Some(original), hwnd, msg, wparam, lparam) }
        }
        _ => {
            // The map entry is kept until restoration is verified or the window is destroyed,
            // so a guard that is still installed must still find its original procedure.
            // Reaching here means that invariant was broken; make it loud and fall back safely.
            tracing::error!(
                "tray panel window procedure has no saved original procedure; using DefWindowProcW"
            );
            // SAFETY: last-resort fallback for an already broken subclass chain.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

fn guard_pointer() -> isize {
    tray_panel_wnd_proc as *const () as usize as isize
}

fn ensure_style_guard(hwnd: HWND) -> Result<(), TrayWindowError> {
    // SAFETY: GWLP_WNDPROC is readable for a live window on this thread.
    let current = unsafe { GetWindowLongPtrW(hwnd, GWLP_WNDPROC) };
    if current == guard_pointer() {
        return ORIGINAL_WNDPROCS.with(|procs| {
            if procs.borrow().contains_key(&(hwnd.0 as isize)) {
                Ok(())
            } else {
                Err(platform_error(TrayPlatformError::WindowStyleFailed))
            }
        });
    }
    if current == 0 {
        return Err(platform_error(TrayPlatformError::WindowStyleFailed));
    }
    // If an HWND is reused after an earlier window was destroyed, the stale entry is replaced.
    let original: WNDPROC =
        // SAFETY: GWLP_WNDPROC stores a WNDPROC function pointer value.
        unsafe { std::mem::transmute::<isize, WNDPROC>(current) };
    if original.is_none() {
        return Err(platform_error(TrayPlatformError::WindowStyleFailed));
    }
    ORIGINAL_WNDPROCS.with(|procs| {
        procs.borrow_mut().insert(hwnd.0 as isize, original);
    });
    // SAFETY: the guard has the same calling convention as winit's window procedure.
    unsafe { SetWindowLongPtrW(hwnd, GWLP_WNDPROC, guard_pointer()) };
    // SAFETY: read back to verify the subclass took effect.
    if unsafe { GetWindowLongPtrW(hwnd, GWLP_WNDPROC) } != guard_pointer() {
        ORIGINAL_WNDPROCS.with(|procs| {
            procs.borrow_mut().remove(&(hwnd.0 as isize));
        });
        return Err(platform_error(TrayPlatformError::WindowStyleFailed));
    }
    Ok(())
}

/// Restores the original window procedure and verifies the read-back before removing the saved
/// entry. If restoration fails or another subclass is currently on top of ours, the entry stays
/// in the map so an installed guard never loses the original winit procedure.
fn release_style_guard(hwnd: HWND) -> bool {
    let key = hwnd.0 as isize;
    let Some(original) = ORIGINAL_WNDPROCS.with(|procs| procs.borrow().get(&key).copied()) else {
        return true;
    };
    // SAFETY: IsWindow and GWLP_WNDPROC are read for the handle that owns the guard.
    let alive = unsafe { IsWindow(Some(hwnd)).as_bool() };
    if !alive {
        ORIGINAL_WNDPROCS.with(|procs| {
            procs.borrow_mut().remove(&key);
        });
        return true;
    }
    // SAFETY: reading the window procedure of the live HWND on this thread.
    let current = unsafe { GetWindowLongPtrW(hwnd, GWLP_WNDPROC) };
    if current != guard_pointer() {
        // Someone else subclassed on top or replaced the procedure. Our guard may still be in the
        // chain, so keep its original procedure; removing the entry could orphan it.
        return false;
    }
    let Some(original) = original else {
        return false;
    };
    let pointer = original as *const () as isize;
    // SAFETY: restore only with the original procedure captured at installation time.
    unsafe { SetWindowLongPtrW(hwnd, GWLP_WNDPROC, pointer) };
    // SAFETY: read back to verify the Win32 call really restored the original procedure.
    let restored = unsafe { GetWindowLongPtrW(hwnd, GWLP_WNDPROC) } == pointer;
    if restored {
        ORIGINAL_WNDPROCS.with(|procs| {
            procs.borrow_mut().remove(&key);
        });
    }
    restored
}

fn apply_tool_window_style(hwnd: HWND) -> Result<(), TrayWindowError> {
    // SAFETY: the HWND is the live panel window on this UI thread.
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
    }
    Ok(())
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

#[cfg(test)]
mod tests {
    use windows::{
        Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, GWLP_WNDPROC, GetWindowLongPtrW, WINDOW_EX_STYLE,
            WINDOW_STYLE,
        },
        core::w,
    };

    use super::{ensure_style_guard, guard_pointer, release_style_guard};

    #[test]
    fn style_guard_is_removed_and_the_original_procedure_is_restored() {
        // A built-in STATIC window gives a real HWND with a non-zero original WNDPROC without
        // creating a Slint/winit window in the headless unit-test process.
        // SAFETY: all arguments are valid for a hidden STATIC window on the test thread.
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("tray440_style_guard_probe"),
                WINDOW_STYLE(0),
                0,
                0,
                10,
                10,
                None,
                None,
                None,
                None,
            )
        }
        .expect("the STATIC probe window is created");
        // SAFETY: live probe HWND on this thread.
        let before = unsafe { GetWindowLongPtrW(hwnd, GWLP_WNDPROC) };
        assert_ne!(0, before);

        ensure_style_guard(hwnd).expect("the style guard is installed");
        // SAFETY: live probe HWND on this thread.
        assert_eq!(guard_pointer(), unsafe {
            GetWindowLongPtrW(hwnd, GWLP_WNDPROC)
        });

        assert!(release_style_guard(hwnd), "restoration is read back");
        // SAFETY: live probe HWND on this thread.
        assert_eq!(
            before,
            unsafe { GetWindowLongPtrW(hwnd, GWLP_WNDPROC) },
            "the original window procedure is restored"
        );
        assert!(
            release_style_guard(hwnd),
            "releasing an already restored guard is a safe no-op"
        );
        // SAFETY: the probe window is no longer used.
        let _ = unsafe { DestroyWindow(hwnd) };
    }
}
