//! The kit's sheet (`src/kit/sheet.rs`): every component in every state, rendered through
//! wgpu in both themes to `target/tmp/look/kit/<theme>.png`. Look at it before and after
//! changing a component; a close-up of a row is `look_at` below with the row's rect.

use eframe::egui::{self, Rect, Shape};
use egui_kittest::Harness;
use std::path::PathBuf;

/// A harness that draws the sheet in `theme`, with the system's fonts as the window has
/// them, and a character no font has failing the test.
fn sheet(theme: &'static str) -> Harness<'static> {
    let mut harness = Harness::builder()
        .with_size(moody_ui::KIT_SHEET_SIZE)
        .with_pixels_per_point(crate::rig::PIXELS_PER_POINT)
        .with_context_setup(|ctx| {
            ctx.add_font_provider(std::sync::Arc::new(egui_system_font_provider::SystemFontProvider::new()));
            ctx.set_missing_glyph_policy(egui::MissingGlyphPolicy::Panic);
            moody_ui::add_fonts(ctx);
        })
        .wgpu()
        .build_ui(move |ui| moody_ui::kit_sheet(ui, theme));
    harness.run();
    harness
}

/// Writes the part of the sheet in `rect` (points, the whole sheet when `None`) and returns
/// its path.
fn look_at(harness: &mut Harness, test: &str, name: &str, rect: Option<Rect>) -> PathBuf {
    let image = harness.render().unwrap_or_else(|e| panic!("the sheet could not be rendered: {e}"));
    let ppp = crate::rig::PIXELS_PER_POINT;
    let rect = rect.unwrap_or(Rect::from_min_size(egui::Pos2::ZERO, moody_ui::KIT_SHEET_SIZE));
    let px = Rect::from_min_max(rect.min * ppp, rect.max * ppp);
    let image =
        image::imageops::crop_imm(&image, px.min.x as u32, px.min.y as u32, px.width() as u32, px.height() as u32).to_image();
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("look").join(test);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}.png"));
    image.save(&path).unwrap();
    eprintln!("look: {}", path.display());
    path
}

/// The text the sheet drew.
fn texts(harness: &Harness) -> Vec<String> {
    fn collect(shape: &Shape, found: &mut Vec<String>) {
        match shape {
            Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect(shape, found)),
            Shape::Text(text) => found.push(text.galley.text().to_string()),
            _ => {}
        }
    }
    let mut found = Vec::new();
    for clipped in &harness.output().shapes {
        collect(&clipped.shape, &mut found);
    }
    found
}

#[test]
fn the_kit_draws_every_component_in_both_themes() {
    for theme in ["dark", "light"] {
        let mut harness = sheet(theme);
        look_at(&mut harness, "kit", theme, None);
        let drawn = texts(&harness);
        for row in [
            "Icon",
            "button::icon",
            "font::bold, italic",
            "button::letter (header 19 × 18)",
            "button::head_ground (a group)",
            "knob::pan",
            "fader::Fader",
            "param::row, choice",
            "menu::frame, line, separator, heading",
        ] {
            assert!(drawn.iter().any(|text| text == row), "{theme}: the row {row} is not drawn: {drawn:?}");
        }
        // The knob says where it stands in the strip's words, the menu its keys, a
        // parameter's row its value.
        for text in ["C", "L30", "R100", "Split at the playhead", "S", "ITEM", "BPM", "120.00", "+3.5 dB", "Bell"] {
            assert!(drawn.iter().any(|t| t == text), "{theme}: {text} is not drawn");
        }
    }
}
