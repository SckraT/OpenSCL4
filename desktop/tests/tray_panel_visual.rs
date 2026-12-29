//! The tray panel's rendered colours (#441): the panel is drawn by Slint's software renderer without a display and
//! the pixels are counted against the theme's declared tokens. The accessibility suite (`tray_panel.rs`) carries
//! the labels, states and keyboard behaviour; this probe carries the appearance the headless element tree cannot
//! read: both themes and an accent family really reach the panel's backgrounds.

#[cfg(test)]
mod tests {

    use std::cell::RefCell;
    use std::rc::Rc;

    use openscq30_desktop::tray_panel_ui::{
        PaletteChoice, Theme, TrayPanel, TrayPanelBattery, TrayPanelConnection, TrayPanelMode,
        TrayPanelPreset,
    };
    use slint::platform::{
        Platform, PlatformError, WindowAdapter,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    };
    use slint::{ComponentHandle, LogicalSize, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};

    thread_local! {
        static WINDOW: RefCell<Option<Rc<MinimalSoftwareWindow>>> = const { RefCell::new(None) };
        static PLATFORM: RefCell<bool> = const { RefCell::new(false) };
    }

    struct Headless;

    impl Platform for Headless {
        fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
            let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
            WINDOW.with(|slot| *slot.borrow_mut() = Some(window.clone()));
            Ok(window)
        }
    }

    fn install_platform() {
        PLATFORM.with(|installed| {
            if !*installed.borrow() {
                slint::platform::set_platform(Box::new(Headless))
                    .expect("the test thread's Slint context is free");
                *installed.borrow_mut() = true;
            }
        });
    }

    fn mode(key: &str, label: &str, enabled: bool) -> TrayPanelMode {
        TrayPanelMode {
            key: key.into(),
            label: label.into(),
            enabled,
        }
    }

    fn battery(slot: i32, percent: i32, known: bool) -> TrayPanelBattery {
        TrayPanelBattery {
            slot,
            percent,
            known,
        }
    }

    fn preset(key: &str, name: &str) -> TrayPanelPreset {
        TrayPanelPreset {
            key: key.into(),
            name: name.into(),
            state: 0,
            enabled: true,
        }
    }

    fn panel(dark: bool, scale: f32, palette: PaletteChoice) -> TrayPanel {
        install_platform();
        let panel = TrayPanel::new().expect("the tray panel opens in the software window");
        let window = WINDOW
            .with(|slot| slot.borrow_mut().take())
            .expect("the platform created the panel's window adapter");
        slint::select_bundled_translation("en").expect("the panel bundled its translations");
        slint::update_all_translations();
        {
            let theme = panel.global::<Theme>();
            theme.set_dark(dark);
            theme.set_content_scale(scale);
            theme.set_palette(palette);
        }
        panel.set_device_name("Space One Pro".into());
        panel.set_device_art(
            slint::Image::load_from_svg_data(include_bytes!(
                "../ui/art/sound_art_headphones_black.svg"
            ))
            .expect("the catalog art loads"),
        );
        panel.set_connection(TrayPanelConnection::Ready);
        panel.set_batteries(ModelRc::new(VecModel::from(vec![battery(3, 60, true)])));
        panel.set_modes(ModelRc::new(VecModel::from(vec![
            mode("NoiseCanceling", "Noise canceling", true),
            mode("Normal", "Normal", true),
            mode("Transparency", "Transparency", true),
        ])));
        panel.set_mode_index(0);
        panel.set_presets(ModelRc::new(VecModel::from(vec![
            preset("work", "Work"),
            preset("trip", "On the go"),
            preset("music", "Music"),
        ])));
        window.set_size(LogicalSize::new(376.0 * scale, 1600.0));
        panel.show().expect("the panel shows");
        panel
    }

    struct Rendered {
        width: usize,
        pixels: Vec<Rgba8Pixel>,
    }

    impl Rendered {
        fn count(&self, colour: (u8, u8, u8)) -> usize {
            self.pixels
                .iter()
                .filter(|pixel| same(**pixel, colour))
                .count()
        }

        fn pixel(&self, x: usize, y: usize) -> Rgba8Pixel {
            self.pixels[y * self.width + x]
        }
    }

    fn same(pixel: Rgba8Pixel, colour: (u8, u8, u8)) -> bool {
        (i16::from(pixel.r) - i16::from(colour.0)).abs() <= 2
            && (i16::from(pixel.g) - i16::from(colour.1)).abs() <= 2
            && (i16::from(pixel.b) - i16::from(colour.2)).abs() <= 2
    }

    fn snapshot(panel: &TrayPanel) -> Rendered {
        let buffer: SharedPixelBuffer<Rgba8Pixel> = panel
            .window()
            .take_snapshot()
            .expect("the software renderer snapshots the panel");
        Rendered {
            width: buffer.width() as usize,
            pixels: buffer.as_slice().to_vec(),
        }
    }

    // The light palette of desktop/ui/theme.slint, purple accent unless a test selects another family.
    const LIGHT_SURFACE: (u8, u8, u8) = (255, 255, 255);
    const LIGHT_PRIMARY_CONTAINER: (u8, u8, u8) = (233, 223, 252);
    const LIGHT_PRIMARY: (u8, u8, u8) = (103, 64, 180);
    const DARK_SURFACE: (u8, u8, u8) = (35, 31, 41);
    const DARK_PRIMARY_CONTAINER: (u8, u8, u8) = (64, 48, 82);
    const DARK_PRIMARY: (u8, u8, u8) = (212, 186, 255);
    const LIGHT_SAGE_CONTAINER: (u8, u8, u8) = (231, 238, 221);
    const LIGHT_SAGE_PRIMARY: (u8, u8, u8) = (82, 99, 71);
    const LIGHT_LINE: (u8, u8, u8) = (220, 214, 224);
    const DARK_LINE: (u8, u8, u8) = (73, 65, 79);
    // Theme.surface.transparentize(32%) drawn over the purple primary container (light) and its dark counterpart.
    const LIGHT_BATTERY_TILE: (u8, u8, u8) = (248, 245, 255);
    const DARK_BATTERY_TILE: (u8, u8, u8) = (44, 36, 54);

    #[test]
    fn both_themes_and_the_chosen_accent_reach_the_drawn_panel() {
        let panel = panel(false, 1.0, PaletteChoice::Purple);
        let light = snapshot(&panel);
        assert_eq!(376, light.width);
        assert!(
            light.count(LIGHT_SURFACE) > 5_000,
            "the light panel draws on the light surface token: {}",
            light.count(LIGHT_SURFACE)
        );
        assert!(
            light.count(LIGHT_PRIMARY_CONTAINER) > 1_000,
            "the light device card uses the light primary container: {}",
            light.count(LIGHT_PRIMARY_CONTAINER)
        );
        assert!(
            light.count(LIGHT_PRIMARY) > 100,
            "the selected mode tile uses the light primary token: {}",
            light.count(LIGHT_PRIMARY)
        );

        panel.global::<Theme>().set_dark(true);
        panel
            .show()
            .expect("the panel relayouts after the theme switch");
        let dark = snapshot(&panel);
        assert!(
            dark.count(DARK_SURFACE) > 5_000,
            "the dark panel draws on the dark surface token: {}",
            dark.count(DARK_SURFACE)
        );
        assert!(
            dark.count(DARK_PRIMARY_CONTAINER) > 1_000,
            "the dark device card uses the dark primary container: {}",
            dark.count(DARK_PRIMARY_CONTAINER)
        );
        assert!(
            dark.count(DARK_PRIMARY) > 100,
            "the selected mode tile uses the dark primary token: {}",
            dark.count(DARK_PRIMARY)
        );

        panel.global::<Theme>().set_dark(false);
        panel.global::<Theme>().set_palette(PaletteChoice::Sage);
        panel
            .show()
            .expect("the panel relayouts after the accent switch");
        let sage = snapshot(&panel);
        assert!(
            sage.count(LIGHT_SAGE_CONTAINER) > 1_000,
            "the sage accent reaches the device card: {}",
            sage.count(LIGHT_SAGE_CONTAINER)
        );
        assert!(
            sage.count(LIGHT_SAGE_PRIMARY) > 100,
            "the sage accent reaches the selected tile: {}",
            sage.count(LIGHT_SAGE_PRIMARY)
        );
        assert!(
            sage.count(LIGHT_PRIMARY) < light.count(LIGHT_PRIMARY) / 10,
            "the purple accent is gone after choosing sage: {} vs {}",
            sage.count(LIGHT_PRIMARY),
            light.count(LIGHT_PRIMARY)
        );
    }

    #[test]
    fn the_content_scale_grows_the_drawn_panel() {
        let small = panel(true, 1.0, PaletteChoice::Purple);
        let small = snapshot(&small);
        let middle = panel(true, 1.1, PaletteChoice::Purple);
        let middle = snapshot(&middle);
        let large = panel(true, 1.25, PaletteChoice::Purple);
        let large = snapshot(&large);
        assert!(
            (middle.width as f32 - 413.6).abs() <= 1.5,
            "the 110 % content scale draws a 413.6 logical px wide panel: {}",
            middle.width
        );
        assert!(
            middle.count(DARK_PRIMARY) > small.count(DARK_PRIMARY) * 105 / 100,
            "the selected tile grows with the 110 % content scale: {} vs {}",
            middle.count(DARK_PRIMARY),
            small.count(DARK_PRIMARY)
        );
        assert!(
            middle.count(DARK_PRIMARY_CONTAINER) > small.count(DARK_PRIMARY_CONTAINER) * 105 / 100,
            "the device card grows with the 110 % content scale: {} vs {}",
            middle.count(DARK_PRIMARY_CONTAINER),
            small.count(DARK_PRIMARY_CONTAINER)
        );
        assert_eq!(470, large.width);
        assert!(
            large.count(DARK_PRIMARY) > middle.count(DARK_PRIMARY) * 11 / 10,
            "the selected tile grows from 110 % to 125 %: {} vs {}",
            large.count(DARK_PRIMARY),
            middle.count(DARK_PRIMARY)
        );
        assert!(
            large.count(DARK_PRIMARY) > small.count(DARK_PRIMARY) * 13 / 10,
            "the selected tile grows with the 125 % content scale: {} vs {}",
            large.count(DARK_PRIMARY),
            small.count(DARK_PRIMARY)
        );
        assert!(
            large.count(DARK_PRIMARY_CONTAINER) > small.count(DARK_PRIMARY_CONTAINER) * 11 / 10,
            "the device card grows with the 125 % content scale: {} vs {}",
            large.count(DARK_PRIMARY_CONTAINER),
            small.count(DARK_PRIMARY_CONTAINER)
        );
    }

    #[test]
    fn pending_on_confirmed_tiles_uses_the_tile_ink_not_the_muted_ink() {
        for dark in [false, true] {
            let on_primary = if dark { (49, 19, 86) } else { (255, 255, 255) };
            let muted = if dark {
                (202, 193, 209)
            } else {
                (107, 100, 112)
            };
            let panel = panel(dark, 1.0, PaletteChoice::Purple);
            panel.set_modes(ModelRc::new(VecModel::from(vec![mode(
                "NoiseCanceling",
                "Noise canceling",
                true,
            )])));
            panel.set_mode_index(0);
            panel.set_presets(ModelRc::new(VecModel::from(vec![TrayPanelPreset {
                key: "work".into(),
                name: "Work".into(),
                state: 2,
                enabled: true,
            }])));
            panel
                .show()
                .expect("the single selected mode and applied preset draw");
            let plain = snapshot(&panel);
            panel.set_pending_mode("NoiseCanceling".into());
            panel.set_pending_preset("work".into());
            panel.show().expect("the pending marks draw");
            let pending = snapshot(&panel);
            assert!(
                pending.count(on_primary) > plain.count(on_primary) + 200,
                "dark={dark}: the pending ring and mark on the confirmed primary tiles add on-primary pixels: {} -> {}",
                plain.count(on_primary),
                pending.count(on_primary)
            );
            assert!(
                pending.count(muted) <= plain.count(muted) + 5,
                "dark={dark}: the pending marks do not use the muted ink: muted pixels {} -> {}",
                plain.count(muted),
                pending.count(muted)
            );
        }
    }

    #[test]
    fn scrolled_content_and_the_bar_stay_inside_the_rounded_panel() {
        let panel = panel(false, 1.25, PaletteChoice::Purple);
        panel.set_available_height(350.0);
        panel.show().expect("the capped panel shows");
        panel
            .window()
            .dispatch_event(slint::platform::WindowEvent::PointerScrolled {
                position: slint::LogicalPosition::new(100.0, 100.0),
                delta_x: 0.0,
                delta_y: -2000.0,
            });
        panel.show().expect("the wheel-scrolled panel relayouts");
        let shot = snapshot(&panel);
        let height = 350usize;
        // The wheel reached the bottom, so the primary-coloured device card is what the top edge now shows.
        assert!(
            same(shot.pixel(100, 20), LIGHT_PRIMARY_CONTAINER),
            "the wheel scrolled the device card to the top edge: {:?}",
            shot.pixel(100, 20)
        );
        // The four 5x5 corner blocks at radius 15 px (12 logical px at 125 % content scale) are outside the rounded
        // surface. Without the rounded clip the card or the bar would paint into them.
        for y in 0..5 {
            for x in 0..5 {
                for (px, py) in [
                    (x, y),
                    (shot.width - 1 - x, y),
                    (x, height - 1 - y),
                    (shot.width - 1 - x, height - 1 - y),
                ] {
                    let pixel = shot.pixel(px, py);
                    for forbidden in [LIGHT_PRIMARY_CONTAINER, LIGHT_PRIMARY, LIGHT_LINE] {
                        assert!(
                            !same(pixel, forbidden),
                            "corner ({px}, {py}) is outside the rounded panel but carries {forbidden:?}: {pixel:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_panel_outline_and_control_radius_are_drawn_in_both_themes() {
        for (dark, surface, line) in [
            (false, LIGHT_SURFACE, LIGHT_LINE),
            (true, DARK_SURFACE, DARK_LINE),
        ] {
            let panel = panel(dark, 1.0, PaletteChoice::Purple);
            let shot = snapshot(&panel);
            let mid_x = shot.width / 2;
            // The software window is taller than the panel's natural height; the device card's first rows are a
            // straight part of the left outline in both themes.
            let edge_y = 200.min(shot.pixels.len() / shot.width - 1);
            let top_row: Vec<_> = (0..4).map(|y| shot.pixel(mid_x, y)).collect();
            let left_row: Vec<_> = (0..4).map(|x| shot.pixel(x, edge_y)).collect();
            assert!(
                same(shot.pixel(mid_x, 0), line),
                "dark={dark}: the top-centre outline is Theme.line, got {top_row:?}"
            );
            assert!(
                same(shot.pixel(0, edge_y), line),
                "dark={dark}: the left-centre outline is Theme.line, got {left_row:?}"
            );
            assert!(
                same(shot.pixel(mid_x, 2), surface),
                "dark={dark}: the outline is one pixel inside the surface, got {:?}",
                shot.pixel(mid_x, 2)
            );
            assert!(
                !same(shot.pixel(1, 1), surface) && !same(shot.pixel(1, 1), line),
                "dark={dark}: the corner is rounded outside the silhouette, got {:?}",
                shot.pixel(1, 1)
            );
            // At radius 12 logical px, (6, 6) is inside the corner. A stale 24 px panel radius would have cut it
            // away; the new control radius keeps the surface there.
            assert!(
                same(shot.pixel(6, 6), surface),
                "dark={dark}: the panel corner uses Theme.radius-control (12 px), got {:?} at (6,6)",
                shot.pixel(6, 6)
            );
            assert!(
                same(shot.pixel(1, 20), surface),
                "dark={dark}: the left edge below the 12 px corner is surface, got {:?}",
                shot.pixel(1, 20)
            );
        }
    }

    #[test]
    fn battery_tiles_use_the_translucent_surface_over_the_device_card_in_both_themes() {
        for (dark, tile) in [(false, LIGHT_BATTERY_TILE), (true, DARK_BATTERY_TILE)] {
            let panel = panel(dark, 1.0, PaletteChoice::Purple);
            let shot = snapshot(&panel);
            assert!(
                shot.count(tile) > 1000,
                "dark={dark}: the battery tile draws Theme.surface.transparentize(32%) over the card, got {} pixels of {tile:?}",
                shot.count(tile)
            );
        }
    }
}
