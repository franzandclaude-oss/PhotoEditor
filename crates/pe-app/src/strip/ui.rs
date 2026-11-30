//! The strip along the bottom of the window: the scans in the open photo's
//! folder, with their thumbnails, the open one highlighted (plan, Task 15).

use crate::strip::thumbs::{THUMB_LONG_EDGE, Thumb};
use crate::worker::{Job, Listing, Worker};
use eframe::egui::{self, Color32, ColorImage, Stroke, TextureHandle, TextureOptions, Vec2};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The size of a thumbnail in the strip, in points (its longer side).
const SHOWN: f32 = 96.0;
/// One cell: the thumbnail, its name, and space round them.
const CELL: Vec2 = Vec2::new(SHOWN + 16.0, SHOWN + 44.0);

/// How often the folder is listed again while the window is in front: a scan
/// copied in is noticed within about this long.
pub const RELIST_EVERY: Duration = Duration::from_secs(3);

/// Which cells' thumbnails are wanted, most wanted first: those in view,
/// then one screenful either side, nearer ones first (B6).
pub fn wanted_order(visible: Range<usize>, len: usize) -> Vec<usize> {
    let visible = visible.start.min(len)..visible.end.min(len);
    let screen = visible.len().max(1);
    let mut order: Vec<usize> = visible.clone().collect();
    for k in 1..=screen {
        if let Some(i) = visible.end.checked_add(k - 1).filter(|i| *i < len) {
            order.push(i);
        }
        if let Some(i) = visible.start.checked_sub(k) {
            order.push(i);
        }
    }
    order
}

enum Shown {
    /// The texture, and whether to mark it "not yet converted".
    Ready(TextureHandle, bool),
    Unreadable,
}

/// The strip's state: the folder listed, and the thumbnails it has.
#[derive(Default)]
pub struct Strip {
    /// The folder wanted: the open photo's.
    folder: Option<PathBuf>,
    /// The folder `scans` was listed from. Until a listing of `folder`
    /// arrives the old list stays on show.
    listed: Option<PathBuf>,
    scans: Vec<PathBuf>,
    /// The listing out with the worker: its token and folder. One at a time.
    asked: Option<(u64, PathBuf)>,
    next_token: u64,
    /// When the last listing came back (answered or failed). The timer
    /// counts from here, not from when it was asked: a listing that takes
    /// longer than the timer must not be asked for again the moment it
    /// answers.
    answered_at: Option<Instant>,
    /// How many times the list shown has changed.
    changes: u64,
    /// The window came back to the front and its thumbnails are not yet
    /// marked to be made again: that waits for the next listing that
    /// arrives, so a scan whose edits changed meanwhile (a folder copied
    /// back from another computer) gets a fresh one.
    refresh_on_listing: bool,
    thumbs: HashMap<PathBuf, Shown>,
    /// Shown, but to be made again (an edit may have changed them): the old
    /// one stays until the new one arrives.
    stale: HashSet<PathBuf>,
    /// The open scan the strip last scrolled to.
    scrolled_to: Option<PathBuf>,
}

impl Strip {
    /// The scans listed, in order.
    pub fn scans(&self) -> &[PathBuf] {
        &self.scans
    }

    /// Whether a listing is out with the worker.
    pub fn listing(&self) -> bool {
        self.asked.is_some()
    }

    /// Tests: a thumbnail on show for `path`, as if one had arrived.
    #[doc(hidden)]
    pub fn pretend_thumb(&mut self, path: &Path) {
        self.thumbs.insert(path.to_path_buf(), Shown::Unreadable);
    }

    /// Tests: the thumbnails that will be asked for again.
    #[doc(hidden)]
    pub fn stale_thumbs(&self) -> Vec<PathBuf> {
        let mut stale: Vec<PathBuf> = self.stale.iter().cloned().collect();
        stale.sort();
        stale
    }

    /// Tests: how many times the list shown has changed.
    #[doc(hidden)]
    pub fn changes(&self) -> u64 {
        self.changes
    }

    /// Called every frame. Takes what the worker has listed, and asks it
    /// to list `folder` when it is not the one listed, when `relist` (the
    /// window has come back to the front), or when the window is `focused`
    /// and [`RELIST_EVERY`] has passed: files may have come or gone with
    /// no event to say so. No folder is read here. At most one listing is
    /// out; the one on screen stays until a newer answer for the current
    /// folder arrives.
    pub fn follow(
        &mut self,
        folder: Option<&Path>,
        relist: bool,
        focused: bool,
        now: Instant,
        worker: &Worker,
    ) {
        self.folder = folder.map(Path::to_path_buf);
        // Only the window coming back to the front, not the timer: an
        // unchanged list on the timer must reload nothing.
        self.refresh_on_listing |= relist;
        for listing in worker.take_listings() {
            self.apply(listing, now);
        }
        let Some(folder) = &self.folder else {
            // Nothing open: nothing to list.
            self.listed = None;
            self.asked = None;
            self.answered_at = None;
            self.refresh_on_listing = false;
            self.scans.clear();
            self.thumbs.clear();
            self.stale.clear();
            return;
        };
        if self.asked.is_some() {
            return;
        }
        let due = self.listed.as_ref() != Some(folder)
            || relist
            || (focused
                && self
                    .answered_at
                    .is_none_or(|at| now.duration_since(at) >= RELIST_EVERY));
        if due {
            self.next_token += 1;
            self.asked = Some((self.next_token, folder.clone()));
            worker.submit(Job::ListFolder {
                folder: folder.clone(),
                token: self.next_token,
            });
        }
    }

    /// Takes a listing from the worker: only the one asked for, and only
    /// if it is for the folder wanted now. `now` is when it arrived.
    fn apply(&mut self, listing: Listing, now: Instant) {
        if self.asked.as_ref().map(|(token, _)| *token) != Some(listing.token) {
            return;
        }
        self.asked = None;
        self.answered_at = Some(now);
        if self.folder.as_ref() != Some(&listing.folder) {
            // Moved on while it was out; the next frame asks again.
            return;
        }
        let moved = self.listed.as_ref() != Some(&listing.folder);
        let scans = match listing.scans {
            Ok(scans) => scans,
            // Out of reach for now: the list on show stays, unless it is
            // another folder's.
            Err(_) if !moved => return,
            Err(_) => Vec::new(),
        };
        let refresh = std::mem::take(&mut self.refresh_on_listing);
        if !moved && scans == self.scans {
            if refresh {
                self.refresh();
            }
            return;
        }
        self.listed = Some(listing.folder);
        self.scans = scans;
        self.changes += 1;
        if moved {
            self.thumbs.clear();
            self.stale.clear();
        } else {
            self.thumbs.retain(|p, _| self.scans.contains(p));
            self.stale.retain(|p| self.thumbs.contains_key(p));
            if refresh {
                self.refresh();
            }
        }
    }

    /// Saves have landed: thumbnails may show an older look.
    pub fn refresh(&mut self) {
        self.stale = self.thumbs.keys().cloned().collect();
    }

    /// Takes finished thumbnails from `worker` as textures.
    fn take(&mut self, ctx: &egui::Context, worker: &Worker) {
        for (path, thumb) in worker.take_thumbs() {
            if !self.scans.contains(&path) {
                continue;
            }
            let shown = match thumb {
                Thumb::Ready {
                    width,
                    height,
                    rgba,
                    unconverted,
                } => {
                    let image = ColorImage::from_rgba_unmultiplied(
                        [width as usize, height as usize],
                        &rgba,
                    );
                    let name = format!("thumb {}", path.display());
                    Shown::Ready(
                        ctx.load_texture(name, image, TextureOptions::LINEAR),
                        unconverted,
                    )
                }
                Thumb::Unreadable => Shown::Unreadable,
                // Never handed over; it stays wanted.
                Thumb::Busy => continue,
            };
            self.stale.remove(&path);
            self.thumbs.insert(path, shown);
        }
    }

    /// Draws the strip. Returns the scan clicked, if any.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        open: Option<&Path>,
        worker: &Worker,
    ) -> Option<PathBuf> {
        if self.scans.is_empty() {
            return None;
        }
        let ctx = ui.ctx().clone();
        self.take(&ctx, worker);
        let mut clicked = None;
        let mut visible = 0..0;
        let open_at = open.and_then(|o| self.scans.iter().position(|p| p == o));
        // A newly opened scan is scrolled into view, once.
        let scroll = open_at.is_some() && self.scrolled_to.as_deref() != open;
        if scroll {
            self.scrolled_to = open.map(Path::to_path_buf);
        }
        egui::Panel::bottom("strip")
            .resizable(false)
            .exact_size(CELL.y + 14.0)
            .show(ui, |ui| {
                egui::ScrollArea::horizontal()
                    .auto_shrink([false, true])
                    .show_viewport(ui, |ui, viewport| {
                        let first = (viewport.min.x / CELL.x).floor().max(0.0) as usize;
                        let last = (viewport.max.x / CELL.x).ceil().max(0.0) as usize;
                        visible = first..last;
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            for (i, path) in self.scans.iter().enumerate() {
                                let (rect, response) =
                                    ui.allocate_exact_size(CELL, egui::Sense::click());
                                if !ui.is_rect_visible(rect) {
                                    continue;
                                }
                                self.cell(ui, rect, path, Some(i) == open_at);
                                if response.clicked() && Some(i) != open_at {
                                    clicked = Some(path.clone());
                                }
                                if scroll && open_at == Some(i) {
                                    response.scroll_to_me(Some(egui::Align::Center));
                                }
                            }
                        });
                    });
            });

        // Only what is missing or stale, in the order wanted.
        let wanted: Vec<PathBuf> = wanted_order(visible, self.scans.len())
            .into_iter()
            .map(|i| &self.scans[i])
            .filter(|p| !self.thumbs.contains_key(*p) || self.stale.contains(*p))
            .cloned()
            .collect();
        worker.want_thumbs(&wanted);
        if worker.thumbs_waiting() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        clicked
    }

    fn cell(&self, ui: &egui::Ui, rect: egui::Rect, path: &Path, open: bool) {
        let painter = ui.painter_at(rect);
        let visuals = ui.visuals();
        if open {
            painter.rect_filled(rect.shrink(2.0), 4.0, visuals.selection.bg_fill);
        }
        let area = egui::Rect::from_center_size(
            egui::pos2(rect.center().x, rect.top() + 8.0 + SHOWN / 2.0),
            Vec2::splat(SHOWN),
        );
        match self.thumbs.get(path) {
            Some(Shown::Ready(texture, unconverted)) => {
                let size = texture.size_vec2();
                let scale = SHOWN / size.x.max(size.y).max(1.0);
                let image = egui::Rect::from_center_size(area.center(), size * scale);
                painter.image(
                    texture.id(),
                    image,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
                if *unconverted {
                    // Call C14: the negative as scanned, said to be so.
                    let label = egui::Rect::from_min_max(
                        egui::pos2(image.left(), image.bottom() - 14.0),
                        image.right_bottom(),
                    );
                    painter.rect_filled(label, 0.0, Color32::from_black_alpha(170));
                    painter.text(
                        label.center(),
                        egui::Align2::CENTER_CENTER,
                        "not yet converted",
                        egui::FontId::proportional(10.0),
                        Color32::from_gray(230),
                    );
                }
            }
            Some(Shown::Unreadable) => {
                painter.rect_filled(area.shrink(8.0), 2.0, Color32::from_gray(90));
                painter.text(
                    area.center(),
                    egui::Align2::CENTER_CENTER,
                    "Can't show",
                    egui::FontId::proportional(11.0),
                    Color32::from_gray(200),
                );
            }
            None => {
                painter.rect_stroke(
                    area.shrink(20.0),
                    2.0,
                    Stroke::new(1.0, Color32::from_gray(110)),
                    egui::StrokeKind::Inside,
                );
            }
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        // At most two lines, ending in "…" when longer.
        let mut job = egui::text::LayoutJob::simple(
            name,
            egui::FontId::proportional(11.0),
            visuals.text_color(),
            CELL.x - 8.0,
        );
        job.wrap.max_rows = 2;
        job.halign = egui::Align::Center;
        let galley = ui.fonts_mut(|f| f.layout_job(job));
        let at = egui::pos2(rect.center().x, area.bottom() + 6.0);
        painter.galley(at, galley, visuals.text_color());
    }
}

/// The thumbnails are made at this size, and shown smaller.
const _: () = assert!(THUMB_LONG_EDGE as f32 >= SHOWN);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbnails_in_view_come_first_then_a_screenful_either_side() {
        // Cells 10..13 in view, of 30.
        assert_eq!(wanted_order(10..13, 30), [10, 11, 12, 13, 9, 14, 8, 15, 7]);
        // At the start: nothing to the left.
        assert_eq!(wanted_order(0..3, 30), [0, 1, 2, 3, 4, 5]);
        // At the end: nothing beyond the last.
        assert_eq!(wanted_order(28..30, 30), [28, 29, 27, 26]);
        // A view wider than the list.
        assert_eq!(wanted_order(0..10, 4), [0, 1, 2, 3]);
        assert!(wanted_order(0..0, 0).is_empty());
    }
}
