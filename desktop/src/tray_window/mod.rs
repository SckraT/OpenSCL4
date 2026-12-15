//! The separate tray panel window: placement next to the anchor that opened it and hiding it again.
//!
//! The geometry and the lifecycle rules are portable. Windows owns only the platform queries and
//! window-style calls; see [`placement`] for the table-tested placement rules.
//!
//! # Wiring in W7
//!
//! Wrap `TrayPanel` in a component inheriting `Window` with `no-frame: true`, create that component
//! and call [`TrayWindow::new`] with it. Keep the returned controller (it is `Clone`) in the tray's
//! click handler and call [`TrayWindow::toggle_at_cursor`] with the panel's logical preferred size
//! (the `376px` width and its adaptive height). Any [`Err`] is the managed fallback signal: open
//! the main window. [`TrayToggle::IgnoredFocusRace`] is not an error; it means the click was the
//! release of the click whose focus loss already hid the panel.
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
            event::{ElementState, KeyEvent, WindowEvent},
            keyboard::{Key, NamedKey},
        },
    },
};

pub use placement::{
    TRAY_PANEL_GAP_LOGICAL, TRAY_SCREEN_MARGIN_LOGICAL, TrayAnchor, TrayMonitor, TrayPanelSize,
    TrayPlacement, TrayPlacementError, TrayPoint, TrayRect, TraySize, place_tray_panel,
};

/// How long after a focus-loss hide an anchor click is treated as the tail of that same click.
pub const TRAY_FOCUS_RACE_GUARD: Duration = Duration::from_millis(400);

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
    /// Re-layout or repositioning after a resize failed, so the panel was hidden.
    LayoutFailed,
}

/// What an anchor click did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayToggle {
    Shown(TrayPlacement),
    Hidden(TrayHideReason),
    /// The click was the release of the press whose focus loss already hid the panel.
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
    ComponentGone,
    Show(PlatformError),
    Hide(PlatformError),
    Placement(TrayPlacementError),
    Platform(TrayPlatformError),
}

impl fmt::Display for TrayWindowError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ComponentGone => formatter.write_str("the tray panel component no longer exists"),
            Self::Show(error) => write!(formatter, "could not show the tray panel: {error}"),
            Self::Hide(error) => write!(formatter, "could not hide the tray panel: {error}"),
            Self::Placement(error) => error.fmt(formatter),
            Self::Platform(error) => error.fmt(formatter),
        }
    }
}

impl Error for TrayWindowError {}

/// The narrow platform seam: read the anchor and its monitor, then apply a placement/activate the window.
trait TrayPlatform {
    fn cursor_anchor(&self) -> Result<TrayAnchor, TrayWindowError>;
    fn monitor_for(&self, anchor: TrayAnchor) -> Result<TrayMonitor, TrayWindowError>;
    fn apply(
        &self,
        window: &slint::Window,
        placement: &TrayPlacement,
    ) -> Result<(), TrayWindowError>;
    fn activate(&self, window: &slint::Window) -> Result<(), TrayWindowError>;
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

#[derive(Default)]
struct TrayWindowState {
    open: bool,
    focused: bool,
    anchor: Option<TrayAnchor>,
    placement: Option<TrayPlacement>,
    hidden_by_focus_at: Option<Instant>,
    reflow_scheduled: bool,
}

type HiddenCallback = Rc<dyn Fn(TrayHideReason)>;

struct TrayWindowShared<C: ComponentHandle + 'static> {
    component: slint::Weak<C>,
    platform: Rc<dyn TrayPlatform>,
    state: RefCell<TrayWindowState>,
    on_hidden: RefCell<Option<HiddenCallback>>,
}

/// Controls one separate Slint panel window, outside the main window.
///
/// `C` is any component inheriting `Window`; the controller holds only a weak handle and never
/// creates a window or a tray icon. W7 wraps `TrayPanel` in such a component and passes the
/// panel's preferred logical size (the logical `376px` width and adaptive height) to [`show`](Self::show)
/// or [`toggle`](Self::toggle). The size is converted to physical pixels once, using the DPI of the
/// monitor that contains the anchor.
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

    fn with_platform(
        component: &C,
        platform: Rc<dyn TrayPlatform>,
        on_hidden: HiddenCallback,
    ) -> Self {
        let shared = Rc::new(TrayWindowShared {
            component: component.as_weak(),
            platform,
            state: RefCell::new(TrayWindowState::default()),
            on_hidden: RefCell::new(Some(on_hidden)),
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

    /// Whether the panel is currently open according to the controller.
    pub fn is_open(&self) -> bool {
        self.shared.state.borrow().open
    }

    /// The last physical placement, while the panel is open.
    pub fn placement(&self) -> Option<TrayPlacement> {
        self.shared.state.borrow().placement
    }

    /// Opens the panel at `anchor` using `panel_size` in logical pixels.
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

    /// Recomputes the placement from the window's current size and activates it, for callers that
    /// changed the panel content without a native resize event yet.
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
        let open = self.shared.state.borrow().open;
        if open {
            return self.shared.hide_open_with_toggle(now);
        }
        let focus_race = self
            .shared
            .state
            .borrow()
            .hidden_by_focus_at
            .is_some_and(|hidden_at| {
                now.checked_duration_since(hidden_at)
                    .is_some_and(|elapsed| elapsed < TRAY_FOCUS_RACE_GUARD)
            });
        if focus_race {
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
}

impl<C: ComponentHandle + 'static> TrayWindowShared<C> {
    fn show_at(
        &self,
        anchor: TrayAnchor,
        panel_size: LogicalSize,
        _now: Instant,
    ) -> Result<TrayPlacement, TrayWindowError> {
        let component = self
            .component
            .upgrade()
            .ok_or(TrayWindowError::ComponentGone)?;
        let window = component.window();
        let monitor = self.platform.monitor_for(anchor)?;
        let placement = place_tray_panel(
            anchor,
            TrayPanelSize::new(panel_size.width, panel_size.height),
            monitor,
        )
        .map_err(TrayWindowError::Placement)?;
        let was_open = self.state.borrow().open;

        // Set both before the first show: Slint stores them in the winit window attributes, so the
        // window is created at the final physical position and size and the first frame does not
        // appear at the default location on another monitor.
        window.set_size(PhysicalSize::new(
            placement.size.width,
            placement.size.height,
        ));
        window.set_position(PhysicalPosition::new(
            placement.position.x,
            placement.position.y,
        ));
        if !was_open && let Err(error) = window.show() {
            let _ = window.hide();
            return Err(TrayWindowError::Show(error));
        }

        let applied = self
            .platform
            .apply(window, &placement)
            .and_then(|()| self.platform.activate(window));
        if let Err(error) = applied {
            let _ = window.hide();
            if was_open {
                self.clear_open_state();
                self.notify_hidden(TrayHideReason::LayoutFailed);
            }
            return Err(error);
        }

        let mut state = self.state.borrow_mut();
        state.open = true;
        // `platform.activate` verified that the window is foreground (on Windows, with
        // GetForegroundWindow). Winit may deliver `Focused(true)` re-entrantly from inside
        // `show()`, before this state is marked open, so the controller records the known
        // activation itself; otherwise the first `Focused(false)` after reopening would be
        // ignored and an outside click would leave the panel on screen.
        state.focused = true;
        state.anchor = Some(anchor);
        state.placement = Some(placement);
        state.hidden_by_focus_at = None;
        drop(state);
        window.request_redraw();
        Ok(placement)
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
        if let Some(component) = self.component.upgrade() {
            component.window().hide().map_err(TrayWindowError::Hide)?;
        }
        self.clear_open_state();
        let mut state = self.state.borrow_mut();
        state.hidden_by_focus_at = (reason == TrayHideReason::FocusLost).then_some(now);
        drop(state);
        self.notify_hidden(reason);
        Ok(true)
    }

    fn clear_open_state(&self) {
        let mut state = self.state.borrow_mut();
        state.open = false;
        state.focused = false;
        state.anchor = None;
        state.placement = None;
        state.hidden_by_focus_at = None;
    }

    fn notify_hidden(&self, reason: TrayHideReason) {
        let callback = self.on_hidden.borrow().clone();
        if let Some(callback) = callback {
            callback(reason);
        }
    }

    fn handle_focus_at(&self, focused: bool, now: Instant) {
        if focused {
            let mut state = self.state.borrow_mut();
            if state.open {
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
        let (open, anchor) = {
            let state = self.state.borrow();
            (state.open, state.anchor)
        };
        if !open {
            return Ok(None);
        }
        let anchor = anchor.ok_or(TrayWindowError::ComponentGone)?;
        let component = self
            .component
            .upgrade()
            .ok_or(TrayWindowError::ComponentGone)?;
        let window = component.window();
        let physical = window.size();
        let scale = window.scale_factor();
        if physical.width == 0 || physical.height == 0 || !scale.is_finite() || scale <= 0.0 {
            return Err(TrayWindowError::Placement(
                TrayPlacementError::InvalidPanelSize,
            ));
        }
        let panel_size = logical_size_from_physical(physical, scale);
        let monitor = self.platform.monitor_for(anchor)?;
        let placement =
            place_tray_panel(anchor, panel_size, monitor).map_err(TrayWindowError::Placement)?;
        let target_size = PhysicalSize::new(placement.size.width, placement.size.height);
        if physical != target_size {
            window.set_size(target_size);
        }
        self.platform.apply(window, &placement)?;
        let mut state = self.state.borrow_mut();
        if state.open {
            state.placement = Some(placement);
            Ok(Some(placement))
        } else {
            Ok(None)
        }
    }

    fn on_winit_event(self: &Rc<Self>, event: &WindowEvent) -> EventResult {
        match event {
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed && is_escape_key(event) =>
            {
                if !self.state.borrow().open {
                    return EventResult::Propagate;
                }
                match self.hide_at(TrayHideReason::Escape, Instant::now()) {
                    Ok(true) => EventResult::PreventDefault,
                    Ok(false) => EventResult::Propagate,
                    Err(error) => {
                        tracing::warn!("could not hide the tray panel on Escape: {error}");
                        EventResult::Propagate
                    }
                }
            }
            WindowEvent::Focused(focused) => {
                self.handle_focus_at(*focused, Instant::now());
                EventResult::Propagate
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.schedule_refresh();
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
            if state.reflow_scheduled || !state.open {
                return;
            }
            state.reflow_scheduled = true;
        }
        let weak = Rc::downgrade(self);
        // A Slint timer is queued on the UI thread and needs no `Send` callback. It runs after the
        // winit `Resized` event has updated Slint's own window size, so the reflow reads the new
        // logical size rather than the pre-resize one.
        slint::Timer::single_shot(Duration::ZERO, move || {
            let Some(shared) = weak.upgrade() else {
                return;
            };
            shared.state.borrow_mut().reflow_scheduled = false;
            if let Err(error) = shared.refresh_after_layout(Instant::now()) {
                tracing::warn!("could not re-layout the tray panel: {error}");
            }
        });
    }
}

fn is_escape_key(event: &KeyEvent) -> bool {
    event.logical_key == Key::Named(NamedKey::Escape)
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
