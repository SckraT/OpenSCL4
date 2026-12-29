use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use slint::{
    ComponentHandle, LogicalSize,
    platform::{PointerEventButton, WindowEvent},
    winit_030::{
        EventResult,
        winit::{
            event::{ElementState, WindowEvent as WinitWindowEvent},
            keyboard::{Key, NamedKey},
        },
    },
};

use super::{
    TRAY_FOCUS_RACE_GUARD, TrayAnchor, TrayHideReason, TrayMonitor, TrayPlacement,
    TrayPlacementError, TrayPlatform, TrayPlatformError, TrayPoint, TrayRect, TrayScheduler,
    TraySize, TrayToggle, TrayWindow, TrayWindowError, place_tray_panel,
};

slint::slint! {
    export component ProbeWindow inherits Window {
        preferred-width: 300px;
        preferred-height: 200px;
        in-out property <int> clicks: 0;
        Rectangle {
            x: 0px;
            y: 0px;
            width: 100px;
            height: 100px;
            background: #cccccc;
            TouchArea {
                clicked => { root.clicks += 1; }
            }
        }
    }
}

const WORK_AREA: TrayRect = TrayRect::new(0, 0, 1920, 1040);
const ICON: TrayAnchor = TrayAnchor::icon(TrayRect::new(1000, 400, 1040, 440));
const PANEL_SIZE: LogicalSize = LogicalSize::new(300.0, 200.0);

#[derive(Default)]
struct FakePlatform {
    cursor: RefCell<Option<TrayAnchor>>,
    monitor: RefCell<Option<TrayMonitor>>,
    native_ready: Cell<bool>,
    window_dpi: Cell<Option<u32>>,
    on_anchor_monitor: Cell<bool>,
    fail_monitor: Cell<bool>,
    fail_prepare: Cell<bool>,
    fail_apply: Cell<bool>,
    fail_activate: Cell<bool>,
    prepared: RefCell<Vec<TrayPlacement>>,
    prepared_while_visible: Cell<u32>,
    applied: RefCell<Vec<TrayPlacement>>,
    activations: Cell<u32>,
    released_visible: RefCell<Vec<bool>>,
    releases: Cell<u32>,
}

impl FakePlatform {
    fn new() -> Rc<Self> {
        Rc::new(Self {
            monitor: RefCell::new(Some(TrayMonitor::new(WORK_AREA, 96))),
            native_ready: Cell::new(true),
            on_anchor_monitor: Cell::new(true),
            ..Self::default()
        })
    }
}

impl TrayPlatform for FakePlatform {
    fn cursor_anchor(&self) -> Result<TrayAnchor, TrayWindowError> {
        self.cursor.borrow().ok_or(TrayWindowError::Platform(
            TrayPlatformError::CursorUnavailable,
        ))
    }

    fn monitor_for(&self, _anchor: TrayAnchor) -> Result<TrayMonitor, TrayWindowError> {
        if self.fail_monitor.get() {
            return Err(TrayWindowError::Platform(
                TrayPlatformError::MonitorUnavailable,
            ));
        }
        self.monitor.borrow().ok_or(TrayWindowError::Platform(
            TrayPlatformError::MonitorUnavailable,
        ))
    }

    fn native_window_ready(&self, _window: &slint::Window) -> bool {
        self.native_ready.get()
    }

    fn window_dpi(&self, _window: &slint::Window) -> Option<u32> {
        self.window_dpi.get()
    }

    fn window_on_anchor_monitor(&self, _window: &slint::Window, _anchor: TrayAnchor) -> bool {
        self.on_anchor_monitor.get()
    }

    fn prepare_hidden(
        &self,
        window: &slint::Window,
        placement: &TrayPlacement,
    ) -> Result<(), TrayWindowError> {
        if self.fail_prepare.get() {
            return Err(TrayWindowError::Platform(
                TrayPlatformError::WindowPlacementFailed,
            ));
        }
        if window.is_visible() {
            self.prepared_while_visible
                .set(self.prepared_while_visible.get() + 1);
        }
        self.prepared.borrow_mut().push(*placement);
        Ok(())
    }

    fn apply(
        &self,
        _window: &slint::Window,
        placement: &TrayPlacement,
    ) -> Result<(), TrayWindowError> {
        if self.fail_apply.get() {
            return Err(TrayWindowError::Platform(
                TrayPlatformError::WindowPlacementFailed,
            ));
        }
        self.applied.borrow_mut().push(*placement);
        Ok(())
    }

    fn activate(&self, _window: &slint::Window) -> Result<(), TrayWindowError> {
        if self.fail_activate.get() {
            return Err(TrayWindowError::Platform(
                TrayPlatformError::WindowActivationFailed,
            ));
        }
        self.activations.set(self.activations.get() + 1);
        Ok(())
    }

    fn release_window(&self, window: &slint::Window) {
        self.releases.set(self.releases.get() + 1);
        self.released_visible.borrow_mut().push(window.is_visible());
    }
}

#[derive(Default)]
struct FakeScheduler {
    tasks: RefCell<Vec<Box<dyn FnOnce()>>>,
}

impl TrayScheduler for FakeScheduler {
    fn schedule(&self, _delay: Duration, task: Box<dyn FnOnce()>) {
        self.tasks.borrow_mut().push(task);
    }
}

impl FakeScheduler {
    fn run_next(&self) -> bool {
        let task = self.tasks.borrow_mut().pop();
        match task {
            Some(task) => {
                task();
                true
            }
            None => false,
        }
    }

    fn run_all(&self) {
        loop {
            let tasks: Vec<_> = self.tasks.borrow_mut().drain(..).collect();
            if tasks.is_empty() {
                break;
            }
            for task in tasks {
                task();
            }
        }
    }
}

struct Fixture {
    controller: TrayWindow<ProbeWindow>,
    window: ProbeWindow,
    platform: Rc<FakePlatform>,
    scheduler: Rc<FakeScheduler>,
    hidden: Rc<RefCell<Vec<TrayHideReason>>>,
}

impl Fixture {
    fn run_next_scheduled(&self) -> bool {
        self.scheduler.run_next()
    }

    fn run_scheduled(&self) {
        self.scheduler.run_all();
    }
}

fn fixture() -> Fixture {
    crate::test_window::hold_window();
    i_slint_backend_testing::init_no_event_loop();
    let window = ProbeWindow::new().expect("the headless probe window opens");
    window.window().set_size(LogicalSize::new(300.0, 200.0));
    let platform = FakePlatform::new();
    let scheduler = Rc::new(FakeScheduler::default());
    let hidden = Rc::new(RefCell::new(Vec::new()));
    let callback_hidden = hidden.clone();
    let controller = TrayWindow::with_platform_and_scheduler(
        &window,
        platform.clone(),
        scheduler.clone(),
        Rc::new(move |reason| callback_hidden.borrow_mut().push(reason)),
    );
    Fixture {
        controller,
        window,
        platform,
        scheduler,
        hidden,
    }
}

#[test]
fn an_anchor_click_opens_then_a_repeat_click_hides_without_a_second_window() {
    let fixture = fixture();
    let shown = fixture
        .controller
        .toggle(ICON, PANEL_SIZE)
        .expect("the anchor opens the panel");
    assert_eq!(
        TrayToggle::Shown(TrayPlacement {
            position: TrayPoint::new(740, 188),
            size: TraySize::new(300, 200),
            size_clamped: false,
            dpi: 96,
        }),
        shown
    );
    assert!(fixture.controller.is_open());
    assert!(fixture.window.window().is_visible());
    assert!(fixture.hidden.borrow().is_empty());

    let hidden = fixture
        .controller
        .toggle(ICON, PANEL_SIZE)
        .expect("the repeat click hides the panel");
    assert_eq!(TrayToggle::Hidden(TrayHideReason::Toggle), hidden);
    assert!(!fixture.controller.is_open());
    assert!(!fixture.window.window().is_visible());
    assert_eq!([TrayHideReason::Toggle], fixture.hidden.borrow().as_slice());
    assert_eq!(1, fixture.platform.applied.borrow().len());
    assert_eq!(None, fixture.controller.placement());
}

#[test]
fn showing_again_reuses_the_same_window_and_only_repositions_it() {
    let fixture = fixture();
    fixture
        .controller
        .show(ICON, PANEL_SIZE)
        .expect("the first show succeeds");
    let second = fixture
        .controller
        .show(TrayAnchor::point(1800, 1060), PANEL_SIZE)
        .expect("the second show repositions the same window");

    assert_eq!(TrayPoint::new(1500, 828), second.position);
    assert!(fixture.window.window().is_visible());
    assert!(fixture.controller.is_open());
    assert!(fixture.hidden.borrow().is_empty());
    assert_eq!(2, fixture.platform.applied.borrow().len());
    assert_eq!(2, fixture.platform.activations.get());
}

#[test]
fn toggle_at_cursor_uses_the_cursor_anchor_and_can_hide_without_reading_it_again() {
    let fixture = fixture();
    *fixture.platform.cursor.borrow_mut() = Some(TrayAnchor::point(1800, 1060));
    let shown = fixture
        .controller
        .toggle_at_cursor(PANEL_SIZE)
        .expect("the cursor anchor opens the panel");
    assert_eq!(
        TrayToggle::Shown(TrayPlacement {
            position: TrayPoint::new(1500, 828),
            size: TraySize::new(300, 200),
            size_clamped: false,
            dpi: 96,
        }),
        shown
    );

    *fixture.platform.cursor.borrow_mut() = None;
    assert_eq!(
        TrayToggle::Hidden(TrayHideReason::Toggle),
        fixture
            .controller
            .toggle_at_cursor(PANEL_SIZE)
            .expect("hiding does not need the cursor")
    );
}

#[test]
fn escape_hides_only_the_panel_and_notifies_the_caller() {
    let fixture = fixture();
    let start = Instant::now();
    fixture
        .controller
        .show_at(ICON, PANEL_SIZE, start)
        .expect("the panel opens");
    assert!(
        fixture
            .controller
            .handle_escape_at(start + Duration::from_millis(20))
            .expect("escape hides the panel")
    );

    assert!(!fixture.controller.is_open());
    assert!(!fixture.window.window().is_visible());
    assert_eq!([TrayHideReason::Escape], fixture.hidden.borrow().as_slice());
}

#[test]
fn focus_loss_after_successful_activation_hides_the_panel_and_notifies() {
    let fixture = fixture();
    let start = Instant::now();
    fixture
        .controller
        .show_at(ICON, PANEL_SIZE, start)
        .expect("the panel opens");
    // `show` succeeded and `activate` confirmed the foreground window: the first focus-loss
    // event is already a real outside click, even when winit delivered Focused(true) before
    // the controller marked the panel open.
    fixture
        .controller
        .handle_focus_at(false, start + Duration::from_millis(20));
    assert!(!fixture.controller.is_open());
    assert!(!fixture.window.window().is_visible());
    assert_eq!(
        [TrayHideReason::FocusLost],
        fixture.hidden.borrow().as_slice()
    );
}

#[test]
fn focus_loss_after_reopening_still_hides_the_panel() {
    let fixture = fixture();
    let start = Instant::now();
    fixture
        .controller
        .show_at(ICON, PANEL_SIZE, start)
        .expect("the panel opens");
    fixture.controller.handle_focus_at(false, start);
    assert!(!fixture.controller.is_open());
    fixture
        .controller
        .show_at(ICON, PANEL_SIZE, start + Duration::from_millis(20))
        .expect("the panel reopens");
    assert!(fixture.controller.is_open());
    fixture
        .controller
        .handle_focus_at(false, start + Duration::from_millis(40));
    assert!(
        !fixture.controller.is_open(),
        "an outside click after reopening must not leave the panel on screen"
    );
    assert_eq!(
        [TrayHideReason::FocusLost, TrayHideReason::FocusLost],
        fixture.hidden.borrow().as_slice()
    );
}

#[test]
fn a_child_pointer_interaction_keeps_the_panel_open_and_does_not_notify_a_hide() {
    let fixture = fixture();
    fixture
        .controller
        .show(ICON, PANEL_SIZE)
        .expect("the panel opens");
    fixture.controller.handle_focus_at(true, Instant::now());
    for event in [
        WindowEvent::PointerPressed {
            position: slint::LogicalPosition::new(50.0, 50.0),
            button: PointerEventButton::Left,
        },
        WindowEvent::PointerReleased {
            position: slint::LogicalPosition::new(50.0, 50.0),
            button: PointerEventButton::Left,
        },
    ] {
        let _ = fixture.window.window().dispatch_event_with_result(event);
    }

    assert_eq!(1, fixture.window.get_clicks());
    assert!(fixture.controller.is_open());
    assert!(fixture.window.window().is_visible());
    assert!(fixture.hidden.borrow().is_empty());
}

#[test]
fn focus_loss_then_the_same_repeat_click_does_not_reopen_the_panel() {
    let fixture = fixture();
    let start = Instant::now();
    fixture
        .controller
        .show_at(ICON, PANEL_SIZE, start)
        .expect("the panel opens");
    fixture.controller.handle_focus_at(true, start);
    let focus_lost_at = start + Duration::from_millis(50);
    fixture.controller.handle_focus_at(false, focus_lost_at);
    assert!(!fixture.controller.is_open());
    assert_eq!(1, fixture.hidden.borrow().len());

    let late_release = focus_lost_at + Duration::from_millis(80);
    assert_eq!(
        TrayToggle::IgnoredFocusRace,
        fixture
            .controller
            .toggle_at(ICON, PANEL_SIZE, late_release)
            .expect("the race is not an error")
    );
    assert!(!fixture.controller.is_open());
    assert!(!fixture.window.window().is_visible());
    assert_eq!(1, fixture.hidden.borrow().len());

    let next_click = focus_lost_at + TRAY_FOCUS_RACE_GUARD;
    assert!(matches!(
        fixture
            .controller
            .toggle_at(ICON, PANEL_SIZE, next_click)
            .expect("a later click opens the panel"),
        TrayToggle::Shown(_)
    ));
    assert!(fixture.controller.is_open());
}

#[test]
fn anchor_click_before_focus_loss_hides_once_and_a_late_focus_loss_is_ignored() {
    let fixture = fixture();
    let start = Instant::now();
    fixture
        .controller
        .show_at(ICON, PANEL_SIZE, start)
        .expect("the panel opens");
    fixture.controller.handle_focus_at(true, start);
    assert_eq!(
        TrayToggle::Hidden(TrayHideReason::Toggle),
        fixture
            .controller
            .toggle_at(ICON, PANEL_SIZE, start + Duration::from_millis(10))
            .expect("the click hides the panel")
    );
    fixture
        .controller
        .handle_focus_at(false, start + Duration::from_millis(20));
    assert!(!fixture.controller.is_open());
    assert_eq!([TrayHideReason::Toggle], fixture.hidden.borrow().as_slice());
    assert!(
        matches!(
            fixture
                .controller
                .toggle_at(ICON, PANEL_SIZE, start + Duration::from_millis(30))
                .expect("the panel opens again"),
            TrayToggle::Shown(_)
        ),
        "a toggle hide does not arm the focus-race guard"
    );
}

#[test]
fn explicit_hide_is_idempotent_and_does_not_notify_a_closed_panel() {
    let fixture = fixture();
    assert!(
        !fixture
            .controller
            .hide()
            .expect("hiding a closed panel is fine")
    );
    fixture
        .controller
        .show(ICON, PANEL_SIZE)
        .expect("the panel opens");
    assert!(
        fixture
            .controller
            .hide()
            .expect("hiding an open panel succeeds")
    );
    assert!(
        !fixture
            .controller
            .hide()
            .expect("the second hide is a no-op")
    );
    assert_eq!(
        [TrayHideReason::Programmatic],
        fixture.hidden.borrow().as_slice()
    );
}

#[test]
fn resizing_after_open_repositions_from_the_new_window_size() {
    let fixture = fixture();
    let start = Instant::now();
    fixture
        .controller
        .show_at(ICON, PANEL_SIZE, start)
        .expect("the panel opens");
    fixture
        .window
        .window()
        .set_size(LogicalSize::new(300.0, 300.0));
    let placement = fixture
        .controller
        .refresh_at(start + Duration::from_millis(20))
        .expect("the new size is placed")
        .expect("the open panel has a placement");

    assert_eq!(TrayPoint::new(740, 88), placement.position);
    assert_eq!(TraySize::new(300, 300), placement.size);
    assert!(fixture.controller.is_open());
    assert!(fixture.hidden.borrow().is_empty());
    assert_eq!(2, fixture.platform.applied.borrow().len());
}

#[test]
fn a_layout_failure_hides_the_panel_and_reports_layout_failed() {
    let fixture = fixture();
    let start = Instant::now();
    fixture
        .controller
        .show_at(ICON, PANEL_SIZE, start)
        .expect("the panel opens");
    fixture.platform.fail_monitor.set(true);
    let error = fixture
        .controller
        .refresh_at(start + Duration::from_millis(20))
        .expect_err("a failed re-layout is an error");

    assert!(matches!(
        error,
        TrayWindowError::Platform(TrayPlatformError::MonitorUnavailable)
    ));
    assert!(!fixture.controller.is_open());
    assert!(!fixture.window.window().is_visible());
    assert_eq!(
        [TrayHideReason::LayoutFailed],
        fixture.hidden.borrow().as_slice()
    );
}

#[test]
fn invalid_size_and_monitor_failures_are_manual_errors_before_the_window_is_shown() {
    let fixture = fixture();
    let error = fixture
        .controller
        .show(ICON, LogicalSize::new(0.0, 200.0))
        .expect_err("a zero-width panel is invalid");
    assert!(matches!(
        error,
        TrayWindowError::Placement(TrayPlacementError::InvalidPanelSize)
    ));
    assert!(!fixture.window.window().is_visible());
    assert!(!fixture.controller.is_open());
    assert!(fixture.platform.applied.borrow().is_empty());

    fixture.platform.fail_monitor.set(true);
    let error = fixture
        .controller
        .show(ICON, PANEL_SIZE)
        .expect_err("a monitor lookup failure is an error");
    assert!(matches!(
        error,
        TrayWindowError::Platform(TrayPlatformError::MonitorUnavailable)
    ));
    assert!(!fixture.window.window().is_visible());
    assert!(!fixture.controller.is_open());
    assert!(fixture.hidden.borrow().is_empty());
}

#[test]
fn a_cursor_failure_is_a_manual_error() {
    let fixture = fixture();
    let error = fixture
        .controller
        .show_at_cursor(PANEL_SIZE)
        .expect_err("without a cursor the panel cannot be anchored");
    assert!(matches!(
        error,
        TrayWindowError::Platform(TrayPlatformError::CursorUnavailable)
    ));
    assert!(!fixture.window.window().is_visible());
    assert!(!fixture.controller.is_open());
}

#[test]
fn placement_failure_after_show_hides_the_window_and_returns_an_error() {
    let fixture = fixture();
    fixture.platform.fail_apply.set(true);
    let error = fixture
        .controller
        .show_at(ICON, PANEL_SIZE, Instant::now())
        .expect_err("a placement failure is an error");
    assert!(matches!(
        error,
        TrayWindowError::Platform(TrayPlatformError::WindowPlacementFailed)
    ));
    assert!(!fixture.window.window().is_visible());
    assert!(!fixture.controller.is_open());
    assert!(fixture.hidden.borrow().is_empty());
}

#[test]
fn activation_failure_after_show_hides_the_window_and_returns_an_error() {
    let fixture = fixture();
    fixture.platform.fail_activate.set(true);
    let error = fixture
        .controller
        .show_at(ICON, PANEL_SIZE, Instant::now())
        .expect_err("an activation failure is an error");
    assert!(matches!(
        error,
        TrayWindowError::Platform(TrayPlatformError::WindowActivationFailed)
    ));
    assert!(!fixture.window.window().is_visible());
    assert!(!fixture.controller.is_open());
    assert!(fixture.hidden.borrow().is_empty());
}

#[test]
fn a_failed_reposition_of_an_open_panel_hides_it_and_notifies_layout_failed() {
    let fixture = fixture();
    fixture
        .controller
        .show(ICON, PANEL_SIZE)
        .expect("the panel opens");
    fixture.platform.fail_apply.set(true);
    let error = fixture
        .controller
        .show(ICON, PANEL_SIZE)
        .expect_err("repositioning an open panel can fail");
    assert!(matches!(
        error,
        TrayWindowError::Platform(TrayPlatformError::WindowPlacementFailed)
    ));
    assert!(!fixture.window.window().is_visible());
    assert!(!fixture.controller.is_open());
    assert_eq!(
        [TrayHideReason::LayoutFailed],
        fixture.hidden.borrow().as_slice()
    );
}

#[test]
fn reflow_of_rounded_physical_sizes_stays_stable_at_unusual_dpi() {
    let anchor = TrayAnchor::point(1000, 500);
    for dpi in [96, 106, 110, 120, 144, 168, 192, 240] {
        let scale = f64::from(dpi) / 96.0;
        let monitor = TrayMonitor::new(TrayRect::new(0, 0, 3840, 2160), dpi);
        for logical in [376.0_f32, 376.4, 416.0, 360.0] {
            let physical = (f64::from(logical) * scale).ceil() as u32;
            let expected = TraySize::new(physical, physical);
            let measured = super::logical_size_from_physical(
                slint::PhysicalSize::new(expected.width, expected.height),
                scale as f32,
            );
            let placement = place_tray_panel(anchor, measured, monitor)
                .unwrap_or_else(|error| panic!("dpi {dpi}: {error}"));
            assert_eq!(expected, placement.size, "dpi {dpi}, logical {logical}");
        }
    }
}

#[test]
fn controller_keeps_the_component_alive_when_the_caller_drops_its_handle() {
    let Fixture {
        controller,
        window,
        platform,
        scheduler: _,
        hidden,
    } = fixture();
    let weak = window.as_weak();
    drop(window);
    assert!(
        weak.upgrade().is_some(),
        "the controller owns a strong handle to the panel component"
    );

    controller
        .show(ICON, PANEL_SIZE)
        .expect("the first show succeeds without the caller's handle");
    assert!(
        weak.upgrade()
            .expect("the component is alive")
            .window()
            .is_visible()
    );
    assert_eq!(
        TrayToggle::Hidden(TrayHideReason::Toggle),
        controller
            .toggle(ICON, PANEL_SIZE)
            .expect("the first click hides the panel")
    );
    assert!(
        weak.upgrade().is_some(),
        "hiding releases Slint's temporary strong reference, not the controller's handle"
    );
    assert!(
        !weak
            .upgrade()
            .expect("the component is alive")
            .window()
            .is_visible()
    );

    assert!(matches!(
        controller
            .toggle(ICON, PANEL_SIZE)
            .expect("the same component opens again"),
        TrayToggle::Shown(_)
    ));
    assert!(
        weak.upgrade()
            .expect("the component is alive")
            .window()
            .is_visible()
    );
    assert_eq!(2, platform.applied.borrow().len());
    assert_eq!(2, platform.activations.get());
    assert_eq!([TrayHideReason::Toggle], hidden.borrow().as_slice());
    controller
        .hide()
        .expect("hide before dropping the controller");
    drop(controller);
    assert!(
        weak.upgrade().is_none(),
        "dropping the last controller releases the component it owned"
    );
}

#[test]
fn lazy_wrapper_is_shown_on_a_deferred_turn_after_its_native_window_appears() {
    let fixture = fixture();
    fixture.platform.native_ready.set(false);
    let placement = fixture
        .controller
        .show(ICON, PANEL_SIZE)
        .expect("a lazy wrapper starts a deferred show");

    assert!(fixture.controller.is_open());
    assert!(
        !fixture.window.window().is_visible(),
        "no window is shown before the native HWND exists"
    );
    assert_eq!(0, fixture.platform.applied.borrow().len());
    assert_eq!(0, fixture.platform.activations.get());
    assert_eq!(
        0,
        fixture.platform.prepared_while_visible.get(),
        "hidden preparation happens before ShowWindow"
    );

    fixture.platform.native_ready.set(true);
    fixture.run_scheduled();

    assert!(fixture.window.window().is_visible());
    assert_eq!(placement, fixture.controller.placement().unwrap());
    assert_eq!(1, fixture.platform.applied.borrow().len());
    assert_eq!(1, fixture.platform.activations.get());
    assert_eq!(0, fixture.platform.prepared_while_visible.get());
    assert!(fixture.hidden.borrow().is_empty());
}

#[test]
fn a_deferred_show_that_never_gets_a_native_window_reports_layout_failed() {
    let fixture = fixture();
    fixture.platform.native_ready.set(false);
    fixture
        .controller
        .show(ICON, PANEL_SIZE)
        .expect("the deferred show is accepted");

    fixture.run_scheduled();

    assert!(!fixture.controller.is_open());
    assert!(!fixture.window.window().is_visible());
    assert_eq!(0, fixture.platform.activations.get());
    assert_eq!(
        [TrayHideReason::LayoutFailed],
        fixture.hidden.borrow().as_slice()
    );
}

#[test]
fn a_scale_change_is_waited_out_before_the_first_show() {
    let fixture = fixture();
    *fixture.platform.monitor.borrow_mut() =
        Some(TrayMonitor::new(TrayRect::new(0, 0, 1920, 1040), 144));
    fixture.platform.window_dpi.set(Some(144));

    let placement = fixture
        .controller
        .show(ICON, PANEL_SIZE)
        .expect("the deferred show computes the target placement");
    assert_eq!(TrayPoint::new(590, 82), placement.position);
    assert_eq!(TraySize::new(450, 300), placement.size);
    assert_eq!(144, placement.dpi);
    assert!(fixture.controller.is_open());
    assert!(
        !fixture.window.window().is_visible(),
        "the window stays hidden while Slint still has the old scale"
    );
    assert_eq!(0, fixture.platform.activations.get());

    assert!(
        fixture.run_next_scheduled(),
        "the stale-scale retry is scheduled"
    );
    assert!(
        !fixture.window.window().is_visible(),
        "the deferred helper must not show at the stale scale"
    );
    assert_eq!(0, fixture.platform.activations.get());

    // Simulate winit dispatching the actual scale and resized size to Slint.
    fixture
        .window
        .window()
        .dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged { scale_factor: 1.5 });
    fixture
        .window
        .window()
        .set_size(slint::PhysicalSize::new(450, 300));
    let result = fixture
        .controller
        .dispatch_winit_event(&WinitWindowEvent::Resized(
            slint::winit_030::winit::dpi::PhysicalSize::new(450, 300),
        ));
    assert_eq!(EventResult::Propagate, result);
    fixture.run_scheduled();

    assert!(fixture.window.window().is_visible());
    let actual = fixture.controller.placement().expect("shown placement");
    assert_eq!(TrayPoint::new(590, 82), actual.position);
    assert_eq!(TraySize::new(450, 300), actual.size);
    assert_eq!(144, actual.dpi);
    assert_eq!(1, fixture.platform.activations.get());
    assert_eq!(0, fixture.platform.prepared_while_visible.get());
}

#[test]
fn a_clamped_placement_is_returned_with_the_logical_height_w7_needs_for_scrolling() {
    let fixture = fixture();
    *fixture.platform.monitor.borrow_mut() =
        Some(TrayMonitor::new(TrayRect::new(0, 0, 1366, 728), 192));
    fixture.platform.window_dpi.set(Some(192));
    fixture
        .window
        .window()
        .dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged { scale_factor: 2.0 });
    let confirmed = Rc::new(RefCell::new(Vec::new()));
    let confirmed_sink = confirmed.clone();
    fixture
        .controller
        .on_placement(move |placement| confirmed_sink.borrow_mut().push(placement));

    let shown = fixture
        .controller
        .show(TrayAnchor::point(1300, 750), LogicalSize::new(376.0, 420.0))
        .expect("a clamped placement is still a successful result");
    fixture.run_scheduled();

    assert!(fixture.window.window().is_visible());
    let placement = fixture.controller.placement().expect("shown placement");
    assert_eq!(shown, placement);
    assert!(shown.size_clamped);
    assert_eq!(TraySize::new(752, 680), shown.size);
    assert_eq!(TrayPoint::new(548, 24), shown.position);
    assert_eq!(
        super::TrayPanelSize::new(376.0, 340.0),
        shown.logical_size()
    );
    assert_eq!(
        vec![placement],
        *confirmed.borrow(),
        "W7 receives the confirmed clamped placement through on_placement"
    );
}

#[test]
fn a_long_press_on_the_tray_icon_is_still_ignored_after_a_focus_loss_hide() {
    let fixture = fixture();
    let icon = TrayPoint::new(1100, 500);
    let start = Instant::now();
    fixture
        .controller
        .show_at(ICON, PANEL_SIZE, start)
        .expect("the panel opens");
    fixture.controller.handle_focus_at(true, start);
    *fixture.platform.cursor.borrow_mut() = Some(TrayAnchor::Point(icon));
    fixture.controller.handle_focus_at(false, start);
    assert!(!fixture.controller.is_open());

    // Releasing the same press 450 ms later must not reopen the panel: the cursor is still on
    // the icon, so this is the tail of the click whose press caused the focus-loss hide.
    let release = start + Duration::from_millis(450);
    assert_eq!(
        TrayToggle::IgnoredFocusRace,
        fixture
            .controller
            .toggle_at_cursor_at(PANEL_SIZE, release)
            .expect("a late release is not an error")
    );
    assert!(!fixture.controller.is_open());
    assert!(!fixture.window.window().is_visible());

    // The same press is consumed; the next click at the same point opens normally.
    assert!(matches!(
        fixture
            .controller
            .toggle_at_cursor_at(PANEL_SIZE, release + Duration::from_millis(20))
            .expect("the next click opens the panel"),
        TrayToggle::Shown(_)
    ));
    assert!(fixture.controller.is_open());
}

#[test]
fn an_outside_focus_loss_does_not_swallow_a_quick_click_on_the_tray_icon() {
    let fixture = fixture();
    let start = Instant::now();
    fixture
        .controller
        .show_at(ICON, PANEL_SIZE, start)
        .expect("the panel opens");
    fixture.controller.handle_focus_at(true, start);
    *fixture.platform.cursor.borrow_mut() = Some(TrayAnchor::point(200, 200));
    fixture.controller.handle_focus_at(false, start);
    assert!(!fixture.controller.is_open());

    *fixture.platform.cursor.borrow_mut() = Some(TrayAnchor::point(1100, 500));
    let icon_click = start + Duration::from_millis(100);
    assert!(matches!(
        fixture
            .controller
            .toggle_at_cursor_at(PANEL_SIZE, icon_click)
            .expect("a click on the icon is not the outside press"),
        TrayToggle::Shown(_)
    ));
    assert!(fixture.controller.is_open());
    assert!(fixture.window.window().is_visible());
    assert_eq!(
        [TrayHideReason::FocusLost],
        fixture.hidden.borrow().as_slice()
    );
}

#[test]
fn winit_event_filter_dispatches_focus_close_and_resize_through_on_winit_event() {
    let fixture = fixture();
    assert_eq!(
        EventResult::Propagate,
        fixture
            .controller
            .dispatch_winit_event(&WinitWindowEvent::Focused(false)),
        "a focus event while closed is propagated and changes nothing"
    );
    assert!(!fixture.controller.is_open());
    assert!(fixture.hidden.borrow().is_empty());

    fixture.controller.show(ICON, PANEL_SIZE).expect("open");
    assert_eq!(
        EventResult::Propagate,
        fixture
            .controller
            .dispatch_winit_event(&WinitWindowEvent::Focused(true))
    );
    assert_eq!(
        EventResult::Propagate,
        fixture
            .controller
            .dispatch_winit_event(&WinitWindowEvent::Focused(false))
    );
    assert!(!fixture.controller.is_open());
    assert!(!fixture.window.window().is_visible());
    assert_eq!(
        [TrayHideReason::FocusLost],
        fixture.hidden.borrow().as_slice()
    );

    fixture.controller.show(ICON, PANEL_SIZE).expect("reopen");
    assert_eq!(
        EventResult::PreventDefault,
        fixture
            .controller
            .dispatch_winit_event(&WinitWindowEvent::CloseRequested)
    );
    assert!(!fixture.controller.is_open());
    assert_eq!(
        [TrayHideReason::FocusLost, TrayHideReason::CloseRequested],
        fixture.hidden.borrow().as_slice()
    );
    assert_eq!(
        EventResult::Propagate,
        fixture
            .controller
            .dispatch_winit_event(&WinitWindowEvent::CloseRequested),
        "a close request while closed is propagated without a second notification"
    );
    assert_eq!(2, fixture.hidden.borrow().len());

    fixture
        .controller
        .show(ICON, PANEL_SIZE)
        .expect("reopen for resize");
    fixture
        .window
        .window()
        .set_size(LogicalSize::new(300.0, 300.0));
    assert_eq!(
        EventResult::Propagate,
        fixture
            .controller
            .dispatch_winit_event(&WinitWindowEvent::Resized(
                slint::winit_030::winit::dpi::PhysicalSize::new(300, 300,)
            ))
    );
    assert_eq!(
        TrayPoint::new(740, 188),
        fixture.controller.placement().unwrap().position
    );
    fixture.run_scheduled();
    assert_eq!(
        TrayPoint::new(740, 88),
        fixture.controller.placement().unwrap().position
    );
    assert_eq!(
        TraySize::new(300, 300),
        fixture.controller.placement().unwrap().size
    );
}

#[test]
fn winit_key_filter_handles_escape_and_propagates_everything_else() {
    let fixture = fixture();
    let now = Instant::now();
    assert_eq!(
        EventResult::Propagate,
        fixture
            .controller
            .key_input_at(ElementState::Pressed, &Key::Named(NamedKey::Escape), now),
        "Escape while closed is propagated without notification"
    );
    assert!(fixture.hidden.borrow().is_empty());

    fixture.controller.show(ICON, PANEL_SIZE).expect("open");
    assert_eq!(
        EventResult::Propagate,
        fixture
            .controller
            .key_input_at(ElementState::Pressed, &Key::Named(NamedKey::Enter), now,)
    );
    assert_eq!(
        EventResult::Propagate,
        fixture
            .controller
            .key_input_at(ElementState::Released, &Key::Named(NamedKey::Escape), now,)
    );
    assert!(fixture.controller.is_open());
    assert!(fixture.hidden.borrow().is_empty());

    assert_eq!(
        EventResult::PreventDefault,
        fixture
            .controller
            .key_input_at(ElementState::Pressed, &Key::Named(NamedKey::Escape), now)
    );
    assert!(!fixture.controller.is_open());
    assert!(!fixture.window.window().is_visible());
    assert_eq!([TrayHideReason::Escape], fixture.hidden.borrow().as_slice());
}

#[test]
fn dropping_the_last_controller_hides_an_open_panel_before_releasing_the_guard() {
    let Fixture {
        controller,
        window,
        platform,
        scheduler: _,
        hidden: _,
    } = fixture();
    controller.show(ICON, PANEL_SIZE).expect("open");
    assert!(window.window().is_visible());

    drop(controller);

    assert!(
        !window.window().is_visible(),
        "Drop hides the visible panel while the component handle is still alive"
    );
    assert_eq!(1, platform.releases.get());
    assert_eq!([false], platform.released_visible.borrow().as_slice());
    window
        .hide()
        .expect("hiding the already hidden component again is safe");
}

#[test]
fn dropping_the_controller_releases_an_open_owned_component_after_hiding_it() {
    let Fixture {
        controller,
        window,
        platform,
        scheduler: _,
        hidden: _,
    } = fixture();
    let weak = window.as_weak();
    drop(window);
    controller.show(ICON, PANEL_SIZE).expect("open");
    assert!(weak.upgrade().is_some());

    drop(controller);

    assert!(
        weak.upgrade().is_none(),
        "hiding in Drop releases Slint's show keepalive before the controller's owned handle"
    );
    assert_eq!([false], platform.released_visible.borrow().as_slice());
}

#[test]
fn the_fast_show_uses_authoritative_window_dpi_over_the_monitor_hint() {
    let fixture = fixture();
    *fixture.platform.monitor.borrow_mut() = Some(TrayMonitor::new(WORK_AREA, 96)); // stale hint (100%)
    fixture.platform.window_dpi.set(Some(144)); // authoritative (150%)
    fixture.platform.on_anchor_monitor.set(true);
    fixture
        .window
        .window()
        .dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged { scale_factor: 1.5 });
    fixture
        .window
        .window()
        .set_size(slint::PhysicalSize::new(450, 300));
    let confirmed = Rc::new(RefCell::new(Vec::new()));
    let confirmed_sink = confirmed.clone();
    fixture
        .controller
        .on_placement(move |placement| confirmed_sink.borrow_mut().push(placement));

    let shown = fixture
        .controller
        .show(ICON, PANEL_SIZE)
        .expect("fast show uses window_dpi");
    assert_eq!(144, shown.dpi);
    assert_eq!(TraySize::new(450, 300), shown.size);
    assert_eq!(TrayPoint::new(590, 82), shown.position);
    assert_eq!(
        super::TrayPanelSize::new(300.0, 200.0),
        shown.logical_size()
    );
    assert!(!shown.size_clamped);
    assert_eq!(Some(shown), fixture.controller.placement());
    assert!(fixture.window.window().is_visible());
    assert_eq!(vec![shown], *confirmed.borrow());
}

#[test]
fn a_deferred_show_reports_the_confirmed_clamped_placement_to_w7() {
    let fixture = fixture();
    *fixture.platform.monitor.borrow_mut() =
        Some(TrayMonitor::new(TrayRect::new(0, 0, 1366, 728), 144)); // stale hint 150%
    fixture.platform.window_dpi.set(None);
    fixture
        .window
        .window()
        .dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged { scale_factor: 1.5 });
    let confirmed = Rc::new(RefCell::new(Vec::new()));
    let confirmed_sink = confirmed.clone();
    fixture
        .controller
        .on_placement(move |placement| confirmed_sink.borrow_mut().push(placement));

    let initial = fixture
        .controller
        .show(TrayAnchor::point(1300, 750), LogicalSize::new(376.0, 420.0))
        .expect("deferred show initial estimate");
    assert_eq!(144, initial.dpi);
    assert_eq!(TraySize::new(564, 630), initial.size);
    assert!(!initial.size_clamped);
    assert!(!fixture.window.window().is_visible());

    // The native window is actually 200%; the final clamped height is what W7 needs for
    // TrayPanel.available-height.
    fixture.platform.window_dpi.set(Some(192));
    fixture
        .window
        .window()
        .dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged { scale_factor: 2.0 });
    fixture
        .window
        .window()
        .set_size(slint::PhysicalSize::new(752, 680));
    assert_eq!(
        EventResult::Propagate,
        fixture
            .controller
            .dispatch_winit_event(&WinitWindowEvent::Resized(
                slint::winit_030::winit::dpi::PhysicalSize::new(752, 680)
            ))
    );
    fixture.run_scheduled();

    assert!(fixture.window.window().is_visible());
    let final_placement = fixture.controller.placement().expect("confirmed placement");
    assert_eq!(192, final_placement.dpi);
    assert_eq!(TraySize::new(752, 680), final_placement.size);
    assert_eq!(TrayPoint::new(548, 24), final_placement.position);
    assert!(final_placement.size_clamped);
    assert_eq!(
        super::TrayPanelSize::new(376.0, 340.0),
        final_placement.logical_size()
    );
    assert_eq!(
        vec![final_placement],
        *confirmed.borrow(),
        "on_placement reports the final confirmed clamped placement, not the stale hint"
    );
}

#[test]
fn a_window_on_another_monitor_uses_the_anchor_hint_until_the_hidden_move() {
    let fixture = fixture();
    *fixture.platform.monitor.borrow_mut() = Some(TrayMonitor::new(WORK_AREA, 144));
    fixture.platform.window_dpi.set(Some(96));
    fixture.platform.on_anchor_monitor.set(false);

    let initial = fixture
        .controller
        .show(ICON, PANEL_SIZE)
        .expect("deferred show while the window is on another monitor");
    assert_eq!(144, initial.dpi);
    assert_eq!(TraySize::new(450, 300), initial.size);
    assert_eq!(TrayPoint::new(590, 82), initial.position);
    assert!(!fixture.window.window().is_visible());

    fixture.platform.on_anchor_monitor.set(true);
    fixture.platform.window_dpi.set(Some(144));
    fixture
        .window
        .window()
        .dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged { scale_factor: 1.5 });
    fixture
        .window
        .window()
        .set_size(slint::PhysicalSize::new(450, 300));
    assert_eq!(
        EventResult::Propagate,
        fixture
            .controller
            .dispatch_winit_event(&WinitWindowEvent::Resized(
                slint::winit_030::winit::dpi::PhysicalSize::new(450, 300)
            ))
    );
    fixture.run_scheduled();

    assert!(fixture.window.window().is_visible());
    let final_placement = fixture.controller.placement().expect("confirmed placement");
    assert_eq!(144, final_placement.dpi);
    assert_eq!(TraySize::new(450, 300), final_placement.size);
    assert_eq!(TrayPoint::new(590, 82), final_placement.position);
}
