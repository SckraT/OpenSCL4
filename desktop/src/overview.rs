use crate::{QuickToggle, curve};
/// Why the shown quick toggles that cannot be changed right now cannot be changed, one per line.
///
/// The panel draws this note under its cells. A text element per disabled toggle would keep taking its space in
/// the compact panel even when it is hidden, so the page gets the disabled toggles' words as one note instead.
pub fn quick_toggle_note(toggles: &[QuickToggle]) -> String {
    toggles
        .iter()
        .filter(|toggle| !toggle.enabled && !toggle.reason.is_empty())
        .map(|toggle| format!("{}: {}", toggle.label, toggle.reason))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The equalizer's curve as path commands in a box of the given size, for Slint's Path.
pub fn curve(values: &[i16], min: i16, max: i16, width: f32, height: f32) -> String {
    if values.is_empty() || max <= min {
        return String::new();
    }
    let left = width * 0.04;
    let right = width * 0.96;
    let step = if values.len() > 1 {
        (right - left) / (values.len() - 1) as f32
    } else {
        0.0
    };
    let y = |v: i16| {
        let v = f32::from(v.clamp(min, max));
        height - 4.0 - (v - f32::from(min)) / f32::from(max - min) * (height - 8.0)
    };
    let points: Vec<(f32, f32)> = values
        .iter()
        .enumerate()
        .map(|(i, v)| (left + i as f32 * step, y(*v)))
        .collect();
    curve::smooth_path(&points)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_curve_runs_through_every_band_inside_the_box() {
        let path = curve(&[-120, 0, 134], -120, 134, 600.0, 100.0);
        assert!(path.starts_with("M 24.0 96.0"), "{path}");
        assert!(path.ends_with("576.0 4.0"), "{path}");
        assert_eq!(2, path.matches(" C ").count());
        assert_eq!("", curve(&[], -6, 6, 600.0, 100.0));
    }
}
