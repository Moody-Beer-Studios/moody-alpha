use moody_model::*;

fn source(secs: u64) -> Source {
    Source {
        id: SourceId::new(),
        path: "audio/guitar.wav".into(),
        hash: "abc".into(),
        rate: 44_100,
        channels: 2,
        frames: secs * 44_100,
    }
}

/// A project with one source, a folder track holding one child, and two items on the child.
fn sample() -> (Project, Vec<Op>) {
    let mut p = Project::new();
    let root = Parent::Root;
    let src = source(10);
    let folder = Track::new("Guitars");
    let mut child = Track::new("Left");
    child.props.colour = Some(Colour(0x33, 0x99, 0xff));
    child.props.input = Some(Input { first: 7, count: 1 });
    let lane = child.lanes[0].id;
    let mut second = Item::new(src.id, 5.0, 2.0, 3.0);
    second.name = Some("Chorus".into());
    let ops = vec![
        Op::SetRecordRate(Some(48_000)),
        Op::AddSource(src.clone()),
        Op::InsertTrack { slot: TrackSlot { parent: root, index: 0 }, track: folder.clone() },
        Op::InsertTrack { slot: TrackSlot { parent: Parent::Track(folder.id), index: 0 }, track: child },
        Op::InsertItem { lane, item: second },
        Op::InsertItem { lane, item: Item::new(src.id, 1.0, 2.0, 0.0) },
    ];
    let mut inverses = Vec::new();
    for op in ops {
        inverses.push(op.apply(&mut p).unwrap());
    }
    (p, inverses)
}

#[test]
fn json_round_trip_is_exact_and_stable() {
    let (p, _) = sample();
    let text = p.to_json();
    let back = Project::from_json(&text).unwrap();
    assert_eq!(back, p);
    assert_eq!(back.to_json(), text);
    assert!(text.contains("\"colour\": \"#3399ff\""));
    assert!(text.ends_with("}\n"));
}

#[test]
fn newer_formats_and_nonsense_are_refused() {
    let (p, _) = sample();
    let newer = p.to_json().replacen(&format!("\"format\": {FORMAT}"), &format!("\"format\": {}", FORMAT + 1), 1);
    assert!(matches!(Project::from_json(&newer), Err(Error::Format(why)) if why.contains("newer")));
    assert!(matches!(Project::from_json(&newer.replacen("\"format\"", "\"formats\"", 1)), Err(Error::Format(_))));
    assert!(matches!(Project::from_json("not json"), Err(Error::Format(_))));
}

/// A document as format 4 wrote it: the timeline in a list of compositions.
const FORMAT_4: &str = r##"{
  "format": 4,
  "record_rate": null,
  "sources": [],
  "compositions": [
    {
      "id": "019a7000-0000-7000-8000-000000000002",
      "name": "Main",
      "tempo": {
        "points": [{ "beat": 0.0, "bpm": 96.0, "ramp": false }],
        "signatures": [{ "bar": 0, "beats_per_bar": 6, "beat_unit": 8 }]
      },
      "tracks": []
    }
  ]
}
"##;

#[test]
fn a_document_from_before_one_timeline_is_refused_in_words() {
    let Err(Error::Format(why)) = Project::from_json(FORMAT_4) else { panic!("it was read") };
    assert_eq!(why, "it is in format 4, from before takes were lanes without a comp; this Moody reads format 6 and later");
    // Not by its shape alone: the format says so first, whatever is in it.
    let flat = Project::new().to_json().replacen(&format!("\"format\": {FORMAT}"), "\"format\": 4", 1);
    assert!(matches!(Project::from_json(&flat), Err(Error::Format(why)) if why.contains("format 4")));
    // And the old shape under the new number is not opened as an empty project.
    let relabelled = FORMAT_4.replacen("\"format\": 4", &format!("\"format\": {FORMAT}"), 1);
    assert!(matches!(Project::from_json(&relabelled), Err(Error::Format(why)) if why.contains("missing field")));
    assert_eq!(Project::from_json_reporting(&Project::new().to_json()).unwrap().1, None, "nothing to migrate");
}

#[test]
fn inverses_restore_the_project_exactly() {
    let empty = Project::new();
    let (mut p, inverses) = sample();
    let full = p.clone();
    let mut redo = Vec::new();
    for op in inverses.into_iter().rev() {
        redo.push(op.apply(&mut p).unwrap());
    }
    assert_eq!(p.sources, empty.sources);
    assert!(p.tracks.is_empty());
    assert_eq!(p.record_rate, None);
    for op in redo.into_iter().rev() {
        op.apply(&mut p).unwrap();
    }
    assert_eq!(p, full);
}

#[test]
fn items_stay_sorted_by_start() {
    let (mut p, _) = sample();
    let before = p.clone();
    let child = &p.tracks[0].children[0];
    let starts: Vec<f64> = child.items().map(|i| i.start).collect();
    assert_eq!(starts, [1.0, 5.0]);
    let mut first = child.lanes[0].items[0].clone();
    first.start = 8.0;
    let undo = Op::SetItem(first).apply(&mut p).unwrap();
    let starts: Vec<f64> = p.tracks[0].children[0].items().map(|i| i.start).collect();
    assert_eq!(starts, [5.0, 8.0]);
    undo.apply(&mut p).unwrap();
    assert_eq!(p, before);
}

#[test]
fn removing_a_track_takes_its_children_and_comes_back_whole() {
    let (mut p, _) = sample();
    let before = p.clone();
    let folder = p.tracks[0].id;
    let item = p.tracks[0].children[0].lanes[0].items[0].id;
    let undo = Op::RemoveTrack(folder).apply(&mut p).unwrap();
    assert!(p.all_tracks().is_empty());
    assert!(p.item(item).is_none());
    undo.apply(&mut p).unwrap();
    assert_eq!(p, before);
}

#[test]
fn bad_edits_fail_and_change_nothing() {
    let (mut p, _) = sample();
    let before = p.clone();
    let lane = p.tracks[0].children[0].lanes[0].id;
    let src = p.sources[0].id;
    let existing = p.tracks[0].children[0].lanes[0].items[0].clone();

    let unknown_source = Item::new(SourceId::new(), 0.0, 1.0, 0.0);
    let mut negative = Item::new(src, -1.0, 1.0, 0.0);
    let mut fades = Item::new(src, 0.0, 1.0, 0.0);
    fades.fade_in.len = 0.8;
    fades.fade_out.len = 0.8;
    let bad = [
        Op::InsertItem { lane, item: unknown_source },
        Op::InsertItem { lane, item: negative.clone() },
        Op::InsertItem { lane, item: fades },
        Op::InsertItem { lane, item: existing },
        Op::InsertItem { lane: LaneId::new(), item: Item::new(src, 0.0, 1.0, 0.0) },
        Op::RemoveItem(ItemId::new()),
        Op::RemoveTrack(TrackId::new()),
        Op::RemoveSource(src),
        Op::SetRecordRate(Some(0)),
        Op::InsertTrack { slot: TrackSlot { parent: Parent::Track(TrackId::new()), index: 0 }, track: Track::new("x") },
        Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index: 9 }, track: Track::new("x") },
    ];
    for op in bad {
        let shown = format!("{op:?}");
        assert!(op.apply(&mut p).is_err(), "{shown} should fail");
        assert_eq!(p, before, "{shown} changed the project");
    }
    negative.start = f64::NAN;
    assert!(Op::InsertItem { lane, item: negative }.apply(&mut p).is_err());
}

#[test]
fn split_keeps_the_audio_in_place() {
    let src = SourceId::new();
    let mut item = Item::new(src, 10.0, 4.0, 1.5);
    item.fade_in.len = 0.5;
    item.fade_out.len = 3.0;
    let (left, right) = item.split_at(11.0);
    assert_eq!((left.start, left.len, left.offset().unwrap()), (10.0, 1.0, 1.5));
    assert_eq!((right.start, right.len, right.offset().unwrap()), (11.0, 3.0, 2.5));
    assert_eq!(left.id, item.id);
    assert_ne!(right.id, item.id);
    // The cut edges have no fade, and the outer fades are kept as far as they fit.
    assert_eq!((left.fade_in.len, left.fade_out.len), (0.5, 0.0));
    assert_eq!((right.fade_in.len, right.fade_out.len), (0.0, 3.0));
    assert!(!item.can_split_at(10.0) && !item.can_split_at(14.0) && item.can_split_at(12.0));
}

#[test]
fn trim_stops_at_the_ends_of_the_source() {
    let item = Item::new(SourceId::new(), 10.0, 4.0, 1.5);
    // A 6 s source: 1.5 s available before the item, 0.5 s after.
    let out = item.trimmed(6.0, 0.0, 100.0);
    assert_eq!((out.start, out.offset().unwrap(), out.end()), (8.5, 0.0, 14.5));
    let inward = item.trimmed(6.0, 11.0, 12.0);
    assert_eq!((inward.start, inward.offset().unwrap(), inward.len), (11.0, 2.5, 1.0));
    // Edges cannot cross.
    let crossed = item.trimmed(6.0, 20.0, 14.0);
    assert!((crossed.len - MIN_ITEM_LEN).abs() < 1e-9 && crossed.end() == 14.0);
    // An item near the timeline start cannot be trimmed to before zero.
    let early = Item::new(SourceId::new(), 0.5, 1.0, 2.0).trimmed(6.0, -5.0, 1.5);
    assert_eq!((early.start, early.offset().unwrap()), (0.0, 1.5));
}

/// 120 bpm in 4/4 with a change to 60 bpm at bar 3, and a click region on it.
fn click_project() -> (Project, LaneId, Item) {
    let mut p = Project::new();
    let root = Parent::Root;
    let mut props = p.props.clone();
    props.tempo.set_point(TempoPoint::new(8.0, 60.0, false)).unwrap();
    Op::SetProject { props }.apply(&mut p).unwrap();
    let track = Track::new("Click");
    let lane = track.lanes[0].id;
    Op::InsertTrack { slot: TrackSlot { parent: root, index: 0 }, track }.apply(&mut p).unwrap();
    let item = Item::click(ClickPattern::default(), 1.0, 4.0);
    Op::InsertItem { lane, item: item.clone() }.apply(&mut p).unwrap();
    (p, lane, item)
}

#[test]
fn clicks_fall_on_the_beats_of_the_tempo_map() {
    let (p, _, item) = click_project();
    let tempo = &p.props.tempo;
    let pattern = item.click_pattern().unwrap();
    let clicks = pattern.clicks(tempo, 0.0, 6.0);
    let times: Vec<f64> = clicks.iter().map(|c| c.secs).collect();
    // Two bars at 0.5 s a beat, then 1 s a beat.
    assert_eq!(times, [0.0, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0, 3.5, 4.0, 5.0]);
    let levels: Vec<f64> = clicks.iter().take(5).map(|c| c.level).collect();
    assert_eq!(levels, [1.0, 0.6, 0.6, 0.6, 1.0]);
    assert!(clicks[0].accent && !clicks[1].accent);

    let eighths = ClickPattern { subdivision: 2, ..pattern.clone() };
    let clicks = eighths.clicks(tempo, 0.2, 1.1);
    let found: Vec<(f64, f64)> = clicks.iter().map(|c| (c.secs, c.level)).collect();
    assert_eq!(found, [(0.25, 0.3), (0.5, 0.6), (0.75, 0.3), (1.0, 0.6)]);

    let accents = ClickPattern { accents: vec![1.0, 0.0, 0.5], ..pattern.clone() };
    let levels: Vec<f64> = accents.clicks(tempo, 0.0, 2.5).iter().map(|c| c.level).collect();
    assert_eq!(levels, [1.0, 0.0, 0.5, 1.0, 1.0], "the accents start again with each bar");

    // Where each click falls in its bar, for drawing to thin them out.
    let clicks = ClickPattern { subdivision: 2, ..pattern.clone() }.clicks(tempo, 0.0, 4.5);
    let places: Vec<(u32, bool, bool)> = clicks.iter().map(|c| (c.bar, c.beat, c.downbeat)).collect();
    assert_eq!(&places[..3], [(0, true, true), (0, false, false), (0, true, false)]);
    assert_eq!(places.iter().filter(|p| p.2).map(|p| p.0).collect::<Vec<_>>(), [0, 1, 2], "a bar start per bar");
}

#[test]
fn bars_of_their_own_are_written_only_when_there_are_some_and_checked_when_read() {
    let (mut p, _, item) = click_project();
    assert!(!p.to_json().contains("\"bars\""), "a pattern without them reads as before");
    let mut changed = item.clone();
    let Content::Click(pattern) = &mut changed.content else { unreachable!() };
    pattern.set_bar(1, Some(BarClick { bar: 1, subdivision: 2, levels: vec![1.0, 0.0], ..BarClick::default() }));
    assert_eq!(pattern.bar_levels(1, 4), (2, vec![1.0, 0.0, 0.6, 0.3, 0.6, 0.3, 0.6, 0.3]));
    assert_eq!(pattern.bar_levels(0, 3), (1, vec![1.0, 0.6, 0.6]));
    Op::SetItem(changed.clone()).apply(&mut p).unwrap();
    let text = p.to_json();
    assert!(text.contains("\"bars\""));
    assert_eq!(Project::from_json(&text).unwrap(), p);

    let Content::Click(pattern) = &mut changed.content else { unreachable!() };
    pattern.bars.push(BarClick { bar: 0, subdivision: 1, levels: vec![], ..BarClick::default() });
    assert!(Op::SetItem(changed.clone()).apply(&mut p).is_err(), "out of order");
    let Content::Click(pattern) = &mut changed.content else { unreachable!() };
    pattern.bars = vec![BarClick { bar: 4, subdivision: 0, levels: vec![], ..BarClick::default() }];
    assert!(Op::SetItem(changed).apply(&mut p).is_err(), "no clicks a beat");
}

#[test]
fn a_click_region_has_no_source_and_trims_outward_freely() {
    let (mut p, lane, item) = click_project();
    assert_eq!((item.source(), item.offset()), (None, None));
    let wide = item.trimmed(0.0, -3.0, 600.0);
    assert_eq!((wide.start, wide.end()), (0.0, 600.0));
    let (left, right) = item.split_at(2.0);
    assert_eq!((&left.content, &right.content), (&item.content, &item.content));
    assert_eq!((right.start, right.len), (2.0, 3.0));

    let text = p.to_json();
    assert!(text.contains("\"click\": {") && text.contains("\"sound\": \"beep\""), "{text}");
    assert_eq!(Project::from_json(&text).unwrap(), p);

    let before = p.clone();
    for pattern in [
        ClickPattern { subdivision: 0, ..ClickPattern::default() },
        ClickPattern { accents: vec![1.5], ..ClickPattern::default() },
    ] {
        assert!(Op::InsertItem { lane, item: Item::click(pattern, 0.0, 1.0) }.apply(&mut p).is_err());
    }
    assert_eq!(p, before);
}

#[test]
fn a_logarithmic_fade_is_silent_at_its_start_full_at_its_end_and_rises_steadily() {
    let gain = |x: f64| FadeShape::Logarithmic.gain(x);
    assert_eq!((gain(0.0), gain(1.0)), (0.0, 1.0), "exactly, so that nothing clicks and nothing is lost");
    assert_eq!((gain(-1.0), gain(2.0)), (0.0, 1.0), "outside the fade it is clamped");
    let mut last = 0.0;
    for n in 1..=1000 {
        let g = gain(n as f64 / 1000.0);
        assert!(g > last && g <= 1.0, "it rises all the way: {last} then {g}");
        last = g;
    }
}

#[test]
fn a_logarithmic_fade_changes_loudness_evenly() {
    let db = |x: f64| 20.0 * FadeShape::Logarithmic.gain(x).log10();
    // 60 dB over the whole fade, so 15 dB per quarter; only the last stretch to silence is
    // bent, to reach zero exactly.
    for x in [0.5, 0.6, 0.7, 0.75] {
        let step = db(x + 0.25) - db(x);
        assert!((step - 15.0).abs() < 0.3, "from {x}: {step} dB");
    }
    assert!((db(0.5) + 30.0).abs() < 0.3, "half way is about 30 dB down");
    assert!(FadeShape::Linear.gain(0.5) == 0.5 && (FadeShape::EqualPower.gain(0.5) - 0.5f64.sqrt()).abs() < 1e-12);
}

#[test]
fn a_fade_stored_without_a_shape_is_equal_power_and_the_stored_shapes_are_kept() {
    let old: Fade = serde_json::from_str(r#"{ "len": 0.5 }"#).unwrap();
    assert_eq!(old, Fade { len: 0.5, shape: FadeShape::EqualPower, ..Default::default() });
    for shape in ALL_SHAPES {
        let fade = Fade { len: 0.25, shape, ..Default::default() };
        let text = serde_json::to_string(&fade).unwrap();
        assert!(text.contains(shape.name()), "the shape is always written: {text}");
        assert_eq!(serde_json::from_str::<Fade>(&text).unwrap(), fade);
        assert_eq!(FadeShape::from_name(shape.name()), Some(shape));
    }
    assert_eq!(serde_json::to_string(&FadeShape::Logarithmic).unwrap(), "\"logarithmic\"");
    assert_eq!(Fade::default().shape, FadeShape::EqualPower, "what a file without one meant");
    assert_eq!(FadeShape::ITEM, FadeShape::Logarithmic);
}

#[test]
fn double_clicking_goes_round_logarithmic_equal_power_linear_s_curve() {
    let mut shape = FadeShape::Logarithmic;
    let mut seen = vec![];
    for _ in 0..4 {
        shape = shape.next();
        seen.push(shape);
    }
    assert_eq!(seen, [FadeShape::EqualPower, FadeShape::Linear, FadeShape::SCurve, FadeShape::Logarithmic]);
}

const ALL_SHAPES: [FadeShape; 4] = [FadeShape::Linear, FadeShape::EqualPower, FadeShape::Logarithmic, FadeShape::SCurve];

#[test]
fn a_fade_is_silent_at_its_start_full_at_its_end_and_never_falls_at_any_bend() {
    for shape in ALL_SHAPES {
        for bend in [-1.0, -0.5, 0.0, 0.5, 1.0] {
            let fade = Fade { len: 1.0, shape, bend };
            assert_eq!((fade.gain(0.0), fade.gain(-1.0)), (0.0, 0.0), "{shape:?} at {bend}");
            assert_eq!((fade.gain(1.0), fade.gain(2.0)), (1.0, 1.0), "{shape:?} at {bend}");
            let mut last = 0.0;
            for n in 0..=1000 {
                let g = fade.gain(n as f64 / 1000.0);
                assert!(g >= last && (0.0..=1.0).contains(&g), "{shape:?} at {bend}: {g} after {last}");
                last = g;
            }
        }
    }
}

#[test]
fn a_fade_with_no_bend_is_its_shape_exactly_and_a_bend_moves_it_the_way_it_says() {
    for shape in ALL_SHAPES {
        for n in 0..=100 {
            let x = n as f64 / 100.0;
            assert_eq!(Fade { len: 1.0, shape, bend: 0.0 }.gain(x).to_bits(), shape.gain(x).to_bits(), "{shape:?} at {x}");
        }
    }
    for shape in [FadeShape::Linear, FadeShape::EqualPower, FadeShape::Logarithmic] {
        let at = |bend| Fade { len: 1.0, shape, bend }.gain(0.5);
        assert!(at(0.5) > at(0.0) && at(0.0) > at(-0.5), "{shape:?}: positive rises sooner");
    }
    let s = |bend| Fade { len: 1.0, shape: FadeShape::SCurve, bend }.gain(0.25);
    assert!(s(1.0) < s(0.0) && s(0.0) < s(-1.0), "a larger bend eases in for longer");
    assert!((s(-1.0) - 0.25).abs() < 1e-12, "the lowest bend is a straight line");
}

#[test]
fn a_bend_is_written_only_when_there_is_one_and_a_file_without_it_reads_as_none() {
    let plain = serde_json::to_string(&Fade { len: 0.5, shape: FadeShape::Linear, bend: 0.0 }).unwrap();
    assert!(!plain.contains("bend"), "{plain}");
    assert_eq!(serde_json::from_str::<Fade>(&plain).unwrap().bend, 0.0);
    let bent = Fade { len: 0.5, shape: FadeShape::SCurve, bend: -0.25 };
    let text = serde_json::to_string(&bent).unwrap();
    assert!(text.contains("\"bend\"") && text.contains("s_curve"), "{text}");
    assert_eq!(serde_json::from_str::<Fade>(&text).unwrap(), bent);
}

#[test]
fn reapers_fades_are_the_curves_reaper_renders() {
    // (shape, Reaper's curvature of a fade-in, x, gain), read from a 24-bit render of a
    // steady signal by Reaper 7.85 (`tools/reaper_fades.py`).
    let measured = [
        (FadeShape::ReaperLinear, 0.0, 0.25, 0.25),
        (FadeShape::ReaperLinear, 0.5, 0.5, 0.28125),
        (FadeShape::ReaperLinear, -1.0, 0.1, 0.3439),
        (FadeShape::ReaperFastStart, 0.0, 0.25, 0.4375),
        (FadeShape::ReaperFastStart, -1.0, 0.05, 0.58015),
        (FadeShape::ReaperFastStart, -0.5, 0.1, 0.47234),
        (FadeShape::ReaperFastStart, 1.0, 0.5, 0.0625),
        (FadeShape::ReaperSlowStart, 1.0, 0.25, 0.0625),
        (FadeShape::ReaperSlowStart, -0.5, 0.5, 0.625),
        (FadeShape::ReaperSCurve, 0.0, 0.25, 0.15625),
        (FadeShape::ReaperSCurve, 1.0, 0.5, 0.17221),
        (FadeShape::ReaperSCurve, 0.5, 0.25, 0.07471),
        (FadeShape::ReaperSCurve, -1.0, 0.2, 0.37002),
        (FadeShape::ReaperSteep, 0.0, 0.3, 0.0648),
        (FadeShape::ReaperSteep, 1.0, 0.75, 0.32805),
        (FadeShape::ReaperSteep, -1.0, 0.1, 0.0648),
        (FadeShape::ReaperEqualPower, 0.0, 0.5, 0.70976),
        (FadeShape::ReaperEqualPower, 0.5, 0.5, 0.38613),
        (FadeShape::ReaperEqualPower, 1.0, 0.9, 0.6561),
        (FadeShape::ReaperEqualPower, -0.5, 0.1, 0.56951),
    ];
    for (shape, curvature, x, gain) in measured {
        // A fade-in's bend is the curvature negated: positive rises sooner here.
        let fade = Fade { len: 1.0, shape, bend: -curvature };
        assert!((fade.gain(x) - gain).abs() < 1e-5, "{shape:?} at curvature {curvature}, x {x}: {} is not {gain}", fade.gain(x));
    }
}

#[test]
fn reapers_fades_keep_their_ends_and_rise_whatever_the_bend() {
    for shape in FadeShape::ALL.into_iter().filter(|s| s.name().starts_with("reaper_")) {
        for bend in [-1.0, -0.6, -0.01, 0.0, 0.3, 1.0] {
            let fade = Fade { len: 1.0, shape, bend };
            assert_eq!((fade.gain(0.0), fade.gain(1.0)), (0.0, 1.0), "{shape:?} bent {bend}");
            let gains: Vec<f64> = (0..=200).map(|i| fade.gain(i as f64 / 200.0)).collect();
            assert!(gains.windows(2).all(|w| w[1] >= w[0] - 1e-12), "{shape:?} bent {bend} falls somewhere");
            assert!(gains.iter().all(|g| (0.0..=1.0).contains(g)), "{shape:?} bent {bend} leaves 0 to 1");
        }
        assert_eq!(FadeShape::from_name(shape.name()), Some(shape));
        assert_eq!(shape.next(), FadeShape::Logarithmic, "a double click brings it into Moody's round");
    }
}

#[test]
fn reapers_equal_power_fades_cross_at_even_power_when_bent() {
    // Reaper's fade-out is its fade-in mirrored with the curvature negated: here the same bend.
    for bend in [-1.0, -0.5, 0.5, 1.0] {
        let fade = Fade { len: 1.0, shape: FadeShape::ReaperEqualPower, bend };
        let other = Fade { bend: -bend, ..fade };
        for i in 1..20 {
            let x = i as f64 / 20.0;
            let power = fade.gain(x).powi(2) + other.gain(1.0 - x).powi(2);
            assert!((power - 1.0).abs() < 1e-9, "bent {bend} at {x}: {power}");
        }
    }
}

#[test]
fn a_click_has_a_pitch_from_its_bar_or_the_region_and_a_pattern_without_one_is_written_as_before() {
    let tempo = TempoMap::default();
    let mut pattern = ClickPattern::default();
    assert!(!serde_json::to_string(&pattern).unwrap().contains("pitches"));
    pattern.set_bar(1, Some(BarClick { bar: 1, subdivision: 1, levels: vec![1.0; 4], pitches: vec![None; 4] }));
    assert!(!serde_json::to_string(&pattern).unwrap().contains("pitches"), "none at all is none written");

    pattern.pitches = vec![Some(12), None, Some(-3), None];
    let pitches =
        |p: &ClickPattern, bar: f64| p.clicks(&tempo, bar * 2.0, bar * 2.0 + 2.0).iter().map(|c| c.pitch).collect::<Vec<_>>();
    assert_eq!(pitches(&pattern, 0.0), [Some(12), None, Some(-3), None]);
    assert_eq!(pitches(&pattern, 1.0), [None; 4], "a bar of its own has its own pitches, here none");
    let read: ClickPattern = serde_json::from_str(&serde_json::to_string(&pattern).unwrap()).unwrap();
    assert_eq!(read, pattern);

    // The second bar's click for the whole region: it has none of its own then.
    pattern.set_bar(1, Some(BarClick { bar: 1, subdivision: 2, levels: vec![1.0, 0.3], pitches: vec![Some(5)] }));
    pattern.set_bar(3, Some(BarClick { bar: 3, subdivision: 1, ..BarClick::default() }));
    pattern.spread_bar(1, 4);
    assert_eq!(pattern.bars.iter().map(|b| b.bar).collect::<Vec<_>>(), [3], "the fourth keeps its own");
    assert_eq!(pattern.bar_levels(0, 4), (2, vec![1.0, 0.3, 0.6, 0.3, 0.6, 0.3, 0.6, 0.3]));
    assert_eq!(pattern.bar_pitches(2, 4)[..2], [Some(5), None]);

    // Another split keeps the pitches of the beats.
    assert_eq!(resplit(&[Some(1), Some(2), Some(3), None], 2, 3), [Some(1), None, None, Some(3), None, None]);
    assert_eq!(resplit(&[None, Some(2)], 2, 1), []);
    assert!(ClickPattern { pitches: vec![Some(13)], ..ClickPattern::default() }.problem().is_some());
}
