//! Isolated desktop probe for the tray panel window lifecycle.
//!
//! This is a test-only executable, not a product screen: it registers the real `Tray` icon from
//! `tray.slint` and a small frameless Slint window that exercises the public `tray_window` API.
//! The window follows the W7 contract: `ProbePanelContent` is a root Rectangle (the stand-in for
//! W3's `TrayPanel`), and `ProbePanelWindow` is the separate `Window { no-frame: true; }` wrapper.
//! Run it with `cargo run --locked -p openscq30-desktop --example tray_window_probe`.

use std::time::Duration;

use openscq30_desktop::{
    Tray,
    tray_window::{TrayToggle, TrayWindow},
};
use slint::{ComponentHandle, LogicalSize};

slint::slint! {
    component ProbePanelContent inherits Rectangle {
        in-out property <int> extra-rows: 0;
        callback open-main();
        callback close-panel();
        background: #231f29;
        border-radius: 18px;
        border-width: 1px;
        border-color: #5b4b70;

        VerticalLayout {
            padding: 16px;
            spacing: 8px;
            alignment: start;

            Text {
                text: "OpenSCL4 tray window probe";
                color: #f1edf6;
                font-size: 18px;
            }
            Text {
                text: root.extra-rows == 0 ? "No child rows" : "Child rows added";
                color: #cac1d1;
                font-size: 13px;
            }
            HorizontalLayout {
                spacing: 8px;
                alignment: start;
                Rectangle {
                    width: 124px;
                    height: 36px;
                    border-radius: 8px;
                    background: #d4baff;
                    Text {
                        text: "Add child row";
                        color: #311356;
                        font-size: 12px;
                    }
                    TouchArea {
                        clicked => { root.extra-rows += 1; }
                    }
                }
                Rectangle {
                    width: 100px;
                    height: 36px;
                    border-radius: 8px;
                    background: #38323f;
                    Text {
                        text: "Open main";
                        color: #f1edf6;
                        font-size: 12px;
                    }
                    TouchArea {
                        clicked => { root.open-main(); }
                    }
                }
                Rectangle {
                    width: 80px;
                    height: 36px;
                    border-radius: 8px;
                    background: #38323f;
                    Text {
                        text: "Close";
                        color: #f1edf6;
                        font-size: 12px;
                    }
                    TouchArea {
                        clicked => { root.close-panel(); }
                    }
                }
            }
            for row in root.extra-rows: Text {
                text: "Resize row";
                color: #cac1d1;
                font-size: 13px;
            }
        }
    }

    export component ProbePanelWindow inherits Window {
        no-frame: true;
        width: 376px;
        height: 360px + 56px * content.extra-rows;
        background: transparent;
        out property <length> panel-width: root.width;
        out property <length> panel-height: root.height;
        callback open-main();
        callback close-panel();

        content := ProbePanelContent {
            x: 0px;
            y: 0px;
            width: root.width;
            height: root.height;
            open-main => { root.open-main(); }
            close-panel => { root.close-panel(); }
        }
    }
}

fn log_placement(outcome: TrayToggle) {
    match outcome {
        TrayToggle::Shown(placement) => eprintln!(
            "PROBE shown x={} y={} width={} height={} clamped={}",
            placement.position.x,
            placement.position.y,
            placement.size.width,
            placement.size.height,
            placement.size_clamped
        ),
        TrayToggle::Hidden(reason) => eprintln!("PROBE hidden by toggle: {reason:?}"),
        TrayToggle::IgnoredFocusRace => eprintln!("PROBE ignored focus race"),
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .select()?;

    let panel = ProbePanelWindow::new()?;
    let tray = Tray::new()?;
    let controller = TrayWindow::new(&panel, |reason| {
        eprintln!("PROBE hidden: {reason:?}");
    });

    let tray_controller = controller.clone();
    let panel_weak = panel.as_weak();
    tray.on_open(move || {
        let Some(panel) = panel_weak.upgrade() else {
            return;
        };
        // Read the wrapper's logical size at click time (including Theme.content-scale); never
        // cache a startup height or multiply by the system DPI here.
        let size = LogicalSize::new(panel.get_panel_width(), panel.get_panel_height());
        match tray_controller.toggle_at_cursor(size) {
            Ok(outcome) => log_placement(outcome),
            Err(error) => eprintln!("PROBE fallback main: {error}"),
        }
    });

    let quit_controller = controller.clone();
    tray.on_quit(move || {
        let _ = quit_controller.hide();
        eprintln!("PROBE quit");
        let _ = slint::quit_event_loop();
    });

    let close_controller = controller.clone();
    panel.on_close_panel(move || match close_controller.hide() {
        Ok(true) => eprintln!("PROBE close button hidden"),
        Ok(false) => eprintln!("PROBE close button no-op"),
        Err(error) => eprintln!("PROBE close button error: {error}"),
    });

    let main_controller = controller.clone();
    panel.on_open_main(move || {
        let _ = main_controller.hide();
        eprintln!("PROBE open-main requested; panel hidden");
    });

    eprintln!("PROBE ready; waiting for a tray click");
    slint::Timer::single_shot(Duration::from_secs(300), || {
        eprintln!("PROBE timeout-quit");
        let _ = slint::quit_event_loop();
    });
    slint::run_event_loop()?;
    let _ = controller.hide();
    drop(tray);
    eprintln!("PROBE end");
    Ok(())
}
