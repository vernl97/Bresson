//! The adjustment sections: Basic, Colour and Finishing, and the roll controls.

use eframe::egui;

use crate::app::NlpApp;
use crate::app::widgets::{self, Slider, fl_combo, grad, segmented};
use crate::engine::settings::*;

use super::{ColorTab, Section, TINT_PER_FILTRATION, caption, section};

impl NlpApp {
    pub(crate) fn basic_section_ui(&mut self, ui: &mut egui::Ui, s: &mut Settings, r: &Settings) {
        let wb_mode = s.wb_mode;
        let basic_open = section(ui, Section::Basic, s, r, true);
        if s.wb_mode != wb_mode
            && let Some(i) = self.session.editor_index()
        {
            // Reset to an auto mode: recompute its Temp / Tint.
            self.session.refresh_wb(i, s);
        }
        if !basic_open {
            return;
        }
        widgets::combo_row(
            ui,
            "Profile",
            &mut s.tone_profile,
            ToneProfile::ALL,
            ToneProfile::label,
            0.0,
        );
        widgets::group_divider(ui);
        self.wb_row(ui, &mut s.wb_mode);
        let auto = matches!(
            s.wb_mode,
            WbMode::AutoNeutral | WbMode::AutoWarm | WbMode::AutoCool | WbMode::AutoMix
        );
        // An auto mode's values are its result, not an edit: nothing to mark
        // or reset. Moving either slider switches to Custom.
        let note = if auto {
            "\n\nSet by the WB mode; moving it switches to Custom."
        } else {
            ""
        };
        let mut t = s.wb_temp;
        if Slider::new("Temp", &mut t, -50.0..=50.0)
            .default(if auto { s.wb_temp } else { 0.0 })
            .decimals(1)
            .tip(&format!(
                "Yellow printing filtration in CC: blue ↔ yellow{note}"
            ))
            .gradient(grad::TEMP)
            .auto(auto)
            .show(ui)
        {
            s.wb_temp = t;
            s.wb_mode = WbMode::Custom;
        }
        // Tint on ±150, as in Lightroom; the setting stays filtration.
        let mut k = s.wb_tint * TINT_PER_FILTRATION;
        let tint_default = if auto { k } else { 0.0 };
        if Slider::new("Tint", &mut k, -150.0..=150.0)
            .default(tint_default)
            .tip(&format!("Green ↔ magenta{note}"))
            .gradient(grad::TINT)
            .auto(auto)
            .show(ui)
        {
            s.wb_tint = k / TINT_PER_FILTRATION;
            s.wb_mode = WbMode::Custom;
        }
        widgets::group_divider(ui);
        let tone = |ui: &mut egui::Ui, l: &str, v: &mut f32, tip: &str| {
            Slider::new(l, v, -50.0..=50.0).tip(tip).show(ui)
        };
        // Shown in stops: 1 EV = 10 plugin units, 0.1 EV steps.
        Slider::new("Exposure", &mut s.print_exposure, -5.0..=5.0)
            .decimals(1)
            .tip("Print exposure in stops, like the print time in a darkroom: + a shorter time, lighter (highlights fade to paper white); − a longer time, darker (shadows block up)")
            .show(ui);
        tone(
            ui,
            "Brightness",
            &mut s.brightness,
            "Midtone gamma: lower = denser, higher = airy",
        );
        tone(ui, "Contrast", &mut s.contrast, "Midtone contrast slope");
        widgets::group_divider(ui);
        tone(ui, "Highlights", &mut s.highlights, "Upper midtones");
        tone(ui, "Shadows", &mut s.shadows, "Lower midtones");
        Slider::new("Whites", &mut s.whites, -100.0..=100.0)
            .tip("Where the print reaches paper white: up clips highlights, down recovers them")
            .show(ui);
        Slider::new("Blacks", &mut s.blacks, -100.0..=100.0)
            .tip("Where the print reaches full black: up = matte and recovers crushed shadows, down = deeper")
            .show(ui);
    }

    pub(crate) fn colour_section_ui(&mut self, ui: &mut egui::Ui, s: &mut Settings, r: &Settings) {
        // Closed by default, like Finishing; the user opens it when wanted.
        if !section(ui, Section::Colour, s, r, false) {
            return;
        }
        segmented(
            ui,
            &mut self.editor.color_tab,
            &[
                (ColorTab::Mids, "Midtones"),
                (ColorTab::Highs, "Highlights"),
                (ColorTab::Shadows, "Shadows"),
            ],
        );
        ui.add_space(6.0);
        let (c, m, y, range) = match self.editor.color_tab {
            ColorTab::Mids => (&mut s.mid_cyan, &mut s.mid_tint, &mut s.mid_temp, None),
            ColorTab::Highs => (
                &mut s.high_cyan,
                &mut s.high_tint,
                &mut s.high_temp,
                Some(&mut s.high_range),
            ),
            ColorTab::Shadows => (
                &mut s.shadow_cyan,
                &mut s.shadow_tint,
                &mut s.shadow_temp,
                Some(&mut s.shadow_range),
            ),
        };
        Slider::new("Cyan", c, -75.0..=75.0)
            .tip("Red ↔ cyan in these tones")
            .gradient(grad::RED_CYAN)
            .show(ui);
        Slider::new("Magenta", m, -75.0..=75.0)
            .tip("Green ↔ magenta in these tones")
            .gradient(grad::GREEN_MAGENTA)
            .show(ui);
        Slider::new("Yellow", y, -75.0..=75.0)
            .tip("Blue ↔ yellow in these tones")
            .gradient(grad::BLUE_YELLOW)
            .show(ui);
        if let Some(r) = range {
            Slider::new("Range", r, 1.0..=10.0)
                .default(5.0)
                .tip("Span of tones affected")
                .show(ui);
        }
        widgets::group_divider(ui);
        widgets::combo_row(ui, "Look", &mut s.lut, Lut::ALL, Lut::label, 0.0);
        Slider::new("Amount", &mut s.lut_strength, 0.0..=200.0)
            .default(100.0)
            .unit("%")
            .tip("Strength of the look")
            .show(ui);
        Slider::u8("Saturation", &mut s.post_saturation, 1..=10)
            .default(5)
            .tip("Look saturation (5 = default)")
            .show(ui);
    }

    pub(crate) fn finishing_section_ui(
        &mut self,
        ui: &mut egui::Ui,
        s: &mut Settings,
        r: &Settings,
    ) {
        // Closed unless wanted: it keeps its state from frame to frame, and a
        // frame with Finishing edits opens it.
        let finished = Section::PrintCharacter.modified(s, r);
        let finishing = section(
            ui,
            Section::PrintCharacter,
            s,
            r,
            self.editor.finishing_open || finished,
        );
        if !finished {
            self.editor.finishing_open = finishing;
        }
        if !finishing {
            return;
        }
        let tone = |ui: &mut egui::Ui, l: &str, v: &mut f32, tip: &str| {
            Slider::new(l, v, -50.0..=50.0).tip(tip).show(ui)
        };
        tone(ui, "Glow", &mut s.glow, "Silky compressed highlights");
        tone(ui, "Fade", &mut s.fade, "Open, compressed deep shadows");
        widgets::group_divider(ui);
        caption(ui, "Noise");
        Slider::new("Chroma", &mut s.chroma_denoise, 0.0..=100.0)
            .default(25.0)
            .tip("Smooths coloured grain and colour noise; luminance grain and detail are kept")
            .show(ui);
    }

    /// Roll analysis: whether the frame is printed from the roll's balance,
    /// and how.
    pub(crate) fn roll_controls(&mut self, ui: &mut egui::Ui, i: usize, s: &mut Settings) {
        if self.session.frames[i].sc.roll.is_none() || !self.session.frames[i].sc.is_converted() {
            return;
        }
        ui.add_space(8.0);
        widgets::checkbox(ui, &mut s.use_roll, "Use roll analysis");
        if s.use_roll {
            fl_combo(
                ui,
                "Roll process",
                &mut s.roll_mode,
                RollMode::ALL,
                RollMode::label,
                "",
            );
        }
    }
}
