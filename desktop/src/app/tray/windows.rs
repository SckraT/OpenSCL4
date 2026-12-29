//! Sizes the notification-area icon and checks the registration Slint 1.18.1 does not expose.

use super::TrayStatus;
use slint::{
    Image,
    private_unstable_api::re_exports::{IntSize, image_to_rgba8_with_target_size},
};
use windows::{
    Win32::{
        Foundation::HWND,
        UI::{
            HiDpi::{GetDpiForSystem, GetDpiForWindow, GetSystemMetricsForDpi},
            Shell::{NOTIFYICONIDENTIFIER, Shell_NotifyIconGetRect},
            WindowsAndMessaging::{
                FindWindowExW, FindWindowW, GetWindowThreadProcessId, HWND_MESSAGE, SM_CXSMICON,
            },
        },
    },
    core::{PCWSTR, w},
};

// Slint 1.18.1's Windows SystemTrayIcon uses this message-only window class and icon ID.
const SLINT_TRAY_CLASS: PCWSTR = w!("SlintSystemTrayWindow");
const SLINT_TRAY_ID: u32 = 1;

fn taskbar_window() -> Option<HWND> {
    // SAFETY: The class name is static, null-terminated UTF-16 and the title is null.
    unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) }.ok()
}

pub(super) fn icon_size() -> u32 {
    // SAFETY: These calls query DPI and size only. GetDpiForWindow returns zero if the taskbar disappeared.
    unsafe {
        let dpi = taskbar_window().map_or(0, |taskbar| GetDpiForWindow(taskbar));
        let dpi = if dpi == 0 { GetDpiForSystem() } else { dpi };
        GetSystemMetricsForDpi(SM_CXSMICON, dpi).max(16) as u32
    }
}

pub(super) fn rasterize_icon(icon: &Image, size: u32) -> Option<Image> {
    // Slint's Windows tray creates an HICON from the image at its intrinsic size.
    image_to_rgba8_with_target_size(icon, IntSize::new(size, size)).map(Image::from_rgba8)
}

pub(super) struct Observation {
    host: Option<usize>,
    registered: bool,
}

impl Observation {
    pub(super) const fn status(&self) -> TrayStatus {
        TrayStatus {
            host: self.host.is_some(),
            registered: self.registered,
        }
    }
}

pub(super) fn observe() -> Observation {
    let host = taskbar_window().map(|hwnd| hwnd.0 as usize);
    Observation {
        host,
        registered: host.is_some() && registered(),
    }
}

fn registered() -> bool {
    let mut previous = None;
    loop {
        // SAFETY: HWND_MESSAGE selects message-only windows. The class name is static UTF-16
        // and a null title allows any title.
        let Ok(hwnd) = (unsafe {
            FindWindowExW(
                Some(HWND_MESSAGE),
                previous,
                SLINT_TRAY_CLASS,
                PCWSTR::null(),
            )
        }) else {
            return false;
        };
        let mut pid = 0;
        // SAFETY: pid is a writable u32 and the API accepts a window handle that may have gone away.
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid == std::process::id() {
            let identifier = NOTIFYICONIDENTIFIER {
                cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32,
                hWnd: hwnd,
                uID: SLINT_TRAY_ID,
                ..Default::default()
            };
            // SAFETY: identifier is initialized and lives through the call. A successful HRESULT
            // also counts when Explorer puts the icon in its overflow.
            if unsafe { Shell_NotifyIconGetRect(&identifier) }.is_ok() {
                return true;
            }
        }
        previous = Some(hwnd);
    }
}

/// One new attempt per host while registration is missing. A new taskbar or a confirmed
/// registration resets the limit. The user can also toggle the icon to start a new binding.
#[derive(Default)]
pub(super) struct Retry {
    host: Option<usize>,
    attempted: bool,
}

impl Retry {
    pub(super) fn should_retry(&mut self, observed: &Observation) -> bool {
        if self.host != observed.host || observed.registered {
            self.host = observed.host;
            self.attempted = false;
        }
        if observed.host.is_none() || observed.registered || self.attempted {
            return false;
        }
        self.attempted = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{Image, Observation, Retry, rasterize_icon};

    #[test]
    fn tray_svg_rasterizes_at_the_requested_physical_size() {
        let svg = Image::load_from_svg_data(include_bytes!("../../../ui/icons/app.svg"))
            .expect("the app icon should be valid SVG");

        for size in [16, 20, 24, 32] {
            let icon = rasterize_icon(&svg, size).expect("the SVG should rasterize");
            let pixels = icon
                .to_rgba8()
                .expect("the tray icon should contain pixels");
            assert_eq!((pixels.width(), pixels.height()), (size, size));
            assert!(pixels.as_slice()[0].a < 255);
            assert!(pixels.as_slice().iter().any(|pixel| pixel.a == 255));
        }
    }

    #[test]
    fn retries_once_while_a_host_cannot_register_the_icon() {
        let mut retry = Retry::default();
        let missing = Observation {
            host: Some(1),
            registered: false,
        };
        assert!(retry.should_retry(&missing));
        assert!(!retry.should_retry(&missing));
    }

    #[test]
    fn a_recreated_taskbar_allows_another_attempt() {
        let mut retry = Retry::default();
        for host in [Some(1), None, Some(2)] {
            let missing = Observation {
                host,
                registered: false,
            };
            assert_eq!(retry.should_retry(&missing), host.is_some());
        }
    }

    #[test]
    fn a_confirmed_icon_can_be_recreated_if_registration_is_lost() {
        let mut retry = Retry::default();
        let mut observed = Observation {
            host: Some(1),
            registered: false,
        };
        assert!(retry.should_retry(&observed));
        observed.registered = true;
        assert!(!retry.should_retry(&observed));
        observed.registered = false;
        assert!(retry.should_retry(&observed));
    }
}
