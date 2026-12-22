//! The click: on or off, its regions, its pattern and the click of a bar.

use super::*;

pub(super) fn actions() -> Vec<ActionDef> {
    vec![
        edit("click.toggle", "Click on or off", GLOBAL, &[], always, toggle_click),
        edit("click.add_region", "Add click region", GLOBAL, CLICK_BARS, has_tracks, add_click_region),
        edit("click.set_pattern", "Set click pattern", TIMELINE, PATTERN, has_items, set_click_pattern),
        edit("click.set_bar", "Set the click of a bar", TIMELINE, CLICK_BAR, has_items, set_click_bar),
        edit("click.reset_bar", "Give a bar back the region's click", TIMELINE, AT_BAR, has_items, |t, a| {
            let bar = bar_arg(t, a)?;
            change_bar(t, bar, |_| Ok(None))
        }),
        edit("click.reset_pitches", "Clear the pitches of a bar's clicks", TIMELINE, AT_BAR, has_items, reset_pitches),
        edit("click.spread_bar", "Every bar like this one", TIMELINE, AT_BAR, has_items, spread_bar),
    ]
}

/// The fewest bars a new click track's region covers.
pub(super) const CLICK_MIN_BARS: u32 = 64;

/// Adds a click track at the top when the project has none, with one region from the
/// start to past the end of the song; otherwise mutes or unmutes the first click track.
pub(super) fn toggle_click(t: &mut Txn, _: &Args) -> Result<(), Error> {
    let existing = t.project().tracks_flat().into_iter().map(|(track, _)| track).find(|track| track.is_click());
    if let Some(track) = existing {
        let (id, mut props) = (track.id, track.props.clone());
        props.mute = !props.mute;
        return t.apply(Op::SetTrack { id, props });
    }
    let tempo = &t.project().props.tempo;
    let song = tempo.bar_at_secs(t.project().end()).ceil() as u32;
    let len = tempo.bar_start_secs(song.max(CLICK_MIN_BARS));
    let mut track = Track::new("Click");
    track.lanes[0].items.push(Item::click(ClickPattern::default(), 0.0, len));
    let slot = TrackSlot { parent: Parent::Root, index: 0 };
    t.apply(Op::InsertTrack { slot, track })
}

/// Adds a click region on the first selected track, from the start of the cursor's bar.
pub(super) fn add_click_region(t: &mut Txn, args: &Args) -> Result<(), Error> {
    let bars = args.num("bars");
    if bars < 1.0 || bars.fract() != 0.0 || bars > 10_000.0 {
        return Err(Error::Refused("a click region is a whole number of bars, at least 1".into()));
    }
    let flat = t.project().tracks_flat();
    let track = flat.iter().map(|(track, _)| *track).find(|track| t.view.selection.tracks.contains(&track.id));
    let Some(lane) = track.map(|track| track.lanes[0].id) else {
        return Err(Error::Refused("select the track to put the click on".into()));
    };
    let tempo = &t.project().props.tempo;
    let bar = tempo.bar_at_secs(t.view.cursor).max(0.0) as u32;
    let start = tempo.bar_start_secs(bar);
    let item = Item::click(ClickPattern::default(), start, tempo.bar_start_secs(bar + bars as u32) - start);
    t.view.selection.items = [item.id].into();
    t.apply(Op::InsertItem { lane, item })
}

/// Gives the selected click regions a new pattern; other selected items are left alone.
pub(super) fn set_click_pattern(t: &mut Txn, args: &Args) -> Result<(), Error> {
    let subdivision = args.num("subdivision");
    if subdivision < 1.0 || subdivision > MAX_SUBDIVISION as f64 || subdivision.fract() != 0.0 {
        return Err(Error::Refused(format!("a beat is split into a whole number of clicks, 1 to {MAX_SUBDIVISION}")));
    }
    let sound = args.text("sound").trim();
    let sound = ClickSound::from_name(sound).ok_or_else(|| {
        let names: Vec<&str> = ClickSound::ALL.iter().map(|s| s.name()).collect();
        Error::Refused(format!("the click sounds are {}, not \"{sound}\"", names.join(", ")))
    })?;
    let accents = args.text("accents").split(',').map(str::trim).filter(|a| !a.is_empty());
    let accents = accents
        .map(|a| a.parse::<f64>().ok().filter(|level| (0.0..=1.0).contains(level)))
        .collect::<Option<Vec<f64>>>()
        .ok_or_else(|| Error::Refused("accents are levels from 0 to 1, separated by commas".into()))?;
    let pitches = pitches_arg(args)?;
    if !t.selected_items().iter().any(|p| p.item.click_pattern().is_some()) {
        return Err(Error::Refused("none of the selected items is a click region".into()));
    }
    // The bars of their own stay: they are what the region plays otherwise.
    each_item(t, |item, _| {
        if let Content::Click(old) = &mut item.content {
            let subdivision = subdivision as u32;
            let pitches = pitches.clone().unwrap_or_else(|| moody_model::resplit(&old.pitches, old.subdivision, subdivision));
            *old = ClickPattern { subdivision, accents: accents.clone(), pitches, sound, bars: old.bars.clone() };
        }
    })
}

/// The pitches an action was given, None when it was given none: a click without one is "-".
fn pitches_arg(args: &Args) -> Result<Option<Vec<Option<i8>>>, Error> {
    let text = args.text("pitches").trim();
    if text.is_empty() {
        return Ok(None);
    }
    let pitch = |p: &str| match p.trim() {
        "-" | "" => Some(None),
        p => p.parse::<i8>().ok().filter(|p| (-MAX_CLICK_PITCH..=MAX_CLICK_PITCH).contains(p)).map(Some),
    };
    let pitches = text.split(',').map(pitch).collect::<Option<Vec<_>>>().ok_or_else(|| {
        Error::Refused(format!(
            "pitches are whole semitones from -{MAX_CLICK_PITCH} to {MAX_CLICK_PITCH}, or - for none, separated by commas"
        ))
    })?;
    // All without one is as never pitched.
    Ok(Some(if pitches.iter().all(Option::is_none) { Vec::new() } else { pitches }))
}

/// Takes the pitches of a bar of the selected click regions away, its levels kept.
fn reset_pitches(t: &mut Txn, args: &Args) -> Result<(), Error> {
    let bar = bar_arg(t, args)?;
    let beats = t.project().props.tempo.signature_at_bar(bar).beats_per_bar;
    change_bar(t, bar, |pattern| {
        // One that has none is left as it is, not given a pattern of its own.
        if pattern.bar_pitches(bar, beats).iter().all(Option::is_none) {
            return Ok(pattern.bar(bar).cloned());
        }
        let (subdivision, levels) = pattern.bar_levels(bar, beats);
        Ok(Some(BarClick { bar, subdivision, levels, pitches: Vec::new() }))
    })
}

/// Makes a bar's click what the selected regions that play it play in every bar without a
/// pattern of its own.
fn spread_bar(t: &mut Txn, args: &Args) -> Result<(), Error> {
    let bar = bar_arg(t, args)?;
    let beats = t.project().props.tempo.signature_at_bar(bar).beats_per_bar;
    change_regions(t, bar, |pattern| {
        pattern.spread_bar(bar, beats);
        Ok(())
    })
}

/// Gives `bar` of the selected click regions that play it a pattern of its own, or back
/// to theirs with None (M-5). Refused when none of them plays that bar.
pub(super) fn change_bar(
    t: &mut Txn,
    bar: u32,
    own: impl Fn(&ClickPattern) -> Result<Option<BarClick>, Error>,
) -> Result<(), Error> {
    change_regions(t, bar, |pattern| {
        let own = own(pattern)?;
        pattern.set_bar(bar, own);
        Ok(())
    })
}

/// Changes the pattern of each selected click region that plays `bar`; refused when none does.
fn change_regions(t: &mut Txn, bar: u32, change: impl Fn(&mut ClickPattern) -> Result<(), Error>) -> Result<(), Error> {
    let tempo = t.project().props.tempo.clone();
    let plays = |item: &Item| {
        let (first, end) = (tempo.bar_at_secs(item.start).floor(), tempo.bar_at_secs(item.end()));
        (first..end).contains(&(bar as f64))
    };
    let regions: Vec<Item> =
        t.selected_items().iter().map(|p| p.item.clone()).filter(|i| i.click_pattern().is_some() && plays(i)).collect();
    if regions.is_empty() {
        return Err(Error::Refused(format!("none of the selected click regions plays bar {}", bar + 1)));
    }
    for mut item in regions {
        if let Content::Click(pattern) = &mut item.content {
            change(pattern)?;
        }
        t.apply(Op::SetItem(item))?;
    }
    Ok(())
}

/// Gives a bar of the selected click regions its own clicks per beat and levels.
pub(super) fn set_click_bar(t: &mut Txn, args: &Args) -> Result<(), Error> {
    let bar = bar_arg(t, args)?;
    let subdivision = args.num("subdivision");
    if subdivision < 0.0 || subdivision > MAX_SUBDIVISION as f64 || subdivision.fract() != 0.0 {
        return Err(Error::Refused(format!("a beat is split into a whole number of clicks, 1 to {MAX_SUBDIVISION}")));
    }
    let levels = args.text("levels").split(',').map(str::trim).filter(|a| !a.is_empty());
    let levels = levels
        .map(|a| a.parse::<f64>().ok().filter(|level| (0.0..=1.0).contains(level)))
        .collect::<Option<Vec<f64>>>()
        .ok_or_else(|| Error::Refused("levels are from 0 to 1, separated by commas".into()))?;
    let pitches = pitches_arg(args)?;
    let beats = t.project().props.tempo.signature_at_bar(bar).beats_per_bar;
    change_bar(t, bar, |pattern| {
        let (now, playing) = pattern.bar_levels(bar, beats);
        let sub = if subdivision == 0.0 { now } else { subdivision as u32 };
        let count = (beats * sub) as usize;
        let given = levels.len().max(pitches.as_ref().map_or(0, Vec::len));
        if given > count {
            return Err(Error::Refused(format!("bar {} has {count} clicks, not {given}", bar + 1)));
        }
        let pitches = pitches.clone().unwrap_or_else(|| moody_model::resplit(&pattern.bar_pitches(bar, beats), now, sub));
        // Without levels: those it plays now when the split stays, otherwise the default.
        let levels = match (levels.is_empty(), sub == now) {
            (false, _) => levels.clone(),
            (true, true) => playing,
            (true, false) => (0..count).map(|n| pattern.default_level(n, sub)).collect(),
        };
        Ok(Some(BarClick { bar, subdivision: sub, levels, pitches }))
    })
}
