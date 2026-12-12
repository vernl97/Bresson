//! Results coming back from the job pool.

use eframe::egui;

use super::frame::ProxyState;
use super::jobs::{self, JobResult};
use super::{NlpApp, auto};
use crate::engine::settings::{CropAspect, WbMode};
use crate::engine::sidecar::{self};

impl NlpApp {
    /// A conversion came back. Frames whose ticket has moved on since it was
    /// asked for keep what happened in the meantime; see [`ConvertTicket`].
    pub(super) fn on_converted(
        &mut self,
        frames: Vec<jobs::ConvertedFrame>,
        roll: Option<sidecar::RollData>,
        errors: Vec<jobs::ConvertError>,
        auto: bool,
    ) {
        // A conversion of a roll that has since closed: its frames are
        // gone, and it is not part of this roll's progress.
        let mut paths = frames
            .iter()
            .map(|f| &f.path)
            .chain(errors.iter().map(|e| &e.path));
        if !(frames.is_empty() && errors.is_empty()) && paths.all(|p| self.index_of(p).is_none()) {
            return;
        }
        self.auto.progress.finish(frames.len() + errors.len());
        if auto && roll.is_some() && self.auto.roll_pass == auto::RollPass::Running {
            self.auto.roll_pass = auto::RollPass::Done;
        }
        // Frames that couldn't be read: nothing is in flight for them any
        // more, and exports waiting for them are cancelled below.
        for e in errors {
            if let Some(i) = self.index_of(&e.path) {
                let f = &mut self.frames[i];
                if f.convert_ticket.is_some_and(|t| t.id == e.ticket) {
                    f.convert_ticket = None;
                }
                if !matches!(f.proxy, ProxyState::Ready(_)) {
                    f.proxy = ProxyState::Failed(e.message.clone());
                }
            }
            self.toast(e.message, true);
        }
        let mut n = 0;
        for cf in frames {
            let Some(i) = self.index_of(&cf.path) else {
                continue;
            };
            let f = &mut self.frames[i];
            if !matches!(f.proxy, ProxyState::Ready(_)) {
                f.thumb_src = Some(cf.thumb);
                f.proxy = ProxyState::Ready(cf.src);
            }
            let ticket = match f.convert_ticket {
                Some(t) if t.id == cf.ticket => t,
                _ => {
                    self.stale_conversion(i);
                    continue;
                }
            };
            f.convert_ticket = None;
            let s = &mut f.sc.settings;
            if let Some(d) = cf.detected
                && (s.crop, s.straighten) == (ticket.crop, ticket.straighten)
                && (d.crop, d.straighten) != (s.crop, s.straighten)
            {
                (s.crop, s.straighten) = (d.crop, d.straighten);
                s.crop_aspect = CropAspect::Free;
            }
            f.sc.analysis = Some(cf.analysis);
            f.sc.roll = roll.clone();
            f.sc.settings.use_roll = roll.is_some();
            if f.sc.settings.wb_mode != WbMode::Custom {
                f.apply_wb_mode();
            }
            self.mark_changed(i);
            self.save_frame(i);
            n += 1;
        }
        if let Some(r) = &roll
            && !r.excluded.is_empty()
        {
            self.toast(
                format!(
                    "Roll: excluded outlier frames from the roll balance: {}",
                    r.excluded.join(", ")
                ),
                false,
            );
        }
        if n > 0 && !auto {
            self.toast(format!("Converted {n} frame(s)"), false);
        } else if n > 0 && roll.is_some() {
            self.toast(format!("Balanced {n} frames as a roll"), false);
        }
        self.editor.invalidate();
        self.flush_waiting_exports();
    }

    pub(super) fn poll_jobs(&mut self) {
        while let Ok(r) = self.jobs.rx.try_recv() {
            match r {
                JobResult::ExposureVariance { items, spread } => {
                    // From a roll that has since closed.
                    if items.iter().all(|it| self.index_of(&it.path).is_none()) {
                        continue;
                    }
                    self.auto.progress.finish(items.len());
                    if let Some(items) = self.auto_exposure_variance(items, spread) {
                        self.exposure_prompt = Some((items, spread));
                    }
                }
                JobResult::RollSummary {
                    dir,
                    exists,
                    info,
                    count,
                    edited,
                } => self.roll.set_summary(&dir, exists, info, count, edited),
                JobResult::RollCover { dir, frames } => {
                    let ctx = self.jobs.ctx().clone();
                    self.roll.set_frames(&ctx, &dir, frames);
                }
                JobResult::Thumb { path, thumb } => {
                    let (Some(i), Some(thumb)) = (self.index_of(&path), thumb) else {
                        continue;
                    };
                    if self.frames[i].thumb_src.is_none() {
                        self.auto_source(i, &thumb);
                        self.frames[i].thumb_src = Some(thumb);
                        self.frames[i].thumb_dirty = true;
                    }
                }
                JobResult::ThumbRendered {
                    path,
                    negative,
                    image,
                } => {
                    let Some(i) = self.index_of(&path) else {
                        continue;
                    };
                    let ctx = self.jobs.ctx().clone();
                    let f = &mut self.frames[i];
                    if negative {
                        f.thumb_neg_rendering = false;
                        f.thumb_neg = Some(ctx.load_texture(
                            format!("thumb-neg-{}", path.display()),
                            image,
                            egui::TextureOptions::LINEAR,
                        ));
                    } else {
                        f.thumb_rendering = false;
                        match &mut f.thumb {
                            Some(t) => t.set(image, egui::TextureOptions::LINEAR),
                            None => {
                                f.thumb = Some(ctx.load_texture(
                                    format!("thumb-{}", path.display()),
                                    image,
                                    egui::TextureOptions::LINEAR,
                                ))
                            }
                        }
                    }
                }
                JobResult::Proxy { path, result } => {
                    let Some(i) = self.index_of(&path) else {
                        continue;
                    };
                    match result {
                        Ok((p, thumb)) => {
                            self.auto_source(i, &p);
                            // A cached thumbnail that arrived first is the same image.
                            if self.frames[i].thumb_src.is_none() {
                                self.frames[i].thumb_src = Some(thumb);
                                self.frames[i].thumb_dirty = true;
                            }
                            self.frames[i].proxy = ProxyState::Ready(p);
                            self.auto_queue(i);
                        }
                        Err(e) => {
                            self.frames[i].proxy = ProxyState::Failed(e);
                            self.read_failed(self.frames[i].name.clone());
                        }
                    }
                }
                JobResult::Editor { path, result } => {
                    if self.editor.path.as_ref() == Some(&path) {
                        match result {
                            Ok(src) => {
                                if let Some(i) = self.index_of(&path) {
                                    self.auto_source(i, &src);
                                }
                                self.editor.image = ProxyState::Ready(src);
                                self.editor.invalidate();
                            }
                            Err(e) => {
                                self.editor.image = ProxyState::Failed(e.clone());
                                self.toast(e, true);
                            }
                        }
                    }
                }
                JobResult::Converted {
                    frames,
                    roll,
                    errors,
                    auto,
                } => {
                    self.on_converted(frames, roll, errors, auto);
                }
                JobResult::Exported { path, result } => {
                    self.exports_running = self.exports_running.saturating_sub(1);
                    self.export_progress.finish(1);
                    if let Some(i) = self.index_of(&path) {
                        self.frames[i].exporting = false;
                    }
                    match result {
                        Ok(p) => {
                            if !self.export_progress.running() {
                                let n = self.export_progress.total;
                                let dir = p.parent().unwrap_or(&p).display().to_string();
                                let msg = format!(
                                    "Exported {n} positive cop{} to {dir}",
                                    if n == 1 { "y" } else { "ies" },
                                );
                                self.toast(msg, false);
                                if let Some(t) = self.toasts.last_mut() {
                                    t.reveal = Some(p);
                                    t.until += 4.0;
                                }
                            }
                        }
                        Err(e) => self.toast(format!("Export failed: {e}"), true),
                    }
                }
                JobResult::ContactSheet(r) => match r {
                    Ok(p) => self.toast(format!("Saved contact sheet: {}", p.display()), false),
                    Err(e) => self.toast(format!("Contact sheet failed: {e}"), true),
                },
                JobResult::Message(m) => self.toast(m, true),
            }
        }
    }
}
