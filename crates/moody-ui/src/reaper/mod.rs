//! Bringing a REAPER user's keys over. REAPER keeps in `reaper-kb.ini` only the keys that
//! differ from its factory ones, which live inside REAPER, so a script run in REAPER
//! (`export-keys.lua`, which Moody hands out) writes every key it has, the factory ones
//! too, with its action's command id and title. Each key whose action Moody has
//! (`actions.rs`) becomes a binding of `keymap.toml`; the rest is reported with why.

mod actions;
mod app;

pub(crate) use app::Outcome;

/// The commands, by their ids.
pub(crate) const FROM_REAPER: &str = "keymap.from_reaper";
pub(crate) const SAVE_SCRIPT: &str = "keymap.save_reaper_script";

use crate::keymap::{Chord, base, is_modifier};
use eframe::egui::Key;
use moody_core::Context;
use serde_json::Value;

/// The script REAPER runs; Moody saves it where the user can find it.
pub(crate) const SCRIPT: &str = include_str!("export-keys.lua");
/// What the script's file starts with.
const MAGIC: &str = "moody-reaper-keys";

/// A shortcut of REAPER's.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Shortcut {
    pub section: u32,
    /// A number for REAPER's own actions, `_` and a name for extensions' and custom ones.
    pub command: String,
    /// As REAPER writes it: "Cmd+Shift+S", "Opt+Mousewheel", "NumPad 1".
    pub keys: String,
    pub title: String,
}

/// What the script wrote.
#[derive(Debug, Default)]
pub(crate) struct Dump {
    /// "7.28/macOS-arm64".
    pub version: String,
    pub shortcuts: Vec<Shortcut>,
    /// The mouse modifiers: context, the keys held (1 ⇧, 2 ⌘/Ctrl, 4 ⌥/Alt, 8 ⌃/Win) and
    /// the action. Moody's gestures are its own table, so these are only reported.
    pub mouse: Vec<(String, u8, String)>,
}

/// Reads what the script wrote. A line that cannot be read is an error, with its number.
pub(crate) fn read(text: &str) -> Result<Dump, String> {
    let mut lines = text.lines().enumerate();
    match lines.next() {
        Some((_, first)) if first.split('\t').next() == Some(MAGIC) => {}
        _ => return Err("this is not a file written by Moody's REAPER script".into()),
    }
    let mut dump = Dump::default();
    for (n, line) in lines {
        let fields: Vec<&str> = line.split('\t').collect();
        let bad = || format!("line {}: cannot be read", n + 1);
        match fields.as_slice() {
            ["reaper", version] => dump.version = version.to_string(),
            ["key", section, command, keys, title] => dump.shortcuts.push(Shortcut {
                section: section.parse().map_err(|_| bad())?,
                command: command.to_string(),
                keys: keys.to_string(),
                title: title.to_string(),
            }),
            ["mouse", context, held, action] => {
                dump.mouse.push((context.to_string(), held.parse().map_err(|_| bad())?, action.to_string()))
            }
            ["section", ..] | ["act", ..] | [""] => {}
            _ => return Err(bad()),
        }
    }
    Ok(dump)
}

/// The modifiers as REAPER names them on macOS and on Windows, and what each is in Moody.
/// Ctrl on Windows is ⌘ as REAPER itself has it on a Mac.
const HELD: [(&str, Held); 8] = [
    ("Cmd+", Held::Cmd),
    ("Ctrl+", Held::Cmd),
    ("Opt+", Held::Alt),
    ("Alt+", Held::Alt),
    ("Shift+", Held::Shift),
    ("Control+", Held::Ctrl),
    ("Win+", Held::Win),
    ("Super+", Held::Win),
];

#[derive(Clone, Copy)]
enum Held {
    Cmd,
    Ctrl,
    Alt,
    Shift,
    Win,
}

/// Characters REAPER names by what they type, with the key and ⇧ that type them on a US
/// keyboard, which is how Moody names keys.
const SHIFTED: &[(char, char)] = &[
    ('{', '['),
    ('}', ']'),
    (':', ';'),
    ('"', '\''),
    ('<', ','),
    ('>', '.'),
    ('?', '/'),
    ('|', '\\'),
    ('~', '`'),
    ('_', '-'),
    ('+', '='),
    ('!', '1'),
    ('@', '2'),
    ('#', '3'),
    ('$', '4'),
    ('%', '5'),
    ('^', '6'),
    ('&', '7'),
    ('*', '8'),
    ('(', '9'),
    (')', '0'),
];

/// REAPER's names of keys that egui names otherwise.
const NAMED: &[(&str, Key)] = &[
    ("Return", Key::Enter),
    ("Enter", Key::Enter),
    ("Space", Key::Space),
    ("Spacebar", Key::Space),
    ("Tab", Key::Tab),
    ("Backspace", Key::Backspace),
    ("Delete", Key::Delete),
    ("Del", Key::Delete),
    ("Insert", Key::Insert),
    ("Ins", Key::Insert),
    ("Home", Key::Home),
    ("End", Key::End),
    ("PageUp", Key::PageUp),
    ("Page Up", Key::PageUp),
    ("PgUp", Key::PageUp),
    ("PageDown", Key::PageDown),
    ("Page Down", Key::PageDown),
    ("PgDn", Key::PageDown),
    ("Left", Key::ArrowLeft),
    ("Right", Key::ArrowRight),
    ("Up", Key::ArrowUp),
    ("Down", Key::ArrowDown),
    ("Esc", Key::Escape),
    ("Escape", Key::Escape),
    ("`", Key::Backtick),
    ("'", Key::Quote),
];

/// Moody's key for REAPER's description of one, or why there is none.
pub(crate) fn chord(keys: &str) -> Result<Chord, String> {
    let mut chord = Chord { cmd: false, ctrl: false, alt: false, shift: false, key: Key::Space };
    let mut rest = keys.trim();
    'held: loop {
        for (name, held) in HELD {
            // "Cmd++" is ⌘ and the + key: a name is only taken off when a key follows it.
            if let Some((prefix, key)) = rest.split_at_checked(name.len())
                && !key.is_empty()
                && prefix.eq_ignore_ascii_case(name)
            {
                match held {
                    Held::Cmd => chord.cmd = true,
                    Held::Ctrl => chord.ctrl = true,
                    Held::Alt => chord.alt = true,
                    Held::Shift => chord.shift = true,
                    Held::Win => return Err("Moody has no Windows key".into()),
                }
                rest = key;
                continue 'held;
            }
        }
        break;
    }
    let lower = rest.to_lowercase();
    if lower.contains("wheel") || lower.contains("mouse") || lower.starts_with("multi") {
        return Err("a wheel or mouse gesture: Moody's are its own".into());
    }
    if lower.starts_with("cc ") || lower.starts_with("note ") || lower.contains("midi") || lower.starts_with("osc") {
        return Err("a MIDI or OSC control, not a key".into());
    }
    if lower.starts_with("numpad") || lower.starts_with("num ") {
        return Err("a key of the number pad, which Moody does not tell from the main keys".into());
    }
    let key = if let Some((_, key)) = NAMED.iter().find(|(name, _)| name.eq_ignore_ascii_case(rest)) {
        *key
    } else if let Some(&(_, typed)) =
        rest.chars().next().filter(|_| rest.chars().count() == 1).and_then(|c| SHIFTED.iter().find(|(s, _)| *s == c))
    {
        chord.shift = true;
        Key::from_name(&typed.to_string()).ok_or_else(|| format!("there is no key \"{rest}\""))?
    } else {
        let named = |key: &&Key| key.name().eq_ignore_ascii_case(rest) || key.symbol_or_name().eq_ignore_ascii_case(rest);
        Key::from_name(rest)
            .or_else(|| Key::ALL.iter().find(named).copied())
            .ok_or_else(|| format!("Moody has no key \"{rest}\""))?
    };
    if key == Key::Escape {
        return Err("Escape always cancels in Moody".into());
    }
    if is_modifier(key) {
        return Err("a modifier alone".into());
    }
    chord.key = base(key);
    // Where Ctrl is the command key, a Mac's Control is on Alt+Shift, as Moody's own are
    // (`keymap::CONTROL`).
    if chord.ctrl && !cfg!(target_os = "macos") {
        if chord.alt || chord.shift {
            return Err("Control with Opt or Shift, which has no key of its own here".into());
        }
        (chord.ctrl, chord.alt, chord.shift) = (false, true, true);
    }
    Ok(chord)
}

/// A key that comes over.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Brought {
    pub chord: Chord,
    pub when: Option<Context>,
    pub action: &'static str,
    pub args: Value,
    /// REAPER's title of what the key did there.
    pub from: String,
    /// Where Moody's action does less or otherwise.
    pub note: &'static str,
}

/// A key that does not, and why.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Left {
    pub keys: String,
    pub title: String,
    pub why: String,
}

#[derive(Debug, Default)]
pub(crate) struct Import {
    pub brought: Vec<Brought>,
    pub left: Vec<Left>,
    /// Shortcuts of sections Moody has nothing like (the event list, the media explorer…).
    pub elsewhere: usize,
}

/// What of `dump` comes over: the keys of REAPER's main section and its MIDI editor whose
/// actions Moody has. Of two that land on one key of Moody's, the first stays.
pub(crate) fn translate(dump: &Dump) -> Import {
    let mut import = Import::default();
    for shortcut in &dump.shortcuts {
        let when = match shortcut.section {
            actions::MAIN => None,
            actions::MIDI_EDITOR => Some(Context::MidiEditor),
            _ => {
                import.elsewhere += 1;
                continue;
            }
        };
        let left = |why: String| Left { keys: shortcut.keys.clone(), title: shortcut.title.clone(), why };
        let chord = match chord(&shortcut.keys) {
            Ok(chord) => chord,
            Err(why) => {
                import.left.push(left(why));
                continue;
            }
        };
        let Some(same) = actions::same(shortcut.section, &shortcut.command) else {
            let why = if shortcut.command.starts_with('_') {
                "a custom action, script or extension's action".to_string()
            } else {
                "Moody has no action like it yet".to_string()
            };
            import.left.push(left(why));
            continue;
        };
        // An id another REAPER gives to something else is not taken on trust.
        if !same.title.eq_ignore_ascii_case(&shortcut.title) {
            import
                .left
                .push(left(format!("REAPER calls command {} \"{}\" here, not \"{}\"", same.command, shortcut.title, same.title)));
            continue;
        }
        if let Some(first) = import.brought.iter().find(|b| b.chord == chord && b.when == when) {
            import.left.push(left(format!("the key already does \"{}\"", first.from)));
            continue;
        }
        let args =
            if same.args.is_empty() { Value::Null } else { serde_json::from_str(same.args).expect("the table's args are JSON") };
        import.brought.push(Brought { chord, when, action: same.action, args, from: shortcut.title.clone(), note: same.note });
    }
    import
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_names_reaper_s_actions_as_reaper_7_86_does() {
        let dump = read(include_str!("factory-7.86.txt")).unwrap();
        assert_eq!(dump.shortcuts.len(), 500);
        let mut wrong = Vec::new();
        for same in actions::SAME {
            let found = dump.shortcuts.iter().find(|s| s.section == same.section && s.command == same.command);
            if let Some(found) = found.filter(|found| found.title != same.title) {
                wrong.push(format!("{}: \"{}\", not \"{}\"", same.command, found.title, same.title));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn reaper_s_names_of_keys_become_moody_s() {
        let spec = |keys: &str| chord(keys).map(|chord| chord.spec());
        assert_eq!(spec("Cmd+Shift+S"), Ok("cmd+shift+s".into()));
        assert_eq!(spec("Ctrl+Alt+Z"), Ok("cmd+alt+z".into()));
        assert_eq!(spec("Space"), Ok("space".into()));
        assert_eq!(spec("Opt+Left"), Ok("alt+left".into()));
        assert_eq!(spec("{"), Ok("shift+[".into()));
        assert_eq!(spec("Cmd++"), Ok("cmd+shift+=".into()));
        assert_eq!(spec("F11"), Ok("f11".into()));
        assert_eq!(spec("Return"), Ok("enter".into()));
        assert!(spec("Opt+Mousewheel").unwrap_err().contains("wheel"));
        assert!(spec("NumPad 1").unwrap_err().contains("number pad"));
        assert!(spec("Win+A").unwrap_err().contains("Windows key"));
        assert!(spec("Escape").is_err());
        assert!(spec("Cmd+Flèche").unwrap_err().contains("Flèche"));
    }

    #[test]
    fn keys_whose_actions_moody_has_come_over_and_the_rest_is_reported() {
        let text = "moody-reaper-keys\t1\nreaper\t7.28/macOS-arm64\nsection\t0\tMain\n\
                    key\t0\t40044\tSpace\tTransport: Play/stop\n\
                    key\t0\t40757\tS\tItem: Split items at edit cursor (no change selection)\n\
                    key\t0\t40012\tS\tItem: Split items at edit or play cursor (select right)\n\
                    key\t0\t40364\tOpt+Mousewheel\tOptions: Toggle metronome\n\
                    key\t0\t40070\tT\tSomething Moody lacks\n\
                    key\t0\t_SWS_ABOUT\tCmd+F1\tSWS: About\n\
                    key\t32060\t40177\tUp\tEdit: Move notes up one semitone\n\
                    key\t32061\t40002\tDelete\tEdit: Delete events\n\
                    mouse\tMM_CTX_ITEM\t2\t2 m\n";
        let dump = read(text).unwrap();
        assert_eq!(dump.version, "7.28/macOS-arm64");
        assert_eq!(dump.mouse, [("MM_CTX_ITEM".to_string(), 2, "2 m".to_string())]);
        let import = translate(&dump);
        let brought: Vec<(String, Option<Context>, &str)> =
            import.brought.iter().map(|b| (b.chord.spec(), b.when, b.action)).collect();
        assert_eq!(
            brought,
            [
                ("space".to_string(), None, "transport.toggle_play"),
                ("s".to_string(), None, "item.split_at_cursor"),
                ("up".to_string(), Some(Context::MidiEditor), "note.move"),
            ]
        );
        let why: Vec<&str> = import.left.iter().map(|l| l.why.as_str()).collect();
        assert_eq!(why.len(), 4, "{why:?}");
        assert!(why[0].starts_with("the key already does"));
        assert!(why[1].contains("wheel"));
        assert!(why[2].contains("no action like it"));
        assert!(why[3].contains("custom action"));
        assert_eq!(import.elsewhere, 1);
        assert!(read("KEY 1 83 40757 0").is_err());
    }
}
