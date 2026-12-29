//! The separate tray panel window: placement next to the anchor that opened it and hiding it again.
//!
//! The geometry and the lifecycle rules are portable. Windows owns only the platform queries and
//! window-style calls; see [`placement`] for the table-tested placement rules.
//!
//! # Wiring in W7
//!
//! `TrayPanel` is a root `Rectangle`, not a window. Wrap it in a separate component inheriting
//! `Window` with `no-frame: true`, a transparent background and the panel's width/height (for
//! example `out property <length> panel-width: panel.width; out property <length> panel-height:
//! panel.height;`), then create that wrapper before the event loop or pass it to
//! [`TrayWindow::new`] on the first click. The controller owns a strong handle to the component,
//! so keeping the controller alive keeps the window alive; W7 may keep only the controller.
//! Dropping the last controller hides an open panel before it releases the component.
//!
//! Call [`TrayWindow::new`] with the wrapper and a hide callback. Keep the returned controller
//! (it is `Clone`) in the tray's click handler and call [`TrayWindow::toggle_at_cursor`] with the
//! panel's logical size read at click time (the wrapper's out properties or the current
//! `TrayPanel` width/height): its `376px` width and adaptive height, not a cached startup
//! constant. Slint lengths already include `Theme.content-scale`; do not multiply by the system
//! DPI. The size is converted to physical pixels once, using the DPI of the monitor that
//! contains the anchor. Any [`Err`] is the managed
//! fallback signal: open the main window. [`TrayToggle::IgnoredFocusRace`] is not an error; it
//! means the click was the release of the click whose focus loss already hid the panel.
//!
//! The first show is two-phase when the wrapper has no native window yet (a wrapper created
//! lazily inside the click) or when the anchor is on a monitor with another scale: the controller
//! keeps the native window hidden, positions it, waits for Slint's scale and size to catch up,
//! then shows it and activates it. `Ok(Shown(placement))` may therefore finish on a later event
//! loop turn; a deferred failure hides the window and reports [`TrayHideReason::LayoutFailed`]
//! through the callback. W7 can also hide/toggle while the show is pending. Register
//! [`TrayWindow::on_placement`] to receive the confirmed placement after the deferred scale/size
//! wait (and after resize reflows); the placement returned by `Shown` on a deferred call is only
//! the initial estimate when the actual window DPI differs from the anchor-monitor hint.
//!
//! If the confirmed placement has `size_clamped`, W7 must set `TrayPanel.available-height` to
//! `placement.logical_size().height` (`0px` is the default natural height; a positive value
//! clamps the height and enables W3's internal `ScrollArea`) or fall back to the main window.
//! W2 does not clip panel content itself; use the final placement from `on_placement` or
//! [`TrayWindow::placement`] after a deferred show.
//!
//! The controller installs that panel window's single winit event filter and never touches the main
//! window or registers another icon. Slint 1.18's `SystemTrayIcon` exposes no icon rectangle, so
//! the Windows anchor is the cursor position read from `GetCursorPos` in the click callback. A
//! caller that has a documented physical icon rectangle can pass [`TrayAnchor::icon`] instead.
//! The monitor is chosen from that anchor (`MonitorFromPoint`), so a second monitor with negative
//! coordinates and an icon in the overflow flyout use the same path. The work area excludes the
//! taskbar.

pub mod placement;
#[cfg(target_os = "windows")]
mod windows;

use std::{
    cell::RefCell,
    error::Error,
    fmt,
    rc::Rc,
    time::{Duration, Instant},
};

use slint::{
    ComponentHandle, LogicalSize, PhysicalPosition, PhysicalSize, PlatformError,
    winit_030::{
        EventResult, WinitWindowAccessor,
        winit::{
            event::{ElementState, WindowEvent},
            keyboard::{Key, NamedKey},
        },
    },
};

pub use placement::{
    TRAY_PANEL_GAP_LOGICAL, TRAY_SCREEN_MARGIN_LOGICAL, TrayAnchor, TrayMonitor, TrayPanelSize,
    TrayPlacement, TrayPlacementError, TrayPoint, TrayRect, TraySize, place_tray_panel,
};

/// How long a focus-loss hide can still be paired with the release of the same press.
///
/// Pairing also requires the cursor to be at the same point (within [`TRAY_FOCUS_SAME_PRESS_TOLERANCE`]);
/// the time window only keeps an unrelated later click on the same spot from being consumed.
pub const TRAY_FOCUS_RACE_GUARD: Duration = Duration::from_secs(2);
/// Fallback window when the cursor position is unavailable at either side of the race.
const TRAY_FOCUS_RACE_FALLBACK: Duration = Duration::from_millis(400);
/// Cursor tolerance in physical pixels for treating two positions as the same press.
pub const TRAY_FOCUS_SAME_PRESS_TOLERANCE: i32 = 8;
const PENDING_RETRY_DELAY: Duration = Duration::from_millis(10);
const MAX_PENDING_ATTEMPTS: u32 = 200;

/// Why the panel was hidden. The callback registered with [`TrayWindow::new`] receives this value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayHideReason {
    /// A second click on the tray anchor.
    Toggle,
    Escape,
    /// Focus went to another window (an outside click or Alt+Tab).
    FocusLost,
    /// A close request (for example Alt+F4); it closes only the panel, never the application.
    CloseRequested,
    /// The caller hid the panel explicitly.
    Programmatic,
    /// A deferred show or a re-layout/reposition after a resize failed, so the panel was hidden.
    /// The caller should fall back to the main window.
    LayoutFailed,
}

/// What an anchor click did.
///
/// [`TrayToggle::Shown`] carries the physical placement. When `placement.size_clamped` is true,
/// W7 must set `TrayPanel.available-height` to `placement.logical_size().height` (`0px` means
/// natural height; a positive value clamps the panel height and W3's internal `ScrollArea` owns
/// the overflow) or fall back to the main window. For a deferred show, register
/// [`TrayWindow::on_placement`] and use the confirmed placement it delivers, because the value
/// returned in `Shown` may be an initial estimate when the hint and actual DPI differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayToggle {
    Shown(TrayPlacement),
    Hidden(TrayHideReason),
    /// The click was the release of the press whose focus loss already hid the panel. The same
    /// press is consumed, so the next click opens the panel normally.
    IgnoredFocusRace,
}

/// A typed platform failure. Callers treat any [`TrayWindowError`] as "fall back to the main window".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayPlatformError {
    UnsupportedPlatform,
    CursorUnavailable,
    MonitorUnavailable,
    NoNativeWindow,
    WindowStyleFailed,
    WindowPlacementFailed,
    WindowActivationFailed,
}

impl fmt::Display for TrayPlatformError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::UnsupportedPlatform => "the tray panel window is not supported on this platform",
            Self::CursorUnavailable => "the tray anchor cursor position is unavailable",
            Self::MonitorUnavailable => "the tray anchor monitor or its DPI is unavailable",
            Self::NoNativeWindow => "the tray panel has no native window",
            Self::WindowStyleFailed => "the tray window style could not be applied",
            Self::WindowPlacementFailed => "the tray window could not be positioned",
            Self::WindowActivationFailed => "the tray window could not be activated",
        })
    }
}

/// A managed failure of [`TrayWindow`]. The caller can open the main window in response to any error.
#[derive(Debug)]
pub enum TrayWindowError {
    Show(PlatformError),
    Hide(PlatformError),
    Placement(TrayPlacementError),
    Platform(TrayPlatformError),
}

impl fmt::Display for TrayWindowError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Show(error) => write!(formatter, "could not show the tray panel: {error}"),
            Self::Hide(error) => write!(formatter, "could not hide the tray panel: {error}"),
            Self::Placement(error) => error.fmt(formatter),
            Self::Platform(error) => error.fmt(formatter),
        }
    }
}

impl Error for TrayWindowError {}

/// The narrow platform seam: anchor/monitor queries and the native window steps.
trait TrayPlatform {
    fn cursor_anchor(&self) -> Result<TrayAnchor, TrayWindowError>;
    fn monitor_for(&self, anchor: TrayAnchor) -> Result<TrayMonitor, TrayWindowError>;
    /// Whether Slint has already created a native winit window.
    fn native_window_ready(&self, window: &slint::Window) -> bool;
    /// The authoritative per-monitor DPI of the native window, once it exists.
    fn window_dpi(&self, window: &slint::Window) -> Option<u32>;
    /// Whether the native window already belongs to the monitor containing `anchor`.
    fn window_on_anchor_monitor(&self, window: &slint::Window, anchor: TrayAnchor) -> bool;
    /// Applies the tray style and places the window while it is still hidden; never shows it.
    fn prepare_hidden(
        &self,
        window: &slint::Window,
        placement: &TrayPlacement,
    ) -> Result<(), TrayWindowError>;
    /// Reasserts the tray style, places the visible window and verifies the native rectangle.
    fn apply(
        &self,
        window: &slint::Window,
        placement: &TrayPlacement,
    ) -> Result<(), TrayWindowError>;
    fn activate(&self, window: &slint::Window) -> Result<(), TrayWindowError>;
    fn release_window(&self, _window: &slint::Window) {}
}

#[cfg(not(target_os = "windows"))]
struct UnsupportedPlatform;

#[cfg(not(target_os = "windows"))]
impl TrayPlatform for UnsupportedPlatform {
    fn cursor_anchor(&self) -> Result<TrayAnchor, TrayWindowError> {
        Err(TrayWindowError::Platform(
            TrayPlatformError::UnsupportedPlatform,
        ))
    }

    fn monitor_for(&self, _anchor: TrayAnchor) -> Result<TrayMonitor, TrayWindowError> {
        Err(TrayWindowError::Platform(
            TrayPlatformError::UnsupportedPlatform,
        ))
    }

    fn native_window_ready(&self, _window: &slint::Window) -> bool {
        false
    }

    fn window_dpi(&self, _window: &slint::Window) -> Option<u32> {
        None
    }

    fn window_on_anchor_monitor(&self, _window: &slint::Window, _anchor: TrayAnchor) -> bool {
        true
    }

    fn prepare_hidden(
        &self,
        _window: &slint::Window,
        _placement: &TrayPlacement,
    ) -> Result<(), TrayWindowError> {
        Ok(())
    }

    fn apply(
        &self,
        _window: &slint::Window,
        _placement: &TrayPlacement,
    ) -> Result<(), TrayWindowError> {
        Ok(())
    }

    fn activate(&self, _window: &slint::Window) -> Result<(), TrayWindowError> {
        Ok(())
    }
}

fn system_platform() -> Rc<dyn TrayPlatform> {
    #[cfg(target_os = "windows")]
    {
        Rc::new(windows::WindowsPlatform)
    }
    #[cfg(not(target_os = "windows"))]
    {
        Rc::new(UnsupportedPlatform)
    }
}

trait TrayScheduler {
    fn schedule(&self, delay: Duration, task: Box<dyn FnOnce()>);
}

struct SlintScheduler;

impl TrayScheduler for SlintScheduler {
    fn schedule(&self, delay: Duration, task: Box<dyn FnOnce()>) {
        slint::Timer::single_shot(delay, task);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PendingStage {
    /// The native window exists (or will be created hidden), but has not been moved to the
    /// anchor monitor yet.
    Position,
    /// The hidden window has been moved; wait for the native DPI and Slint's scale/size.
    AwaitScale,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct PendingShow {
    anchor: TrayAnchor,
    panel_size: TrayPanelSize,
    stage: PendingStage,
    attempts: u32,
    generation: u64,
}

#[derive(Clone, Copy, Debug)]
struct FocusHidden {
    at: Instant,
    cursor: Option<TrayPoint>,
}

#[derive(Default)]
struct TrayWindowState {
    open: bool,
    focused: bool,
    anchor: Option<TrayAnchor>,
    placement: Option<TrayPlacement>,
    pending: Option<PendingShow>,
    focus_hidden: Option<FocusHidden>,
    reflow_scheduled: bool,
    retry_scheduled: bool,
    generation: u64,
}

type HiddenCallback = Rc<dyn Fn(TrayHideReason)>;
type PlacementCallback = Rc<dyn Fn(TrayPlacement)>;

struct TrayWindowShared<C: ComponentHandle + 'static> {
    /// The controller owns the component, so keeping it alive keeps the panel window alive.
    component: C,
    platform: Rc<dyn TrayPlatform>,
    scheduler: Rc<dyn TrayScheduler>,
    state: RefCell<TrayWindowState>,
    on_hidden: RefCell<Option<HiddenCallback>>,
    on_placement: RefCell<Option<PlacementCallback>>,
}

impl<C: ComponentHandle + 'static> Drop for TrayWindowShared<C> {
    fn drop(&mut self) {
        // Window::show() keeps Slint's own strong reference to the component until hide() is
        // called. Hide first while this component handle is still alive, then release the native
        // style guard; otherwise an open panel would outlive its controller without an event filter.
        let window = self.component.window();
        let _ = window.hide();
        self.platform.release_window(window);
    }
}

/// Controls one separate Slint panel window, outside the main window.
///
/// `C` is any component inheriting `Window`; the controller owns a strong handle to it and never
/// creates a window or a tray icon. W7 wraps `TrayPanel` in such a component (with `no-frame:
/// true`) and passes the panel's preferred logical size to [`show`](Self::show) or
/// [`toggle`](Self::toggle).
pub struct TrayWindow<C: ComponentHandle + 'static> {
    shared: Rc<TrayWindowShared<C>>,
}

impl<C: ComponentHandle + 'static> Clone for TrayWindow<C> {
    fn clone(&self) -> Self {
        Self {
            shared: Rc::clone(&self.shared),
        }
    }
}

impl<C: ComponentHandle + 'static> TrayWindow<C> {
    /// Registers the controller on `component`'s window and receives every hide reason.
    pub fn new(component: &C, on_hidden: impl Fn(TrayHideReason) + 'static) -> Self {
        Self::with_platform(component, system_platform(), Rc::new(on_hidden))
    }

    /// Registers a callback for confirmed placement changes: a direct show, a deferred show when
    /// the native scale/size have settled, and a resize reflow. W7 uses this confirmed placement
    /// for `TrayPanel.available-height` when `size_clamped` is true. The callback replaces a
    /// previously registered one.
    pub fn on_placement(&self, callback: impl Fn(TrayPlacement) + 'static) {
        *self.shared.on_placement.borrow_mut() = Some(Rc::new(callback));
    }

    fn with_platform(
        component: &C,
        platform: Rc<dyn TrayPlatform>,
        on_hidden: HiddenCallback,
    ) -> Self {
        Self::with_platform_and_scheduler(component, platform, Rc::new(SlintScheduler), on_hidden)
    }

    fn with_platform_and_scheduler(
        component: &C,
        platform: Rc<dyn TrayPlatform>,
        scheduler: Rc<dyn TrayScheduler>,
        on_hidden: HiddenCallback,
    ) -> Self {
        let shared = Rc::new(TrayWindowShared {
            component: component.clone_strong(),
            platform,
            scheduler,
            state: RefCell::new(TrayWindowState::default()),
            on_hidden: RefCell::new(Some(on_hidden)),
            on_placement: RefCell::new(None),
        });
        let weak = Rc::downgrade(&shared);
        component.window().on_winit_window_event(move |_, event| {
            let Some(shared) = weak.upgrade() else {
                return EventResult::Propagate;
            };
            shared.on_winit_event(event)
        });
        Self { shared }
    }

    /// Whether the panel is currently open according to the controller (including a deferred show).
    pub fn is_open(&self) -> bool {
        self.shared.state.borrow().open
    }

    /// The last known physical placement while the panel is open. During a deferred show this is
    /// the initial estimate until the native scale/size settle and [`Self::on_placement`] reports
    /// the confirmed placement.
    pub fn placement(&self) -> Option<TrayPlacement> {
        self.shared.state.borrow().placement
    }

    /// Opens the panel at `anchor` using `panel_size` in logical pixels.
    ///
    /// The placement is computed synchronously. When the wrapper has no native window yet or the
    /// target monitor has another scale, the window is shown on a later event loop turn after its
    /// scale and size are settled; a failure of that deferred step arrives as
    /// [`TrayHideReason::LayoutFailed`] through the hide callback.
    pub fn show(
        &self,
        anchor: TrayAnchor,
        panel_size: LogicalSize,
    ) -> Result<TrayPlacement, TrayWindowError> {
        self.show_at(anchor, panel_size, Instant::now())
    }

    /// Opens the panel at the current cursor position.
    pub fn show_at_cursor(
        &self,
        panel_size: LogicalSize,
    ) -> Result<TrayPlacement, TrayWindowError> {
        let anchor = self.shared.platform.cursor_anchor()?;
        self.show_at(anchor, panel_size, Instant::now())
    }

    /// Hides an open panel on a repeated anchor click, or opens it at `anchor`.
    pub fn toggle(
        &self,
        anchor: TrayAnchor,
        panel_size: LogicalSize,
    ) -> Result<TrayToggle, TrayWindowError> {
        self.toggle_at(anchor, panel_size, Instant::now())
    }

    /// Toggles at the current cursor position; hiding does not need to read the cursor again.
    pub fn toggle_at_cursor(&self, panel_size: LogicalSize) -> Result<TrayToggle, TrayWindowError> {
        self.toggle_at_cursor_at(panel_size, Instant::now())
    }

    /// Hides the panel explicitly (for example before opening the main window or quitting).
    /// Returns whether an open panel was hidden.
    pub fn hide(&self) -> Result<bool, TrayWindowError> {
        self.shared
            .hide_at(TrayHideReason::Programmatic, Instant::now())
    }

    /// Recomputes the placement from the window's current size and repositions the panel. It does
    /// not activate the window.
    pub fn refresh(&self) -> Result<Option<TrayPlacement>, TrayWindowError> {
        self.shared.refresh_after_layout(Instant::now())
    }

    fn show_at(
        &self,
        anchor: TrayAnchor,
        panel_size: LogicalSize,
        now: Instant,
    ) -> Result<TrayPlacement, TrayWindowError> {
        self.shared.show_at(anchor, panel_size, now)
    }

    fn toggle_at(
        &self,
        anchor: TrayAnchor,
        panel_size: LogicalSize,
        now: Instant,
    ) -> Result<TrayToggle, TrayWindowError> {
        if self.shared.state.borrow().open {
            return self.shared.hide_open_with_toggle(now);
        }
        let click_point = anchor_point(anchor);
        let focus_race = {
            let state = self.shared.state.borrow();
            is_focus_race(state.focus_hidden.as_ref(), click_point, now)
        };
        if focus_race {
            // The release of the press that caused the focus-loss hide is consumed, so the next
            // click opens normally instead of being swallowed by a time window.
            self.shared.state.borrow_mut().focus_hidden = None;
            return Ok(TrayToggle::IgnoredFocusRace);
        }
        Ok(TrayToggle::Shown(
            self.shared.show_at(anchor, panel_size, now)?,
        ))
    }

    fn toggle_at_cursor_at(
        &self,
        panel_size: LogicalSize,
        now: Instant,
    ) -> Result<TrayToggle, TrayWindowError> {
        if self.shared.state.borrow().open {
            return self.shared.hide_open_with_toggle(now);
        }
        let anchor = self.shared.platform.cursor_anchor()?;
        self.toggle_at(anchor, panel_size, now)
    }

    #[cfg(test)]
    fn handle_escape_at(&self, now: Instant) -> Result<bool, TrayWindowError> {
        self.shared.hide_at(TrayHideReason::Escape, now)
    }

    #[cfg(test)]
    fn handle_focus_at(&self, focused: bool, now: Instant) {
        self.shared.handle_focus_at(focused, now);
    }

    #[cfg(test)]
    fn refresh_at(&self, now: Instant) -> Result<Option<TrayPlacement>, TrayWindowError> {
        self.shared.refresh_after_layout(now)
    }

    #[cfg(test)]
    fn dispatch_winit_event(&self, event: &WindowEvent) -> EventResult {
        self.shared.on_winit_event(event)
    }

    #[cfg(test)]
    fn key_input_at(&self, state: ElementState, key: &Key, now: Instant) -> EventResult {
        self.shared.on_key_input_at(state, key, now)
    }
}

impl<C: ComponentHandle + 'static> TrayWindowShared<C> {
    fn show_at(
        self: &Rc<Self>,
        anchor: TrayAnchor,
        panel_size: LogicalSize,
        now: Instant,
    ) -> Result<TrayPlacement, TrayWindowError> {
        let window = self.component.window();
        let hint_monitor = self.platform.monitor_for(anchor)?;
        let requested_size = TrayPanelSize::new(panel_size.width, panel_size.height);
        let native_ready = self.platform.native_window_ready(window);
        // When the HWND already exists on the anchor's monitor, GetDpiForWindow (through winit's
        // scale factor) is authoritative over GetDpiForMonitor's hint. When it is on another
        // monitor, keep the anchor-monitor hint for the hidden move; the deferred step will read
        // the authoritative DPI again after the move.
        let effective_monitor =
            if native_ready && self.platform.window_on_anchor_monitor(window, anchor) {
                TrayMonitor::new(
                    hint_monitor.work_area,
                    self.platform.window_dpi(window).unwrap_or(hint_monitor.dpi),
                )
            } else {
                hint_monitor
            };
        let placement = place_tray_panel(anchor, requested_size, effective_monitor)
            .map_err(TrayWindowError::Placement)?;
        let target_size = PhysicalSize::new(placement.size.width, placement.size.height);

        let (was_open, was_pending) = {
            let state = self.state.borrow();
            (state.open, state.pending.is_some())
        };
        if was_open && was_pending {
            // A new explicit show replaces the pending one; keep the native window hidden until
            // the new placement is settled.
            let _ = window.hide();
            self.clear_closed_state();
        }
        let was_open = was_open && !was_pending;

        let target_scale = scale_for_dpi(effective_monitor.dpi);
        let geometry_ready = native_ready
            && scale_matches(window.scale_factor(), target_scale)
            && window.size() == target_size;

        if geometry_ready && was_open {
            window.set_size(target_size);
            window.set_position(PhysicalPosition::new(
                placement.position.x,
                placement.position.y,
            ));
            let applied = self
                .platform
                .apply(window, &placement)
                .and_then(|()| self.platform.activate(window));
            if let Err(error) = applied {
                self.abandon_open(window, true);
                return Err(error);
            }
            self.note_shown(anchor, placement);
            self.notify_placement(placement);
            window.request_redraw();
            return Ok(placement);
        }

        if geometry_ready {
            // Existing hidden native window on the right DPI and size: style and position it
            // before ShowWindow, so the first frame never appears with a foreign scale or an
            // app-window style.
            window.set_size(target_size);
            window.set_position(PhysicalPosition::new(
                placement.position.x,
                placement.position.y,
            ));
            if let Err(error) = self.platform.prepare_hidden(window, &placement) {
                self.abandon_open(window, false);
                return Err(error);
            }
            if let Err(error) = window.show() {
                self.abandon_open(window, false);
                return Err(TrayWindowError::Show(error));
            }
            if let Err(error) = self
                .platform
                .apply(window, &placement)
                .and_then(|()| self.platform.activate(window))
            {
                self.abandon_open(window, false);
                return Err(error);
            }
            self.note_shown(anchor, placement);
            self.notify_placement(placement);
            window.request_redraw();
            return Ok(placement);
        }

        // Deferred path: either the native window does not exist yet (lazy wrapper), or its DPI
        // /size has not settled. Keep it hidden until the pending helper has the right geometry.
        if was_open {
            let _ = window.hide();
        }
        if !native_ready {
            window.set_size(target_size);
            window.set_position(PhysicalPosition::new(
                placement.position.x,
                placement.position.y,
            ));
            // `show()` registers the inactive window so winit creates a native window on its next
            // turn. `hide()` immediately clears the visibility attribute again: the window is
            // created hidden and cannot flash at the wrong scale or with a taskbar style.
            if let Err(error) = window.show() {
                self.abandon_open(window, false);
                return Err(TrayWindowError::Show(error));
            }
            if let Err(error) = window.hide() {
                self.abandon_open(window, false);
                return Err(TrayWindowError::Hide(error));
            }
        } else {
            window.set_size(target_size);
            window.set_position(PhysicalPosition::new(
                placement.position.x,
                placement.position.y,
            ));
            if let Err(error) = self.platform.prepare_hidden(window, &placement) {
                self.abandon_open(window, was_open);
                return Err(error);
            }
        }

        {
            let mut state = self.state.borrow_mut();
            state.generation = state.generation.wrapping_add(1);
            state.open = true;
            state.focused = false;
            state.anchor = Some(anchor);
            state.placement = Some(placement);
            state.pending = Some(PendingShow {
                anchor,
                panel_size: requested_size,
                stage: if native_ready {
                    PendingStage::AwaitScale
                } else {
                    PendingStage::Position
                },
                attempts: 0,
                generation: state.generation,
            });
            state.focus_hidden = None;
            state.retry_scheduled = false;
            state.reflow_scheduled = false;
        }
        let _ = now;
        self.schedule_pending_retry(Duration::ZERO);
        Ok(placement)
    }

    fn note_shown(&self, anchor: TrayAnchor, placement: TrayPlacement) {
        let mut state = self.state.borrow_mut();
        state.open = true;
        state.focused = true;
        state.anchor = Some(anchor);
        state.placement = Some(placement);
        state.pending = None;
        state.focus_hidden = None;
        state.retry_scheduled = false;
        state.generation = state.generation.wrapping_add(1);
    }

    fn notify_placement(&self, placement: TrayPlacement) {
        let callback = self.on_placement.borrow().clone();
        if let Some(callback) = callback {
            callback(placement);
        }
    }

    fn clear_closed_state(&self) {
        let mut state = self.state.borrow_mut();
        state.open = false;
        state.focused = false;
        state.anchor = None;
        state.placement = None;
        state.pending = None;
        state.retry_scheduled = false;
        state.reflow_scheduled = false;
        state.generation = state.generation.wrapping_add(1);
    }

    /// Hides and clears the state after a failed show/reposition. A previously open panel notifies
    /// the caller so it can fall back; a failed first show only returns the error.
    fn abandon_open(&self, window: &slint::Window, was_open: bool) {
        let _ = window.hide();
        let callback = {
            let mut state = self.state.borrow_mut();
            state.open = false;
            state.focused = false;
            state.anchor = None;
            state.placement = None;
            state.pending = None;
            state.focus_hidden = None;
            state.retry_scheduled = false;
            state.reflow_scheduled = false;
            state.generation = state.generation.wrapping_add(1);
            if was_open {
                self.on_hidden.borrow().clone()
            } else {
                None
            }
        };
        if let Some(callback) = callback {
            callback(TrayHideReason::LayoutFailed);
        }
    }

    fn fail_pending(&self, generation: u64) {
        let window = self.component.window();
        let (callback, failed) = {
            let mut state = self.state.borrow_mut();
            if state.generation != generation || !state.open {
                return;
            }
            state.open = false;
            state.focused = false;
            state.anchor = None;
            state.placement = None;
            state.pending = None;
            state.focus_hidden = None;
            state.retry_scheduled = false;
            state.reflow_scheduled = false;
            state.generation = state.generation.wrapping_add(1);
            (self.on_hidden.borrow().clone(), true)
        };
        if failed {
            let _ = window.hide();
            if let Some(callback) = callback {
                callback(TrayHideReason::LayoutFailed);
            }
        }
    }

    fn schedule_pending_retry(self: &Rc<Self>, delay: Duration) {
        let generation = {
            let mut state = self.state.borrow_mut();
            if !state.open || state.pending.is_none() || state.retry_scheduled {
                return;
            }
            state.retry_scheduled = true;
            state.generation
        };
        let weak = Rc::downgrade(self);
        self.scheduler.schedule(
            delay,
            Box::new(move || {
                let Some(shared) = weak.upgrade() else {
                    return;
                };
                {
                    let mut state = shared.state.borrow_mut();
                    if state.generation != generation {
                        return;
                    }
                    state.retry_scheduled = false;
                }
                shared.try_complete_pending(Instant::now());
            }),
        );
    }

    fn try_complete_pending(self: &Rc<Self>, _now: Instant) {
        let pending = {
            let state = self.state.borrow();
            if !state.open {
                return;
            }
            match state.pending {
                Some(pending) if pending.generation == state.generation => pending,
                _ => return,
            }
        };
        if pending.attempts >= MAX_PENDING_ATTEMPTS {
            self.fail_pending(pending.generation);
            return;
        }
        {
            let mut state = self.state.borrow_mut();
            if state.generation != pending.generation || !state.open {
                return;
            }
            if let Some(active) = state.pending.as_mut() {
                active.attempts += 1;
            }
        }

        let window = self.component.window();
        if !self.platform.native_window_ready(window) {
            self.schedule_pending_retry(PENDING_RETRY_DELAY);
            return;
        }
        if window.is_visible() {
            let _ = window.hide();
        }
        let monitor = match self.platform.monitor_for(pending.anchor) {
            Ok(monitor) => monitor,
            Err(_) => {
                self.fail_pending(pending.generation);
                return;
            }
        };

        match pending.stage {
            PendingStage::Position => {
                let placement = match place_tray_panel(pending.anchor, pending.panel_size, monitor)
                {
                    Ok(placement) => placement,
                    Err(_) => {
                        self.fail_pending(pending.generation);
                        return;
                    }
                };
                window.set_size(PhysicalSize::new(
                    placement.size.width,
                    placement.size.height,
                ));
                window.set_position(PhysicalPosition::new(
                    placement.position.x,
                    placement.position.y,
                ));
                if self.platform.prepare_hidden(window, &placement).is_err() {
                    self.fail_pending(pending.generation);
                    return;
                }
                {
                    let mut state = self.state.borrow_mut();
                    if state.generation != pending.generation || !state.open {
                        return;
                    }
                    if let Some(active) = state.pending.as_mut() {
                        active.stage = PendingStage::AwaitScale;
                    }
                }
                self.schedule_pending_retry(PENDING_RETRY_DELAY);
            }
            PendingStage::AwaitScale => {
                let actual_dpi = self.platform.window_dpi(window).unwrap_or(monitor.dpi);
                let actual_scale = scale_for_dpi(actual_dpi);
                if !scale_matches(window.scale_factor(), actual_scale) {
                    self.schedule_pending_retry(PENDING_RETRY_DELAY);
                    return;
                }
                let actual_monitor = TrayMonitor::new(monitor.work_area, actual_dpi);
                let placement =
                    match place_tray_panel(pending.anchor, pending.panel_size, actual_monitor) {
                        Ok(placement) => placement,
                        Err(_) => {
                            self.fail_pending(pending.generation);
                            return;
                        }
                    };
                let target_size = PhysicalSize::new(placement.size.width, placement.size.height);
                if window.size() != target_size {
                    window.set_size(target_size);
                    window.set_position(PhysicalPosition::new(
                        placement.position.x,
                        placement.position.y,
                    ));
                    if self.platform.prepare_hidden(window, &placement).is_err() {
                        self.fail_pending(pending.generation);
                        return;
                    }
                    self.schedule_pending_retry(PENDING_RETRY_DELAY);
                    return;
                }
                if self.platform.prepare_hidden(window, &placement).is_err() {
                    self.fail_pending(pending.generation);
                    return;
                }
                {
                    let state = self.state.borrow();
                    if state.generation != pending.generation
                        || !state.open
                        || state.pending.is_none()
                    {
                        return;
                    }
                }
                if window.show().is_err() {
                    self.fail_pending(pending.generation);
                    return;
                }
                if self
                    .platform
                    .apply(window, &placement)
                    .and_then(|()| self.platform.activate(window))
                    .is_err()
                {
                    let _ = window.hide();
                    self.fail_pending(pending.generation);
                    return;
                }
                let mut state = self.state.borrow_mut();
                if state.generation != pending.generation || !state.open {
                    drop(state);
                    let _ = window.hide();
                    return;
                }
                state.pending = None;
                state.placement = Some(placement);
                state.anchor = Some(pending.anchor);
                state.focused = true;
                state.focus_hidden = None;
                state.retry_scheduled = false;
                state.generation = state.generation.wrapping_add(1);
                drop(state);
                self.notify_placement(placement);
                window.request_redraw();
            }
        }
    }

    fn hide_open_with_toggle(&self, now: Instant) -> Result<TrayToggle, TrayWindowError> {
        if self.hide_at(TrayHideReason::Toggle, now)? {
            Ok(TrayToggle::Hidden(TrayHideReason::Toggle))
        } else {
            Ok(TrayToggle::IgnoredFocusRace)
        }
    }

    fn hide_at(&self, reason: TrayHideReason, now: Instant) -> Result<bool, TrayWindowError> {
        if !self.state.borrow().open {
            return Ok(false);
        }
        let focus_cursor = if reason == TrayHideReason::FocusLost {
            self.platform.cursor_anchor().ok().map(anchor_point)
        } else {
            None
        };
        self.component
            .window()
            .hide()
            .map_err(TrayWindowError::Hide)?;
        let callback = {
            let mut state = self.state.borrow_mut();
            state.open = false;
            state.focused = false;
            state.anchor = None;
            state.placement = None;
            state.pending = None;
            state.retry_scheduled = false;
            state.reflow_scheduled = false;
            state.generation = state.generation.wrapping_add(1);
            state.focus_hidden = (reason == TrayHideReason::FocusLost).then_some(FocusHidden {
                at: now,
                cursor: focus_cursor,
            });
            self.on_hidden.borrow().clone()
        };
        if let Some(callback) = callback {
            callback(reason);
        }
        Ok(true)
    }

    fn handle_focus_at(&self, focused: bool, now: Instant) {
        if focused {
            let mut state = self.state.borrow_mut();
            if state.open && state.pending.is_none() {
                state.focused = true;
            }
            return;
        }
        let should_hide = {
            let state = self.state.borrow();
            state.open && state.focused
        };
        if should_hide && let Err(error) = self.hide_at(TrayHideReason::FocusLost, now) {
            tracing::warn!("could not hide the tray panel after focus loss: {error}");
        }
    }

    fn refresh_after_layout(&self, now: Instant) -> Result<Option<TrayPlacement>, TrayWindowError> {
        match self.reflow() {
            Ok(placement) => Ok(placement),
            Err(error) => {
                if let Err(hide_error) = self.hide_at(TrayHideReason::LayoutFailed, now) {
                    tracing::warn!(
                        "could not hide the tray panel after a layout failure: {hide_error}"
                    );
                }
                Err(error)
            }
        }
    }

    fn reflow(&self) -> Result<Option<TrayPlacement>, TrayWindowError> {
        let (open, anchor, pending) = {
            let state = self.state.borrow();
            (state.open, state.anchor, state.pending.is_some())
        };
        if !open || pending {
            return Ok(None);
        }
        let anchor = anchor.ok_or(TrayWindowError::Platform(TrayPlatformError::NoNativeWindow))?;
        let window = self.component.window();
        let physical = window.size();
        let scale = window.scale_factor();
        if physical.width == 0 || physical.height == 0 || !scale.is_finite() || scale <= 0.0 {
            return Err(TrayWindowError::Placement(
                TrayPlacementError::InvalidPanelSize,
            ));
        }
        let panel_size = logical_size_from_physical(physical, scale);
        let monitor = self.platform.monitor_for(anchor)?;
        let actual_dpi = self.platform.window_dpi(window).unwrap_or(monitor.dpi);
        let actual_monitor = TrayMonitor::new(monitor.work_area, actual_dpi);
        let placement = place_tray_panel(anchor, panel_size, actual_monitor)
            .map_err(TrayWindowError::Placement)?;
        let target_size = PhysicalSize::new(placement.size.width, placement.size.height);
        if physical != target_size {
            window.set_size(target_size);
        }
        self.platform.apply(window, &placement)?;
        let updated = {
            let mut state = self.state.borrow_mut();
            if state.open {
                state.placement = Some(placement);
                true
            } else {
                false
            }
        };
        if updated {
            self.notify_placement(placement);
            Ok(Some(placement))
        } else {
            Ok(None)
        }
    }

    fn on_key_input_at(&self, key_state: ElementState, key: &Key, now: Instant) -> EventResult {
        if key_state != ElementState::Pressed || key != &Key::Named(NamedKey::Escape) {
            return EventResult::Propagate;
        }
        if !self.state.borrow().open {
            return EventResult::Propagate;
        }
        match self.hide_at(TrayHideReason::Escape, now) {
            Ok(true) => EventResult::PreventDefault,
            Ok(false) => EventResult::Propagate,
            Err(error) => {
                tracing::warn!("could not hide the tray panel on Escape: {error}");
                EventResult::Propagate
            }
        }
    }

    fn on_winit_event(self: &Rc<Self>, event: &WindowEvent) -> EventResult {
        match event {
            WindowEvent::KeyboardInput { event, .. } => {
                self.on_key_input_at(event.state, &event.logical_key, Instant::now())
            }
            WindowEvent::Focused(focused) => {
                self.handle_focus_at(*focused, Instant::now());
                EventResult::Propagate
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                if self.state.borrow().pending.is_some() {
                    self.schedule_pending_retry(Duration::ZERO);
                } else {
                    self.schedule_refresh();
                }
                EventResult::Propagate
            }
            WindowEvent::CloseRequested => {
                if !self.state.borrow().open {
                    return EventResult::Propagate;
                }
                match self.hide_at(TrayHideReason::CloseRequested, Instant::now()) {
                    Ok(true) => EventResult::PreventDefault,
                    Ok(false) => EventResult::Propagate,
                    Err(error) => {
                        tracing::warn!("could not hide the tray panel on close: {error}");
                        EventResult::Propagate
                    }
                }
            }
            _ => EventResult::Propagate,
        }
    }

    fn schedule_refresh(self: &Rc<Self>) {
        {
            let mut state = self.state.borrow_mut();
            if state.reflow_scheduled || !state.open || state.pending.is_some() {
                return;
            }
            state.reflow_scheduled = true;
        }
        let weak = Rc::downgrade(self);
        self.scheduler.schedule(
            Duration::ZERO,
            Box::new(move || {
                let Some(shared) = weak.upgrade() else {
                    return;
                };
                shared.state.borrow_mut().reflow_scheduled = false;
                if let Err(error) = shared.refresh_after_layout(Instant::now()) {
                    tracing::warn!("could not re-layout the tray panel: {error}");
                }
            }),
        );
    }
}

fn anchor_point(anchor: TrayAnchor) -> TrayPoint {
    match anchor {
        TrayAnchor::Point(point) => point,
        TrayAnchor::Icon(rect) => TrayPoint::new(
            ((i64::from(rect.left) + i64::from(rect.right)) / 2) as i32,
            ((i64::from(rect.top) + i64::from(rect.bottom)) / 2) as i32,
        ),
    }
}

fn scale_for_dpi(dpi: u32) -> f64 {
    f64::from(dpi) / 96.0
}

fn scale_matches(current: f32, target: f64) -> bool {
    current.is_finite() && (f64::from(current) - target).abs() <= 0.001
}

fn points_close(left: TrayPoint, right: TrayPoint) -> bool {
    (i64::from(left.x) - i64::from(right.x)).abs() <= i64::from(TRAY_FOCUS_SAME_PRESS_TOLERANCE)
        && (i64::from(left.y) - i64::from(right.y)).abs()
            <= i64::from(TRAY_FOCUS_SAME_PRESS_TOLERANCE)
}

fn is_focus_race(hidden: Option<&FocusHidden>, click_point: TrayPoint, now: Instant) -> bool {
    let Some(hidden) = hidden else {
        return false;
    };
    let Some(elapsed) = now.checked_duration_since(hidden.at) else {
        return false;
    };
    if elapsed > TRAY_FOCUS_RACE_GUARD {
        return false;
    }
    match hidden.cursor {
        Some(cursor) => points_close(cursor, click_point),
        None => elapsed <= TRAY_FOCUS_RACE_FALLBACK,
    }
}

/// Converts a physical window size back to logical pixels for a reflow.
///
/// Physical sizes were rounded up when the panel was laid out. Subtracting half a physical pixel
/// before converting keeps `ceil(logical * scale)` at the same physical size at fractional DPI,
/// so a resize event cannot start a one-pixel growth loop.
fn logical_size_from_physical(size: PhysicalSize, scale: f32) -> TrayPanelSize {
    let scale = f64::from(scale);
    let logical = |physical: u32| ((f64::from(physical) - 0.5).max(0.5) / scale) as f32;
    TrayPanelSize::new(logical(size.width), logical(size.height))
}

#[cfg(test)]
mod tests;
