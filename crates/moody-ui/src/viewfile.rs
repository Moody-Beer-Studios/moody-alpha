//! The view of a project, kept in `.moody/view.json` so that it opens as it was left. It
//! is not part of the document and not undoable; losing the file loses nothing else.

use moody_model::{ConversationId, EventId, FxId, ItemId, SetId, TrackId};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

/// Horizontal zoom (points per second), horizontal and vertical scroll, track height,
/// the factor of it that tracks of a height of their own have, the height of the Tempo
/// lane, the panel of the lower zone and its height, and playhead position.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ViewState {
    pub pps: f64,
    pub scroll_t: f64,
    pub scroll_y: f64,
    pub track_h: f64,
    pub tempo_h: f64,
    /// How wide the track headers are.
    pub header_w: f64,
    /// Which global lanes are shown.
    pub lanes: crate::lanes::ShownLanes,
    pub scales: BTreeMap<TrackId, f64>,
    /// The automation rows and the take rows of a height of their own, in points.
    pub auto_heights: BTreeMap<moody_model::AutoId, f64>,
    pub take_heights: BTreeMap<moody_model::LaneId, f64>,
    /// The heights of their own of the master's and the monitor's rows under the tracks, and
    /// whether each is hidden.
    pub pin_heights: [Option<f64>; 2],
    pub pins_hidden: [bool; 2],
    /// What the lower zone shows, by name ("mixer"); empty while it is closed.
    pub lower: String,
    pub lower_h: f64,
    /// The panels that live in windows of their own.
    pub windows: Vec<PanelWindow>,
    pub cursor: f64,
    /// Which tracks are shown: the hidden ones, the folded folders and the visibility set
    /// last recalled (T-10, T-8). Each user's own, as the rest of the view is.
    pub hidden: BTreeSet<TrackId>,
    pub folded: BTreeSet<TrackId>,
    /// The tracks selected.
    pub selected: BTreeSet<TrackId>,
    pub set: Option<SetId>,
    /// The arrangement chosen to play (O-4), if one is.
    pub arrangement: Option<moody_model::ArrangementId>,
    /// The time range, the one turned off, and whether the range is looped.
    pub range: Option<(f64, f64)>,
    pub range_off: Option<(f64, f64)>,
    pub looping: bool,
    /// Whether the mixer shows the path of the selection instead of the tracks shown.
    pub mixer_path: bool,
    /// What the left zone shows, by name ("inspector"); empty while it is closed.
    pub left: String,
    /// The layout chosen last, by name; empty before one was.
    pub layout: String,
    /// The tracks whose audio items the Editor opens in its Pitch view (16a); the others
    /// open in Waveform.
    pub pitch: BTreeSet<TrackId>,
    /// The Pitch view does not draw the item's sound behind its notes (its Wave chip off).
    pub no_wave: bool,
    /// The Editor's grid, chosen by hand or following the zoom.
    pub editor_grid: crate::editor::Grid,
    /// The Editor's lanes under the notes, for the tracks that show more than velocity
    /// alone: what each shows (as `editor.lane` takes it) and how high, top to bottom.
    pub editor_lanes: BTreeMap<TrackId, Vec<(String, f64)>>,
    /// The channel the Editor shows of each item that shows one, counted from 0, and
    /// whether the other channels' notes are drawn faintly behind.
    pub editor_channels: BTreeMap<ItemId, u8>,
    pub no_channel_ghosts: bool,
    /// The comments: which the list shows ("open"), whether the pins are hidden, and for
    /// each conversation the newest line about it when it was last open (what was read).
    pub comment_filter: String,
    pub comments_hidden: bool,
    pub comments_read: BTreeMap<ConversationId, EventId>,
    /// The built-ins' windows open inside the main window, bottom first, and where; and the
    /// plug-ins' editors open, and where on the screen.
    pub fx_windows: Vec<FxPlace>,
    pub editors: Vec<FxPlace>,
}

/// An fx's window that was open, and where.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FxPlace {
    pub fx: FxId,
    pub pos: Option<(f64, f64)>,
}

impl FxPlace {
    fn read(value: &Value) -> Option<FxPlace> {
        let fx = value.get("fx")?.as_str()?.parse().ok()?;
        let pos = value.get("pos").and_then(Value::as_array).and_then(|p| Some((p.first()?.as_f64()?, p.get(1)?.as_f64()?)));
        Some(FxPlace { fx, pos: pos.filter(|(x, y)| x.abs() <= 1e6 && y.abs() <= 1e6) })
    }

    fn json(&self) -> Value {
        json!({ "fx": self.fx.to_string(), "pos": self.pos.map(|(x, y)| [x, y]) })
    }
}

fn places(value: &Value, key: &str) -> Vec<FxPlace> {
    value.get(key).and_then(Value::as_array).map(|list| list.iter().filter_map(FxPlace::read).collect()).unwrap_or_default()
}

/// A panel in a window of its own: which, whether the window is shown, where it is on the
/// screen and how big.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PanelWindow {
    pub panel: String,
    pub open: bool,
    pub pos: Option<(f64, f64)>,
    pub size: (f64, f64),
}

impl From<(String, crate::panelwindow::Out)> for PanelWindow {
    fn from((panel, out): (String, crate::panelwindow::Out)) -> Self {
        let pos = out.pos.map(|p| (p.x as f64, p.y as f64));
        PanelWindow { panel, open: out.open, pos, size: (out.size.x as f64, out.size.y as f64) }
    }
}

impl PanelWindow {
    pub fn out(&self) -> crate::panelwindow::Out {
        let pos = self.pos.map(|(x, y)| eframe::egui::pos2(x as f32, y as f32));
        crate::panelwindow::Out { open: self.open, pos, size: eframe::egui::vec2(self.size.0 as f32, self.size.1 as f32) }
    }

    fn read(value: &Value) -> Option<PanelWindow> {
        let pair = |key: &str| {
            let list = value.get(key)?.as_array()?;
            Some((list.first()?.as_f64()?, list.get(1)?.as_f64()?))
        };
        let size = pair("size").filter(|(w, h)| (100.0..=20_000.0).contains(w) && (100.0..=20_000.0).contains(h))?;
        let pos = pair("pos").filter(|(x, y)| x.abs() <= 1e6 && y.abs() <= 1e6);
        Some(PanelWindow {
            panel: value.get("panel")?.as_str()?.to_string(),
            open: value.get("open").and_then(Value::as_bool).unwrap_or(false),
            pos,
            size,
        })
    }
}

/// The heights kept under `key`, by the row's id: an entry that cannot be read, or is no
/// height a row can have, is left out, and the row has its default.
fn heights<Id: std::str::FromStr + Ord>(value: &Value, key: &str) -> BTreeMap<Id, f64> {
    let entry = |(id, v): (&String, &Value)| Some((id.parse().ok()?, v.as_f64()?));
    let kept = value.get(key).and_then(Value::as_object).map(|map| map.iter().filter_map(entry).collect::<Vec<(Id, f64)>>());
    kept.unwrap_or_default().into_iter().filter(|(_, h)| h.is_finite() && (8.0..=400.0).contains(h)).collect()
}

/// The pinned rows as the file names them.
const PINS: [&str; 2] = ["master", "monitor"];

impl ViewState {
    fn in_range(&self) -> bool {
        let within = |v: f64, lo: f64, hi: f64| v.is_finite() && (lo..=hi).contains(&v);
        within(self.pps, 0.01, 20_000.0)
            && within(self.scroll_t, 0.0, 1e7)
            && within(self.scroll_y, 0.0, 1e7)
            && within(self.track_h, 16.0, 260.0)
            && within(self.tempo_h, 20.0, 240.0)
            && within(self.header_w, crate::timeline::MIN_HEADER_W as f64, crate::timeline::MAX_HEADER_W as f64)
            && within(self.lower_h, 100.0, 4000.0)
            && within(self.cursor, 0.0, 1e7)
    }

    /// Reads the file; anything missing, unreadable or out of range is `None`, silently.
    pub fn read(file: &Path) -> Option<ViewState> {
        let value: Value = serde_json::from_str(&fs::read_to_string(file).ok()?).ok()?;
        let get = |key: &str| value.get(key)?.as_f64();
        let view = ViewState {
            pps: get("pps")?,
            scroll_t: get("scroll_t")?,
            scroll_y: get("scroll_y")?,
            track_h: get("track_h")?,
            // Missing in files from before the lane could be resized: the default.
            tempo_h: get("tempo_h").unwrap_or(crate::lanes::TEMPO_H as f64),
            // Missing in files from before the headers' edge could be dragged: the default.
            header_w: get("header_w").unwrap_or(crate::timeline::HEADER_W as f64),
            // Missing in files from before the global lanes could be hidden: the default.
            lanes: value
                .get("lanes")
                .and_then(Value::as_array)
                .map(|names| crate::lanes::ShownLanes::from_names(names.iter().filter_map(Value::as_str)))
                .unwrap_or_default(),
            // Missing in files from before tracks had a height of their own; an entry that
            // cannot be read is the default height, not a reason to lose the rest.
            scales: value
                .get("track_scales")
                .and_then(Value::as_object)
                .map(|map| {
                    let entry = |(id, v): (&String, &Value)| Some((id.parse().ok()?, v.as_f64()?));
                    map.iter().filter_map(entry).filter(|(_, f)| f.is_finite() && (0.05..=20.0).contains(f)).collect()
                })
                .unwrap_or_default(),
            // Missing in files from before these rows had heights of their own.
            auto_heights: heights(&value, "auto_heights"),
            take_heights: heights(&value, "take_heights"),
            // Missing in files from before the pinned rows could be dragged or hidden: the
            // tracks' height, both shown.
            pin_heights: PINS.map(|pin| {
                let h = value.get("pin_heights")?.get(pin)?.as_f64()?;
                (crate::app::MIN_TRACK_H as f64..=crate::app::MAX_TRACK_H as f64).contains(&h).then_some(h)
            }),
            pins_hidden: PINS.map(|pin| {
                let hidden = value.get("pins_hidden").and_then(Value::as_array);
                hidden.is_some_and(|names| names.iter().any(|name| name.as_str() == Some(pin)))
            }),
            // Missing in files from before the lower zone: closed, at its default height.
            lower: value.get("lower").and_then(Value::as_str).unwrap_or_default().to_string(),
            lower_h: get("lower_h").unwrap_or(crate::mixer::LOWER_H as f64),
            // Missing in files from before a panel could leave the main window; one that
            // cannot be read is docked.
            windows: value
                .get("windows")
                .and_then(Value::as_array)
                .map(|list| list.iter().filter_map(PanelWindow::read).collect())
                .unwrap_or_default(),
            cursor: get("cursor")?,
            // Missing in files from before tracks could be hidden: all shown, none folded.
            hidden: ids(&value, "hidden"),
            folded: ids(&value, "folded"),
            // Missing in files from before the selection was kept: none selected.
            selected: ids(&value, "selected_tracks"),
            set: value.get("set").and_then(Value::as_str).and_then(|id| id.parse().ok()),
            // Missing in files from before arrangements: the timeline as it lies.
            arrangement: value.get("arrangement").and_then(Value::as_str).and_then(|id| id.parse().ok()),
            // Missing in files from before the range was kept: none, and no loop.
            range: span(&value, "range"),
            range_off: span(&value, "range_off"),
            looping: value.get("looping").and_then(Value::as_bool).unwrap_or(false),
            mixer_path: value.get("mixer_path").and_then(Value::as_bool).unwrap_or(false),
            // Missing in files from before the left zone: closed.
            left: value.get("left").and_then(Value::as_str).unwrap_or_default().to_string(),
            layout: value.get("layout").and_then(Value::as_str).unwrap_or_default().to_string(),
            // Missing in files from before the Editor took audio: every track in Waveform.
            pitch: ids(&value, "pitch_view"),
            no_wave: value.get("no_wave").and_then(Value::as_bool).unwrap_or(false),
            // Missing in files from before the grid was chosen: it follows the zoom.
            editor_grid: value.get("editor_grid").map(crate::editor::Grid::read).unwrap_or_default(),
            // Missing in files from before there were lanes to choose: velocity alone. A lane
            // that cannot be read is left out; a track left with none has velocity.
            editor_lanes: value
                .get("editor_lanes")
                .and_then(Value::as_object)
                .map(|map| {
                    let lane = |v: &Value| {
                        let pair = v.as_array()?;
                        let h = pair.get(1)?.as_f64().filter(|h| (16.0..=400.0).contains(h))?;
                        Some((pair.first()?.as_str()?.to_string(), h))
                    };
                    let entry = |(id, v): (&String, &Value)| {
                        let lanes: Vec<_> = v.as_array()?.iter().filter_map(lane).collect();
                        Some((id.parse().ok()?, lanes)).filter(|(_, l): &(TrackId, Vec<_>)| !l.is_empty())
                    };
                    map.iter().filter_map(entry).collect()
                })
                .unwrap_or_default(),
            // Missing in files from before a channel could be shown alone: all of them.
            editor_channels: value
                .get("editor_channels")
                .and_then(Value::as_object)
                .map(|map| {
                    let entry = |(id, v): (&String, &Value)| Some((id.parse().ok()?, u8::try_from(v.as_u64()?).ok()?));
                    map.iter().filter_map(entry).filter(|(_, ch)| *ch < 16).collect()
                })
                .unwrap_or_default(),
            no_channel_ghosts: value.get("no_channel_ghosts").and_then(Value::as_bool).unwrap_or(false),
            // Missing in files from before the list of comments: open ones, shown, none read.
            comment_filter: value.get("comment_filter").and_then(Value::as_str).unwrap_or_default().to_string(),
            comments_hidden: value.get("comments_hidden").and_then(Value::as_bool).unwrap_or(false),
            comments_read: value
                .get("comments_read")
                .and_then(Value::as_object)
                .map(|map| {
                    let entry = |(id, v): (&String, &Value)| Some((id.parse().ok()?, v.as_str()?.parse().ok()?));
                    map.iter().filter_map(entry).collect()
                })
                .unwrap_or_default(),
            // Missing in files from before fx windows were kept: none open.
            fx_windows: places(&value, "fx_windows"),
            editors: places(&value, "editors"),
        };
        view.in_range().then_some(view)
    }

    /// Best effort: a view that cannot be kept is not worth a message.
    pub fn write(&self, file: &Path) {
        let scales: BTreeMap<String, f64> = self.scales.iter().map(|(id, f)| (id.to_string(), *f)).collect();
        let windows: Vec<Value> = self
            .windows
            .iter()
            .map(|w| json!({ "panel": w.panel, "open": w.open, "pos": w.pos.map(|(x, y)| [x, y]), "size": [w.size.0, w.size.1] }))
            .collect();
        let heights = |of: Vec<(String, f64)>| of.into_iter().collect::<BTreeMap<String, f64>>();
        let auto_heights = heights(self.auto_heights.iter().map(|(id, h)| (id.to_string(), *h)).collect());
        let take_heights = heights(self.take_heights.iter().map(|(id, h)| (id.to_string(), *h)).collect());
        let pin_heights: BTreeMap<&str, f64> =
            PINS.into_iter().zip(self.pin_heights).filter_map(|(pin, h)| Some((pin, h?))).collect();
        let pins_hidden: Vec<&str> =
            PINS.into_iter().zip(self.pins_hidden).filter_map(|(pin, hidden)| hidden.then_some(pin)).collect();
        let text = json!({
            "pps": self.pps, "scroll_t": self.scroll_t, "scroll_y": self.scroll_y,
            "track_h": self.track_h, "tempo_h": self.tempo_h, "header_w": self.header_w, "lanes": self.lanes.names(), "track_scales": scales,
            "auto_heights": auto_heights, "take_heights": take_heights,
            "pin_heights": pin_heights, "pins_hidden": pins_hidden,
            "lower": self.lower, "lower_h": self.lower_h, "cursor": self.cursor,
            "hidden": self.hidden.iter().map(TrackId::to_string).collect::<Vec<_>>(),
            "folded": self.folded.iter().map(TrackId::to_string).collect::<Vec<_>>(),
            "selected_tracks": self.selected.iter().map(TrackId::to_string).collect::<Vec<_>>(),
            "set": self.set.map(|id| id.to_string()),
            "arrangement": self.arrangement.map(|id| id.to_string()),
            "range": self.range.map(|(a, b)| [a, b]), "range_off": self.range_off.map(|(a, b)| [a, b]),
            "looping": self.looping, "mixer_path": self.mixer_path, "windows": windows, "left": self.left, "layout": self.layout,
            "pitch_view": self.pitch.iter().map(TrackId::to_string).collect::<Vec<_>>(),
            "no_wave": self.no_wave, "editor_grid": self.editor_grid.to_json(),
            "editor_lanes": self.editor_lanes.iter().map(|(id, lanes)| {
                (id.to_string(), lanes.iter().map(|(shows, h)| json!([shows, h])).collect::<Vec<_>>())
            }).collect::<BTreeMap<_, _>>(),
            "editor_channels": self.editor_channels.iter().map(|(id, ch)| (id.to_string(), *ch)).collect::<BTreeMap<_, _>>(),
            "no_channel_ghosts": self.no_channel_ghosts,
            "comment_filter": self.comment_filter, "comments_hidden": self.comments_hidden,
            "comments_read": self.comments_read.iter().map(|(c, e)| (c.to_string(), e.to_string())).collect::<BTreeMap<_, _>>(),
            "fx_windows": self.fx_windows.iter().map(FxPlace::json).collect::<Vec<_>>(),
            "editors": self.editors.iter().map(FxPlace::json).collect::<Vec<_>>(),
        });
        if let Some(dir) = file.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let _ = fs::write(file, text.to_string());
    }
}

/// The track ids listed under `key`; one that cannot be read is left out.
fn ids(value: &Value, key: &str) -> BTreeSet<TrackId> {
    let list = value.get(key).and_then(Value::as_array);
    list.map(|list| list.iter().filter_map(|id| id.as_str()?.parse().ok()).collect()).unwrap_or_default()
}

/// The range under `key`: two times, the start before the end; anything else is none.
fn span(value: &Value, key: &str) -> Option<(f64, f64)> {
    let ends = value.get(key)?.as_array()?;
    let (a, b) = (ends.first()?.as_f64()?, ends.get(1)?.as_f64()?);
    (ends.len() == 2 && a >= 0.0 && a < b && b <= 1e7).then_some((a, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_view_comes_back_and_a_bad_file_is_ignored() {
        let dir = std::env::temp_dir().join(format!("moody-viewfile-{}", std::process::id()));
        let file = dir.join(".moody").join("view.json");
        let scales = BTreeMap::from([(TrackId::new(), 1.5)]);
        let (lower, lower_h) = ("mixer".to_string(), 420.0);
        let view = ViewState {
            pps: 120.0,
            scroll_t: 3.5,
            scroll_y: 10.0,
            track_h: 90.0,
            tempo_h: 120.0,
            header_w: 320.0,
            lanes: crate::lanes::ShownLanes::from_names(["key", "tempo"]),
            scales,
            auto_heights: BTreeMap::from([(moody_model::AutoId::new(), 96.0)]),
            take_heights: BTreeMap::from([(moody_model::LaneId::new(), 18.0)]),
            pin_heights: [None, Some(68.0)],
            pins_hidden: [true, false],
            lower,
            lower_h,
            windows: vec![
                PanelWindow { panel: "mixer".into(), open: true, pos: Some((-1200.0, 80.0)), size: (1100.0, 440.0) },
                PanelWindow { panel: "editor".into(), open: false, pos: None, size: (900.0, 500.0) },
            ],
            cursor: 2.0,
            hidden: [TrackId::new(), TrackId::new()].into(),
            folded: [TrackId::new()].into(),
            selected: [TrackId::new(), TrackId::new()].into(),
            set: Some(SetId::new()),
            arrangement: Some(moody_model::ArrangementId::new()),
            range: Some((1.0, 5.0)),
            range_off: Some((2.0, 3.0)),
            looping: true,
            mixer_path: true,
            left: "inspector".into(),
            layout: "Edit".into(),
            pitch: [TrackId::new()].into(),
            no_wave: true,
            editor_grid: crate::editor::Grid { value: Some(0.5), n: 3, m: 2 },
            editor_lanes: [(TrackId::new(), vec![("velocity".to_string(), 48.0), ("cc1".to_string(), 90.0)])].into(),
            editor_channels: [(ItemId::new(), 9)].into(),
            no_channel_ghosts: true,
            comment_filter: "all".into(),
            comments_hidden: true,
            comments_read: [(ConversationId::new(), EventId::new())].into(),
            fx_windows: vec![FxPlace { fx: FxId::new(), pos: Some((40.0, 60.0)) }],
            editors: vec![FxPlace { fx: FxId::new(), pos: Some((-300.0, 200.0)) }, FxPlace { fx: FxId::new(), pos: None }],
        };
        view.write(&file);
        assert_eq!(ViewState::read(&file), Some(view.clone()));

        // A file from before tracks had heights of their own has none; bad entries go.
        let id = TrackId::new();
        let old = r#"{"pps":120,"scroll_t":0,"scroll_y":0,"track_h":72,"cursor":0}"#;
        fs::write(&file, old).unwrap();
        assert_eq!(ViewState::read(&file).map(|v| (v.scales, v.tempo_h)), Some((BTreeMap::new(), crate::lanes::TEMPO_H as f64)));
        assert_eq!(ViewState::read(&file).map(|v| (v.lower, v.lower_h)), Some((String::new(), crate::mixer::LOWER_H as f64)));
        assert_eq!(ViewState::read(&file).map(|v| v.left), Some(String::new()), "a file from before the left zone has it closed");
        let lanes = ViewState::read(&file).map(|v| v.lanes);
        assert_eq!(lanes, Some(Default::default()), "a file from before hiding the global lanes shows all but Key");
        let pins = ViewState::read(&file).map(|v| (v.pin_heights, v.pins_hidden));
        assert_eq!(pins, Some(([None; 2], [false; 2])), "a file from before the pinned rows could be hidden shows both");
        let shown = ViewState::read(&file).map(|v| (v.hidden.is_empty(), v.folded.is_empty(), v.selected.is_empty(), v.set));
        assert_eq!(shown, Some((true, true, true, None)), "a file from before hiding shows everything");
        let mixed = format!(
            r#"{{"pps":120,"scroll_t":0,"scroll_y":0,"track_h":72,"cursor":0,"track_scales":{{"{id}":2.0,"x":1.5,"{}":-3}}}}"#,
            TrackId::new()
        );
        fs::write(&file, mixed).unwrap();
        assert_eq!(ViewState::read(&file).map(|v| v.scales), Some(BTreeMap::from([(id, 2.0)])));

        for bad in ["", "not json", "{}", r#"{"pps":-1,"scroll_t":0,"scroll_y":0,"track_h":72,"cursor":0}"#] {
            fs::write(&file, bad).unwrap();
            assert_eq!(ViewState::read(&file), None, "{bad:?}");
        }
        assert_eq!(ViewState::read(&dir.join("missing.json")), None);
        let _ = fs::remove_dir_all(dir);
    }
}
