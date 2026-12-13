use std::path::Path;

use crate::app::widgets::theme;
use crate::engine::sidecar::Flag;
use crate::session::{RollSummary, pick_cover, pick_leads, time_ago};

use super::cards::{RowAction, roll_card};
use super::*;

#[test]
fn cover_prefers_picks_and_skips_rejects_and_unusable() {
    let n = (Flag::None, true);
    let p = (Flag::Pick, true);
    let r = (Flag::Reject, true);
    let unusable = (Flag::None, false);
    assert_eq!(pick_cover(&[r, n, unusable, p, n, n], 4), vec![1, 3, 4, 5]);
    // Plenty of picks: only picks, spread over them, in roll order.
    assert_eq!(pick_cover(&[p, n, p, n, p, p, p, p, p, p], 2), vec![0, 6]);
    assert!(pick_cover(&[r, unusable], 4).is_empty());
    assert_eq!(pick_cover(&[], 4), Vec::<usize>::new());
}

/// Clicks reach the part of the row they land on, not the row beneath it.
#[test]
fn row_clicks_reach_the_right_control() {
    use egui_kittest::Harness;

    #[derive(Default)]
    struct State {
        themed: bool,
        rect: Option<egui::Rect>,
        action: Option<&'static str>,
    }
    let cover = RollSummary {
        loaded: true,
        count: 36,
        ..Default::default()
    };
    let mut h = Harness::builder()
        .with_size(vec2(800.0, 480.0))
        .build_ui_state(
            move |ui, st: &mut State| {
                // The app's fonts take effect on the next pass.
                if !st.themed {
                    theme::apply(ui.ctx());
                    st.themed = true;
                    return;
                }
                let min = ui.next_widget_position();
                let r = egui::Rect::from_min_size(min, grid_layout(360.0).1);
                let mut card = ui.new_child(egui::UiBuilder::new().max_rect(r));
                let (a, _) = roll_card(&mut card, r, Path::new("/rolls/one"), Some(&cover), &[]);
                st.rect = Some(r);
                if let Some(a) = a {
                    st.action = Some(match a {
                        RowAction::Open => "open",
                        RowAction::Details => "details",
                        RowAction::Remove => "remove",
                        RowAction::Locate => "locate",
                    });
                }
            },
            State::default(),
        );
    h.run_steps(3);
    let rect = h.state().rect.unwrap();
    let mut click = |pos: egui::Pos2| {
        h.state_mut().action = None;
        h.input_mut().events.push(egui::Event::PointerMoved(pos));
        h.run_steps(3);
        for pressed in [true, false] {
            h.input_mut().events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            h.run_steps(2);
        }
        h.state().action
    };
    // The text under the picture ends in the remove icon; the picture opens.
    let meta_y = rect.bottom() - CARD_PAD - META_H / 2.0;
    let remove = egui::pos2(rect.right() - CARD_PAD - 13.0, meta_y - NAME_H / 2.0);
    assert_eq!(click(remove), Some("remove"));
    assert_eq!(click(rect.center()), Some("open"));
    // No film stock, so the details end in the link while hovered.
    let details = egui::pos2(rect.left() + CARD_PAD + 110.0, meta_y);
    assert_eq!(click(details), Some("details"));
}

#[test]
fn grid_fills_the_width_with_columns_that_fit() {
    for (width, cols) in [
        (200.0, 1),
        (640.0, 2),
        (1152.0, 3),
        (1382.0, 4),
        (1600.0, 5),
    ] {
        let (n, card) = grid_layout(width);
        assert_eq!(n, cols, "{width}");
        let used = card.x * n as f32 + CARD_GAP * (n - 1) as f32;
        assert!((used - width).abs() < 1e-3, "{width}");
    }
}

#[test]
fn three_frames_make_squares() {
    let (_, card) = grid_layout(1000.0);
    let w = card.x - CARD_PAD * 2.0;
    let h = card.y - CARD_PAD * 2.0 - TEXT_GAP - NAME_H - META_H;
    let rect = egui::Rect::from_min_size(egui::pos2(5.0, 7.0), vec2(w, h));
    let tiles = mosaic(rect, 3);
    for t in &tiles {
        assert!((t.width() - t.height()).abs() < 1e-3, "{t:?}");
    }
    assert!((tiles[0].height() - h).abs() < 1e-3);
    assert!((tiles[1].right() - rect.right()).abs() < 1e-3);
    assert!((tiles[2].bottom() - rect.bottom()).abs() < 1e-3);
    assert_eq!(mosaic(rect, 1), vec![rect]);
    assert_eq!(mosaic(rect, 2).len(), 2);
    assert!(mosaic(rect, 0).is_empty());
}

#[test]
fn cover_crops_to_the_centred_shape() {
    let square = vec2(100.0, 100.0);
    let landscape = cover_uv([300, 200], square);
    assert!((landscape.width() - 2.0 / 3.0).abs() < 1e-6);
    assert_eq!(landscape.height(), 1.0);
    assert_eq!(landscape.center(), egui::pos2(0.5, 0.5));
    let portrait = cover_uv([200, 300], square);
    assert_eq!(portrait.width(), 1.0);
    assert!((portrait.height() - 2.0 / 3.0).abs() < 1e-6);
    assert_eq!(cover_uv([100, 100], square).size(), vec2(1.0, 1.0));
}

#[test]
fn first_pick_takes_the_large_spot() {
    let n = (Flag::None, true);
    let p = (Flag::Pick, true);
    let mut picked = vec![0, 2, 3];
    pick_leads(&mut picked, &[n, n, p, p]);
    assert_eq!(picked, vec![2, 0, 3]);
    let mut none = vec![0, 1];
    pick_leads(&mut none, &[n, n]);
    assert_eq!(none, vec![0, 1]);
}

#[test]
fn time_ago_words() {
    const D: u64 = 86_400;
    assert_eq!(time_ago(60), "Today");
    assert_eq!(time_ago(D), "Yesterday");
    assert_eq!(time_ago(3 * D), "3 days ago");
    assert_eq!(time_ago(14 * D), "2 weeks ago");
    assert_eq!(time_ago(90 * D), "3 months ago");
    assert_eq!(time_ago(800 * D), "2 years ago");
}
