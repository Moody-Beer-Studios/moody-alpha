//! The mix in the document: fx chains, sends, polarity and the master, and the rule that
//! routing never loops.

use moody_model::*;

/// A document as Moody wrote it before the mix: no fx, sends, polarity or master.
const BEFORE_THE_MIX: &str = r#"{
  "format": 6,
  "record_rate": null,
  "sources": [],
  "tempo": {
    "points": [
      {
        "beat": 0.0,
        "bpm": 120.0,
        "ramp": false
      }
    ],
    "signatures": [
      {
        "bar": 0,
        "beats_per_bar": 4,
        "beat_unit": 4
      }
    ]
  },
  "tracks": [
    {
      "id": "01a1d498-f3ca-733a-bdac-26b401ba63bf",
      "name": "Bass",
      "gain_db": 0.0,
      "pan": 0.0,
      "mute": false,
      "solo": false,
      "armed": false,
      "lanes": [
        {
          "id": "01a1d498-f3ca-733a-bdac-26b5aabfb8df",
          "name": "Take 1",
          "items": []
        }
      ],
      "children": []
    }
  ]
}
"#;

#[test]
fn a_document_from_before_the_mix_reads_with_a_plain_master_and_writes_back_unchanged() {
    let (project, migrated) = Project::from_json_reporting(BEFORE_THE_MIX).unwrap();
    assert_eq!(migrated, None, "nothing to migrate");
    assert_eq!(project.props.master, Master { gain_db: 0.0, fx: Vec::new(), output: None, automation: Automation::default() });
    let props = &project.tracks[0].props;
    assert!(!props.phase && props.fx.is_empty() && props.sends.is_empty());
    assert_eq!(project.to_json(), BEFORE_THE_MIX);
}

/// Two top-level tracks and a folder with a child, in a new project.
fn tracks() -> (Project, [TrackId; 4]) {
    let mut p = Project::new();
    let root = Parent::Root;
    let (a, b, folder, child) = (Track::new("A"), Track::new("B"), Track::new("Folder"), Track::new("Child"));
    let ids = [a.id, b.id, folder.id, child.id];
    for (index, track) in [a, b, folder].into_iter().enumerate() {
        Op::InsertTrack { slot: TrackSlot { parent: root, index }, track }.apply(&mut p).unwrap();
    }
    Op::InsertTrack { slot: TrackSlot { parent: Parent::Track(ids[2]), index: 0 }, track: child }.apply(&mut p).unwrap();
    (p, ids)
}

fn set(p: &mut Project, id: TrackId, change: impl FnOnce(&mut TrackProps)) -> Result<Op, Error> {
    let mut props = p.track(id).unwrap().props.clone();
    change(&mut props);
    Op::SetTrack { id, props }.apply(p)
}

#[test]
fn fx_sends_polarity_and_the_master_are_written_and_read_back() {
    let (mut p, [a, b, ..]) = tracks();
    let mut utility = FxSlot::new(FxKind::builtin("utility"));
    let FxKind::Builtin { params, .. } = &mut utility.kind else { unreachable!() };
    params.insert("width".into(), 50.0);
    set(&mut p, a, |props| {
        props.phase = true;
        props.fx = vec![utility.clone(), FxSlot { bypass: true, ..FxSlot::new(FxKind::builtin("utility")) }];
        props.sends = vec![Send { pre: true, mute: true, ..Send::new(b, -6.0) }];
    })
    .unwrap();
    let mut props = p.props.clone();
    props.master = Master {
        gain_db: -3.0,
        fx: vec![FxSlot::new(FxKind::builtin("utility"))],
        output: None,
        automation: Automation::default(),
    };
    Op::SetProject { props }.apply(&mut p).unwrap();
    let text = p.to_json();
    assert!(text.contains(r#""builtin": {"#) && text.contains(r#""width": 50.0"#) && text.contains(r#""master": {"#));
    let back = Project::from_json(&text).unwrap();
    assert_eq!(back, p);
    assert_eq!(back.to_json(), text);
}

#[test]
fn a_chains_bypass_is_written_only_when_on_and_keeps_each_fxs_own() {
    let (mut p, [a, ..]) = tracks();
    let own = FxSlot { bypass: true, ..FxSlot::new(FxKind::builtin("utility")) };
    set(&mut p, a, |props| props.fx = vec![FxSlot::new(FxKind::builtin("utility")), own]).unwrap();
    assert!(!p.to_json().contains("fx_bypass"), "off, it is not written");
    let props = &p.track(a).unwrap().props;
    assert!(!props.fx_out(&props.fx[0]) && props.fx_out(&props.fx[1]));
    set(&mut p, a, |props| props.fx_bypass = true).unwrap();
    let text = p.to_json();
    assert!(text.contains(r#""fx_bypass": true"#));
    let back = Project::from_json(&text).unwrap();
    assert_eq!(back, p);
    assert_eq!(back.to_json(), text);
    let props = &back.track(a).unwrap().props;
    assert!(props.fx.iter().all(|slot| props.fx_out(slot)), "every fx is out");
    assert_eq!([props.fx[0].bypass, props.fx[1].bypass], [false, true], "each keeps its own switch");
}

#[test]
fn a_plugin_slot_is_written_with_its_name_and_state_and_read_back() {
    let (mut p, [a, ..]) = tracks();
    let mut kind = FxKind::plugin(PluginFormat::Clap, "com.vendor.verb", "Verb");
    assert_eq!(kind.key(), "clap:com.vendor.verb");
    assert!(kind.plugin_state().is_none());
    let FxKind::Plugin { state, .. } = &mut kind else { unreachable!() };
    *state = Some(base64::encode(&[0, 1, 2, 250, 255]));
    assert_eq!(kind.plugin_state().unwrap().unwrap(), [0, 1, 2, 250, 255]);
    assert!(kind.same_processor(&FxKind::plugin(PluginFormat::Clap, "com.vendor.verb", "Renamed")));
    assert!(!kind.same_processor(&FxKind::builtin("com.vendor.verb")));
    set(&mut p, a, |props| props.fx = vec![FxSlot::new(kind.clone())]).unwrap();
    let text = p.to_json();
    assert!(text.contains(r#""plugin": {"#) && text.contains(r#""format": "clap""#) && text.contains(r#""state": "AAEC+v8=""#));
    let back = Project::from_json(&text).unwrap();
    assert_eq!(back, p);
    assert_eq!(back.to_json(), text);
    let no_id = FxKind::plugin(PluginFormat::Clap, "", "Nothing");
    assert!(matches!(set(&mut p, a, |props| props.fx = vec![FxSlot::new(no_id)]), Err(Error::Invalid(_))));
}

#[test]
fn a_send_that_would_bring_a_signal_back_to_its_track_is_refused() {
    let (mut p, [a, b, folder, child]) = tracks();
    let before = p.clone();
    let loops = |r: Result<Op, Error>| matches!(r, Err(Error::Invalid(why)) if why.contains("back into itself"));
    assert!(matches!(set(&mut p, a, |props| props.sends = vec![Send::new(a, 0.0)]), Err(Error::Invalid(_))), "not to itself");
    // A child already feeds its folder.
    assert!(loops(set(&mut p, folder, |props| props.sends = vec![Send::new(child, 0.0)])));
    set(&mut p, a, |props| props.sends = vec![Send::new(b, 0.0)]).unwrap();
    assert!(loops(set(&mut p, b, |props| props.sends = vec![Send::new(a, 0.0)])));
    set(&mut p, b, |props| props.sends = vec![Send::new(child, 0.0)]).unwrap();
    // Through the folder: child → folder, and a send from the folder back to a.
    assert!(loops(set(&mut p, folder, |props| props.sends = vec![Send::new(a, 0.0)])));
    // Moving a track into a folder it is fed from closes a loop too.
    let mut q = before.clone();
    set(&mut q, folder, |props| props.sends = vec![Send::new(a, 0.0)]).unwrap();
    let track = q.track(a).unwrap().clone();
    Op::RemoveTrack(a).apply(&mut q).unwrap();
    let into = Op::InsertTrack { slot: TrackSlot { parent: Parent::Track(folder), index: 1 }, track };
    let kept = q.clone();
    assert!(loops(into.apply(&mut q)));
    assert_eq!(q, kept, "a refused edit changes nothing");
}

#[test]
fn a_track_a_document_already_loops_through_can_still_be_edited() {
    let (mut p, [a, b, ..]) = tracks();
    set(&mut p, a, |props| props.sends = vec![Send::new(b, 0.0)]).unwrap();
    // Written by hand, past the check.
    p.tracks[1].props.sends.push(Send::new(a, 0.0));
    set(&mut p, b, |props| props.gain_db = -3.0).unwrap();
    assert!(p.loops_through(b));
}

#[test]
fn chains_and_sends_must_be_well_formed() {
    let (mut p, [a, b, ..]) = tracks();
    let slot = FxSlot::new(FxKind::builtin("utility"));
    let invalid = |r: Result<Op, Error>| matches!(r, Err(Error::Invalid(_)));
    assert!(invalid(set(&mut p, a, |props| props.fx = vec![slot.clone(), slot.clone()])), "one id twice");
    assert!(invalid(set(&mut p, a, |props| props.fx = vec![FxSlot::new(FxKind::builtin(""))])), "no name");
    let mut nan = slot.clone();
    let FxKind::Builtin { params, .. } = &mut nan.kind else { unreachable!() };
    params.insert("gain".into(), f64::NAN);
    assert!(invalid(set(&mut p, a, |props| props.fx = vec![nan])), "a parameter that is no number");
    assert!(invalid(set(&mut p, a, |props| props.sends = vec![Send::new(b, f64::NAN)])));
    let send = Send::new(b, 0.0);
    assert!(invalid(set(&mut p, a, |props| props.sends = vec![send.clone(), send.clone()])));
    // A silent send is fine; so is a master at minus infinity, but not one that is no number.
    set(&mut p, a, |props| props.sends = vec![Send::new(b, f64::NEG_INFINITY)]).unwrap();
    let mut props = p.props.clone();
    props.master.gain_db = f64::NAN;
    assert!(invalid(Op::SetProject { props }.apply(&mut p)));
}

#[test]
fn routes_follow_folders_and_sends_within_the_project() {
    let (mut p, [a, b, folder, child]) = tracks();
    set(&mut p, child, |props| props.sends = vec![Send::new(b, 0.0)]).unwrap();
    let c = &p;
    assert!(c.reaches(child, folder) && c.reaches(child, b));
    assert!(!c.reaches(folder, child) && !c.reaches(a, b));
    assert!(!c.loops_through(child));
}
