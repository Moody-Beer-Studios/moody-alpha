//! The names of a job's files: a pattern with tokens, read for each file, made safe for a
//! file system, and kept apart from each other and from what is in the folder already. A
//! render never writes over a file: a name that is taken gets a number ("Bass 2.wav").

use super::{Depth, FileKind, Format, MidiFiles, Planned, Range, Refused, Scope, Settings, Source};
use std::collections::HashSet;
use std::path::Path;

/// The tokens a pattern may use, with what each stands for.
pub const TOKENS: [(&str, &str); 8] = [
    ("project", "the project's name"),
    ("source", "Master, or the track's name"),
    ("range", "Song, Selection or the section's name"),
    ("date", "the day of the render, 2026-11-13"),
    ("rate", "the sample rate, 48k"),
    ("bits", "16, 24 or 32f; 320k for an MP3"),
    ("format", "wav, flac, mp3, or mid for a .mid"),
    ("n", "the file's number in the render, 01"),
];

/// `pattern` with every `{token}` replaced by what `value` gives for it; an unknown token
/// is kept as it is written, braces and all, so that a typo shows in the name.
pub fn expand(pattern: &str, mut value: impl FnMut(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = pattern;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        match after.find('}') {
            Some(close) => {
                let token = &after[..close];
                match value(token.trim()) {
                    Some(v) => out.push_str(&v),
                    None => out.push_str(&rest[open..open + close + 2]),
                }
                rest = &after[close + 1..];
            }
            None => {
                out.push_str(&rest[open..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// The tokens of `pattern` that are not tokens, braces and all, each once: they stay in
/// the names as typed, so the panel says so.
pub fn unknown_tokens(pattern: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    expand(pattern, |token| {
        if !TOKENS.iter().any(|(t, _)| *t == token) {
            let token = format!("{{{token}}}");
            if !out.contains(&token) {
                out.push(token);
            }
        }
        Some(String::new())
    });
    out
}

/// A name a file system takes on every platform: no separators or characters Windows
/// refuses, no leading dot (a hidden file) and no spaces or dots at the ends.
fn safe(name: &str) -> String {
    let cleaned: String = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '-' } else { c }).collect();
    let trimmed = cleaned.trim().trim_start_matches('.').trim_end_matches(['.', ' ']).trim();
    if trimmed.is_empty() { "Render".into() } else { trimmed.into() }
}

fn rate_text(rate: u32) -> String {
    match rate % 1000 {
        0 => format!("{}k", rate / 1000),
        _ => format!("{}k", rate as f64 / 1000.0),
    }
}

fn bits_text(depth: Depth) -> &'static str {
    match depth {
        Depth::Int16 => "16",
        Depth::Int24 => "24",
        Depth::Float32 => "32f",
    }
}

/// The files `cells` make, in order, named by the settings' pattern and kept apart from
/// each other and from the files in `folder`; or, for each cell that cannot be rendered,
/// why. A cell is its audio file, then its `.mid` when its source has MIDI and the settings
/// ask for one (N-6); a track with MIDI and no audio (`Scope::no_audio`) is its `.mid`
/// alone, which says why. The `.mid` is named as the audio is, `{format}` reading "mid".
pub fn file_names(scope: &Scope, settings: &Settings, cells: &[(Source, Range)], folder: &Path) -> Vec<Result<Planned, Refused>> {
    let rate = scope.rate_of(settings);
    let bits = match settings.format {
        Format::Mp3 => format!("{}k", settings.bitrate),
        _ => bits_text(settings.depth_for_format()).to_string(),
    };
    let width = cells.len().to_string().len().max(2);
    let mut taken: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for (n, &(source, range)) in cells.iter().enumerate() {
        let planned = (|| -> Result<Vec<Planned>, String> {
            let (from, to) = scope.span(range)?;
            let source_name = scope.source_name(source).ok_or("the track is gone")?;
            let range_name = scope.range_name(range).ok_or("the section is gone")?;
            let route = scope.route(range);
            let silent = scope.no_audio(source);
            let has_midi = !scope.midi_tracks(source).is_empty();
            let audio = silent.is_none() && settings.midi != MidiFiles::Only;
            let midi = has_midi && (silent.is_some() || settings.midi != MidiFiles::No);
            if !audio && !midi {
                return Err(match silent {
                    Some(why) => format!("{why}, and no MIDI"),
                    None => "no MIDI to write".into(),
                });
            }
            let exts = [(audio, settings.format.name()), (midi, "mid")];
            let mut files = Vec::new();
            for ext in exts.iter().filter(|e| e.0).map(|e| e.1) {
                let stem = safe(&expand(&settings.pattern, |token| {
                    Some(match token {
                        "project" => scope.name.to_string(),
                        "source" => source_name.clone(),
                        "range" => range_name.clone(),
                        "date" => scope.date.to_string(),
                        "rate" => rate_text(rate),
                        "bits" => bits.clone(),
                        "format" => ext.to_string(),
                        "n" => format!("{:0width$}", n + 1),
                        _ => return None,
                    })
                }));
                // Told apart without case, as the Mac's disks do.
                let mut k = 1;
                let name = loop {
                    let name = if k == 1 { format!("{stem}.{ext}") } else { format!("{stem} {k}.{ext}") };
                    if !taken.contains(&name.to_lowercase()) && !folder.join(&name).exists() {
                        break name;
                    }
                    k += 1;
                };
                taken.insert(name.to_lowercase());
                let mut file = Planned::audio(source, range, from, to, name.clone(), stem, folder.join(&name));
                file.route.clone_from(&route);
                if ext == "mid" {
                    file.kind = FileKind::Midi { title: scope.name.to_string() };
                    file.note = silent.clone();
                }
                files.push(file);
            }
            Ok(files)
        })();
        match planned {
            Ok(files) => out.extend(files.into_iter().map(Ok)),
            Err(why) => out.push(Err(((source, range), why))),
        }
    }
    out
}

/// Today as `{date}` writes it, in local time where Moody can tell it.
pub fn today() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) as i64;
    #[cfg(target_os = "macos")]
    {
        let t = secs as libc::time_t;
        // SAFETY: a `tm` is plain integers (and a pointer that may be null), so zeroes are one.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        // SAFETY: localtime_r writes the struct it is given and reads `t`.
        if !unsafe { libc::localtime_r(&t, &mut tm) }.is_null() {
            return format!("{:04}-{:02}-{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday);
        }
    }
    // UTC: days since 1970 to a civil date (Howard Hinnant's algorithm).
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + if month <= 2 { 1 } else { 0 };
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_replaced_and_unknown_ones_are_kept_as_written() {
        let value = |t: &str| (t == "a").then(|| "x".to_string());
        assert_eq!(expand("{a} - {b} - {a", value), "x - {b} - {a");
        assert_eq!(expand("plain", value), "plain");
        assert_eq!(expand("{ a }", value), "x");
    }

    #[test]
    fn tokens_that_are_not_tokens_are_named() {
        assert_eq!(unknown_tokens("{project} {sorce} {n} {sorce} {}"), ["{sorce}", "{}"]);
        assert!(unknown_tokens("{ range } - {date}").is_empty());
    }

    #[test]
    fn names_are_made_safe_for_any_disk() {
        assert_eq!(safe("AC/DC: Live?"), "AC-DC- Live-");
        assert_eq!(safe("..hidden. "), "hidden");
        assert_eq!(safe("  "), "Render");
        assert_eq!(rate_text(44_100), "44.1k");
        assert_eq!(rate_text(48_000), "48k");
    }

    #[test]
    fn today_is_a_date() {
        let d = today();
        assert_eq!(d.len(), 10);
        assert!(d.starts_with("20"));
    }
}
