//! The faces beside egui's own: a bold and an italic of Ubuntu, the family egui's text is
//! in (its Light). egui's `FontId` has no weight or slant, so each face is a family of its
//! own, which `crate::add_fonts` installs before the first frame.
//!
//! The files are Ubuntu 0.83 from Google Fonts (`fonts/README.md`), under the Ubuntu Font
//! Licence, whose text the About window already holds for egui's Light.

use eframe::egui::{self, FontFamily, FontId};

/// The bold's family. Medium rather than Bold: nearer the design's semibold (600), and at 9
/// and 10 points Bold closes a letter's counters while Medium keeps them open.
pub(crate) const BOLD: &str = "moody-bold";
/// The italic's family: Light Italic, so a word set in it keeps the weight of its line.
pub(crate) const ITALIC: &str = "moody-italic";

const BOLD_DATA: &[u8] = include_bytes!("../../fonts/Ubuntu-Medium.ttf");
const ITALIC_DATA: &[u8] = include_bytes!("../../fonts/Ubuntu-LightItalic.ttf");

/// The bold at `size`.
pub(crate) fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

/// The italic at `size`.
pub(crate) fn italic(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(ITALIC.into()))
}

/// egui's fonts with both faces added, each as a family of its own that falls back on the
/// proportional one's fonts for what it lacks (⌘, ♩), and then on the system's.
pub(crate) fn definitions() -> egui::FontDefinitions {
    let mut defs = egui::FontDefinitions::default();
    let proportional = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (family, data) in [(BOLD, BOLD_DATA), (ITALIC, ITALIC_DATA)] {
        defs.font_data.insert(family.into(), egui::FontData::from_static(data).into());
        let chain = std::iter::once(family.to_string()).chain(proportional.iter().cloned()).collect();
        defs.families.insert(FontFamily::Name(family.into()), chain);
    }
    defs
}

/// Every family the window draws in, the faces' included.
pub(crate) fn families() -> [FontFamily; 4] {
    [FontFamily::Proportional, FontFamily::Monospace, FontFamily::Name(BOLD.into()), FontFamily::Name(ITALIC.into())]
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_about_window_holds_the_licence_the_faces_ask_to_go_with_them() {
        // It comes with egui's own Light; were egui to drop it, the faces would still need it.
        let notices = crate::about::notices();
        assert!(notices.licences.iter().any(|l| l.id == "Ubuntu-font-1.0" && l.text.contains("UBUNTU FONT LICENCE")));
    }
}
