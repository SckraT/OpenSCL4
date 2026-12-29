//! Preserve the focused control while publishing changes to an open dialog.
use slint::{Model, ModelRc, VecModel};

/// Replacing a Slint repeater's model destroys its focus scopes, even for one changed checkbox.
/// These lists are backed by VecModel. Keep each slot alive until the list changes size.
pub(super) fn refresh<T: Clone + PartialEq + 'static>(
    current: ModelRc<T>,
    rows: Vec<T>,
) -> ModelRc<T> {
    if current.row_count() != rows.len() {
        return ModelRc::new(VecModel::from(rows));
    }
    for (index, row) in rows.into_iter().enumerate() {
        if current.row_data(index).as_ref() != Some(&row) {
            current.set_row_data(index, row);
        }
    }
    current
}
