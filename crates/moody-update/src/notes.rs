//! Release notes: `CHANGELOG.md`, a `## <version> …` heading for each release, newest first,
//! and the little Markdown What's changed draws: paragraphs, `### ` headings, `- ` lists,
//! **bold**, `code`, [links](url) and pictures (a line that is only `![caption](path)`).

use crate::version::Version;

/// A version's part of the changelog.
#[derive(Clone, Debug, PartialEq)]
pub struct Notes {
    pub version: Version,
    /// What follows the version on its heading (a date, "not released yet").
    pub after: String,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Heading(String),
    Para(Vec<Span>),
    Item(Vec<Span>),
    Picture { caption: String, path: String },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Span {
    Text(String),
    Bold(String),
    Code(String),
    Link { text: String, url: String },
}

/// Every version's notes in `changelog`, as it lists them (newest first). A `## ` heading whose
/// first word is not a version is not a version's.
pub fn parse(changelog: &str) -> Vec<Notes> {
    let mut all: Vec<(Version, String, String)> = Vec::new();
    for line in changelog.lines() {
        if let Some(heading) = line.strip_prefix("## ") {
            let mut words = heading.trim().splitn(2, char::is_whitespace);
            if let Some(version) = words.next().and_then(Version::parse) {
                let after = words.next().unwrap_or_default().trim().trim_start_matches(['—', '-']).trim();
                let after = after.trim_start_matches('(').trim_end_matches(')').to_owned();
                all.push((version, after, String::new()));
                continue;
            }
        }
        if let Some((_, _, body)) = all.last_mut() {
            body.push_str(line);
            body.push('\n');
        }
    }
    all.into_iter().map(|(version, after, body)| Notes { version, after, blocks: blocks(&body) }).collect()
}

/// The notes of the versions after `had` up to and including `running`, newest first: what an
/// update brought. With no `had`, the newest that is not newer than the running one alone.
pub fn since<'a>(all: &'a [Notes], had: Option<&Version>, running: &Version) -> Vec<&'a Notes> {
    let upto = all.iter().filter(|n| n.version <= *running);
    match had {
        Some(had) => upto.filter(|n| n.version > *had).collect(),
        None => upto.take(1).collect(),
    }
}

/// The blocks of a body of Markdown. Lines of a paragraph or an item are joined.
pub fn blocks(body: &str) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    // Whether the last block takes the next line.
    let mut open = false;
    for line in body.lines() {
        let text = line.trim();
        if text.is_empty() {
            open = false;
            continue;
        }
        if let Some(heading) = text.strip_prefix("### ").or_else(|| text.strip_prefix("#### ")) {
            out.push(Block::Heading(heading.trim().to_owned()));
            open = false;
        } else if let Some(picture) = picture(text.strip_prefix("- ").unwrap_or(text)) {
            out.push(picture);
            open = false;
        } else if let Some(item) = text.strip_prefix("- ").or_else(|| text.strip_prefix("* ")) {
            out.push(Block::Item(spans(item)));
            open = true;
        } else if open && line.starts_with(char::is_whitespace) || open && matches!(out.last(), Some(Block::Para(_))) {
            // The line goes on with the item or paragraph above it.
            match out.last_mut() {
                Some(Block::Item(s) | Block::Para(s)) => {
                    s.push(Span::Text(" ".into()));
                    s.extend(spans(text));
                }
                _ => out.push(Block::Para(spans(text))),
            }
        } else {
            out.push(Block::Para(spans(text)));
            open = true;
        }
    }
    out
}

fn picture(text: &str) -> Option<Block> {
    let rest = text.strip_prefix("![")?;
    let (caption, rest) = rest.split_once("](")?;
    let path = rest.strip_suffix(')')?;
    Some(Block::Picture { caption: caption.to_owned(), path: path.to_owned() })
}

/// The spans of a line: **bold**, `code`, [words](url), the rest text.
pub fn spans(text: &str) -> Vec<Span> {
    let mut out = Vec::new();
    let mut plain = String::new();
    let mut rest = text;
    let flush = |plain: &mut String, out: &mut Vec<Span>| {
        if !plain.is_empty() {
            out.push(Span::Text(std::mem::take(plain)));
        }
    };
    while let Some(c) = rest.chars().next() {
        let taken = match c {
            '*' if rest.starts_with("**") => rest[2..].find("**").map(|end| {
                flush(&mut plain, &mut out);
                out.push(Span::Bold(rest[2..2 + end].to_owned()));
                4 + end
            }),
            '`' => rest[1..].find('`').map(|end| {
                flush(&mut plain, &mut out);
                out.push(Span::Code(rest[1..1 + end].to_owned()));
                2 + end
            }),
            '[' => rest[1..].split_once("](").and_then(|(words, after)| {
                let end = after.find(')')?;
                (!words.contains(']')).then(|| {
                    flush(&mut plain, &mut out);
                    out.push(Span::Link { text: words.to_owned(), url: after[..end].to_owned() });
                    1 + words.len() + 2 + end + 1
                })
            }),
            _ => None,
        };
        match taken {
            Some(n) => rest = &rest[n..],
            None => {
                plain.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    flush(&mut plain, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "# What's changed\n\nIntro.\n\n## 0.1.0-alpha.2 — 8 January 2027\n\nA quieter month.\n\n### New\n\n\
        - The Piano has a soft pedal. [How the pedals work](docs/piano)\n- ![The soft pedal's row](changelog/0.1.0-alpha.2/soft.png)\n\
        - A **long** item\n  that goes on.\n\n## 0.1.0-alpha.1 (not released yet)\n\nThe first.\n\n## Older\n\nNot a version.\n";

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn each_version_has_its_part_of_the_changelog() {
        let all = parse(LOG);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].version, v("0.1.0-alpha.2"));
        assert_eq!(all[0].after, "8 January 2027");
        assert_eq!(all[1].after, "not released yet");
        assert_eq!(all[0].blocks[1], Block::Heading("New".into()));
        assert_eq!(
            all[0].blocks[3],
            Block::Picture { caption: "The soft pedal's row".into(), path: "changelog/0.1.0-alpha.2/soft.png".into() }
        );
        assert_eq!(
            all[0].blocks[4],
            Block::Item(vec![
                Span::Text("A ".into()),
                Span::Bold("long".into()),
                Span::Text(" item".into()),
                Span::Text(" ".into()),
                Span::Text("that goes on.".into())
            ])
        );
    }

    #[test]
    fn an_update_shows_the_versions_it_brought() {
        let all = parse(LOG);
        let shown = |had: Option<&str>, running: &str| {
            since(&all, had.map(v).as_ref(), &v(running)).iter().map(|n| n.version.to_string()).collect::<Vec<_>>()
        };
        assert_eq!(shown(Some("0.0.9"), "0.1.0-alpha.2"), ["0.1.0-alpha.2", "0.1.0-alpha.1"]);
        assert_eq!(shown(Some("0.1.0-alpha.1"), "0.1.0-alpha.2"), ["0.1.0-alpha.2"]);
        assert_eq!(shown(None, "0.1.0-alpha.1"), ["0.1.0-alpha.1"]);
        // A build between releases shows the last release's.
        assert_eq!(shown(None, "0.1.0-alpha.3"), ["0.1.0-alpha.2"]);
    }

    #[test]
    fn links_bold_and_code_are_read_from_a_line() {
        assert_eq!(
            spans("See [the docs](docs/piano), `moody render` and **this**."),
            vec![
                Span::Text("See ".into()),
                Span::Link { text: "the docs".into(), url: "docs/piano".into() },
                Span::Text(", ".into()),
                Span::Code("moody render".into()),
                Span::Text(" and ".into()),
                Span::Bold("this".into()),
                Span::Text(".".into()),
            ]
        );
        assert_eq!(spans("a [lone bracket and * star"), vec![Span::Text("a [lone bracket and * star".into())]);
    }
}
