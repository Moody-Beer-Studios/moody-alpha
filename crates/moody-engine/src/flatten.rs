//! Flattening items (C-5): what the selected pieces of a track play, to a file that comes
//! back as one item in their place. It holds the pieces as they are heard: their levels,
//! fades, crossfades, direction and stretch; not the track's polarity, fx, fader or pan,
//! which go on acting on the new item as they did on the pieces. There is no tail.
//!
//! The outer edges are left out of the file: the fade in of the first piece and the fade
//! out of the last are the new item's own (`moody_model::Flat`), and an edge without a
//! fade gets the short ramp every edge has when the item plays, not here as well. So the
//! track plays the same before and after, to the sample.
//!
//! The file begins and ends on a frame of the timeline (`span`), and the item starts that
//! part of a frame into it: every piece is then read at the same frames of its source as
//! when the track plays, wherever between two frames it starts.

use crate::media::Media;
use crate::render::{Channels, Depth, Format, Instances, Job, Planned, Range, Settings, Source};
use moody_model::{ChannelFormat, Content, Fade, Flat, Item, ItemId, Lane, Master, OVERLAP_MIN, Project, TrackId};
use std::path::Path;

/// A fade this long changes no sample, and keeps the ramp of an edge without a fade away.
const NO_EDGE: f64 = 1e-9;

/// Why the items of `track` cannot be flattened, if they cannot.
pub fn refusal(project: &Project, track: TrackId) -> Option<String> {
    let Some(t) = project.track(track) else { return Some("the track is gone".into()) };
    let name = &t.props.name;
    if let Some(above) = project.frozen_above(track) {
        return Some(crate::freeze::with(name, &above.props.name));
    }
    t.props.freeze.is_some().then(|| format!("“{name}” is frozen: unfreeze it to flatten its items"))
}

/// The stretch of the timeline the file of `flat` holds at `rate`: from the frame at or
/// before its start to the frame at or after its end.
pub fn span(flat: &Flat, rate: u32) -> (f64, f64) {
    let rate = rate as f64;
    ((flat.start * rate + 1e-6).floor() / rate, (flat.end * rate - 1e-6).ceil() / rate)
}

/// The pieces of `flat` as the items of as few lanes as hold them without one lying over
/// another, each lane for a track of its own: put on one row again they would not always
/// be heard as they were (a piece cut short under a long crossfade would come to lie
/// inside the piece that fades out). A piece goes with the one it carries on from, so
/// that the cut between them stays without a ramp. The outer edges are left to the new
/// item.
fn layers(flat: &Flat) -> Vec<Vec<Item>> {
    let mut items: Vec<Item> = flat.pieces.iter().filter(|i| matches!(i.content, Content::Audio { .. })).cloned().collect();
    // An item heard on both sides of another is two pieces with one id.
    let mut seen: Vec<ItemId> = Vec::new();
    for item in &mut items {
        if seen.contains(&item.id) {
            item.id = ItemId::new();
        }
        seen.push(item.id);
    }
    let edge = |fade: Fade| Fade { len: NO_EDGE, ..fade };
    if let Some(first) = items.first_mut() {
        first.fade_in = edge(first.fade_in);
    }
    if let Some(last) = items.iter_mut().max_by(|a, b| a.end().total_cmp(&b.end())) {
        last.fade_out = edge(last.fade_out);
    }
    let mut layers: Vec<Vec<Item>> = Vec::new();
    for item in items {
        let free =
            |layer: &Vec<Item>| layer.iter().all(|o| o.end() <= item.start + OVERLAP_MIN || o.start >= item.end() - OVERLAP_MIN);
        let carries_on =
            |layer: &Vec<Item>| layer.iter().any(|o| (o.end() - item.start).abs() < OVERLAP_MIN && o.runs_into(&item));
        let found = (0..layers.len()).find(|n| free(&layers[*n]) && carries_on(&layers[*n]));
        match found.or_else(|| (0..layers.len()).find(|n| free(&layers[*n]))) {
            Some(n) => layers[n].push(item),
            None => layers.push(vec![item]),
        }
    }
    layers
}

/// The render of what `flat` played on `track` at `rate`, to `path`: the pieces alone, on
/// tracks at unity with no fx, as 32-bit float.
pub fn job(project: &Project, track: TrackId, flat: &Flat, path: &Path, rate: u32, media: &Media) -> Result<Job, String> {
    if let Some(why) = refusal(project, track) {
        return Err(why);
    }
    let mut alone = project.track(track).ok_or("the track is gone")?.clone();
    alone.children.clear();
    alone.automation = Default::default();
    let props = &mut alone.props;
    (props.gain_db, props.pan, props.mute, props.solo, props.phase) = (0.0, 0.0, false, false, false);
    props.fx.clear();
    props.sends.clear();
    (props.output, props.input, props.armed, props.midi_out) = (None, None, false, None);
    // The bus's own format acts on the new item as it did on the pieces.
    props.format = ChannelFormat::Stereo;
    // A track for each layer of pieces, all alike: together they play what the track did.
    let mut tracks = Vec::new();
    for (n, items) in layers(flat).into_iter().enumerate() {
        let mut layer = alone.clone();
        if n > 0 {
            layer.id = TrackId::new();
        }
        let mut lane = Lane::new("Flat");
        lane.items = items;
        layer.lanes = vec![lane];
        tracks.push(layer);
    }
    let mut solo = project.clone();
    solo.props.master = Master::default();
    // Warped pieces are planned with their counterparts in the track's edit group (D-10),
    // on whichever of its layers they are; those tracks come along, silent.
    crate::warp::set_alone(&mut solo, project, track, tracks);
    // Mono takes stay mono: their file is one channel, as the recordings were. A centred
    // mono piece on the unity track comes out of the mono mix as it went in.
    let mono = |i: &Item| i.source().and_then(|id| project.source(id)).is_some_and(|s| s.channels == 1);
    let audio = |i: &&Item| matches!(i.content, Content::Audio { .. });
    let channels = match flat.pieces.iter().filter(audio).all(mono) {
        true => Channels::Mono,
        false => Channels::Stereo,
    };
    let settings = Settings {
        format: Format::Wav,
        depth: Depth::Float32,
        rate: Some(rate),
        dither: Some(false),
        tail: Some(0.0),
        through_master: false,
        channels,
        // Made beside what plays, which goes on meanwhile.
        plugins: Instances::Own,
        ..Settings::default()
    };
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let base = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let (from, to) = span(flat, rate);
    let files = vec![Planned::audio(Source::Master, Range::Song, from, to, name, base, path.to_path_buf())];
    Ok(Job { project: solo, media: media.clone(), settings, rate, files })
}
