//! Results coming back from the job pool.

use super::Session;
use super::events::SessionEvent;
use super::jobs::{self, JobResult};
use super::types::{ProxyState, RollPass};
use crate::engine::settings::{CropAspect, WbMode};
use crate::engine::sidecar;

impl Session {
    /// A conversion came back. Frames whose ticket has moved on since it was
    /// asked for keep what happened in the meantime; see [`ConvertTicket`].
    pub fn on_converted(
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
        if self.auto.progress.total > 0 {
            self.auto.progress.finish(frames.len() + errors.len());
        }
        if auto && roll.is_some() && self.auto.roll_pass == RollPass::Running {
            self.auto.roll_pass = RollPass::Done;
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
        let mut to_save = Vec::with_capacity(frames.len());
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
            to_save.push(i);
            n += 1;
        }
        self.save_indices(&to_save);
        self.recompute_work();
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
        self.push_event(SessionEvent::InvalidateEditor);
        self.flush_waiting_exports();
    }

    pub fn poll_jobs(&mut self) {
        let mut processed = false;
        while let Ok(r) = self.jobs.rx.try_recv() {
            processed = true;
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
                    if self.roll.summaries.contains_key(&dir) {
                        let image_ids: Vec<u64> = frames
                            .into_iter()
                            .map(|img| self.images.insert_rgb(img))
                            .collect();
                        self.set_covers(&dir, image_ids.clone());
                        self.push_event(SessionEvent::RollCoverRendered { dir, image_ids });
                    }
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
                    let (width, height) = (image.width, image.height);
                    let image_id = self.images.insert_rgb(image);
                    self.set_thumb(i, negative, image_id);
                    self.push_event(SessionEvent::ThumbRendered {
                        path,
                        negative,
                        image_id,
                        width,
                        height,
                    });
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
                    if self.editor_path.as_ref() == Some(&path) {
                        match result {
                            Ok(src) => {
                                if let Some(i) = self.index_of(&path) {
                                    self.auto_source(i, &src);
                                }
                                self.editor_image = ProxyState::Ready(src);
                                self.push_event(SessionEvent::EditorImageLoaded {
                                    path,
                                    ok: true,
                                    error: None,
                                });
                                self.push_event(SessionEvent::InvalidateEditor);
                            }
                            Err(e) => {
                                self.editor_image = ProxyState::Failed(e.clone());
                                self.push_event(SessionEvent::EditorImageLoaded {
                                    path,
                                    ok: false,
                                    error: Some(e.clone()),
                                });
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
                    let shared = self.finish_share_frame(&path, &result);
                    match result {
                        Ok(p) if !shared => {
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
                        Ok(_) => {}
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
        if processed {
            self.recompute_work();
            self.bump_revision();
        }
    }
}
