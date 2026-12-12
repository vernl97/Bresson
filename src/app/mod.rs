//! NLP Studio GUI: a Folder View for browsing / batch-editing a set of scans
//! and an Editor View for fine-tuning a single frame.

mod auto;
mod convert_dialog;
mod editor;
mod export_dialog;
mod folder;
mod frame;
mod gpu;
mod grid;
mod history;
mod jobs;
mod picker;
mod quicklook;
mod roll;
mod shortcuts;
#[cfg(test)]
mod tests;
mod widgets;

mod convert;
mod export;
mod proxy;
mod results;
mod session;

use std::collections::{BTreeSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui;

use crate::engine::settings::{ExportSettings, Settings};
use crate::engine::sidecar::{self, Defaults};
use jobs::{JobResult, Jobs};

pub use frame::{Frame, Progress, ProxyState, Screen, THUMB_SIZE, Toast, View};

pub struct NlpApp {
    pub view: View,
    pub folder: Option<PathBuf>,
    pub frames: Vec<Frame>,
    pub selected: BTreeSet<usize>,
    pub anchor: Option<usize>,
    pub active: Option<usize>,
    pub jobs: Jobs,
    pub defaults: Defaults,
    pub clipboard: Option<Settings>,
    pub editor: editor::Editor,
    pub toasts: Vec<Toast>,
    /// The keyboard shortcut sheet is showing.
    pub shortcuts_open: bool,
    /// Exports sent and finished, for the progress bar.
    pub export_progress: Progress,
    /// Exports waiting for a free slot on the pool: `(frame, target, settings)`.
    pub export_queue: VecDeque<(PathBuf, PathBuf, ExportSettings)>,
    /// Exports on the pool now, capped so their peak memory fits.
    pub exports_running: usize,
    pub thumb_size: f32,
    /// Grid filter, quick look and the other grid view state.
    pub grid: folder::GridState,
    pub time: f64,
    /// Opened as a lone image: "back" returns to the welcome screen.
    pub single_mode: bool,
    pub export_targets: Option<Vec<usize>>,
    /// Open "Convert" dialog: the conversion options before analysis runs.
    pub convert_dialog: Option<convert_dialog::ConvertDialog>,
    /// A roll conversion paused because its frames' exposures differ by
    /// more than 1 EV: the frames and the spread.
    pub exposure_prompt: Option<(Vec<jobs::ConvertItem>, f64)>,
    /// Name being typed for a new export preset.
    pub preset_draft: Option<String>,
    /// Roll info, its dialog and the Projects screen.
    pub roll: roll::RollState,
    /// The editor preview is drawn on the GPU (wgpu available).
    pub gpu: bool,
    /// Conversions and exports the app runs by itself.
    pub auto: auto::AutoState,
    /// Undo / redo of settings edits, editor and grid alike.
    pub history: history::History,
}

impl NlpApp {
    pub fn new(cc: &eframe::CreationContext<'_>, open: Option<PathBuf>) -> Self {
        widgets::theme::apply(&cc.egui_ctx);
        let mut defaults = sidecar::load_defaults();
        // Temp rolls that are gone (older test runs) don't belong in Projects.
        let tmp = std::env::temp_dir();
        defaults
            .projects
            .retain(|p| p.is_dir() || !p.starts_with(&tmp));
        if defaults.projects.is_empty()
            && let Some(last) = defaults.last_folder.clone().filter(|p| p.is_dir())
        {
            sidecar::remember_project(&mut defaults, &last);
        }
        let mut app = Self {
            view: View::Folder,
            folder: None,
            frames: Vec::new(),
            selected: BTreeSet::new(),
            anchor: None,
            active: None,
            jobs: Jobs::new(cc.egui_ctx.clone()),
            defaults,
            clipboard: None,
            editor: editor::Editor::default(),
            toasts: Vec::new(),
            shortcuts_open: false,
            export_progress: Progress::default(),
            export_queue: VecDeque::new(),
            exports_running: 0,
            thumb_size: 180.0,
            grid: Default::default(),
            time: 0.0,
            single_mode: false,
            export_targets: None,
            convert_dialog: None,
            auto: Default::default(),
            history: Default::default(),
            exposure_prompt: None,
            preset_draft: None,
            roll: Default::default(),
            gpu: gpu::install(cc),
        };
        if open.is_none() {
            app.show_projects();
        }
        if let Some(p) = open {
            if p.is_dir() {
                app.open_folder(&p);
            } else if p.is_file() {
                app.open_files(vec![p]);
            }
        }
        app
    }

    pub fn screen(&self) -> Screen {
        if self.view == View::Editor {
            return Screen::Editor;
        }
        // An open roll shows its (maybe still empty) grid, so its Scan button is reachable.
        let open_roll = self.folder.is_some() && !self.single_mode && !self.roll.projects_open;
        if !self.frames.is_empty() || open_roll {
            Screen::Roll
        } else if self.roll.projects_open && !self.defaults.projects.is_empty() {
            Screen::Projects
        } else {
            Screen::Welcome
        }
    }

    /// A modal dialog is up: the keyboard shortcuts of the screen under it
    /// wait. Every modal belongs here.
    pub fn modal_open(&self) -> bool {
        self.shortcuts_open
            || self.export_targets.is_some()
            || self.convert_dialog.is_some()
            || self.exposure_prompt.is_some()
            || self.roll.dialog.is_some()
            || self.editor.film_open
    }

    pub fn toast(&mut self, text: impl Into<String>, error: bool) {
        let until = self.time + if error { 8.0 } else { 4.0 };
        self.toasts.push(Toast {
            text: text.into(),
            until,
            error,
            reveal: None,
        });
    }

    /// Report a file that couldn't be read. Failures arriving together
    /// share one toast instead of one each.
    fn read_failed(&mut self, name: String) {
        let until = self.time + 8.0;
        self.auto.read_failures.push(name);
        let names = &self.auto.read_failures;
        let text = match names.len() {
            1 => format!("Couldn't read {}", names[0]),
            n => format!("Couldn't read {n} files: {}", names.join(", ")),
        };
        let live = self
            .toasts
            .iter_mut()
            .find(|t| t.error && t.text.starts_with("Couldn't read"));
        match live {
            Some(t) => (t.text, t.until) = (text, until),
            None => self.toasts.push(Toast {
                text,
                until,
                error: true,
                reveal: None,
            }),
        }
    }

    // ---- library --------------------------------------------------------------

    // ---- conversion -----------------------------------------------------------

    // ---- export -------------------------------------------------------------------

    // ---- job results ------------------------------------------------------------

    pub fn open_editor(&mut self, i: usize) {
        self.active = Some(i);
        if !self.selected.contains(&i) {
            self.selected.clear();
            self.selected.insert(i);
        }
        let path = self.frames[i].path.clone();
        if self.editor.path.as_ref() != Some(&path) {
            self.editor.load(&path, self.frames[i].sc.settings.clone());
            self.load_editor_image(i);
        } else if self.editor.load_error().is_some() {
            // It failed last time (a network folder that was away, say): try again.
            self.load_editor_image(i);
        }
        self.request_proxy(i);
        self.view = View::Editor;
    }

    /// Decode frame `i`'s editor preview in the background.
    pub fn load_editor_image(&mut self, i: usize) {
        self.editor.image = ProxyState::Loading;
        let p = self.frames[i].path.clone();
        self.jobs.spawn(move || {
            let result = jobs::load_editor(&p)
                .map(Arc::new)
                .map_err(|e| format!("{e:#}"));
            JobResult::Editor { path: p, result }
        });
    }

    fn toasts_ui(&mut self, ctx: &egui::Context) {
        use widgets::theme;
        let now = self.time;
        self.toasts.retain(|t| t.until > now);
        if self.toasts.is_empty() {
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
        egui::Area::new(egui::Id::new("toasts"))
            .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -96.0])
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                    let n = self.toasts.len();
                    let mut reveal = None;
                    for t in self.toasts.iter().skip(n.saturating_sub(3)) {
                        egui::Frame::new()
                            .fill(theme::SURFACE)
                            .stroke(egui::Stroke::new(1.0, theme::LINE))
                            .corner_radius(16.0)
                            .inner_margin(egui::Margin::symmetric(14, 7))
                            .shadow(ui.visuals().popup_shadow)
                            .show(ui, |ui| {
                                // A max width makes the Area reserve it all and
                                // pushes short toasts off centre; only long ones
                                // need it, to wrap.
                                if t.text.len() > 60 {
                                    ui.set_max_width(520.0);
                                }
                                ui.horizontal(|ui| {
                                    if t.error {
                                        let (r, _) = ui.allocate_exact_size(
                                            egui::vec2(8.0, 8.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().circle_filled(r.center(), 3.5, theme::ERR);
                                    }
                                    let label = egui::Label::new(
                                        egui::RichText::new(&t.text).color(theme::TEXT),
                                    );
                                    ui.add(if t.text.len() > 60 {
                                        label.wrap()
                                    } else {
                                        label.extend()
                                    });
                                    if let Some(p) = &t.reveal {
                                        let label = if cfg!(target_os = "macos") {
                                            "Show in Finder"
                                        } else {
                                            "Show"
                                        };
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    egui::RichText::new(label).color(theme::ACCENT),
                                                )
                                                .frame(false),
                                            )
                                            .clicked()
                                        {
                                            reveal = Some(p.clone());
                                        }
                                    }
                                });
                            });
                    }
                    if let Some(p) = reveal {
                        picker::reveal(&p);
                    }
                });
            });
    }
}

pub fn to_color_image(px: &[[f32; 3]], w: usize, h: usize) -> egui::ColorImage {
    let mut rgb = Vec::with_capacity(px.len() * 3);
    for p in px {
        for v in p {
            rgb.push((v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
        }
    }
    egui::ColorImage::from_rgb([w, h], &rgb)
}

impl eframe::App for NlpApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.time = ctx.input(|i| i.time);
        // Drag & drop of a folder or image files anywhere in the window.
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if let Some(first) = dropped.first() {
            if first.is_dir() {
                let d = first.clone();
                self.open_folder(&d);
            } else {
                self.open_files(dropped);
            }
        }
        self.poll_jobs();
        self.pump_proxies();
        self.pump_exports();
        self.auto_tick();
        self.render_thumbs();
        self.render_negative_thumbs(ctx);
        self.autosave();
        if self.jobs.busy() > 0 || self.auto.queued_since.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        match self.screen() {
            Screen::Welcome => {
                self.open_shortcut(&ctx);
                self.welcome_ui(ui);
            }
            Screen::Projects => {
                self.open_shortcut(&ctx);
                self.projects_ui(ui);
            }
            Screen::Roll => self.folder_ui(ui),
            Screen::Editor => self.editor_ui(ui),
        }
        self.toasts_ui(&ctx);
        self.export_dialog(&ctx);
        self.convert_dialog_ui(&ctx);
        self.roll_dialog_ui(&ctx);
        self.exposure_prompt_ui(&ctx);
        self.shortcuts_ui(&ctx);
        if ctx.input(|i| i.viewport().close_requested()) {
            self.save_all();
            sidecar::flush();
        }
    }
}

/// The Dock tile of a bare binary (`cargo run`, `target/release/nlp_studio`)
/// would be the generic executable icon; a packaged `.app` uses its bundle
/// icon. Setting the application image makes both show the app icon.
#[cfg(target_os = "macos")]
fn set_dock_icon() {
    use objc2::{AnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;

    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let data = NSData::with_bytes(include_bytes!("../../assets/app-icon.png"));
    let Some(icon) = NSImage::initWithData(NSImage::alloc(), &data) else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    // AppKit may only be touched from the main thread, which `mtm` proves.
    unsafe { app.setApplicationIconImage(Some(&icon)) };
}

#[cfg(not(target_os = "macos"))]
fn set_dock_icon() {}

pub fn run(open: Option<PathBuf>) -> eframe::Result {
    set_dock_icon();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1480.0, 940.0])
            .with_min_inner_size([980.0, 640.0])
            .with_title("NLP Studio")
            .with_app_id("nlp-studio"),
        ..Default::default()
    };
    eframe::run_native(
        "NLP Studio",
        options,
        Box::new(move |cc| Ok(Box::new(NlpApp::new(cc, open)))),
    )
}
