//! The tray panel host shared by the release window and the modular `--desktop-pilot` window (#445).
//!
//! The host owns one `TrayPanelWindow` wrapper and one [`TrayWindow`] controller, renders a [`TrayPanelView`] into
//! the panel's separate Slint unit, and turns a left click on the tray icon into a toggle at the cursor. W2 owns
//! placement, focus and the event filter; W3 owns the drawing; W1 owns the view; W5/W6 own the actions. This module
//! only maps the view into the component, keeps the available-height cap, and forwards the panel callbacks.
//!
//! The panel window is the one separate window: it is never recreated for another view, another theme or another
//! tray icon. A failed show or a layout failure calls the fallback (open the main window) instead of leaving the
//! application unreachable.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use openscq30_i18n::Translate;
use slint::{ComponentHandle, LogicalSize, ModelRc, SharedString, VecModel};

use crate::{
    app::tray_panel::{
        TrayBatterySlot, TrayPanelAction, TrayPanelConnection as ViewConnection, TrayPanelNotice,
        TrayPanelView, TrayPresetState, TrayPresetStopReason,
    },
    config::{Settings, TrayVisibility},
    model::device_art::{DeviceArt, art_color},
    presentation::Presentation,
    tray_panel_window_ui::{
        PaletteChoice as PanelPalette, Theme as PanelTheme, TrayPanelBattery, TrayPanelConnection,
        TrayPanelMode, TrayPanelPreset, TrayPanelPresetStop, TrayPanelWindow,
    },
    tray_window::{TrayHideReason, TrayPlacement, TrayToggle, TrayWindow, TrayWindowError},
};

/// The part of W2's controller the host calls. It is a trait so the host logic can be driven by a headless fake
/// surface without a native window; production uses [`TrayWindow`] itself.
pub trait TrayPanelSurface {
    fn toggle_at_cursor(&self, panel_size: LogicalSize) -> Result<TrayToggle, TrayWindowError>;
    fn hide(&self) -> Result<bool, TrayWindowError>;
    fn is_open(&self) -> bool;
}

impl TrayPanelSurface for TrayWindow<TrayPanelWindow> {
    fn toggle_at_cursor(&self, panel_size: LogicalSize) -> Result<TrayToggle, TrayWindowError> {
        Self::toggle_at_cursor(self, panel_size)
    }

    fn hide(&self) -> Result<bool, TrayWindowError> {
        Self::hide(self)
    }

    fn is_open(&self) -> bool {
        Self::is_open(self)
    }
}

#[derive(Default)]
struct HostState {
    /// The logical height W2 clamped the panel to during the present show. `None` is the natural height. It is held
    /// for the whole show: a reflow after the cap fits can report `size_clamped = false`, and dropping the cap then
    /// would make the panel request its full height again and oscillate between the two sizes.
    cap: Option<f32>,
    /// Whether the confirmed placement of the present show has arrived. W2's `Shown` return is only an estimate on a
    /// deferred show, so the first confirmed `on_placement` owns the cap decision; later reflow callbacks must keep
    /// the cap of that show (see `cap`) instead of clearing it when the capped panel now fits.
    show_confirmed: bool,
}

struct PanelCore {
    panel: TrayPanelWindow,
    state: RefCell<HostState>,
    dispatch: Box<dyn Fn(TrayPanelAction)>,
    fallback: Box<dyn Fn()>,
    /// Filled after the W2 controller (or the test double) exists. It lets a width-clamped confirmed placement hide
    /// the panel immediately without relying on a potentially borrowed backend callback.
    surface: RefCell<Option<Rc<dyn TrayPanelSurface>>>,
    /// True while `toggle_at_cursor` is on the stack. A synchronous confirmed placement cannot call the backend's
    /// fallback closure there (the click callback already borrows the app); it records the need and the toggle
    /// caller opens the main window directly after the surface returns.
    in_toggle: Cell<bool>,
    fallback_needed: Cell<bool>,
}

impl PanelCore {
    fn set_cap(&self, cap: Option<f32>) {
        let mut state = self.state.borrow_mut();
        if state.cap == cap {
            return;
        }
        state.cap = cap;
        self.panel.set_available_height(cap.unwrap_or(0.0));
    }

    /// Clears the show state before a new toggled show: a later report belongs to the new show, not to the last one.
    fn begin_show(&self) {
        self.set_cap(None);
        self.state.borrow_mut().show_confirmed = false;
    }

    /// A confirmed placement from W2's `on_placement`: the final one for a direct or a deferred show, and every later
    /// reflow while the panel stays open.
    fn on_placement(&self, placement: TrayPlacement) {
        let logical = placement.logical_size();
        // W2 clamps both extents. The panel has no horizontal scrollbar, so a width-clamped panel would cut off its
        // right side and the Quit/Open actions; fall back to the main window instead of showing it.
        let preferred_width = self.panel.get_panel_width();
        if placement.size_clamped && preferred_width > 0.0 && logical.width + 0.5 < preferred_width
        {
            self.set_cap(None);
            self.state.borrow_mut().show_confirmed = false;
            // Hide at once: a width-clamped panel has no horizontal scroll and must never stay on screen cut off.
            let surface = self.surface.borrow().clone();
            if let Some(surface) = surface
                && let Err(err) = surface.hide()
            {
                tracing::warn!("could not hide the width-clamped tray panel: {err}");
            }
            if self.in_toggle.get() {
                // A direct show confirms its placement synchronously inside the click callback. The backend already
                // holds its `&mut self` borrow there, so it consumes this flag after the toggle returns and opens the
                // main window directly; calling the fallback closure here would be a nested, ignored borrow.
                self.fallback_needed.set(true);
            } else {
                // A deferred show or a later reflow arrives from the event loop, outside the backend borrow.
                self.fallback_needed.set(false);
                (self.fallback)();
            }
            return;
        }
        let first = {
            let mut state = self.state.borrow_mut();
            let first = !state.show_confirmed;
            state.show_confirmed = true;
            first
        };
        if placement.size_clamped {
            let height = logical.height;
            if height.is_finite() && height > 0.0 {
                self.set_cap(Some(height));
            }
        } else if first {
            // The confirmed first placement says the panel fits naturally; an earlier cap could only have come from
            // an estimate that must not survive the confirmation.
            self.set_cap(None);
        }
        // A non-clamped reflow after the confirmed placement keeps an existing cap (see HostState::cap).
    }

    fn on_hidden(&self, reason: TrayHideReason) {
        self.set_cap(None);
        self.state.borrow_mut().show_confirmed = false;
        if reason == TrayHideReason::LayoutFailed {
            (self.fallback)();
        }
    }
}

/// One tray panel window and the model-to-component mapping, shared by both launch paths.
#[derive(Clone)]
pub struct TrayPanelHost {
    core: Rc<PanelCore>,
    surface: Rc<dyn TrayPanelSurface>,
}

impl TrayPanelHost {
    /// Creates the single panel window and its W2 controller. The caller stores the host for the lifetime of the
    /// app; a second call creates a second window and is never made by either launch path.
    pub fn new(
        dispatch: Box<dyn Fn(TrayPanelAction)>,
        fallback: Box<dyn Fn()>,
    ) -> Result<Self, slint::PlatformError> {
        let panel = TrayPanelWindow::new()?;
        let core = Rc::new(PanelCore {
            panel,
            state: RefCell::new(HostState::default()),
            dispatch,
            fallback,
            surface: RefCell::new(None),
            in_toggle: Cell::new(false),
            fallback_needed: Cell::new(false),
        });
        install_callbacks(&core);
        let weak = Rc::downgrade(&core);
        let window = TrayWindow::new(&core.panel, move |reason| {
            if let Some(core) = weak.upgrade() {
                core.on_hidden(reason);
            }
        });
        let weak = Rc::downgrade(&core);
        window.on_placement(move |placement| {
            if let Some(core) = weak.upgrade() {
                core.on_placement(placement);
            }
        });
        let surface: Rc<dyn TrayPanelSurface> = Rc::new(window);
        core.surface.replace(Some(surface.clone()));
        Ok(Self { core, surface })
    }

    /// Creates a host over a caller-supplied surface (tests only): the real headless component and a fake W2.
    #[cfg(test)]
    pub fn with_surface(
        panel: TrayPanelWindow,
        surface: Rc<dyn TrayPanelSurface>,
        dispatch: Box<dyn Fn(TrayPanelAction)>,
        fallback: Box<dyn Fn()>,
    ) -> Self {
        let core = Rc::new(PanelCore {
            panel,
            state: RefCell::new(HostState::default()),
            dispatch,
            fallback,
            surface: RefCell::new(None),
            in_toggle: Cell::new(false),
            fallback_needed: Cell::new(false),
        });
        core.surface.replace(Some(surface.clone()));
        install_callbacks(&core);
        Self { core, surface }
    }

    /// Applies the current view, the shared visibility settings and the window's resolved appearance to the panel
    /// and its own Slint globals. It does not change the panel's available-height cap.
    pub fn render(
        &self,
        view: &TrayPanelView,
        visibility: TrayVisibility,
        presentation: &Presentation,
        settings: &Settings,
    ) {
        let theme = self.core.panel.global::<PanelTheme>();
        theme.set_dark(presentation.dark());
        theme.set_content_scale(presentation.content_scale());
        theme.set_palette(panel_palette(presentation.palette()));
        write_view(
            &self.core.panel,
            view,
            visibility,
            presentation.dark(),
            settings,
        );
    }

    /// A left click on the tray icon: toggle the panel at the current cursor position. The logical panel size is
    /// read from the component at this moment (never cached), after a fresh show cleared any cap from the last one.
    pub fn toggle_at_cursor(&self) -> Result<TrayToggle, TrayWindowError> {
        if !self.surface.is_open() {
            self.core.begin_show();
        }
        self.core.fallback_needed.set(false);
        let size = LogicalSize::new(
            self.core.panel.get_panel_width(),
            self.core.panel.get_panel_height(),
        );
        self.core.in_toggle.set(true);
        let outcome = self.surface.toggle_at_cursor(size);
        self.core.in_toggle.set(false);
        match &outcome {
            // On a deferred show this is only W2's initial estimate; the confirmed placement arrives through
            // `TrayWindow::on_placement` (the same for a direct show, synchronously before this returns).
            Ok(TrayToggle::Shown(_)) => {}
            Ok(TrayToggle::Hidden(_)) => {
                self.core.set_cap(None);
                self.core.state.borrow_mut().show_confirmed = false;
            }
            // The release of the press whose focus loss already hid the panel: nothing to do and no fallback.
            Ok(TrayToggle::IgnoredFocusRace) => {}
            Err(_) => {
                self.core.set_cap(None);
                self.core.state.borrow_mut().show_confirmed = false;
            }
        }
        outcome
    }

    /// Whether a synchronous confirmed placement asked for the main-window fallback during the last toggle. The
    /// backend consumes this immediately after `toggle_at_cursor` and opens its main window directly while it already
    /// owns `&mut self`; an asynchronous placement calls the fallback closure itself outside that borrow.
    pub fn take_fallback_needed(&self) -> bool {
        self.core.fallback_needed.replace(false)
    }

    /// Explicitly hides the panel (Open, Quit, a removed tray icon).
    pub fn hide(&self) -> Result<bool, TrayWindowError> {
        let result = self.surface.hide();
        if result.is_ok() || !self.surface.is_open() {
            self.core.set_cap(None);
            self.core.state.borrow_mut().show_confirmed = false;
        }
        result
    }

    #[cfg(test)]
    pub fn handle_hidden(&self, reason: TrayHideReason) {
        self.core.on_hidden(reason);
    }

    #[cfg(test)]
    pub fn handle_placement(&self, placement: TrayPlacement) {
        self.core.on_placement(placement);
    }

    #[cfg(test)]
    pub fn panel(&self) -> TrayPanelWindow {
        self.core.panel.clone_strong()
    }

    #[cfg(test)]
    pub fn same_host(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.core, &other.core)
    }
}

/// Registers the panel's callbacks on the core. Every callback upgrades a weak core, so the panel window's own
/// Slint reference never forms a cycle with the host.
fn install_callbacks(core: &Rc<PanelCore>) {
    {
        let weak = Rc::downgrade(core);
        core.panel.on_choose_mode(move |key| {
            if let Some(core) = weak.upgrade() {
                (core.dispatch)(TrayPanelAction::ChooseMode(key.to_string()));
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        core.panel.on_apply_preset(move |key| {
            if let Some(core) = weak.upgrade() {
                (core.dispatch)(TrayPanelAction::ApplyPreset(key.to_string()));
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        core.panel.on_connect(move || {
            if let Some(core) = weak.upgrade() {
                (core.dispatch)(TrayPanelAction::Connect);
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        core.panel.on_retry(move || {
            if let Some(core) = weak.upgrade() {
                (core.dispatch)(TrayPanelAction::Retry);
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        core.panel.on_open(move || {
            if let Some(core) = weak.upgrade() {
                (core.dispatch)(TrayPanelAction::Open);
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        core.panel.on_quit(move || {
            if let Some(core) = weak.upgrade() {
                (core.dispatch)(TrayPanelAction::Quit);
            }
        });
    }
}

/// Maps the resolved window palette to the panel unit's own palette enum.
fn panel_palette(palette: crate::PaletteChoice) -> PanelPalette {
    match palette {
        crate::PaletteChoice::Purple => PanelPalette::Purple,
        crate::PaletteChoice::Sage => PanelPalette::Sage,
        crate::PaletteChoice::Rose => PanelPalette::Rose,
    }
}

fn panel_connection(connection: ViewConnection) -> TrayPanelConnection {
    match connection {
        ViewConnection::NoDevice => TrayPanelConnection::NoDevice,
        ViewConnection::Connecting => TrayPanelConnection::Connecting,
        ViewConnection::Ready => TrayPanelConnection::Ready,
        ViewConnection::Recovering => TrayPanelConnection::Recovering,
        ViewConnection::Disconnected => TrayPanelConnection::Disconnected,
        ViewConnection::Failed => TrayPanelConnection::Failed,
    }
}

fn panel_notice(notice: TrayPanelNotice) -> i32 {
    match notice {
        TrayPanelNotice::None => 0,
        TrayPanelNotice::CommandFailed => 1,
        TrayPanelNotice::PartialPreset => 2,
    }
}

/// Writes a view into the wrapper. Every field is safe model data; the artwork is picked from the shared catalog by
/// the view's `DeviceArt` key and the current appearance, never derived from an identifier.
fn write_view(
    panel: &TrayPanelWindow,
    view: &TrayPanelView,
    visibility: TrayVisibility,
    dark: bool,
    settings: &Settings,
) {
    panel.set_device_name(view.device_name.as_str().into());
    panel.set_device_art(crate::art::image(
        view.art.unwrap_or(DeviceArt::Headphones),
        art_color(dark, settings.earbuds_color),
    ));
    panel.set_connection(panel_connection(view.connection));

    let batteries: Vec<TrayPanelBattery> = view
        .batteries
        .iter()
        .map(|battery| {
            let slot = match battery.slot {
                TrayBatterySlot::Left => 0,
                TrayBatterySlot::Right => 1,
                TrayBatterySlot::Case => 2,
                TrayBatterySlot::Device => 3,
            };
            TrayPanelBattery {
                slot,
                percent: i32::from(battery.percent.unwrap_or(0)),
                known: battery.percent.is_some(),
            }
        })
        .collect();
    panel.set_batteries(ModelRc::new(VecModel::from(batteries)));

    let modes: Vec<TrayPanelMode> = view
        .modes
        .iter()
        .map(|mode| TrayPanelMode {
            key: SharedString::from(mode.key.as_str()),
            label: SharedString::from(mode.label.as_str()),
            enabled: mode.enabled,
        })
        .collect();
    panel.set_modes(ModelRc::new(VecModel::from(modes)));
    panel.set_mode_index(
        view.mode_index
            .map_or(-1, |index| i32::try_from(index).unwrap_or(-1)),
    );

    let presets: Vec<TrayPanelPreset> = view
        .presets
        .iter()
        .map(|preset| TrayPanelPreset {
            key: SharedString::from(preset.key.as_str()),
            name: SharedString::from(preset.name.as_str()),
            state: match preset.state {
                TrayPresetState::NotApplied => 0,
                TrayPresetState::MatchesCurrent => 1,
                TrayPresetState::AppliedLast => 2,
            },
            enabled: preset.enabled,
        })
        .collect();
    panel.set_presets(ModelRc::new(VecModel::from(presets)));

    panel.set_pending_mode(view.pending_mode.as_deref().unwrap_or("").into());
    panel.set_pending_preset(view.pending_preset.as_deref().unwrap_or("").into());
    panel.set_busy(view.busy());
    panel.set_notice(panel_notice(view.notice));
    panel.set_can_connect(view.can_connect);
    panel.set_can_retry(view.can_retry);
    panel.set_show_battery(visibility.battery);
    panel.set_show_modes(visibility.modes);
    panel.set_show_presets(visibility.presets);

    // The preset detail belongs to the notice owner only: `preset_notice()` is `None` while a sound-mode notice (or
    // no notice) owns the single notice slot, so a stored earlier preset result never describes that notice.
    let detail = view.preset_notice();
    let confirmed = detail
        .map(|result| {
            result
                .confirmed_fields
                .iter()
                .map(|field| field.label())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    let (unconfirmed, stop, unavailable_reason) = match detail {
        None => (String::new(), TrayPanelPresetStop::None, String::new()),
        Some(result) => {
            let unconfirmed = result
                .unconfirmed_field
                .as_ref()
                .map(|field| field.label())
                .unwrap_or_default();
            let (stop, cause) = match result.reason {
                TrayPresetStopReason::NotConfirmed => {
                    (TrayPanelPresetStop::NotConfirmed, String::new())
                }
                TrayPresetStopReason::Failed => (TrayPanelPresetStop::Failed, String::new()),
                TrayPresetStopReason::Unavailable { reason } => {
                    (TrayPanelPresetStop::Unavailable, reason.translate())
                }
                TrayPresetStopReason::Interrupted {
                    may_have_written: true,
                } => (
                    TrayPanelPresetStop::InterruptedMayHaveWritten,
                    String::new(),
                ),
                TrayPresetStopReason::Interrupted {
                    may_have_written: false,
                } => (TrayPanelPresetStop::Interrupted, String::new()),
            };
            (unconfirmed, stop, cause)
        }
    };
    panel.set_preset_confirmed(confirmed.into());
    panel.set_preset_unconfirmed(unconfirmed.into());
    panel.set_preset_stop(stop);
    panel.set_preset_unavailable_reason(unavailable_reason.into());
    panel.set_preset_skipped(i32::try_from(view.preset_skipped).unwrap_or(i32::MAX));
}

#[cfg(test)]
pub mod test_support {
    //! A headless W2 surface for host and backend tests.

    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use slint::LogicalSize;

    use super::{TrayPanelAction, TrayPanelHost, TrayPanelSurface};
    use crate::tray_panel_window_ui::TrayPanelWindow;
    use crate::tray_window::{TrayPlacement, TrayPoint, TraySize, TrayToggle, TrayWindowError};

    type PlacementCallback = Rc<dyn Fn(TrayPlacement)>;

    /// The fake surface mirrors W2's toggle at cursor: closed -> shown, open -> hidden. A test can ask for a clamped
    /// show or a platform error and can simulate the asynchronous placement/hide callbacks through the host.
    pub struct FakeTrayPanelSurface {
        open: Cell<bool>,
        last_size: RefCell<Option<LogicalSize>>,
        toggles: Cell<u32>,
        clamped_height: Cell<Option<f32>>,
        fail_next_toggle: Cell<bool>,
        fail_hide: Cell<bool>,
        /// An optional placement delivered synchronously from inside `toggle_at_cursor`, like W2's direct show.
        sync_placement: RefCell<Option<TrayPlacement>>,
        placement_callback: RefCell<Option<PlacementCallback>>,
    }

    impl Default for FakeTrayPanelSurface {
        fn default() -> Self {
            Self {
                open: Cell::new(false),
                last_size: RefCell::new(None),
                toggles: Cell::new(0),
                clamped_height: Cell::new(None),
                fail_next_toggle: Cell::new(false),
                fail_hide: Cell::new(false),
                sync_placement: RefCell::new(None),
                placement_callback: RefCell::new(None),
            }
        }
    }

    impl FakeTrayPanelSurface {
        pub fn set_clamped_height(&self, height: Option<f32>) {
            self.clamped_height.set(height);
        }

        pub fn fail_next_toggle(&self) {
            self.fail_next_toggle.set(true);
        }

        pub fn fail_hide(&self) {
            self.fail_hide.set(true);
        }

        /// Makes the next show call the placement callback synchronously with `placement` (as W2's direct show
        /// does) before `toggle_at_cursor` returns.
        pub fn set_sync_placement(&self, placement: Option<TrayPlacement>) {
            *self.sync_placement.borrow_mut() = placement;
        }

        fn attach_placement_callback(&self, callback: PlacementCallback) {
            *self.placement_callback.borrow_mut() = Some(callback);
        }

        pub fn set_open(&self, open: bool) {
            self.open.set(open);
        }

        pub fn is_fake_open(&self) -> bool {
            self.open.get()
        }

        pub fn last_size(&self) -> Option<LogicalSize> {
            *self.last_size.borrow()
        }

        pub fn toggles(&self) -> u32 {
            self.toggles.get()
        }
    }

    impl TrayPanelSurface for FakeTrayPanelSurface {
        fn toggle_at_cursor(&self, panel_size: LogicalSize) -> Result<TrayToggle, TrayWindowError> {
            self.toggles.set(self.toggles.get() + 1);
            *self.last_size.borrow_mut() = Some(panel_size);
            if self.fail_next_toggle.replace(false) {
                return Err(TrayWindowError::Platform(
                    crate::tray_window::TrayPlatformError::CursorUnavailable,
                ));
            }
            if self.open.replace(false) {
                return Ok(TrayToggle::Hidden(
                    crate::tray_window::TrayHideReason::Toggle,
                ));
            }
            self.open.set(true);
            let clamped = self.clamped_height.get();
            let dpi = 96u32;
            let scale = f64::from(dpi) / 96.0;
            let logical_height = panel_size.height;
            let physical_width = (f64::from(panel_size.width) * scale).round() as u32;
            let physical_height = match clamped {
                Some(height) => (f64::from(height) * scale).round() as u32,
                None => (f64::from(logical_height) * scale).round() as u32,
            };
            let mut placement = TrayPlacement {
                position: TrayPoint::new(100, 100),
                size: TraySize::new(physical_width, physical_height),
                size_clamped: clamped.is_some(),
                dpi,
            };
            if let Some(confirmed) = self.sync_placement.borrow_mut().take() {
                placement = confirmed;
                let callback = self.placement_callback.borrow().clone();
                if let Some(callback) = callback {
                    callback(placement);
                }
            }
            Ok(TrayToggle::Shown(placement))
        }

        fn hide(&self) -> Result<bool, TrayWindowError> {
            if self.fail_hide.replace(false) {
                return Err(TrayWindowError::Platform(
                    crate::tray_window::TrayPlatformError::NoNativeWindow,
                ));
            }
            Ok(self.open.replace(false))
        }

        fn is_open(&self) -> bool {
            self.open.get()
        }
    }

    /// A headless host with a fake surface and recorded dispatch/fallback calls. The caller must have installed a
    /// Slint backend.
    pub type HeadlessHost = (
        TrayPanelHost,
        Rc<FakeTrayPanelSurface>,
        Rc<RefCell<Vec<TrayPanelAction>>>,
        Rc<Cell<u32>>,
    );

    pub fn headless_host() -> HeadlessHost {
        let panel = TrayPanelWindow::new().expect("the headless tray panel window opens");
        let surface = Rc::new(FakeTrayPanelSurface::default());
        let actions = Rc::new(RefCell::new(Vec::new()));
        let fallbacks = Rc::new(Cell::new(0));
        let recorded = actions.clone();
        let fallback_count = fallbacks.clone();
        let host = TrayPanelHost::with_surface(
            panel,
            surface.clone(),
            Box::new(move |action| recorded.borrow_mut().push(action)),
            Box::new(move || fallback_count.set(fallback_count.get() + 1)),
        );
        attach_placement_callback(&host, &surface);
        (host, surface, actions, fallbacks)
    }

    /// A headless host whose dispatch and fallback are supplied by the caller (backend routing tests).
    pub fn headless_host_with(
        dispatch: Box<dyn Fn(TrayPanelAction)>,
        fallback: Box<dyn Fn()>,
    ) -> (TrayPanelHost, Rc<FakeTrayPanelSurface>) {
        let panel = TrayPanelWindow::new().expect("the headless tray panel window opens");
        let surface = Rc::new(FakeTrayPanelSurface::default());
        let host = TrayPanelHost::with_surface(panel, surface.clone(), dispatch, fallback);
        attach_placement_callback(&host, &surface);
        (host, surface)
    }

    fn attach_placement_callback(host: &TrayPanelHost, surface: &Rc<FakeTrayPanelSurface>) {
        let weak = Rc::downgrade(&host.core);
        surface.attach_placement_callback(Rc::new(move |placement| {
            if let Some(core) = weak.upgrade() {
                core.on_placement(placement);
            }
        }));
    }
}

#[cfg(test)]
mod tests {
    use i_slint_backend_testing::{AccessibleRole, ElementQuery};
    use openscq30_i18n::Translate;
    use openscq30_lib::{client::availability::AvailabilityReason, settings::SettingId};
    use slint::{ComponentHandle, Model};

    use super::test_support::headless_host;
    use crate::{
        app::tray_panel::{
            TrayBatterySlot, TrayPanelAction, TrayPanelBattery as ViewBattery, TrayPanelConnection,
            TrayPanelMode as ViewMode, TrayPanelNotice, TrayPanelNoticeOwner,
            TrayPanelPreset as ViewPreset, TrayPanelView, TrayPresetField, TrayPresetResult,
            TrayPresetState, TrayPresetStopReason,
        },
        config::{Accent, AppTheme, ContentScale, Settings, TrayVisibility},
        model::device_art::{DeviceArt, EarbudsColor},
        presentation::Presentation,
        tray_panel_window_ui::{
            PaletteChoice as PanelPalette, Theme as PanelTheme,
            TrayPanelConnection as PanelConnection, TrayPanelPresetStop, TrayPanelWindow,
        },
        tray_window::{TrayHideReason, TrayPlacement, TrayPoint, TraySize, TrayToggle},
    };

    fn setup() {
        crate::test_window::hold_window();
        i_slint_backend_testing::init_no_event_loop();
    }

    /// One turn of the headless event loop settles Slint's layout, as the real loop does between two user events.
    fn settle() {
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(50));
    }

    fn shown_placement(outcome: TrayToggle) -> TrayPlacement {
        match outcome {
            TrayToggle::Shown(placement) => placement,
            other => panic!("expected a shown placement, got {other:?}"),
        }
    }

    fn accessible_labels(panel: &TrayPanelWindow, role: AccessibleRole) -> Vec<String> {
        ElementQuery::from_root(panel)
            .match_accessible_role(role)
            .find_all()
            .iter()
            .map(|element| element.accessible_label().unwrap_or_default().to_string())
            .collect()
    }

    fn interrupted_without_field(reason: TrayPresetStopReason) -> TrayPanelView {
        TrayPanelView {
            device_name: "Space One Pro".to_owned(),
            connection: TrayPanelConnection::Ready,
            notice: TrayPanelNotice::PartialPreset,
            notice_owner: Some(TrayPanelNoticeOwner::Preset),
            preset_result: Some(TrayPresetResult {
                preset: "Work".to_owned(),
                notice: TrayPanelNotice::PartialPreset,
                confirmed_fields: vec![
                    TrayPresetField::new(SettingId::AmbientSoundMode),
                    TrayPresetField::new(SettingId::WearingDetection),
                ],
                unconfirmed_field: None,
                reason,
            }),
            preset_skipped: 1,
            ..TrayPanelView::default()
        }
    }

    fn settings() -> Settings {
        Settings {
            theme: AppTheme::Dark,
            accent: Accent::Sage,
            content_scale: ContentScale::Percent125,
            ..Settings::default()
        }
    }

    fn view() -> TrayPanelView {
        TrayPanelView {
            device_name: "Space One Pro".to_owned(),
            art: Some(DeviceArt::MotionPlus),
            connection: TrayPanelConnection::Ready,
            batteries: vec![
                ViewBattery {
                    slot: TrayBatterySlot::Left,
                    percent: Some(97),
                },
                ViewBattery {
                    slot: TrayBatterySlot::Right,
                    percent: None,
                },
                ViewBattery {
                    slot: TrayBatterySlot::Case,
                    percent: Some(0),
                },
            ],
            modes: vec![
                ViewMode {
                    key: "NoiseCanceling".to_owned(),
                    label: "Noise canceling".to_owned(),
                    enabled: true,
                },
                ViewMode {
                    key: "Normal".to_owned(),
                    label: "Normal".to_owned(),
                    enabled: false,
                },
            ],
            mode_index: Some(0),
            presets: vec![
                ViewPreset {
                    key: "work".to_owned(),
                    name: "Work".to_owned(),
                    state: TrayPresetState::NotApplied,
                    enabled: true,
                },
                ViewPreset {
                    key: "trip".to_owned(),
                    name: "On the go".to_owned(),
                    state: TrayPresetState::MatchesCurrent,
                    enabled: true,
                },
                ViewPreset {
                    key: "music".to_owned(),
                    name: "Music".to_owned(),
                    state: TrayPresetState::AppliedLast,
                    enabled: false,
                },
            ],
            pending_mode: Some("Normal".to_owned()),
            pending_preset: None,
            notice: TrayPanelNotice::CommandFailed,
            notice_owner: Some(TrayPanelNoticeOwner::Mode),
            notice_sequence: 4,
            preset_skipped: 0,
            preset_result: None,
            can_connect: true,
            can_retry: true,
            ..TrayPanelView::default()
        }
    }

    fn all_visible() -> TrayVisibility {
        TrayVisibility {
            battery: true,
            modes: true,
            presets: true,
            ldac: false,
        }
    }

    #[test]
    fn the_view_and_appearance_reach_the_panel_and_its_own_theme_globals() {
        setup();
        let (host, _surface, actions, fallbacks) = headless_host();
        let settings = settings();
        let presentation = Presentation::resolve(&settings, || false);
        host.render(&view(), all_visible(), &presentation, &settings);
        let panel = host.panel();

        assert_eq!("Space One Pro", panel.get_device_name().as_str());
        assert!(panel.get_device_art().size().width > 0, "the art is loaded");
        assert_eq!(PanelConnection::Ready, panel.get_connection());
        let batteries = panel.get_batteries();
        assert_eq!(3, batteries.row_count());
        let left = batteries.row_data(0).expect("left battery");
        assert_eq!((0, 97, true), (left.slot, left.percent, left.known));
        let right = batteries.row_data(1).expect("right battery");
        assert_eq!((1, 0, false), (right.slot, right.percent, right.known));
        let case = batteries.row_data(2).expect("case battery");
        assert_eq!((2, 0, true), (case.slot, case.percent, case.known));
        let modes = panel.get_modes();
        assert_eq!(2, modes.row_count());
        let first = modes.row_data(0).expect("first mode");
        assert_eq!(
            ("NoiseCanceling", "Noise canceling", true),
            (first.key.as_str(), first.label.as_str(), first.enabled)
        );
        assert!(!modes.row_data(1).expect("second mode").enabled);
        assert_eq!(0, panel.get_mode_index());
        let presets = panel.get_presets();
        assert_eq!(3, presets.row_count());
        assert_eq!(0, presets.row_data(0).expect("work preset").state);
        assert_eq!(1, presets.row_data(1).expect("trip preset").state);
        assert_eq!(2, presets.row_data(2).expect("music preset").state);
        assert!(!presets.row_data(2).expect("music preset").enabled);
        assert_eq!("Normal", panel.get_pending_mode().as_str());
        assert_eq!("", panel.get_pending_preset().as_str());
        assert!(panel.get_busy(), "the pending mode makes the view busy");
        assert_eq!(1, panel.get_notice());
        assert!(panel.get_can_connect());
        assert!(panel.get_can_retry());
        assert!(panel.get_show_battery() && panel.get_show_modes() && panel.get_show_presets());
        assert_eq!(0.0, panel.get_available_height());

        let theme = panel.global::<PanelTheme>();
        assert!(theme.get_dark());
        assert!((theme.get_content_scale() - 1.25).abs() < f32::EPSILON);
        assert_eq!(PanelPalette::Sage, theme.get_palette());

        assert!(actions.borrow().is_empty());
        assert_eq!(0, fallbacks.get());
    }

    #[test]
    fn a_hidden_section_follows_the_shared_visibility_and_the_defaults_are_safe() {
        setup();
        let (host, _surface, _, _) = headless_host();
        let settings = settings();
        let presentation = Presentation::resolve(&settings, || false);
        host.render(
            &TrayPanelView::default(),
            TrayVisibility::default(),
            &presentation,
            &settings,
        );
        let panel = host.panel();
        assert_eq!(PanelConnection::NoDevice, panel.get_connection());
        assert_eq!("", panel.get_device_name().as_str());
        assert_eq!(0, panel.get_batteries().row_count());
        assert!(!panel.get_show_battery());
        assert!(!panel.get_show_modes());
        assert!(!panel.get_show_presets());
        assert_eq!(0, panel.get_notice());
        assert_eq!(TrayPanelPresetStop::None, panel.get_preset_stop());
        assert_eq!("", panel.get_preset_confirmed().as_str());

        host.render(
            &view(),
            TrayVisibility {
                battery: true,
                modes: false,
                presets: true,
                ldac: true,
            },
            &presentation,
            &settings,
        );
        assert!(panel.get_show_battery());
        assert!(!panel.get_show_modes());
        assert!(panel.get_show_presets());
    }

    fn detail_view(
        notice_owner: Option<TrayPanelNoticeOwner>,
        reason: TrayPresetStopReason,
        unconfirmed: Option<SettingId>,
    ) -> TrayPanelView {
        let result = TrayPresetResult {
            preset: "work".to_owned(),
            notice: TrayPanelNotice::PartialPreset,
            confirmed_fields: vec![
                TrayPresetField::new(SettingId::AmbientSoundMode),
                TrayPresetField::new(SettingId::VolumeAdjustments),
            ],
            unconfirmed_field: unconfirmed.map(TrayPresetField::new),
            reason,
        };
        TrayPanelView {
            notice: if notice_owner.is_some() {
                TrayPanelNotice::PartialPreset
            } else {
                TrayPanelNotice::None
            },
            notice_owner,
            preset_result: Some(result),
            preset_skipped: 2,
            ..TrayPanelView::default()
        }
    }

    #[test]
    fn the_preset_detail_names_confirmed_and_unconfirmed_fields_and_their_reason() {
        setup();
        let (host, _surface, _, _) = headless_host();
        let settings = settings();
        let presentation = Presentation::resolve(&settings, || false);
        let view = detail_view(
            Some(TrayPanelNoticeOwner::Preset),
            TrayPresetStopReason::Unavailable {
                reason: AvailabilityReason::RequiresBothEarbuds,
            },
            Some(SettingId::Ldac),
        );
        host.render(&view, all_visible(), &presentation, &settings);
        let panel = host.panel();
        let expected_confirmed = format!(
            "{}, {}",
            TrayPresetField::new(SettingId::AmbientSoundMode).label(),
            TrayPresetField::new(SettingId::VolumeAdjustments).label()
        );
        assert_eq!(expected_confirmed, panel.get_preset_confirmed().as_str());
        assert_eq!(
            TrayPresetField::new(SettingId::Ldac).label(),
            panel.get_preset_unconfirmed().as_str()
        );
        assert_eq!(TrayPanelPresetStop::Unavailable, panel.get_preset_stop());
        assert_eq!(
            AvailabilityReason::RequiresBothEarbuds.translate(),
            panel.get_preset_unavailable_reason().as_str()
        );
        assert_eq!(2, panel.get_preset_skipped());
        assert_eq!(2, panel.get_notice());
    }

    #[test]
    fn the_preset_detail_hides_when_a_mode_notice_or_no_notice_owns_the_slot() {
        setup();
        let (host, _surface, _, _) = headless_host();
        let settings = settings();
        let presentation = Presentation::resolve(&settings, || false);
        for owner in [None, Some(TrayPanelNoticeOwner::Mode)] {
            let view = detail_view(
                owner,
                TrayPresetStopReason::NotConfirmed,
                Some(SettingId::VolumeAdjustments),
            );
            host.render(&view, all_visible(), &presentation, &settings);
            let panel = host.panel();
            assert_eq!("", panel.get_preset_confirmed().as_str(), "{owner:?}");
            assert_eq!("", panel.get_preset_unconfirmed().as_str(), "{owner:?}");
            assert_eq!(
                TrayPanelPresetStop::None,
                panel.get_preset_stop(),
                "{owner:?}"
            );
            assert_eq!(
                "",
                panel.get_preset_unavailable_reason().as_str(),
                "{owner:?}"
            );
            assert_eq!(
                2,
                panel.get_preset_skipped(),
                "the existing skipped count is not a notice detail and stays"
            );
        }
    }

    #[test]
    fn every_stop_reason_maps_to_its_own_panel_value() {
        setup();
        let (host, _surface, _, _) = headless_host();
        let settings = settings();
        let presentation = Presentation::resolve(&settings, || false);
        let cases = [
            (
                TrayPresetStopReason::NotConfirmed,
                TrayPanelPresetStop::NotConfirmed,
            ),
            (TrayPresetStopReason::Failed, TrayPanelPresetStop::Failed),
            (
                TrayPresetStopReason::Interrupted {
                    may_have_written: false,
                },
                TrayPanelPresetStop::Interrupted,
            ),
            (
                TrayPresetStopReason::Interrupted {
                    may_have_written: true,
                },
                TrayPanelPresetStop::InterruptedMayHaveWritten,
            ),
            (
                TrayPresetStopReason::Unavailable {
                    reason: AvailabilityReason::NoReadBack,
                },
                TrayPanelPresetStop::Unavailable,
            ),
        ];
        for (reason, expected) in cases {
            let view = detail_view(
                Some(TrayPanelNoticeOwner::Preset),
                reason,
                Some(SettingId::AmbientSoundMode),
            );
            host.render(&view, all_visible(), &presentation, &settings);
            assert_eq!(expected, host.panel().get_preset_stop(), "{reason:?}");
        }
    }

    #[test]
    fn a_left_click_toggles_one_panel_reading_the_current_size_each_time() {
        setup();
        let (host, surface, actions, fallbacks) = headless_host();
        let settings = settings();
        let presentation = Presentation::resolve(&settings, || false);
        host.render(&view(), all_visible(), &presentation, &settings);
        settle();

        let shown = host.toggle_at_cursor().expect("the fake show succeeds");
        assert!(matches!(shown, crate::tray_window::TrayToggle::Shown(_)));
        assert_eq!(1, surface.toggles());
        assert!(surface.is_fake_open());
        let first_size = surface.last_size().expect("the click passed a size");
        let panel = host.panel();
        assert!((first_size.width - panel.get_panel_width()).abs() < f32::EPSILON);
        assert!((first_size.height - panel.get_panel_height()).abs() < f32::EPSILON);
        assert!(actions.borrow().is_empty());
        assert_eq!(0, fallbacks.get());

        let hidden = host.toggle_at_cursor().expect("the second toggle hides");
        assert!(matches!(
            hidden,
            crate::tray_window::TrayToggle::Hidden(TrayHideReason::Toggle)
        ));
        assert!(!surface.is_fake_open());

        // A view change while hidden changes the size the next click reads: no startup constant is cached.
        let mut taller = view();
        taller.device_name = "Liberty 4 Pro".to_owned();
        taller.presets.extend((0..5).map(|index| ViewPreset {
            key: format!("extra-{index}"),
            name: format!("A longer preset name {index}"),
            state: TrayPresetState::NotApplied,
            enabled: true,
        }));
        host.render(&taller, all_visible(), &presentation, &settings);
        settle();
        let before = surface.last_size().expect("the first size");
        let _ = host.toggle_at_cursor().expect("the third click shows");
        let after = surface.last_size().expect("the next size");
        assert_eq!(3, surface.toggles());
        assert_ne!(
            (before.width, before.height),
            (after.width, after.height),
            "the click read the current panel height after the view changed"
        );
        assert!((after.width - 376.0 * 1.25).abs() < 1.5, "{}", after.width);
        assert_eq!(0, fallbacks.get());
    }

    #[test]
    fn a_clamped_placement_caps_the_panel_and_a_reflow_does_not_oscillate() {
        setup();
        let (host, surface, _, fallbacks) = headless_host();
        let settings = settings();
        let presentation = Presentation::resolve(&settings, || false);
        host.render(&view(), all_visible(), &presentation, &settings);
        settle();
        surface.set_clamped_height(Some(420.0));
        let estimate = shown_placement(host.toggle_at_cursor().expect("the fake clamped show"));
        assert!(estimate.size_clamped);
        assert_eq!(
            0.0,
            host.panel().get_available_height(),
            "Shown is only W2's estimate until the confirmed placement callback"
        );
        host.handle_placement(estimate);
        assert_eq!(420.0, host.panel().get_available_height());

        // W2 reflows after the capped panel fits and reports size_clamped = false; the cap must stay for this show.
        let fits = TrayPlacement {
            position: TrayPoint::new(0, 0),
            size: TraySize::new(470, 525),
            size_clamped: false,
            dpi: 96,
        };
        host.handle_placement(fits);
        assert_eq!(
            420.0,
            host.panel().get_available_height(),
            "a non-clamped reflow during the show keeps the cap"
        );

        let smaller = TrayPlacement {
            position: TrayPoint::new(0, 0),
            size: TraySize::new(470, 380),
            size_clamped: true,
            dpi: 96,
        };
        host.handle_placement(smaller);
        assert_eq!(380.0, host.panel().get_available_height());
        assert_eq!(0, fallbacks.get());

        surface.set_open(false);
        host.handle_hidden(TrayHideReason::Escape);
        assert_eq!(0.0, host.panel().get_available_height());
        assert!(!surface.is_fake_open());
        assert_eq!(0, fallbacks.get(), "Esc hides only the panel");
    }

    #[test]
    fn a_deferred_shown_estimate_is_not_applied_and_a_confirmed_fit_clears_it() {
        setup();
        let (host, surface, _, fallbacks) = headless_host();
        let settings = settings();
        let presentation = Presentation::resolve(&settings, || false);
        host.render(&view(), all_visible(), &presentation, &settings);
        settle();
        surface.set_clamped_height(Some(420.0));
        let estimate = shown_placement(host.toggle_at_cursor().expect("the estimate"));
        assert!(estimate.size_clamped);
        assert_eq!(
            0.0,
            host.panel().get_available_height(),
            "an estimated clamp must not cap the panel before the final placement"
        );

        // Mixed-DPI final placement: the panel fits (525 high, 470 wide), so no cap survives.
        let fits = TrayPlacement {
            position: TrayPoint::new(0, 0),
            size: TraySize::new(470, 525),
            size_clamped: false,
            dpi: 96,
        };
        host.handle_placement(fits);
        assert_eq!(0.0, host.panel().get_available_height());
        assert_eq!(0, fallbacks.get());

        // A second show whose confirmed placement differs from the estimate caps only at the confirmed height.
        surface.set_open(false);
        host.handle_hidden(TrayHideReason::Escape);
        surface.set_clamped_height(Some(420.0));
        let _ = shown_placement(host.toggle_at_cursor().expect("the second estimate"));
        assert_eq!(0.0, host.panel().get_available_height());
        let confirmed = TrayPlacement {
            position: TrayPoint::new(0, 0),
            size: TraySize::new(470, 340),
            size_clamped: true,
            dpi: 96,
        };
        host.handle_placement(confirmed);
        assert_eq!(340.0, host.panel().get_available_height());
        assert_eq!(0, fallbacks.get());
    }

    #[test]
    fn a_width_clamped_confirmed_placement_falls_back_to_the_main_window() {
        setup();
        let (host, surface, _, fallbacks) = headless_host();
        let settings = settings();
        let presentation = Presentation::resolve(&settings, || false);
        host.render(&view(), all_visible(), &presentation, &settings);
        settle();
        let _ = shown_placement(host.toggle_at_cursor().expect("the estimate"));
        let narrow = TrayPlacement {
            position: TrayPoint::new(0, 0),
            size: TraySize::new(300, 400),
            size_clamped: true,
            dpi: 96,
        };
        host.handle_placement(narrow);
        assert_eq!(1, fallbacks.get());
        assert_eq!(0.0, host.panel().get_available_height());
        assert!(
            !surface.is_fake_open(),
            "the host hides the width-clamped panel before calling the fallback"
        );
    }

    #[test]
    fn a_synchronous_width_clamp_hides_the_panel_and_reports_the_fallback_to_the_toggle_caller() {
        setup();
        let (host, surface, _, fallbacks) = headless_host();
        let settings = settings();
        let presentation = Presentation::resolve(&settings, || false);
        host.render(&view(), all_visible(), &presentation, &settings);
        settle();
        let narrow = TrayPlacement {
            position: TrayPoint::new(0, 0),
            size: TraySize::new(300, 400),
            size_clamped: true,
            dpi: 96,
        };
        surface.set_sync_placement(Some(narrow));
        let outcome = host
            .toggle_at_cursor()
            .expect("the fake direct show succeeds");
        assert!(matches!(outcome, TrayToggle::Shown(_)));
        assert!(!surface.is_fake_open(), "the panel is hidden at once");
        assert!(
            host.take_fallback_needed(),
            "a synchronous confirmed width clamp records the fallback for the caller"
        );
        assert!(!host.take_fallback_needed(), "the flag is consumed once");
        assert_eq!(
            0,
            fallbacks.get(),
            "the fallback closure is not called while the click still borrows the app"
        );
    }

    #[test]
    fn a_layout_failure_after_a_show_opens_the_main_window_through_the_fallback() {
        setup();
        let (host, _surface, _, fallbacks) = headless_host();
        host.handle_hidden(TrayHideReason::LayoutFailed);
        assert_eq!(1, fallbacks.get());
        host.handle_hidden(TrayHideReason::FocusLost);
        assert_eq!(1, fallbacks.get(), "only a layout failure falls back");
    }

    #[test]
    fn a_platform_error_is_returned_and_the_host_clears_the_cap() {
        setup();
        let (host, surface, _, _) = headless_host();
        surface.set_clamped_height(Some(300.0));
        let estimate = shown_placement(host.toggle_at_cursor().expect("the first show"));
        host.handle_placement(estimate);
        assert_eq!(300.0, host.panel().get_available_height());
        surface.fail_next_toggle();
        let error = host
            .toggle_at_cursor()
            .expect_err("the platform error is returned");
        assert!(error.to_string().contains("cursor"), "{error}");
        assert_eq!(0.0, host.panel().get_available_height());
    }

    #[test]
    fn panel_callbacks_dispatch_stable_keys_and_never_invent_commands() {
        setup();
        let (host, _surface, actions, _) = headless_host();
        let panel = host.panel();
        panel.invoke_choose_mode("NoiseCanceling".into());
        panel.invoke_apply_preset("work".into());
        panel.invoke_connect();
        panel.invoke_retry();
        panel.invoke_open();
        panel.invoke_quit();
        assert_eq!(
            vec![
                TrayPanelAction::ChooseMode("NoiseCanceling".to_owned()),
                TrayPanelAction::ApplyPreset("work".to_owned()),
                TrayPanelAction::Connect,
                TrayPanelAction::Retry,
                TrayPanelAction::Open,
                TrayPanelAction::Quit,
            ],
            *actions.borrow()
        );
    }

    #[test]
    fn a_failed_explicit_hide_keeps_the_cap_while_the_panel_is_still_open() {
        setup();
        let (host, surface, _, _) = headless_host();
        surface.set_clamped_height(Some(350.0));
        let estimate = shown_placement(host.toggle_at_cursor().expect("the clamped show"));
        assert_eq!(0.0, host.panel().get_available_height());
        host.handle_placement(estimate);
        assert_eq!(350.0, host.panel().get_available_height());
        surface.fail_hide();
        let _ = host.hide().expect_err("the first hide fails");
        assert_eq!(350.0, host.panel().get_available_height());
        assert!(host.hide().expect("the next hide succeeds"));
        assert_eq!(0.0, host.panel().get_available_height());
    }

    /// Spec P1: W6 can finish a partial preset with every reported field Applied and `unconfirmed_field = None` when
    /// the link drops before the command completes. The reason must still be rendered from the real
    /// `TrayPanelView::preset_notice()`, in both languages and scales, and the capped panel must stay scrollable.
    #[test]
    fn a_fieldless_interrupted_reason_is_drawn_in_en_and_ru_at_100_and_125_percent() {
        setup();
        let (host, _surface, _, _) = headless_host();
        let expected_en = [
            "The connection was lost before the preset application completed. The settings confirmed above stayed on the device.",
            "The connection was lost before the preset application completed. Changes already sent may have reached the device but were not confirmed.",
        ];
        let expected_ru = [
            "Соединение прервалось до завершения применения пресета. Подтверждённые выше настройки остались на устройстве.",
            "Соединение прервалось до завершения применения пресета. Уже отправленные изменения могли дойти до устройства, но не были подтверждены.",
        ];
        for (language, scale, expected) in [
            ("en", ContentScale::Percent100, &expected_en),
            ("ru", ContentScale::Percent100, &expected_ru),
            ("en", ContentScale::Percent125, &expected_en),
            ("ru", ContentScale::Percent125, &expected_ru),
        ] {
            let _ = crate::model::languages::apply(Some(language));
            slint::update_all_translations();
            let mut settings = settings();
            settings.content_scale = scale;
            let presentation = Presentation::resolve(&settings, || false);
            for (index, may_have_written) in [false, true].into_iter().enumerate() {
                let reason = TrayPresetStopReason::Interrupted { may_have_written };
                let detail = interrupted_without_field(reason);
                let notice = detail
                    .preset_notice()
                    .expect("the preset result owns the notice");
                assert!(notice.unconfirmed_field.is_none());
                let mut plain = detail.clone();
                plain.notice = TrayPanelNotice::None;
                plain.notice_owner = None;
                plain.preset_result = None;
                plain.preset_skipped = 0;
                host.render(&plain, all_visible(), &presentation, &settings);
                settle();
                let plain_height = host.panel().get_panel_height();

                host.render(&detail, all_visible(), &presentation, &settings);
                settle();
                let panel = host.panel();
                let texts = accessible_labels(&panel, AccessibleRole::Text);
                assert!(
                    texts.iter().any(|text| text == expected[index]),
                    "{language} {scale:?} {reason:?}: missing reason in {texts:?}"
                );
                let confirmed = format!(
                    "{}, {}",
                    TrayPresetField::new(SettingId::AmbientSoundMode).label(),
                    TrayPresetField::new(SettingId::WearingDetection).label()
                );
                assert!(
                    texts.iter().any(|text| text.contains(&confirmed)),
                    "{language}: the confirmed fields are named: {texts:?}"
                );
                let detail_height = panel.get_panel_height();
                assert!(
                    detail_height > plain_height,
                    "{language} {scale:?}: the reason notes take space ({detail_height} vs {plain_height})"
                );

                // With a height cap the panel scrolls as a whole; the notes are still part of its content tree.
                panel.set_available_height(220.0);
                settle();
                assert!(panel.get_panel_height() <= 220.5);
                panel.set_available_height(0.0);
                settle();
                let restored_texts = accessible_labels(&panel, AccessibleRole::Text);
                assert!(restored_texts.iter().any(|text| text == expected[index]));
            }
        }
        let _ = crate::model::languages::apply(Some("en"));
        slint::update_all_translations();
    }

    /// Spec P3(a): the already created window follows a second render after the language, theme, accent, scale,
    /// device colour and section visibility all change; the drawn labels and component/global values are current.
    #[test]
    fn a_repeated_render_updates_language_theme_scale_colour_and_visibility_of_the_same_window() {
        setup();
        let (host, _surface, _, _) = headless_host();
        let mut light = settings();
        light.theme = AppTheme::Light;
        light.accent = Accent::Purple;
        light.content_scale = ContentScale::Percent100;
        light.earbuds_color = Some(EarbudsColor::Silver);
        let light_presentation = Presentation::resolve(&light, || false);
        let _ = crate::model::languages::apply(Some("en"));
        slint::update_all_translations();
        let mut english = view();
        english.device_name = "Space One Pro".to_owned();
        english.pending_mode = None;
        english.pending_preset = None;
        english.notice = TrayPanelNotice::None;
        english.notice_owner = None;
        english.can_retry = false;
        let visibility = TrayVisibility {
            battery: true,
            modes: false,
            presets: true,
            ldac: false,
        };
        host.render(&english, visibility, &light_presentation, &light);
        settle();
        let panel = host.panel();
        let texts = accessible_labels(&panel, AccessibleRole::Text);
        assert!(texts.iter().any(|text| text == "Connected"), "{texts:?}");
        assert!(
            !texts.iter().any(|text| text == "Noise canceling"),
            "modes are hidden when their visibility flag is off: {texts:?}"
        );
        let buttons = accessible_labels(&panel, AccessibleRole::Button);
        assert!(
            !buttons.iter().any(|label| label == "Noise canceling"),
            "modes are hidden when their visibility flag is off: {buttons:?}"
        );
        assert!(buttons.iter().any(|label| label == "Open OpenSCL4"));
        assert!(buttons.iter().any(|label| label == "Quit"));
        let theme = panel.global::<PanelTheme>();
        assert!(!theme.get_dark());
        assert_eq!(PanelPalette::Purple, theme.get_palette());
        assert!((theme.get_content_scale() - 1.0).abs() < f32::EPSILON);
        assert!(panel.get_show_battery());
        assert!(!panel.get_show_modes());
        assert!(panel.get_show_presets());
        assert!(panel.get_device_art().size().width > 0);

        let mut dark = settings();
        dark.theme = AppTheme::Dark;
        dark.accent = Accent::Rose;
        dark.content_scale = ContentScale::Percent125;
        dark.earbuds_color = Some(EarbudsColor::Black);
        let dark_presentation = Presentation::resolve(&dark, || false);
        let _ = crate::model::languages::apply(Some("ru"));
        slint::update_all_translations();
        let mut russian = view();
        russian.device_name = "Liberty 4 Pro".to_owned();
        russian.pending_mode = None;
        russian.pending_preset = None;
        russian.notice = TrayPanelNotice::None;
        russian.notice_owner = None;
        russian.can_retry = false;
        russian.modes[0].label = "Шумоподавление".to_owned();
        russian.modes[1].label = "Обычный".to_owned();
        russian.presets[0].name = "Работа".to_owned();
        let visibility = TrayVisibility {
            battery: true,
            modes: true,
            presets: false,
            ldac: false,
        };
        host.render(&russian, visibility, &dark_presentation, &dark);
        settle();
        let panel = host.panel();
        let texts = accessible_labels(&panel, AccessibleRole::Text);
        assert!(texts.iter().any(|text| text == "Подключено"), "{texts:?}");
        assert!(!texts.iter().any(|text| text == "Connected"), "{texts:?}");
        let buttons = accessible_labels(&panel, AccessibleRole::Button);
        assert!(
            buttons.iter().any(|label| label == "Шумоподавление"),
            "the mode buttons are in the drawn language: {buttons:?}"
        );
        assert!(
            !buttons.iter().any(|label| label == "Работа"),
            "presets are hidden when their visibility flag is off: {buttons:?}"
        );
        assert!(buttons.iter().any(|label| label == "Открыть OpenSCL4"));
        assert!(buttons.iter().any(|label| label == "Выйти"));
        assert!(!buttons.iter().any(|label| label == "Open OpenSCL4"));
        let theme = panel.global::<PanelTheme>();
        assert!(theme.get_dark());
        assert_eq!(PanelPalette::Rose, theme.get_palette());
        assert!((theme.get_content_scale() - 1.25).abs() < f32::EPSILON);
        assert_eq!("Liberty 4 Pro", panel.get_device_name().as_str());
        assert!(panel.get_show_battery());
        assert!(panel.get_show_modes());
        assert!(!panel.get_show_presets());
        assert!(panel.get_device_art().size().width > 0);

        let _ = crate::model::languages::apply(Some("en"));
        slint::update_all_translations();
    }
}
