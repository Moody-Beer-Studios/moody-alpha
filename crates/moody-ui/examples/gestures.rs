//! Writes the list of pointer gestures from the table the window goes by
//! (`moody_ui::listed`): `tools/gestures.sh` runs it. It keeps the head and the style of
//! the page it is given and writes the rest anew.
//!
//! `gestures <page.html> <seen.txt> <out.html>`: `seen.txt` holds the numbers of the lines
//! the tests ran (`MOODY_GESTURES_SEEN`).

use moody_ui::{Listed, listed};
use std::collections::BTreeSet;
use std::fmt::Write;

const COLUMNS: [&str; 5] = ["click", "double click", "drag", "right click", "wheel"];
const SCRIPT: &str = r#"<script>
// The filters over the list. The rows are in the page as written; this only hides.
(function () {
  const bar = document.getElementById('ifilt'), list = document.getElementById('ilist');
  if (!bar || !list) return;
  const rows = [...list.tBodies[0].rows], n = document.getElementById('icount');
  const val = k => bar.querySelector(`[data-f="${k}"]`).value;
  function run() {
    const z = val('z'), g = val('g'), m = val('m'), d = val('d'), q = val('q').trim().toLowerCase();
    let shown = 0;
    for (const r of rows) {
      const ms = r.dataset.m, dead = r.classList.contains('dead');
      const ok = (!z || r.cells[0].textContent === z) && (!g || r.dataset.g === g)
        && (!m || (m === 'none' ? ms === 'none' : ms.split('+').includes(m)))
        && (!d || (d === '0') === dead) && (!q || r.textContent.toLowerCase().includes(q));
      r.hidden = !ok; if (ok) shown++;
    }
    n.textContent = shown + ' of ' + rows.length;
  }
  bar.addEventListener('input', run); run();
})();
</script>
"#;

fn esc(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The keys a line wants down, as the symbols it is listed under: none for a plain line.
fn held(line: &Listed) -> String {
    line.keys.chars().take_while(|c| "⌃⌥⇧⌘".contains(*c)).collect()
}

/// As the filter names them: "none", or "cmd+alt".
fn held_names(line: &Listed) -> String {
    let names: Vec<&str> = held(line)
        .chars()
        .map(|c| match c {
            '⌃' => "ctrl",
            '⌥' => "alt",
            '⇧' => "shift",
            _ => "cmd",
        })
        .collect();
    if names.is_empty() { "none".into() } else { names.join("+") }
}

fn options(values: &[&str]) -> String {
    values.iter().map(|v| format!("<option value=\"{}\">{}</option>", esc(v), esc(v))).collect()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, page, seen, out] = args.as_slice() else {
        eprintln!("gestures <page.html> <seen.txt> <out.html>");
        std::process::exit(2);
    };
    let page = std::fs::read_to_string(page).expect("the page as it is");
    let head = &page[..page.find("<div class=\"page\">").expect("the page's body")];
    let seen: BTreeSet<usize> =
        std::fs::read_to_string(seen).unwrap_or_default().lines().filter_map(|l| l.trim().parse().ok()).collect();
    let lines = listed();

    let mut zones: Vec<&str> = Vec::new();
    let mut places: Vec<(&str, &str)> = Vec::new();
    for line in &lines {
        if !zones.contains(&line.zone) {
            zones.push(line.zone);
        }
        if !places.contains(&(line.zone, line.on)) {
            places.push((line.zone, line.on));
        }
    }
    let live = lines.iter().filter(|l| !l.does.is_empty()).count();
    let free = lines.len() - live;
    let claimed = lines.iter().filter(|l| l.gesture != "hover" && !l.does.is_empty());
    let (held_by_test, claimable) = (claimed.clone().filter(|l| seen.contains(&l.line)).count(), claimed.count());

    let mut body = String::new();
    let _ = write!(
        body,
        r#"<div class="page">
  <section class="intro">
    <span class="eyebrow">Moody · as built</span>
    <h1>Every pointer gesture, by place</h1>
    <p class="lede">{live} gestures on {} things that can be pointed at, in {} zones: what a click, a double click, a drag, a right click, the wheel and a drop do, with each modifier. {free} more are gestures that were looked at and do nothing, so they are free.</p>
    <p class="lede">This page is written from the table the window itself goes by (<code>crates/moody-ui/src/gestures</code>): a handler names the place a press landed on and what the press turned out to be, the line for the keys down at the press is looked up (a key the handler reads later, such as <kbd>⌘</kbd> against snapping, counts as it is then), and a gesture with no line fails the tests. So a line here cannot say something the code does not do with that place and keys, and no two lines can answer the same gesture. What a line <i>says</i> it does is written by hand; the last column says whether a test ran it (<i>test</i>), only the code answers it (<i>code</i>), or it is said by the table alone, as a free gesture or what a hover shows (<i>table</i>): {held_by_test} of the {claimable} lines that a handler answers were run by the window tests, the others are held by the code only. What the keys mean, where meanings meet and what is free is summed up in the design page, <a href="https://claude.ai/artifact/J34MeavF4a18xnHGDh5W5x">Moody Window Layout</a>, in its section <code>#interactions</code>.</p>
  </section>
"#,
        places.len(),
        zones.len(),
    );

    // The grid: a line per place, a column per gesture, a mark per key that means something.
    body.push_str(
        r#"  <section class="sec" id="grid">
    <div class="body">
      <h2>What is taken</h2>
      <p>One line per thing that can be pointed at. A mark is a modifier that has a meaning there (rest on it to read which); <b class="mk">plain</b> is the gesture with no key held, or with keys that are not read. A ring is a gesture that was looked at and does nothing there, so it is free; a dot has no line in the table: nothing answers it.</p>
      <div class="tbl"><table class="imap"><thead><tr><th>On</th><th>Click</th><th>Double click</th><th>Drag</th><th>Right click</th><th>Wheel</th></tr></thead><tbody>"#,
    );
    for zone in &zones {
        let _ = write!(body, "<tr class=\"zrow\"><td colspan=\"6\">{}</td></tr>", esc(zone));
        for (_, on) in places.iter().filter(|(z, _)| z == zone) {
            let _ = write!(body, "<tr><td class=\"k\">{}</td>", esc(on));
            for column in COLUMNS {
                let here: Vec<&Listed> = lines.iter().filter(|l| l.zone == *zone && l.on == *on && l.gesture == column).collect();
                let mut marks: Vec<(String, Vec<String>)> = Vec::new();
                for line in here.iter().filter(|l| !l.does.is_empty()) {
                    let (mark, said) = (held(line), line.does.to_string());
                    match marks.iter_mut().find(|m| m.0 == mark) {
                        Some(found) => found.1.push(said),
                        None => marks.push((mark, vec![said])),
                    }
                }
                if marks.is_empty() {
                    body.push_str(if here.is_empty() { "<td class=f>·</td>" } else { "<td class=f>○</td>" });
                    continue;
                }
                body.push_str("<td>");
                for (mark, said) in marks {
                    let mark = if mark.is_empty() { "plain".to_string() } else { mark };
                    let _ = write!(body, "<b class=\"mk\" title=\"{}\">{mark}</b>", esc(&said.join(" / ")));
                }
                body.push_str("</td>");
            }
            body.push_str("</tr>");
        }
    }
    body.push_str("</tbody></table></div>\n    </div>\n  </section>\n");

    // The list: every line, to filter.
    let mut gestures: Vec<&str> = Vec::new();
    for line in &lines {
        if !gestures.contains(&line.gesture) {
            gestures.push(line.gesture);
        }
    }
    let _ = write!(
        body,
        r#"  <section class="sec" id="list">
    <div class="body">
      <h2>The list</h2>
      <div class="ifilt" id="ifilt"><label>Zone <select data-f="z"><option value="">All</option>{}</select></label><label>Gesture <select data-f="g"><option value="">All</option>{}</select></label><label>Modifier <select data-f="m"><option value="">Any</option><option value="none">None</option><option value="ctrl">⌃ ctrl</option><option value="alt">⌥ alt</option><option value="shift">⇧ shift</option><option value="cmd">⌘ cmd</option></select></label><label>Does <select data-f="d"><option value="">Anything</option><option value="1">Something</option><option value="0">Nothing</option></select></label><label>Find <input type="search" data-f="q" placeholder="any word"></label><span class="n" id="icount"></span></div>
      <div class="tbl"><table class="ilist" id="ilist"><thead><tr><th>Zone</th><th>On</th><th>Gesture</th><th>Does</th><th>Known from</th></tr></thead><tbody>"#,
        options(&zones),
        options(&gestures),
    );
    for line in &lines {
        let dead = line.does.is_empty();
        let keys = held(line);
        let kbd = if keys.is_empty() { String::new() } else { format!("<kbd>{keys}</kbd> ") };
        let also = match line.keys.split_once(" (") {
            Some((_, rest)) => {
                format!(" <span class=\"when\">Keys: {} ({}</span>", if keys.is_empty() { "none" } else { &keys }, esc(rest))
            }
            None if line.keys == "any keys" => " <span class=\"when\">Keys: not read</span>".to_string(),
            None => String::new(),
        };
        let does = if dead { format!("Nothing: {}.", esc(line.when)) } else { esc(line.does) };
        let when = if dead || line.when.is_empty() {
            String::new()
        } else {
            format!(" <span class=\"when\">When: {}</span>", esc(line.when))
        };
        let cursor = if line.cursor.is_empty() {
            String::new()
        } else {
            format!(" <span class=\"when\">Pointer: {}</span>", esc(line.cursor))
        };
        let known = match (line.gesture == "hover" || dead, seen.contains(&line.line)) {
            (true, _) => "<i class=r>table</i> not claimed",
            (false, true) => "<i class=t>test</i> run",
            (false, false) => "<i class=r>code</i> no test",
        };
        let _ = writeln!(
            body,
            "<tr{} data-g=\"{}\" data-m=\"{}\"><td>{}</td><td class=\"k\">{}</td><td class=\"g\">{kbd}{}</td><td>{does}{when}{also}{cursor}</td><td class=kn>{known}</td></tr>",
            if dead { " class=\"dead\"" } else { "" },
            esc(line.gesture),
            held_names(line),
            esc(line.zone),
            esc(line.on),
            esc(line.gesture),
        );
    }
    body.push_str("</tbody></table></div>\n    </div>\n  </section>\n</div>\n");

    std::fs::write(out, format!("{head}{body}{SCRIPT}")).expect("the page written");
    println!(
        "{live} gestures, {free} free, on {} places in {} zones; {held_by_test} of {claimable} answered lines run by the tests",
        places.len(),
        zones.len()
    );
}
