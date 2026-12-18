//! Evening out item levels (D-11): each selected item's loudness is measured from its
//! file's loudness steps, as it is heard (its gain line and fades included, its gain not), the median of
//! them is the target, and each item's gain moves towards it by the strength asked for.
//! Measured as BS.1770 measures a programme, gated, so the pauses in a line of scratch
//! vocal do not count; an item under 400 ms is the mean of all of it.

use crate::Error;
use crate::actions::{ActionDef, TIMELINE, edit};
use crate::args::{Args, Param};
use crate::session::{Session, Txn};
use moody_analysis::Analysis;
use moody_dsp::loudness::NONE;
use moody_model::{Item, Op};

/// The loudness of `item` as heard before its gain, LUFS: `NONE` when it is silent or not
/// audio. `analysis` is its source's.
pub fn loudness(analysis: &Analysis, item: &Item) -> f64 {
    let Some(offset) = item.offset() else { return NONE };
    let rate = analysis.rate as f64;
    let (fade_in, fade_out) = (item.fade_in, item.fade_out);
    let heard = |frame: f64| {
        let s = frame / rate - offset;
        // Seconds into the item at which the step is heard.
        let x = if item.reversed { item.len - s } else { s }.clamp(0.0, item.len);
        // The gain line plays before the gain, so it is part of what is heard.
        let mut gain = item.gain_line.gain_at(frame / rate) as f64;
        if fade_in.len > 0.0 && x < fade_in.len {
            gain *= fade_in.gain(x / fade_in.len);
        }
        if fade_out.len > 0.0 && item.len - x < fade_out.len {
            gain *= fade_out.gain((item.len - x) / fade_out.len);
        }
        gain
    };
    analysis.levels.loudness(offset * rate, (offset + item.len) * rate, heard)
}

impl Session {
    /// The loudness of `item` as heard before its gain, LUFS; `None` while its file has not
    /// been measured.
    pub fn loudness(&self, item: &Item) -> Option<f64> {
        Some(loudness(self.analysis(item.source()?)?, item))
    }
}

pub(crate) fn actions() -> Vec<ActionDef> {
    const STRENGTH: &[Param] = &[Param::num(
        "strength",
        "How far each item's gain moves towards the median loudness, %: 100 makes them all as loud",
        Some(100.0),
    )];
    const WORDS: &[Param] = &[
        Param::text("item", "The item's id; empty is the one selected", Some("")),
        Param::num(
            "strength",
            "How far each word's level moves towards the item's median, %: 100 makes them all as loud",
            Some(100.0),
        ),
    ];
    vec![
        edit("item.even_out_levels", "Even out item levels", TIMELINE, STRENGTH, two_items, even_out),
        edit("item.even_out_words", "Even out words", TIMELINE, WORDS, one_audio_item, even_out_words),
    ]
}

/// A word shorter than this, source seconds, joins the one before it: an onset this close
/// is a consonant inside a word, not a new one.
const SHORTEST_WORD: f64 = 0.06;
/// A word this far under the median is a breath or noise, and is left as it is.
const BREATH_UNDER: f64 = 20.0;
/// The most a word is moved, dB.
const MOST_MOVED: f64 = 12.0;

fn one_audio_item(s: &Session) -> bool {
    let selected = &s.view().selection.items;
    selected.len() == 1 && selected.iter().all(|id| s.project().item(*id).is_some_and(|f| f.item.source().is_some()))
}

/// D-11 inside one item: the stretches between its transients (its words) are measured as
/// heard through its gain line, and the gain line moves each towards their median, ramped
/// over the moment before each transient so that no attack is touched.
fn even_out_words(t: &mut Txn, args: &Args) -> Result<(), Error> {
    let strength = args.num("strength");
    if !(0.0..=100.0).contains(&strength) {
        return Err(Error::Refused("a strength is from 0 to 100 %".into()));
    }
    let named = args.text("item").trim().to_string();
    let item = if named.is_empty() {
        let mut selected = t.selected_items().into_iter().map(|p| p.item);
        match (selected.next(), selected.next()) {
            (Some(item), None) => item,
            _ => return Err(Error::Refused("select one audio item, or name it".into())),
        }
    } else {
        let id = named.parse().map_err(|_| Error::Refused(format!("\"{named}\" is not an item id")))?;
        t.project().item(id).map(|f| f.item.clone()).ok_or_else(|| Error::Refused("there is no such item".into()))?
    };
    let Some(source) = item.source() else { return Err(Error::Refused("only an audio item has words".into())) };
    let Some(analysis) = t.analysis.get(&source).cloned() else {
        return Err(Error::Refused("the item's file is still being measured".into()));
    };
    if item.reversed {
        return Err(Error::Refused("a reversed item's words play backwards: even it out before reversing".into()));
    }
    let Some(offset) = item.offset() else { return Err(Error::Refused("only an audio item has words".into())) };
    let rate = analysis.rate as f64;
    // The stretch of source it plays, through its warp, cut at each transient.
    let (first, last) = (item.warp.source(offset), item.warp.source(offset + item.len));
    let hits = crate::transients::of_item(&analysis, &item).into_iter().filter_map(|at| item.source_at(at));
    let mut cuts = vec![first];
    for s in hits.chain([last]) {
        if s - cuts[cuts.len() - 1] >= SHORTEST_WORD {
            cuts.push(s);
        } else if s == last {
            *cuts.last_mut().unwrap() = last;
        }
    }
    let line = &item.gain_line;
    let words: Vec<(f64, f64, f64)> = cuts
        .windows(2)
        .map(|w| (w[0], w[1], analysis.levels.loudness(w[0] * rate, w[1] * rate, |frame| line.gain_at(frame / rate) as f64)))
        .collect();
    let mut levels: Vec<f64> = words.iter().map(|w| w.2).filter(|l| l.is_finite()).collect();
    if levels.len() < 2 {
        return Err(Error::Refused(
            "evening out needs two or more words with sound in them: the item has no transients to cut at".into(),
        ));
    }
    levels.sort_by(f64::total_cmp);
    let n = levels.len();
    let target = if n % 2 == 1 { levels[n / 2] } else { (levels[n / 2 - 1] + levels[n / 2]) * 0.5 };
    let mut out = item.gain_line.clone();
    let last_word = words.len() - 1;
    for (i, (a, b, level)) in words.into_iter().enumerate() {
        if !level.is_finite() || level < target - BREATH_UNDER {
            continue;
        }
        let by = ((target - level) * strength / 100.0).clamp(-MOST_MOVED, MOST_MOVED);
        if by.abs() < 0.05 {
            continue;
        }
        // It ends a ramp before the next word, which then glides in before its attack.
        let end = if i == last_word { b } else { b - crate::gain::RAMP };
        out = out.over(a, end.max(a + moody_model::GAIN_POINT_GAP), crate::gain::RAMP, |db| db + by);
    }
    let out = out.tidy();
    if out == item.gain_line {
        return Err(Error::Refused("the words are as even as that already".into()));
    }
    t.apply(Op::SetItem(Item { gain_line: out, ..item }))
}

fn two_items(s: &Session) -> bool {
    s.view().selection.items.len() >= 2
}

fn even_out(t: &mut Txn, args: &Args) -> Result<(), Error> {
    let strength = args.num("strength");
    if !(0.0..=100.0).contains(&strength) {
        return Err(Error::Refused("a strength is from 0 to 100 %".into()));
    }
    let items: Vec<Item> = t.selected_items().into_iter().map(|p| p.item).filter(|i| i.source().is_some()).collect();
    let waiting = items.iter().filter(|i| i.source().is_some_and(|s| !t.analysis.contains_key(&s))).count();
    if waiting > 0 {
        return Err(Error::Refused(format!("the levels of {waiting} of the items are still being measured")));
    }
    // As heard, gain included; silent items have no level to move to.
    let heard: Vec<(Item, f64)> = items
        .into_iter()
        .filter_map(|i| {
            let l = loudness(&t.analysis[&i.source()?], &i);
            l.is_finite().then(|| (i.clone(), l + i.gain_db))
        })
        .collect();
    if heard.len() < 2 {
        return Err(Error::Refused("evening out needs two or more selected audio items with sound in them".into()));
    }
    let mut levels: Vec<f64> = heard.iter().map(|(_, l)| *l).collect();
    levels.sort_by(f64::total_cmp);
    let n = levels.len();
    let target = if n % 2 == 1 { levels[n / 2] } else { (levels[n / 2 - 1] + levels[n / 2]) * 0.5 };
    for (item, level) in heard {
        let gain_db = item.gain_db + (target - level) * strength / 100.0;
        if (gain_db - item.gain_db).abs() > 1e-9 {
            t.apply(Op::SetItem(Item { gain_db, ..item }))?;
        }
    }
    Ok(())
}
