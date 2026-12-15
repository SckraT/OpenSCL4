use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use slint::{
    ComponentHandle, LogicalSize,
    platform::{PointerEventButton, WindowEvent},
};

use super::{
    TRAY_FOCUS_RACE_GUARD, TrayAnchor, TrayHideReason, TrayMonitor, TrayPlacement,
    TrayPlacementError, TrayPlatform, TrayPlatformError, TrayPoint, TrayRect, TraySize, TrayToggle,
    TrayWindow, TrayWindowError, place_tray_panel,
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
    fail_monitor: Cell<bool>,
    fail_apply: Cell<bool>,
    fail_activate: Cell<bool>,
    applied: RefCell<Vec<TrayPlacement>>,
    activations: Cell<u32>,
}

impl FakePlatform {
    fn new() -> Rc<Self> {
        Rc::new(Self {
            monitor: RefCell::new(Some(TrayMonitor::new(WORK_AREA, 96))),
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
}

struct Fixture {
    controller: TrayWindow<ProbeWindow>,
    window: ProbeWindow,
    platform: Rc<FakePlatform>,
    hidden: Rc<RefCell<Vec<TrayHideReason>>>,
}

fn fixture() -> Fixture {
    crate::test_window::hold_window();
    i_slint_backend_testing::init_no_event_loop();
    let window = ProbeWindow::new().expect("the headless probe window opens");
    window.window().set_size(LogicalSize::new(300.0, 200.0));
    let platform = FakePlatform::new();
    let hidden = Rc::new(RefCell::new(Vec::new()));
    let callback_hidden = hidden.clone();
    let controller = TrayWindow::with_platform(
        &window,
        platform.clone(),
        Rc::new(move |reason| callback_hidden.borrow_mut().push(reason)),
    );
    Fixture {
        controller,
        window,
        platform,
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
