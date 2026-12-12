//! Form layout, dropdowns, checkboxes, and collapsible sections.
//!
//! `layout` holds the label column and the text rows, `combo` the dropdowns,
//! and `sections` the sidebar's collapsible headers and the scrolling fades.

use eframe::egui::{self, Ui};

mod combo;
mod layout;
mod sections;

pub use combo::{combo, combo_row, fl_combo, stock_combo};
pub use layout::{FORM_LABEL_W, form, form_heading, form_label, form_text, form_with};
pub use sections::{checkbox, fold_section, form_disclosure, reset_section_gap, scroll_fade};

/// The label column width set by the enclosing [`form`], if any.
pub(super) fn form_label_w(ui: &Ui) -> Option<f32> {
    ui.data(|d| d.get_temp::<f32>(egui::Id::new("form_label_w")))
}
