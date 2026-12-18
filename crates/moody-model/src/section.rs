//! Sections (M-3): the named stretches of a song, and plain markers.

use crate::{Colour, Error, SectionId};
use serde::{Deserialize, Serialize};

/// Positions closer than this are the same place.
const NEAR: f64 = 1e-9;

/// A named stretch of the timeline from `start`, `len` seconds long. A `len` of 0 is a
/// marker. Sections sit on beats: tempo edits move them with the musical items.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Section {
    pub id: SectionId,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<Colour>,
    pub start: f64,
    pub len: f64,
}

impl Section {
    pub fn new(name: impl Into<String>, start: f64, len: f64) -> Self {
        Self { id: SectionId::new(), name: name.into(), colour: None, start, len }
    }

    pub fn end(&self) -> f64 {
        self.start + self.len
    }

    pub fn is_marker(&self) -> bool {
        self.len == 0.0
    }
}

/// Puts the sections in order, and says why they cannot be kept: a time that is negative
/// or not a number. Regions may overlap and nest; markers may sit anywhere.
pub(crate) fn tidy(sections: &mut [Section]) -> Result<(), Error> {
    for s in sections.iter() {
        if ![s.start, s.len].iter().all(|n| n.is_finite() && *n >= 0.0) {
            return Err(Error::Invalid(format!("section {} has a time that is negative or not a number", s.id)));
        }
    }
    sections.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.id.cmp(&b.id)));
    Ok(())
}

/// The row each section is drawn in, in the order given, and how many rows that takes (at
/// least one). A region that overlaps an earlier one drops to the first row that is free
/// there. They are placed by start, then the longer first, then by id, so a region sits
/// above what it holds and the rows do not depend on the order of the list. Markers are
/// not packed: they are in row 0.
pub fn section_rows(sections: &[Section]) -> (Vec<usize>, usize) {
    let mut order: Vec<usize> = (0..sections.len()).filter(|n| !sections[*n].is_marker()).collect();
    order.sort_by(|a, b| {
        let (a, b) = (&sections[*a], &sections[*b]);
        a.start.total_cmp(&b.start).then(b.len.total_cmp(&a.len)).then(a.id.cmp(&b.id))
    });
    let mut rows = vec![0; sections.len()];
    // Where the last region of each row ends.
    let mut ends: Vec<f64> = Vec::new();
    for n in order {
        let s = &sections[n];
        let row = ends.iter().position(|end| s.start >= end - NEAR).unwrap_or(ends.len());
        if row == ends.len() {
            ends.push(0.0);
        }
        ends[row] = s.end();
        rows[n] = row;
    }
    (rows, ends.len().max(1))
}

/// The region at `at`. Regions may overlap, so where there are several it is the innermost:
/// the one that starts last, then the shortest. A region holds its start and not its end.
pub fn region_at(sections: &[Section], at: f64) -> Option<&Section> {
    let regions = sections.iter().filter(|s| !s.is_marker() && at >= s.start - NEAR && at < s.end());
    regions.max_by(|a, b| a.start.total_cmp(&b.start).then(b.len.total_cmp(&a.len)).then(b.id.cmp(&a.id)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(spans: &[(f64, f64)]) -> (Vec<usize>, usize) {
        let sections: Vec<Section> = spans.iter().map(|(start, len)| Section::new("", *start, *len)).collect();
        section_rows(&sections)
    }

    #[test]
    fn regions_that_do_not_overlap_share_one_row_and_no_sections_still_take_one() {
        assert_eq!(rows(&[]), (vec![], 1));
        assert_eq!(rows(&[(0.0, 4.0), (4.0, 4.0), (10.0, 2.0)]), (vec![0, 0, 0], 1));
    }

    #[test]
    fn a_region_that_overlaps_an_earlier_one_drops_to_the_next_free_row() {
        // The third starts where the first has ended, so it is back in the first row.
        assert_eq!(rows(&[(0.0, 4.0), (2.0, 4.0), (4.0, 4.0)]), (vec![0, 1, 0], 2));
        assert_eq!(rows(&[(0.0, 8.0), (1.0, 6.0), (2.0, 2.0), (5.0, 1.0)]), (vec![0, 1, 2, 2], 3));
    }

    #[test]
    fn a_region_sits_above_what_it_holds_whatever_the_order_of_the_list() {
        // The same start: the longer one is the upper.
        assert_eq!(rows(&[(0.0, 2.0), (0.0, 8.0)]), (vec![1, 0], 2));
        assert_eq!(rows(&[(4.0, 2.0), (0.0, 8.0)]), (vec![1, 0], 2));
    }

    #[test]
    fn markers_take_no_row() {
        assert_eq!(rows(&[(0.0, 4.0), (1.0, 0.0), (2.0, 0.0)]), (vec![0, 0, 0], 1));
        assert_eq!(rows(&[(1.0, 0.0)]), (vec![0], 1));
    }

    #[test]
    fn the_region_at_a_time_is_the_innermost() {
        let sections = [Section::new("Part", 0.0, 16.0), Section::new("Verse", 4.0, 8.0), Section::new("Solo", 6.0, 2.0)];
        let name = |at: f64| region_at(&sections, at).map(|s| s.name.as_str());
        assert_eq!(
            (name(0.0), name(4.0), name(7.0), name(8.0), name(12.0), name(16.0)),
            (Some("Part"), Some("Verse"), Some("Solo"), Some("Verse"), Some("Part"), None)
        );
        // The same start: the shorter one is inside the longer.
        let sections = [Section::new("Long", 0.0, 8.0), Section::new("Short", 0.0, 2.0), Section::new("Mark", 1.0, 0.0)];
        assert_eq!(region_at(&sections, 1.0).map(|s| s.name.as_str()), Some("Short"));
    }
}
