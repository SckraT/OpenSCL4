//! Portable placement of the tray panel in physical virtual-screen coordinates.

use std::{error::Error, fmt};

/// A point in physical virtual-screen pixels. Coordinates may be negative on a monitor left of or above the primary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrayPoint {
    pub x: i32,
    pub y: i32,
}

impl TrayPoint {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

/// A rectangle in physical virtual-screen pixels. `right` and `bottom` are exclusive.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrayRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl TrayRect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub const fn width(self) -> i32 {
        self.right - self.left
    }

    pub const fn height(self) -> i32 {
        self.bottom - self.top
    }
}

/// A physical size in device pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TraySize {
    pub width: u32,
    pub height: u32,
}

impl TraySize {
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }
}

/// The preferred logical size of the panel content.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrayPanelSize {
    pub width: f32,
    pub height: f32,
}

impl TrayPanelSize {
    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

/// Where the tray icon or click was: a physical cursor point or a physical icon rectangle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAnchor {
    Point(TrayPoint),
    Icon(TrayRect),
}

impl TrayAnchor {
    pub const fn point(x: i32, y: i32) -> Self {
        Self::Point(TrayPoint::new(x, y))
    }

    pub const fn icon(rect: TrayRect) -> Self {
        Self::Icon(rect)
    }
}

/// The monitor that owns the anchor, its work area and effective DPI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrayMonitor {
    pub work_area: TrayRect,
    pub dpi: u32,
}

impl TrayMonitor {
    pub const fn new(work_area: TrayRect, dpi: u32) -> Self {
        Self { work_area, dpi }
    }
}

/// A physical placement that fits the monitor's work area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrayPlacement {
    /// Physical top-left of the borderless window.
    pub position: TrayPoint,
    /// Physical size after clamping to the work area.
    pub size: TraySize,
    /// Whether clamping reduced the preferred physical size.
    pub size_clamped: bool,
    /// Effective DPI of the anchor monitor used for the physical conversion.
    pub dpi: u32,
}

impl TrayPlacement {
    /// The logical size the clamped window actually has.
    ///
    /// When the confirmed [`Self::size_clamped`] is true, W7 must set
    /// `TrayPanel.available-height` to this logical height (`0px` is natural height; a positive
    /// value clamps the panel height and W3's internal `ScrollArea` owns the overflow), or fall
    /// back to the main window. Use the final placement delivered by `TrayWindow::on_placement`
    /// after a deferred show. Otherwise the window would clip the content.
    pub fn logical_size(self) -> TrayPanelSize {
        let scale = f64::from(self.dpi) / 96.0;
        if scale <= 0.0 || !scale.is_finite() {
            return TrayPanelSize::new(0.0, 0.0);
        }
        TrayPanelSize::new(
            (f64::from(self.size.width) / scale) as f32,
            (f64::from(self.size.height) / scale) as f32,
        )
    }
}

/// Why the placement could not be computed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayPlacementError {
    InvalidPanelSize,
    InvalidMonitor,
}

impl fmt::Display for TrayPlacementError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InvalidPanelSize => {
                "the tray panel has a non-positive or non-finite logical size"
            }
            Self::InvalidMonitor => "the tray monitor has an invalid work area or DPI",
        })
    }
}

impl Error for TrayPlacementError {}

/// The logical gap between the panel and its anchor or the work-area edge.
pub const TRAY_PANEL_GAP_LOGICAL: f32 = 12.0;
/// The logical margin kept between the panel and every work-area edge.
pub const TRAY_SCREEN_MARGIN_LOGICAL: f32 = 12.0;

pub fn place_tray_panel(
    anchor: TrayAnchor,
    panel_size: TrayPanelSize,
    monitor: TrayMonitor,
) -> Result<TrayPlacement, TrayPlacementError> {
    if !panel_size.width.is_finite()
        || !panel_size.height.is_finite()
        || panel_size.width <= 0.0
        || panel_size.height <= 0.0
    {
        return Err(TrayPlacementError::InvalidPanelSize);
    }
    let work = monitor.work_area;
    let work_width = i64::from(work.right) - i64::from(work.left);
    let work_height = i64::from(work.bottom) - i64::from(work.top);
    if monitor.dpi == 0 || work_width <= 0 || work_height <= 0 {
        return Err(TrayPlacementError::InvalidMonitor);
    }

    let scale = f64::from(monitor.dpi) / 96.0;
    let gap = scaled_logical(TRAY_PANEL_GAP_LOGICAL, scale);
    let margin_x =
        scaled_logical(TRAY_SCREEN_MARGIN_LOGICAL, scale).min((work_width - 1).max(0) / 2);
    let margin_y =
        scaled_logical(TRAY_SCREEN_MARGIN_LOGICAL, scale).min((work_height - 1).max(0) / 2);
    let inner_left = i64::from(work.left) + margin_x;
    let inner_right = i64::from(work.right) - margin_x;
    let inner_top = i64::from(work.top) + margin_y;
    let inner_bottom = i64::from(work.bottom) - margin_y;
    let available_width = inner_right - inner_left;
    let available_height = inner_bottom - inner_top;

    let preferred_width = physical_extent(panel_size.width, scale);
    let preferred_height = physical_extent(panel_size.height, scale);
    let width = preferred_width.min(available_width as u32);
    let height = preferred_height.min(available_height as u32);
    let size_clamped = width != preferred_width || height != preferred_height;

    let (_, anchor_top, anchor_right, anchor_bottom) = match anchor {
        TrayAnchor::Point(point) => (
            i64::from(point.x),
            i64::from(point.y),
            i64::from(point.x),
            i64::from(point.y),
        ),
        TrayAnchor::Icon(rect) => (
            i64::from(rect.left),
            i64::from(rect.top),
            i64::from(rect.right),
            i64::from(rect.bottom),
        ),
    };
    let width = i64::from(width);
    let height = i64::from(height);

    // The panel's right edge follows the anchor's right edge: a tray icon opens a panel towards the free
    // side of the screen, and clamping keeps the same edge from leaving the work area.
    let x = (anchor_right - width).clamp(inner_left, inner_right - width);

    // Prefer above the anchor, flip below when the work-area top is in the way, then clamp to the
    // work area. The clamp also handles a cursor in a bottom taskbar: its point is outside the work
    // area, so the panel ends up at the nearest edge with the margin kept above the taskbar.
    let above = anchor_top - gap - height;
    let below = anchor_bottom + gap;
    let preferred_y = if above >= inner_top { above } else { below };
    let y = preferred_y.clamp(inner_top, inner_bottom - height);

    Ok(TrayPlacement {
        position: TrayPoint::new(x as i32, y as i32),
        size: TraySize::new(width as u32, height as u32),
        size_clamped,
        dpi: monitor.dpi,
    })
}

fn scaled_logical(logical: f32, scale: f64) -> i64 {
    (f64::from(logical) * scale).round() as i64
}

/// The physical size is rounded up so a fractional scale never cuts off a logical pixel.
fn physical_extent(logical: f32, scale: f64) -> u32 {
    let physical = f64::from(logical) * scale;
    if physical >= f64::from(u32::MAX) {
        u32::MAX
    } else {
        physical.ceil().max(1.0) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::{
        TrayAnchor, TrayMonitor, TrayPanelSize, TrayPlacementError, TrayPoint, TrayRect, TraySize,
        place_tray_panel,
    };

    fn assert_inside(placement: &super::TrayPlacement, work_area: TrayRect, margin: i32) {
        let right = placement.position.x + placement.size.width as i32;
        let bottom = placement.position.y + placement.size.height as i32;
        assert!(placement.position.x >= work_area.left + margin);
        assert!(placement.position.y >= work_area.top + margin);
        assert!(right <= work_area.right - margin);
        assert!(bottom <= work_area.bottom - margin);
    }

    #[test]
    fn dpi_is_applied_once_at_the_taskbar_edge() {
        let work_area = TrayRect::new(0, 0, 1920, 1040);
        let anchor = TrayAnchor::point(1800, 1060);
        let panel = TrayPanelSize::new(376.0, 420.0);
        let cases = [
            (96, TrayPoint::new(1424, 608), TraySize::new(376, 420)),
            (120, TrayPoint::new(1330, 500), TraySize::new(470, 525)),
            (144, TrayPoint::new(1236, 392), TraySize::new(564, 630)),
            (192, TrayPoint::new(1048, 176), TraySize::new(752, 840)),
        ];

        for (dpi, position, size) in cases {
            let placement = place_tray_panel(anchor, panel, TrayMonitor::new(work_area, dpi))
                .unwrap_or_else(|error| panic!("dpi {dpi}: {error}"));
            assert_eq!(position, placement.position, "dpi {dpi}");
            assert_eq!(size, placement.size, "dpi {dpi}");
            assert!(!placement.size_clamped, "dpi {dpi}");
            assert_inside(&placement, work_area, 3 * dpi as i32 / 24);
        }
    }

    #[test]
    fn a_monitor_left_of_and_above_the_primary_keeps_negative_physical_coordinates() {
        let work_area = TrayRect::new(-1920, -1080, 0, -40);
        let anchor = TrayAnchor::point(-100, -20);
        let panel = TrayPanelSize::new(376.0, 420.0);
        let cases = [
            (96, TrayPoint::new(-476, -472), TraySize::new(376, 420)),
            (120, TrayPoint::new(-570, -580), TraySize::new(470, 525)),
            (144, TrayPoint::new(-664, -688), TraySize::new(564, 630)),
            (192, TrayPoint::new(-852, -904), TraySize::new(752, 840)),
        ];

        for (dpi, position, size) in cases {
            let placement = place_tray_panel(anchor, panel, TrayMonitor::new(work_area, dpi))
                .unwrap_or_else(|error| panic!("dpi {dpi}: {error}"));
            assert_eq!(position, placement.position, "dpi {dpi}");
            assert_eq!(size, placement.size, "dpi {dpi}");
            assert!(placement.position.x < 0, "dpi {dpi}");
            assert!(placement.position.y < 0, "dpi {dpi}");
            assert_inside(&placement, work_area, 3 * dpi as i32 / 24);
        }
    }

    #[test]
    fn anchors_at_every_edge_flip_or_clamp_inside_the_work_area() {
        let work_area = TrayRect::new(0, 0, 1920, 1040);
        let monitor = TrayMonitor::new(work_area, 96);
        let panel = TrayPanelSize::new(376.0, 300.0);
        let cases = [
            (TrayAnchor::point(10, 500), TrayPoint::new(12, 188)),
            (TrayAnchor::point(1910, 500), TrayPoint::new(1532, 188)),
            (TrayAnchor::point(1000, -50), TrayPoint::new(624, 12)),
            (TrayAnchor::point(1000, 2000), TrayPoint::new(624, 728)),
            (TrayAnchor::point(-50, 500), TrayPoint::new(12, 188)),
            (
                TrayAnchor::icon(TrayRect::new(10, 10, 34, 34)),
                TrayPoint::new(12, 46),
            ),
            (
                TrayAnchor::icon(TrayRect::new(1880, 10, 1904, 34)),
                TrayPoint::new(1528, 46),
            ),
            (
                TrayAnchor::icon(TrayRect::new(10, 1000, 34, 1024)),
                TrayPoint::new(12, 688),
            ),
            (
                TrayAnchor::icon(TrayRect::new(1880, 1000, 1904, 1024)),
                TrayPoint::new(1528, 688),
            ),
        ];

        for (anchor, expected) in cases {
            let placement = place_tray_panel(anchor, panel, monitor).unwrap();
            assert_eq!(expected, placement.position, "anchor {anchor:?}");
            assert_eq!(TraySize::new(376, 300), placement.size);
            assert_inside(&placement, work_area, 12);
        }
    }

    #[test]
    fn a_panel_that_does_not_fit_is_clamped_to_the_work_area_and_reports_it() {
        let work_area = TrayRect::new(0, 0, 800, 600);
        let monitor = TrayMonitor::new(work_area, 96);
        let placement = place_tray_panel(
            TrayAnchor::point(790, 590),
            TrayPanelSize::new(1000.0, 700.0),
            monitor,
        )
        .unwrap();

        assert_eq!(TraySize::new(776, 576), placement.size);
        assert_eq!(TrayPoint::new(12, 12), placement.position);
        assert!(placement.size_clamped);
        assert_inside(&placement, work_area, 12);
    }

    #[test]
    fn two_hundred_percent_on_a_smaller_display_clamps_height_but_not_width() {
        let work_area = TrayRect::new(0, 0, 1366, 728);
        let placement = place_tray_panel(
            TrayAnchor::point(1300, 750),
            TrayPanelSize::new(376.0, 420.0),
            TrayMonitor::new(work_area, 192),
        )
        .unwrap();

        assert_eq!(TraySize::new(752, 680), placement.size);
        assert_eq!(TrayPoint::new(548, 24), placement.position);
        assert!(placement.size_clamped);
        assert_inside(&placement, work_area, 24);
    }

    #[test]
    fn resizing_after_open_keeps_the_anchor_edge_and_never_leaves_the_work_area() {
        let work_area = TrayRect::new(0, 0, 1920, 1040);
        let monitor = TrayMonitor::new(work_area, 96);
        let anchor = TrayAnchor::icon(TrayRect::new(1000, 400, 1040, 440));

        let short = place_tray_panel(anchor, TrayPanelSize::new(300.0, 200.0), monitor).unwrap();
        let tall = place_tray_panel(anchor, TrayPanelSize::new(300.0, 300.0), monitor).unwrap();
        assert_eq!(TrayPoint::new(740, 188), short.position);
        assert_eq!(TrayPoint::new(740, 88), tall.position);
        assert_eq!(short.position.y + short.size.height as i32, 388);
        assert_eq!(tall.position.y + tall.size.height as i32, 388);

        let taskbar_anchor = TrayAnchor::point(1800, 1060);
        let normal =
            place_tray_panel(taskbar_anchor, TrayPanelSize::new(376.0, 300.0), monitor).unwrap();
        let grown =
            place_tray_panel(taskbar_anchor, TrayPanelSize::new(376.0, 720.0), monitor).unwrap();
        assert_eq!(TrayPoint::new(1424, 728), normal.position);
        assert_eq!(TrayPoint::new(1424, 308), grown.position);
        assert!(!normal.size_clamped);
        assert!(!grown.size_clamped);
        assert_eq!(normal.position.y + normal.size.height as i32, 1028);
        assert_eq!(grown.position.y + grown.size.height as i32, 1028);

        let clamped = place_tray_panel(
            TrayAnchor::point(790, 590),
            TrayPanelSize::new(376.0, 700.0),
            TrayMonitor::new(TrayRect::new(0, 0, 800, 600), 96),
        )
        .unwrap();
        assert_eq!(TraySize::new(376, 576), clamped.size);
        assert_eq!(TrayPoint::new(412, 12), clamped.position);
        assert!(clamped.size_clamped);
    }

    #[test]
    fn fractional_logical_sizes_round_up_so_content_is_not_clipped() {
        let placement = place_tray_panel(
            TrayAnchor::point(1000, 500),
            TrayPanelSize::new(376.1, 420.1),
            TrayMonitor::new(TrayRect::new(0, 0, 1920, 1040), 120),
        )
        .unwrap();
        assert_eq!(TraySize::new(471, 526), placement.size);
    }

    #[test]
    fn invalid_panel_sizes_and_monitors_are_errors_not_panics() {
        let monitor = TrayMonitor::new(TrayRect::new(0, 0, 1920, 1040), 96);
        let anchor = TrayAnchor::point(0, 0);
        for size in [
            TrayPanelSize::new(0.0, 100.0),
            TrayPanelSize::new(100.0, 0.0),
            TrayPanelSize::new(-1.0, 100.0),
            TrayPanelSize::new(f32::NAN, 100.0),
            TrayPanelSize::new(100.0, f32::INFINITY),
        ] {
            assert_eq!(
                Err(TrayPlacementError::InvalidPanelSize),
                place_tray_panel(anchor, size, monitor)
            );
        }
        for monitor in [
            TrayMonitor::new(TrayRect::new(0, 0, 0, 100), 96),
            TrayMonitor::new(TrayRect::new(10, 0, 0, 100), 96),
            TrayMonitor::new(TrayRect::new(0, 0, 100, 0), 96),
            TrayMonitor::new(TrayRect::new(0, 0, 100, 100), 0),
        ] {
            assert_eq!(
                Err(TrayPlacementError::InvalidMonitor),
                place_tray_panel(anchor, TrayPanelSize::new(100.0, 100.0), monitor)
            );
        }
    }
}
