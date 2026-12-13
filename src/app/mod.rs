//! NLP Studio GUI: a Folder View for browsing / batch-editing a set of scans
//! and an Editor View for fine-tuning a single frame.

mod convert_dialog;
mod editor;
mod export_dialog;
mod folder;
mod gpu;
mod grid;
mod picker;
mod quicklook;
mod roll;
mod shortcuts;
#[cfg(test)]
mod tests;
mod textures;
mod widgets;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui;

use crate::session::{Action, Session, SessionEvent, Wake};

pub use crate::session::{ProxyState, Screen, View};
pub use textures::{TextureStore, from_rendered_image};

pub struct NlpApp {
    pub session: Session,
    pub textures: TextureStore,
    pub editor: editor::Editor,
    /// The keyboard shortcut sheet is showing.
    pub shortcuts_open: bool,
    pub thumb_size: f32,
    /// Grid view state: quick look, negatives and the visible frames.
    pub grid: grid::GridUi,
    /// Name being typed for a new export preset.
    pub preset_draft: Option<String>,
    /// The editor preview is drawn on the GPU (wgpu available).
    pub gpu: bool,
}

impl NlpApp {
    pub fn new(cc: &eframe::CreationContext<'_>, open: Option<PathBuf>) -> Self {
        widgets::theme::apply(&cc.egui_ctx);
        let wake_ctx = cc.egui_ctx.clone();
        let wake: Wake = Arc::new(move || wake_ctx.request_repaint());
        let session = Session::new(wake, open);
        let mut app = Self {
            session,
            textures: TextureStore::default(),
            editor: editor::Editor::default(),
            shortcuts_open: false,
            thumb_size: 180.0,
            grid: Default::default(),
            preset_draft: None,
            gpu: gpu::install(cc),
        };
        app.sync_events();
        app
    }

    pub fn dispatch(&mut self, action: Action) {
        self.session.dispatch(action);
        self.sync_events();
    }

    pub fn sync_events(&mut self) {
        for event in self.session.take_events() {
            match event {
                SessionEvent::ThumbRendered {
                    path,
                    negative,
                    image_id,
                    ..
                } => {
                    if let Some(img) = self.session.images.get_rgb(image_id) {
                        self.textures.queue_thumb(path, negative, (*img).clone());
                        self.session.release_image(image_id);
                    }
                }
                SessionEvent::ClearNegativeThumb { path } => {
                    self.textures.clear_neg_thumb(&path);
                }
                SessionEvent::RollCoverRendered { dir, image_ids } => {
                    let mut frames = Vec::new();
                    for id in image_ids {
                        if let Some(img) = self.session.images.get_rgb(id) {
                            frames.push((*img).clone());
                            self.session.release_image(id);
                        }
                    }
                    self.textures.queue_roll_cover(dir, frames);
                }
                SessionEvent::ClearRollCover { dir } => {
                    self.textures.clear_roll_cover(&dir);
                }
                SessionEvent::ClearAllRollCovers => {
                    self.textures.clear_all_roll_covers();
                }
                SessionEvent::EditorOpened { path, retry_load } => {
                    if retry_load {
                        self.editor.image = ProxyState::Loading;
                    } else {
                        self.editor.load(&path);
                    }
                }
                SessionEvent::EditorImageLoaded { path, ok, error } => {
                    if self.editor.path.as_ref() == Some(&path) {
                        if ok {
                            if let Some(src) = self.session.editor_source().cloned() {
                                self.editor.image = ProxyState::Ready(src);
                                self.editor.invalidate();
                            }
                        } else {
                            self.editor.image = ProxyState::Failed(error.unwrap_or_default());
                        }
                    }
                }
                SessionEvent::EditorCommitted { path } => {
                    if self.editor.path.as_ref() == Some(&path) {
                        self.editor.invalidate();
                    }
                }
                SessionEvent::EditorClosed { reset } => {
                    if reset {
                        self.editor = editor::Editor::default();
                    } else {
                        self.editor.close_tool();
                    }
                }
                SessionEvent::InvalidateEditor => self.editor.invalidate(),
                SessionEvent::ScrollGridTo { index } => self.grid.scroll_to = Some(index),
                SessionEvent::ResetGridForRoll => self.grid.reset_for_roll(),
                SessionEvent::ClearAllFrameTextures => self.textures.clear_all_frames(),
            }
        }
    }

    fn apply_events(&mut self, ctx: &egui::Context) {
        self.sync_events();
        self.textures.flush(ctx);
    }

    /// A modal dialog is up: the keyboard shortcuts of the screen under it
    /// wait. Every modal belongs here.
    pub fn modal_open(&self) -> bool {
        self.shortcuts_open || self.editor.film_open || self.session.has_modal()
    }

    pub fn open_editor(&mut self, i: usize) {
        let retry_if_failed = self.editor.path.as_ref()
            == self.session.frames.get(i).map(|f| &f.path)
            && self.editor.load_error().is_some();
        self.dispatch(Action::OpenEditor {
            index: i,
            retry_if_failed,
        });
    }

    /// One chooser for files or a folder (welcome screen).
    pub fn choose_anything(&mut self) {
        let start = self
            .session
            .folder
            .clone()
            .or_else(|| self.session.defaults.last_folder.clone());
        let picked = picker::pick_files_or_folder(start.as_deref());
        if let Some(dir) = picked.iter().find(|p| p.is_dir()).cloned() {
            self.dispatch(Action::OpenFolder { dir });
        } else if !picked.is_empty() {
            self.dispatch(Action::OpenFiles { files: picked });
        }
    }

    pub fn choose_files(&mut self) {
        let start = self
            .session
            .folder
            .clone()
            .or_else(|| self.session.defaults.last_folder.clone());
        let files = picker::pick_files(start.as_deref());
        if !files.is_empty() {
            self.dispatch(Action::OpenFiles { files });
        }
    }

    pub fn choose_folder(&mut self) {
        let start = self
            .session
            .folder
            .clone()
            .or_else(|| self.session.defaults.last_folder.clone());
        if let Some(p) = picker::pick_folder(start.as_deref(), Some("Open")) {
            self.dispatch(Action::OpenFolder { dir: p });
        }
    }

    /// Choose or create a folder and open it as a roll: its empty grid is
    /// where the Scan button lives.
    pub fn choose_new_roll(&mut self) {
        let start = self
            .session
            .defaults
            .last_folder
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf);
        if let Some(dir) = picker::pick_folder(start.as_deref(), Some(picker::NEW_ROLL_PROMPT)) {
            self.dispatch(Action::OpenFolder { dir });
        }
    }

    fn toasts_ui(&mut self, ctx: &egui::Context) {
        use widgets::theme;
        self.session.prune_toasts();
        if self.session.toasts.is_empty() {
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
        egui::Area::new(egui::Id::new("toasts"))
            .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -96.0])
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                    let n = self.session.toasts.len();
                    let mut reveal = None;
                    for t in self.session.toasts.iter().skip(n.saturating_sub(3)) {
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

impl eframe::App for NlpApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.session.set_time(ctx.input(|i| i.time));
        // Drag & drop of a folder or image files anywhere in the window.
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !dropped.is_empty() {
            self.dispatch(Action::OpenDropped { paths: dropped });
        }
        let negatives = self.negatives_shown(ctx);
        let visible = self.grid.visible.clone();
        self.session.tick(&visible, negatives);
        self.apply_events(ctx);
        if self.session.needs_repaint() {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        match self.session.screen() {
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
            self.session.flush_on_close();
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
