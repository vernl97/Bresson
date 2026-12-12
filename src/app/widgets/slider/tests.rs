use super::*;
use eframe::egui;
use egui_kittest::{Harness, kittest::Queryable};

/// The dot beside an edited slider's label becomes a reset button on hover.
#[test]
fn edited_slider_resets_from_the_dot_beside_its_label() {
    let mut h = Harness::new_ui_state(
        |ui, v: &mut f32| {
            ui.add_space(0.0);
            ui.horizontal(|ui| {
                ui.add_space(40.0);
                ui.vertical(|ui| {
                    Slider::new("Exposure", v, -5.0..=5.0).decimals(1).show(ui);
                });
            });
        },
        2.0f32,
    );
    h.run();
    let label = h.get_by_label("Exposure").rect();
    let dot = egui::pos2(label.min.x - 9.0, (label.min.y + label.max.y) / 2.0);
    h.event(egui::Event::PointerMoved(dot));
    h.run();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: dot,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.run();
    }
    assert_eq!(*h.state(), 0.0);
}
