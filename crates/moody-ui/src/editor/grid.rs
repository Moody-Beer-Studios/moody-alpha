//! The Editor's grid chosen by hand (the design page's `editor-grid`): a note value, or the
//! finest the zoom leaves 12 points for, and how each step of it is divided, `n` in the
//! time of `m`. Everything that uses the Editor's grid (drawing, moving, nudging, Quantize)
//! asks `App::editor_grid`, so it follows. Kept with the view, one for the Editor.

use crate::app::App;
use crate::context::Target;
use crate::menu::MenuItem;
use crate::palette::Choice;
use serde_json::{Value, json};

/// The actions: the value, the division by name or `n:m`, and a tuplet typed in the palette.
pub(crate) const GRID: &str = "editor.grid";
pub(crate) const DIVISION: &str = "editor.grid_division";
pub(crate) const TUPLET: &str = "editor.grid_tuplet";

/// The values the menu offers, in quarter-note beats, and their names.
pub(crate) const VALUES: [(f64, &str); 7] =
    [(4.0, "1/1"), (2.0, "1/2"), (1.0, "1/4"), (0.5, "1/8"), (0.25, "1/16"), (0.125, "1/32"), (0.0625, "1/64")];
/// The divisions the menu offers by name: `n` in the time of `m`, the name, and its plural
/// in the button.
pub(crate) const DIVISIONS: [(u32, u32, &str, &str); 5] = [
    (1, 1, "Straight", ""),
    (2, 3, "Dotted", "dotted"),
    (3, 2, "Triplets", "triplets"),
    (5, 4, "Quintuplets", "quintuplets"),
    (7, 4, "Septuplets", "septuplets"),
];
/// The most a tuplet can have in either half: past that a step is under a tick of 960 a beat.
const MOST: u32 = 32;

/// The Editor's grid: a value in quarter-note beats (`None` follows the zoom), its steps
/// `n` in the time of `m`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Grid {
    pub value: Option<f64>,
    pub n: u32,
    pub m: u32,
}

impl Default for Grid {
    fn default() -> Self {
        Grid { value: None, n: 1, m: 1 }
    }
}

impl Grid {
    /// How much of the value one step is.
    pub fn factor(self) -> f64 {
        self.m as f64 / self.n as f64
    }

    /// Whether it is anything but the grid as built: following the zoom, straight.
    pub fn chosen(self) -> bool {
        self.value.is_some() || self.n != self.m
    }

    /// As kept in the view: `{"value": 0.25 or null, "division": "5:4"}`.
    pub fn to_json(self) -> Value {
        json!({ "value": self.value, "division": format!("{}:{}", self.n, self.m) })
    }

    /// As `to_json` wrote it; anything that cannot be read is the grid as built.
    pub fn read(value: &Value) -> Grid {
        let at = value.get("value").and_then(Value::as_f64).filter(|v| VALUES.iter().any(|(b, _)| b == v));
        let (n, m) = value.get("division").and_then(Value::as_str).and_then(|d| parse_division(d).ok()).unwrap_or((1, 1));
        Grid { value: at, n, m }
    }

    /// What the division adds to the value's name: nothing when straight.
    fn division_text(self) -> String {
        if self.n == self.m {
            return String::new();
        }
        match DIVISIONS.iter().find(|(n, m, _, _)| (*n, *m) == (self.n, self.m)) {
            Some((_, _, _, plural)) => format!(" {plural}"),
            None => format!(" · {}:{}", self.n, self.m),
        }
    }
}

/// The name of a value of `beats` (quarter notes): "1/16".
pub(crate) fn value_name(beats: f64) -> String {
    match VALUES.iter().find(|(b, _)| (b - beats).abs() < 1e-9) {
        Some((_, name)) => name.to_string(),
        None if beats >= 4.0 => format!("{} bars", beats / 4.0),
        None => format!("1/{}", (4.0 / beats).round()),
    }
}

/// A division as it is typed or named: "quintuplets", "5" (5 in the time of the power of
/// two below it), "7:8" (7 in the time of 8), "straight".
pub(crate) fn parse_division(text: &str) -> Result<(u32, u32), String> {
    let text = text.trim().to_lowercase();
    if let Some((n, m, _, _)) = DIVISIONS.iter().find(|(_, _, name, plural)| {
        text == name.to_lowercase()
            || (!plural.is_empty() && text == *plural)
            || text == name.to_lowercase().trim_end_matches('s')
    }) {
        return Ok((*n, *m));
    }
    let number = |s: &str| s.trim().parse::<u32>().ok().filter(|v| (1..=MOST).contains(v));
    let why = || format!("a tuplet is n (such as 5 or 7) or n:m (such as 7:8), each 1 to {MOST}");
    let (n, m) = match text.split_once(':') {
        Some((n, m)) => (number(n).ok_or_else(why)?, number(m).ok_or_else(why)?),
        None => {
            let n = number(&text).ok_or_else(why)?;
            if n < 3 || n.is_power_of_two() {
                return Err(format!("{n} alone is no tuplet: type n:m, such as {n}:3"));
            }
            (n, 1 << (31 - n.leading_zeros()))
        }
    };
    let factor = m as f64 / n as f64;
    if !(0.125..=4.0).contains(&factor) {
        return Err(format!(
            "{n} in the time of {m} is too far from the value: a step is at most 4 and at least an eighth of it"
        ));
    }
    Ok((n, m))
}

impl App {
    /// The value the Editor's grid divides, in beats: the one chosen, or the finest power of
    /// two of the beat whose steps, divided, are still 12 points apart at its zoom.
    pub(crate) fn editor_grid_value(&self) -> f64 {
        let grid = self.editor.grid;
        grid.value.unwrap_or_else(|| self.grid_at(self.editor.pps * grid.factor(), self.editor.scroll_t))
    }

    /// The editor's snap grid, beats: one step of it.
    pub fn editor_grid(&self) -> f64 {
        self.editor_grid_value() * self.editor.grid.factor()
    }

    /// What the Grid button says after "Grid: ": "auto, 1/16", "1/16 quintuplets", "1/8 · 7:8".
    pub fn editor_grid_text(&self) -> String {
        let grid = self.editor.grid;
        let auto = if grid.value.is_none() { "auto, " } else { "" };
        format!("{auto}{}{}", value_name(self.editor_grid_value()), grid.division_text())
    }

    /// The lines of the Grid button's menu: the values, then the divisions, the ones in
    /// force ticked.
    pub(crate) fn grid_lines(&self) -> Vec<(MenuItem, Value)> {
        let grid = self.editor.grid;
        let tick = |on: bool, title: &str| if on { format!("✓ {title}") } else { title.to_string() };
        let line = |id: &'static str, title: String, shortcut: Option<String>, args: Value| {
            (MenuItem::Action { id, title, shortcut, enabled: true }, args)
        };
        let now = value_name(self.grid_at(self.editor.pps * grid.factor(), self.editor.scroll_t));
        let mut lines = vec![line(
            GRID,
            tick(grid.value.is_none(), "Follows the zoom"),
            Some(format!("now {now}")),
            json!({ "value": "auto" }),
        )];
        for (beats, name) in VALUES {
            lines.push(line(GRID, tick(grid.value == Some(beats), name), None, json!({ "value": name })));
        }
        lines.push((MenuItem::Separator, Value::Null));
        for (n, m, name, _) in DIVISIONS {
            let key = (n != m).then(|| format!("{n} in the time of {m}"));
            lines.push(line(DIVISION, tick((grid.n, grid.m) == (n, m), name), key, json!({ "division": format!("{n}:{m}") })));
        }
        let other = !DIVISIONS.iter().any(|(n, m, _, _)| (*n, *m) == (grid.n, grid.m));
        let key = other.then(|| format!("{}:{}", grid.n, grid.m));
        lines.push(line(TUPLET, tick(other, "Other tuplet…"), key, Value::Null));
        lines
    }

    /// Opens the Grid button's menu under `button`.
    pub(crate) fn open_grid_menu(&mut self, button: eframe::egui::Rect) {
        self.open_context_on(eframe::egui::pos2(button.left(), button.bottom() + 2.0), Target::EditorGrid);
    }

    /// The grid's actions: they need no item.
    pub(crate) fn grid_command(&mut self, id: &str, args: &Value) {
        let mut grid = self.editor.grid;
        match id {
            GRID => {
                let value = args.get("value").and_then(Value::as_str).unwrap_or_default().trim();
                if value.eq_ignore_ascii_case("auto") {
                    grid.value = None;
                } else if let Some((beats, _)) = VALUES.iter().find(|(_, name)| *name == value) {
                    grid.value = Some(*beats);
                } else {
                    self.message = format!("“{value}” is no grid: auto, or 1/1 to 1/64");
                    return;
                }
            }
            _ => {
                let text = args.get("division").or_else(|| args.get("tuplet")).and_then(Value::as_str).unwrap_or_default();
                match parse_division(text) {
                    Ok((n, m)) => (grid.n, grid.m) = (n, m),
                    Err(why) => {
                        self.message = why;
                        return;
                    }
                }
            }
        }
        self.editor.grid = grid;
        let auto = if grid.value.is_none() { ": the finest the zoom leaves room for" } else { "" };
        self.message = format!("Grid: {}{auto}", self.editor_grid_text());
    }

    /// What the palette offers for the grid's actions.
    pub(crate) fn grid_choices(&self, id: &str, param: &str) -> Option<Vec<Choice>> {
        match (id, param) {
            (GRID, "value") => Some(
                std::iter::once(Choice::new("Follows the zoom", "auto").noted("the finest the zoom leaves 12 points for"))
                    .chain(VALUES.iter().map(|(_, name)| Choice::new(*name, *name)))
                    .collect(),
            ),
            (DIVISION, "division") => Some(
                DIVISIONS
                    .iter()
                    .map(|(n, m, name, _)| {
                        let choice = Choice::new(*name, format!("{n}:{m}"));
                        if n == m { choice } else { choice.noted(&format!("{n} in the time of {m}")) }
                    })
                    .collect(),
            ),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_division_is_read_by_name_by_number_and_as_a_ratio() {
        assert_eq!(parse_division("Quintuplets"), Ok((5, 4)));
        assert_eq!(parse_division("triplet"), Ok((3, 2)));
        assert_eq!(parse_division("straight"), Ok((1, 1)));
        assert_eq!(parse_division("5"), Ok((5, 4)));
        assert_eq!(parse_division("11"), Ok((11, 8)));
        assert_eq!(parse_division(" 7:8 "), Ok((7, 8)));
        assert!(parse_division("4").is_err(), "a power of two alone is straight, not a tuplet");
        assert!(parse_division("40").is_err());
        assert!(parse_division("1:16").is_err(), "a step sixteen times the value is too far from it");
        assert!(parse_division("swing").is_err());
    }

    #[test]
    fn a_grid_comes_back_from_the_view_and_a_bad_one_is_the_grid_as_built() {
        let grid = Grid { value: Some(0.25), n: 5, m: 4 };
        assert_eq!(Grid::read(&grid.to_json()), grid);
        assert_eq!(Grid::read(&json!({ "value": 0.3, "division": "nonsense" })), Grid::default());
        assert_eq!(Grid::read(&Value::Null), Grid::default());
    }

    #[test]
    fn values_have_their_names() {
        assert_eq!(value_name(0.25), "1/16");
        assert_eq!(value_name(4.0), "1/1");
        assert_eq!(value_name(8.0), "2 bars");
    }
}
