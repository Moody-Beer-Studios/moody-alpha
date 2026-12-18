//! The website's pictures and its list of keys (`site/`), made from the real window on the
//! sample song (`sample.rs`), so that they are true to the app and can be made again when it
//! changes. Not a test of anything: ignored, and run on its own by `tools/site.sh`.
//!
//! ```text
//! cargo test -p moody-ui --test it site:: -- --ignored --test-threads 1
//! ```

use crate::rig::*;
use crate::sample::song;
use crate::showcase::id_of;
use eframe::egui::{Key, Rect, pos2, vec2};
use image::RgbaImage;
use moody_engine::SimSpec;
use moody_ui::MenuItem;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

fn site() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../site")
}

/// Writes the part of the window in `rect` (points) to `site/img/<name>.png`, at `scale`
/// pixels a point: 2 for a close-up that stays sharp on a Retina screen, less for the whole
/// window, which the page shows smaller than it is.
fn shoot(rig: &mut Rig, name: &str, rect: Rect, scale: f32) {
    assert!(rect.height() >= 1.0 && rect.width() >= 1.0, "{name}: {rect:?} is empty");
    let image = rig.render();
    assert_eq!(image.width() as f32, rig.window_size().x * 2.0, "{name}: the picture is not at twice the points");
    let px = 2.0;
    let window = Rect::from_min_size(pos2(0.0, 0.0), vec2(image.width() as f32, image.height() as f32));
    let cut = Rect::from_min_max((rect.min.to_vec2() * px).to_pos2(), (rect.max.to_vec2() * px).to_pos2()).intersect(window);
    let image: RgbaImage =
        image::imageops::crop_imm(&image, cut.min.x as u32, cut.min.y as u32, cut.width() as u32, cut.height() as u32).to_image();
    let image = if scale < px {
        let (w, h) = ((image.width() as f32 * scale / px) as u32, (image.height() as f32 * scale / px) as u32);
        image::imageops::resize(&image, w, h, image::imageops::FilterType::Lanczos3)
    } else {
        image
    };
    let dir = site().join("img");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}.png"));
    // Opaque: the window has no see-through parts, and RGB is a quarter smaller.
    image::DynamicImage::ImageRgba8(image).to_rgb8().save(&path).unwrap();
    eprintln!("site: {}", path.display());
}

fn whole(rig: &Rig) -> Rect {
    Rect::from_min_size(pos2(0.0, 0.0), rig.window_size())
}

fn open(test: &str) -> Rig {
    let dir = scratch(&format!("{test}-song"));
    let _ = std::fs::remove_dir_all(&dir);
    let mut rig = song(test, &dir);
    // Saved and opened again, as a person would find it the next day, so that the takes'
    // audio is read, and drawn, as any other's.
    rig.app.write();
    let project = rig.app.store().unwrap().dir().to_path_buf();
    drop(rig);
    let devices = vec![SimSpec::new("MacBook Pro Speakers", 2, 1), SimSpec::new("Studio Interface", 8, 8)];
    let mut rig = Rig::with_devices(&format!("{test}-again"), vec![project], devices);
    // As the real window: ⌘- and ⌘= are the timeline's, not egui's zoom of everything.
    rig.ctx.options_mut(|o| o.zoom_with_keyboard = false);
    rig.analysed();
    rig.wait(0.2);
    rig
}

/// The row a track's header is on, of those shown.
fn row(rig: &Rig, name: &str) -> usize {
    let id = id_of(rig, name);
    rig.app.layout().headers.iter().position(|h| h.track == id).unwrap_or_else(|| panic!("{name} is not shown"))
}

/// Shows only the tracks named, as a visibility would, so that a picture has room for them.
fn only(rig: &mut Rig, names: &[&str]) {
    crate::showcase::run_on(rig, names, "track.show_only", serde_json::json!({}));
    rig.app.session_mut().view_mut().selection = Default::default();
    rig.wait(0.1);
}

fn around(rect: Rect, by: f32) -> Rect {
    rect.expand(by)
}

#[test]
#[ignore = "writes the site's pictures: run by tools/site.sh"]
fn pictures() {
    let mut rig = open("site-pictures");
    rig.key(Key::Num0, CMD);
    // The guitar's takes in sight.
    crate::showcase::run_on(&mut rig, &["Guitar L"], "track.toggle_open", serde_json::json!({}));
    rig.app.session_mut().view_mut().selection = Default::default();
    for _ in 0..2 {
        rig.key(Key::Minus, CMD | ALT);
    }
    rig.wait(0.2);
    let all = whole(&rig);
    shoot(&mut rig, "window", all, 1.5);
    for _ in 0..2 {
        rig.key(Key::Equals, CMD | ALT);
    }

    // The palette, over the window.
    let kick = row(&rig, "Kick");
    let on = rig.at(20.0, kick, 0.6);
    rig.click(on, NONE);
    rig.key(Key::K, CMD);
    rig.text("split item");
    rig.wait(0.1);
    let palette = rig.app.palette_rect().expect("the palette is open");
    shoot(&mut rig, "palette", around(palette, 24.0), 2.0);
    rig.key(Key::Escape, NONE);
    rig.app.session_mut().view_mut().selection = Default::default();

    // The mixer, under the song.
    rig.key(Key::Num1, CMD);
    rig.wait(0.2);
    // Tall enough for the strips whole.
    let top = rig.mixer().zone.top();
    rig.drag(pos2(700.0, top + 1.0), pos2(700.0, top - 160.0), NONE);
    rig.wait(0.2);
    let mixer = rig.mixer().zone;
    shoot(&mut rig, "mixer", mixer, 1.5);
    rig.key(Key::Num1, CMD);

    // Render.
    rig.key(Key::Num3, CMD);
    rig.wait(0.2);
    let render = rig.app.render_layout().expect("render is open").zone;
    shoot(&mut rig, "render", render, 1.5);
    rig.key(Key::Num3, CMD);
    rig.wait(0.1);

    // The headers of the drums: a folder edited as one, its tracks.
    only(&mut rig, &["Drums", "Kick", "Snare", "Overheads"]);
    let heads = {
        let (a, b) = (rig.head(row(&rig, "Drums")).rect, rig.head(row(&rig, "Overheads")).rect);
        Rect::from_min_max(a.min - vec2(0.0, 1.0), b.max + vec2(0.0, 1.0))
    };
    shoot(&mut rig, "headers", heads, 2.0);

    // The takes of Guitar L, alone.
    only(&mut rig, &["Guitar L"]);
    let takes = rig.take_rows().iter().map(|t| t.rect.bottom()).fold(0.0f32, f32::max);
    let guitar = rig.head(row(&rig, "Guitar L")).rect;
    let at = Rect::from_min_max(pos2(0.0, guitar.top() - 1.0), pos2(rig.window_size().x, takes + 1.0));
    shoot(&mut rig, "takes", at, 1.5);

    // The Vocal's volume, as automation.
    only(&mut rig, &["Vocal"]);
    if rig.auto_rows().is_empty() {
        let id = id_of(&rig, "Vocal");
        rig.app.session_mut().view_mut().selection.tracks = [id].into();
        rig.key(Key::A, NONE);
    }
    rig.app.session_mut().view_mut().selection = Default::default();
    rig.wait(0.1);
    let rows = rig.auto_rows();
    let bottom = rows.iter().map(|r| r.rect.bottom()).fold(0.0f32, f32::max);
    let vocal = rig.head(row(&rig, "Vocal")).rect;
    let at = Rect::from_min_max(pos2(0.0, vocal.top() - 1.0), pos2(rig.window_size().x, bottom + 1.0));
    shoot(&mut rig, "automation", at, 1.5);

    // The Vocal's fx list, open from its header.
    let fx = rig.head(row(&rig, "Vocal")).fx.expect("the Vocal has an fx button");
    rig.click(fx.center(), NONE);
    rig.wait(0.1);
    let list = rig.app.fx_list_layout().expect("the fx list is open").rect;
    let head = rig.head(row(&rig, "Vocal")).rect;
    shoot(&mut rig, "fx-list", around(list.union(head), 12.0), 2.0);
    rig.key(Key::Escape, NONE);
    rig.app.session_mut().view_mut().selection = Default::default();

    // The Keys' chords in the Editor.
    only(&mut rig, &["Keys"]);
    let keys = row(&rig, "Keys");
    let on = rig.at(12.0, keys, 0.6);
    rig.double_click(on);
    rig.wait(0.2);
    let editor = rig.editor().zone;
    shoot(&mut rig, "editor", editor, 1.5);
    let all = whole(&rig);
    shoot(&mut rig, "editor-window", all, 1.5);
    rig.key(Key::Num2, CMD);

    // Settings.
    rig.key(Key::Comma, CMD);
    rig.wait(0.2);
    rig.app.run_menu("audio.panel");
    rig.wait(0.2);
    let all = whole(&rig);
    shoot(&mut rig, "settings", all, 1.5);
}

/// A key's line: what it does, the Mac's key and the key on Windows and Linux.
type Row = (String, String, String);

/// The page of keys and pointer gestures, written from the keys built in and the table of
/// gestures the window goes by, with the titles the menus give the actions: the part of
/// `site/docs/keys.html` between its two markers.
#[test]
#[ignore = "writes the site's list of keys: run by tools/site.sh"]
fn keys() {
    let rig = Rig::new("site-keys");
    let mut titles = HashMap::new();
    for menu in rig.app.menus() {
        titled(&menu.items, menu.title, &mut titles);
    }
    let mut html = String::new();
    // The keys, grouped under the menu their action is in, in the menus' order.
    let mut groups: Vec<(String, Vec<Row>)> = Vec::new();
    let mut untitled = Vec::new();
    for key in moody_ui::written_keys() {
        let Some((menu, title)) = title_of(&key, &titles) else {
            untitled.push(key.action.clone());
            continue;
        };
        let menu = if key.editor { "In the Editor".to_string() } else { menu };
        let (mac, other) = shown(&key);
        match groups.iter_mut().find(|(m, _)| *m == menu) {
            Some((_, rows)) => rows.push((title, mac, other)),
            None => groups.push((menu, vec![(title, mac, other)])),
        }
    }
    assert!(untitled.is_empty(), "keys whose action has no title here: {untitled:?}");
    // The Editor's keys after the rest.
    groups.sort_by_key(|(menu, _)| menu == "In the Editor");
    html.push_str("<h2 id=\"keys\">Keys</h2>\n");
    for (menu, rows) in &groups {
        html.push_str(&format!("<h3>{}</h3>\n<table class=\"keys\">\n<thead><tr><th>Does</th><th>Mac</th><th>Windows, Linux</th></tr></thead>\n<tbody>\n", esc(menu)));
        for (title, mac, other) in rows {
            html.push_str(&format!(
                "<tr><td>{}</td><td><kbd>{}</kbd></td><td><kbd>{}</kbd></td></tr>\n",
                esc(title),
                esc(mac),
                esc(other)
            ));
        }
        html.push_str("</tbody>\n</table>\n");
    }
    // The pointer, by place, for the places a person works in most.
    html.push_str("<h2 id=\"pointer\">The pointer</h2>\n");
    let zones = ["Lanes", "Take lanes", "Track headers", "Ruler", "Automation", "Navigation", "Editor", "Mixer"];
    let lines = moody_ui::listed();
    for zone in zones {
        let mut rows: Vec<&moody_ui::Listed> = lines
            .iter()
            .filter(|l| l.zone == zone && !l.does.is_empty())
            .filter(|l| ["click", "double click", "drag", "wheel", "pinch", "drop"].contains(&l.gesture))
            .collect();
        // Places that answer a gesture alike are one line.
        let mut merged: Vec<(String, &moody_ui::Listed)> = Vec::new();
        for l in rows.drain(..) {
            match merged.iter_mut().find(|(_, m)| m.gesture == l.gesture && m.keys == l.keys && m.does == l.does) {
                Some((on, _)) if !on.split(", ").any(|o| o == l.on) => *on = format!("{on}, {}", l.on),
                Some(_) => {}
                None => merged.push((l.on.to_string(), l)),
            }
        }
        html.push_str(&format!("<h3>{}</h3>\n<table class=\"gestures\">\n<thead><tr><th>Where</th><th>What</th><th>Keys</th><th>Does</th></tr></thead>\n<tbody>\n", esc(zone)));
        for (on, l) in merged {
            let keys = if l.keys == "plain" { String::new() } else { format!("<kbd>{}</kbd>", esc(&l.keys)) };
            html.push_str(&format!(
                "<tr><td>{}</td><td>{}</td><td>{keys}</td><td>{}</td></tr>\n",
                esc(&on),
                esc(l.gesture),
                esc(l.does)
            ));
        }
        html.push_str("</tbody>\n</table>\n");
    }
    let path = site().join("docs/keys.html");
    let page = std::fs::read_to_string(&path).expect("site/docs/keys.html is the page the list goes in");
    let (begin, end) = ("<!-- written by tools/site.sh -->\n", "<!-- end of what tools/site.sh writes -->");
    let (Some(from), Some(to)) = (page.find(begin), page.find(end)) else { panic!("keys.html has lost its markers") };
    let page = format!("{}{begin}{html}{}", &page[..from], &page[to..]);
    std::fs::write(&path, page).unwrap();
    eprintln!("site: {}", path.display());
}

/// Each action's title and the menu it is first in.
fn titled(items: &[MenuItem], menu: &'static str, out: &mut HashMap<String, (String, String)>) {
    for item in items {
        match item {
            MenuItem::Action { id, title, .. } => {
                out.entry(id.to_string()).or_insert_with(|| (menu.to_string(), title.trim_end_matches('…').to_string()));
            }
            MenuItem::Sub { items, .. } => titled(items, menu, out),
            MenuItem::Separator => {}
        }
    }
}

/// What a key does, in words: the menus' title, and for a key that gives its action
/// arguments, what they say. Actions no menu lists are named here.
fn title_of(key: &moody_ui::WrittenKey, titles: &HashMap<String, (String, String)>) -> Option<(String, String)> {
    let a = &key.args;
    let num = |name: &str| a.get(name).and_then(|v| v.as_f64()).unwrap_or(0.0);
    let text = |name: &str| a.get(name).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let own = match key.action.as_str() {
        "cursor.move_by_bars" => Some((
            "Transport",
            format!(
                "Move the playhead {} bar{} {}",
                num("bars").abs(),
                if num("bars").abs() == 1.0 { "" } else { "s" },
                if num("bars") < 0.0 { "back" } else { "on" }
            ),
        )),
        "cursor.glide" => Some((
            "Transport",
            format!(
                "Glide the playhead {}{} while held",
                if num("speed") < 0.0 { "back" } else { "on" },
                if num("speed").abs() > 0.5 { ", fast" } else { "" }
            ),
        )),
        "cursor.set" => Some(("Transport", "Move the playhead to the start".to_string())),
        "set.recall" => Some(("View", format!("Show visibility set {}", text("set")))),
        "item.split_at_cursor" if a.get("exact").is_some() => {
            Some(("Item", "Split items exactly at the playhead, not between notes".to_string()))
        }
        "view.zoom_in" | "view.zoom_out" | "view.zoom_tracks_in" | "view.zoom_tracks_out" => None,
        "track.select_previous" | "track.select_next" if a.get("add").is_some() => Some((
            "Track",
            format!("Add the track {} to the selection", if key.action.ends_with("previous") { "above" } else { "below" }),
        )),
        "range.shift" => {
            Some(("Edit", format!("Shift the range a length {}", if num("lengths") < 0.0 { "earlier" } else { "later" })))
        }
        "note.move" => Some((
            "Editor",
            format!(
                "Move notes {} {}",
                if num("pitch").abs() == 12.0 { "an octave" } else { "a semitone" },
                if num("pitch") > 0.0 { "up" } else { "down" }
            ),
        )),
        "note.adjust_velocity" => {
            Some(("Editor", format!("{} velocity by {}", if num("by") > 0.0 { "Raise" } else { "Lower" }, num("by").abs())))
        }
        "editor.nudge" => Some((
            "Editor",
            if a.get("bars").is_some() {
                format!("Nudge notes a bar {}", if num("bars") < 0.0 { "earlier" } else { "later" })
            } else if a.get("fine").is_some() {
                format!("Nudge notes a little {}", if num("fine") < 0.0 { "earlier" } else { "later" })
            } else {
                format!("Nudge notes a grid step {}", if num("steps") < 0.0 { "earlier" } else { "later" })
            },
        )),
        _ => None,
    };
    if let Some((menu, title)) = own {
        return Some((menu.to_string(), title));
    }
    let (menu, title) = titles.get(&key.action).cloned().or_else(|| fallback(&key.action))?;
    // A key that gives arguments the title does not say: say them.
    let more = match (text("to").as_str(), a_add(key)) {
        ("left", add) => format!(" to the left{}", if add { ", adding it to the selection" } else { "" }),
        ("right", add) => format!(" to the right{}", if add { ", adding it to the selection" } else { "" }),
        ("up", add) => format!(" above{}", if add { ", adding it to the selection" } else { "" }),
        ("down", add) => format!(" below{}", if add { ", adding it to the selection" } else { "" }),
        ("song", _) => ": the song".into(),
        ("selection", _) => ": the selection".into(),
        ("focus", _) => ": the selected tracks tall, the rest low".into(),
        _ if a.get("steps").is_some() => if num("steps") < 0.0 { " back" } else { " on" }.into(),
        _ if a.get("n").is_some() => format!(": {}", num("n")),
        _ if key.action.contains("to_item") || a.get("end").is_some() => {
            if a.get("end").is_some() { ": the end" } else { ": the start" }.into()
        }
        _ if a.get("by").is_some() => if num("by") > 0.0 { ": taller" } else { ": lower" }.into(),
        _ => String::new(),
    };
    Some((menu, format!("{title}{more}")))
}

fn a_add(key: &moody_ui::WrittenKey) -> bool {
    key.args.get("add").and_then(|v| v.as_bool()).unwrap_or(false)
}

/// Titles for the actions the menus do not list.
fn fallback(action: &str) -> Option<(String, String)> {
    let (menu, title) = match action {
        "view.zoom_in" => ("View", "Zoom in"),
        "view.zoom_out" => ("View", "Zoom out"),
        "view.zoom_tracks_in" => ("View", "Make the tracks taller"),
        "view.zoom_tracks_out" => ("View", "Make the tracks lower"),
        _ => return None,
    };
    Some((menu.to_string(), title.to_string()))
}

/// The key the Mac's way and the others' way. ⌃ on a Mac is Alt+Shift elsewhere
/// (`keymap::CONTROL`), and ⌘ is Ctrl.
fn shown(key: &moody_ui::WrittenKey) -> (String, String) {
    if key.action == "view.toggle_full_screen" {
        return ("⌃⌘F".into(), "F11".into());
    }
    let parts: Vec<&str> = key.spec.split('+').collect();
    let (held, last) = parts.split_at(parts.len() - 1);
    let name = |k: &str, mac: bool| -> String {
        match k {
            "space" => "Space".into(),
            "enter" => if mac { "Return" } else { "Enter" }.into(),
            "backspace" => if mac { "⌫" } else { "Backspace" }.into(),
            "delete" => if mac { "⌦" } else { "Delete" }.into(),
            "tab" => "Tab".into(),
            "left" => "←".into(),
            "right" => "→".into(),
            "up" => "↑".into(),
            "down" => "↓".into(),
            "home" => "Home".into(),
            "end" => "End".into(),
            "pageup" => "Page Up".into(),
            "pagedown" => "Page Down".into(),
            k if k.len() == 1 => k.to_uppercase(),
            k => k.to_string(),
        }
    };
    let has = |m: &str| held.contains(&m);
    let mut mac = String::new();
    for (m, sym) in [("ctrl", "⌃"), ("alt", "⌥"), ("shift", "⇧"), ("cmd", "⌘")] {
        if has(m) {
            mac.push_str(sym);
        }
    }
    mac.push_str(&name(last[0], true));
    let mut other: Vec<String> = Vec::new();
    if has("cmd") {
        other.push("Ctrl".into());
    }
    if has("alt") || has("ctrl") {
        other.push("Alt".into());
    }
    if has("shift") || has("ctrl") {
        other.push("Shift".into());
    }
    other.push(name(last[0], false));
    (mac, other.join("+"))
}

fn esc(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}
