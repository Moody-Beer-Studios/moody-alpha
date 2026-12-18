//! Looking at what the rig's window draws: pictures rendered offscreen through wgpu, as
//! the real window would show them, and the text that was drawn where. No window, no
//! display and no screen control are needed, so this works for any test at any step.
//!
//! - `rig.look("name")` writes the whole window, at one pixel per point.
//! - `rig.look_at("name", rect)` writes the part of the window in `rect` (points), at
//!   the full Retina resolution: use it for anything small.
//! - `rig.texts()` / `rig.texts_in(rect)` list the text drawn, cheaply and without a
//!   picture.
//! - `MOODY_LOOK=1 cargo test …` writes a picture of every rig as it was when its test
//!   ended, also when the test failed.
//!
//! Pictures go to `target/tmp/look/<test>/<name>.png`, and their paths are printed.

use super::{PIXELS_PER_POINT, Rig};
use eframe::egui::{self, Rect, Shape};
use egui_kittest::TestRenderer;
use image::RgbaImage;
use std::path::PathBuf;

impl Rig {
    /// Writes a picture of the whole window, scaled to one pixel per point (1440 × 900),
    /// and returns its path.
    pub fn look(&mut self, name: &str) -> PathBuf {
        let image = self.render();
        let (w, h) = (image.width() as f32 / PIXELS_PER_POINT, image.height() as f32 / PIXELS_PER_POINT);
        let image = image::imageops::resize(&image, w as u32, h as u32, image::imageops::FilterType::Triangle);
        self.save(name, &image)
    }

    /// Writes a picture of the part of the window in `rect`, given in points as the
    /// layout gives them, at full resolution, and returns its path.
    pub fn look_at(&mut self, name: &str, rect: Rect) -> PathBuf {
        let image = self.render();
        let window = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(image.width() as f32, image.height() as f32));
        let px = Rect::from_min_max(rect.min * PIXELS_PER_POINT, rect.max * PIXELS_PER_POINT).intersect(window);
        assert!(px.width() >= 1.0 && px.height() >= 1.0, "{rect:?} is outside the window");
        let image =
            image::imageops::crop_imm(&image, px.min.x as u32, px.min.y as u32, px.width() as u32, px.height() as u32).to_image();
        self.save(name, &image)
    }

    /// Every piece of text the last frame drew, with where it shows, top to bottom and
    /// left to right. Text clipped out of sight is left out.
    pub fn texts(&self) -> Vec<(Rect, String)> {
        reading_order(self.drawn_texts())
    }

    /// The text the last frame drew inside `rect`, in reading order: put in lines among
    /// themselves, so that text elsewhere at nearly their height does not split a line.
    pub fn texts_in(&self, rect: Rect) -> Vec<String> {
        let inside = self.drawn_texts().into_iter().filter(|(r, _)| rect.intersects(*r)).collect();
        reading_order(inside).into_iter().map(|(_, text)| text).collect()
    }

    fn drawn_texts(&self) -> Vec<(Rect, String)> {
        // Each text with the clip it was drawn in.
        let mut found: Vec<(Rect, String, Rect)> = Vec::new();
        self.drawn(|output| {
            for clipped in &output.shapes {
                let mut texts = Vec::new();
                collect(&clipped.shape, clipped.clip_rect, &mut texts);
                found.extend(texts.into_iter().map(|(rect, text)| (rect, text, clipped.clip_rect)));
            }
        });
        if self.window.is_none() {
            // What a task's window drawn inside the main one covers is not read: text under
            // it drawn before its title, the first text the window draws.
            for (title, rect) in self.app.task_windows() {
                let Some(window) = rect else { continue };
                let title_line = window.with_max_y(window.top() + 24.0);
                let Some(at) = found.iter().position(|(r, text, _)| text == title && title_line.contains_rect(*r)) else {
                    continue;
                };
                let mut n = 0;
                found.retain(|(r, _, _)| {
                    n += 1;
                    n > at || !window.intersects(*r)
                });
            }
        }
        found.into_iter().map(|(rect, text, _)| (rect, text)).collect()
    }

    /// Where item `n` of track `row` is drawn, with a margin of a few points: a rect to
    /// hand to `look_at` or `texts_in`.
    pub fn item_rect(&self, row: usize, n: usize) -> Rect {
        let item = &self.items(row)[n];
        Rect::from_min_max(self.at(item.start, row, 0.0), self.at(item.start + item.len, row, 1.0)).expand(4.0)
    }

    /// The whole row of track `row` (hidden take lanes aside): its header and its lane.
    pub fn row_rect(&self, row: usize) -> Rect {
        let (top, bottom) = (self.at(0.0, row, 0.0).y, self.at(0.0, row, 1.0).y);
        Rect::from_min_max(egui::pos2(0.0, top), egui::pos2(self.app.layout().lanes.right(), bottom))
    }

    /// The last frame, drawn at `PIXELS_PER_POINT`.
    pub fn render(&mut self) -> RgbaImage {
        // A software renderer on a busy machine (WARP on CI, with every test drawing) can
        // outlast egui_kittest's 10 s wait for a frame; it gets two more.
        let mut tries = 0;
        loop {
            let (ctx, renderer) = (&self.ctx, &mut self.renderer);
            let rendered = match &self.window {
                None => renderer.render(ctx, &self.output),
                Some(_) => super::windows::render(ctx, renderer, self.window.as_deref()),
            };
            match rendered {
                // A second window is drawn into the main one's picture, from its corner.
                Ok(image) => {
                    let size = self.window_size() * PIXELS_PER_POINT;
                    let (w, h) = ((size.x as u32).min(image.width()), (size.y as u32).min(image.height()));
                    return image::imageops::crop_imm(&image, 0, 0, w, h).to_image();
                }
                Err(e) if e.contains("timed out") && tries < 2 => tries += 1,
                Err(e) => panic!("the frame could not be rendered: {e:?}"),
            }
        }
    }

    fn save(&self, name: &str, image: &RgbaImage) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("look").join(&self.test);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{name}.png"));
        image.save(&path).unwrap();
        eprintln!("look: {}", path.display());
        path
    }
}

/// Top to bottom and left to right. Text on one line can differ a point or two in height: a
/// text within 3 points of a line's first is on it. Not a grid of fixed lines, which a panel
/// moved by a point or two crosses.
fn reading_order(mut found: Vec<(Rect, String)>) -> Vec<(Rect, String)> {
    found.sort_by(|(a, _), (b, _)| a.center().y.total_cmp(&b.center().y));
    let mut lines: Vec<Vec<(Rect, String)>> = Vec::new();
    for text in found {
        match lines.last_mut() {
            Some(line) if text.0.center().y - line[0].0.center().y <= 3.0 => line.push(text),
            _ => lines.push(vec![text]),
        }
    }
    for line in &mut lines {
        line.sort_by(|(a, _), (b, _)| a.left().total_cmp(&b.left()));
    }
    lines.concat()
}

fn collect(shape: &Shape, clip: Rect, found: &mut Vec<(Rect, String)>) {
    match shape {
        Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect(shape, clip, found)),
        Shape::Text(text) => {
            let rect = text.visual_bounding_rect().intersect(clip);
            if rect.is_positive() && !text.galley.text().trim().is_empty() {
                found.push((rect, text.galley.text().to_string()));
            }
        }
        _ => {}
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        if std::env::var_os("MOODY_LOOK").is_some() {
            self.look(if std::thread::panicking() { "failed" } else { "end" });
        }
        // The test plug-ins are strict about the host, as real ones are: a rig that used
        // them fails when the host did what their format forbids.
        let said = self.plugin_misbehaviour();
        if !said.is_empty() && !std::thread::panicking() {
            panic!("the host misbehaved toward a test plug-in:\n{said}");
        }
    }
}
