//! The text of an `.rpp`: nested chunks, each opened by a line `<NAME args…` and closed by
//! a line `>`, holding lines of space-separated tokens and further chunks.
//!
//! Every line is kept as it was read, indentation and line ending included, so that a file
//! read and written unchanged is the same bytes, and one changed in a single place differs
//! from what Reaper wrote only there. A line is split into tokens when it is asked for.
//!
//! A token is bare, or quoted with `"`, `'` or a backtick when it holds a space, is empty,
//! or starts with a quote; the quote is one the text does not hold. Text that holds all
//! three has its backticks turned into `'` and is quoted with backticks, as Reaper does.

use std::fmt;

/// Why a file could not be read: what was wrong and on which line, counted from 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for Error {}

/// A whole file: the project chunk, with whatever stood before and after it.
#[derive(Clone, Debug, PartialEq)]
pub struct Rpp {
    /// A byte order mark, if the file starts with one.
    before: String,
    pub root: Chunk,
    /// Blank lines after the last `>`.
    after: String,
}

/// A chunk: its opening line, what it holds, and its closing line.
#[derive(Clone, Debug, PartialEq)]
pub struct Chunk {
    head: Line,
    pub body: Vec<Node>,
    close: Line,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Line(Line),
    Chunk(Chunk),
}

/// One line as it was read: its text, indentation included, and what ended it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    text: String,
    eol: &'static str,
}

impl Line {
    /// The line's tokens; the first is its key (`NAME`, `POSITION`, or `<TRACK` without
    /// its `<` for a chunk's opening line).
    pub fn tokens(&self) -> Vec<String> {
        tokens(self.content())
    }

    /// The first token, as written.
    pub fn key(&self) -> &str {
        self.content().split_whitespace().next().unwrap_or("")
    }

    /// The text without its indentation.
    pub fn content(&self) -> &str {
        self.text.trim_start()
    }

    fn indent(&self) -> &str {
        &self.text[..self.text.len() - self.content().len()]
    }
}

impl Rpp {
    pub fn parse(text: &str) -> Result<Rpp, Error> {
        let (before, text) = match text.strip_prefix('\u{feff}') {
            Some(rest) => ("\u{feff}".to_owned(), rest),
            None => (String::new(), text),
        };
        let mut lines = text.split_inclusive('\n').enumerate().map(|(n, raw)| (n + 1, split_eol(raw))).peekable();
        // Blank lines before the project are not Reaper's; refused, so that `before` stays a BOM.
        let Some((n, head)) = lines.next() else {
            return Err(Error { line: 1, message: "the file is empty".into() });
        };
        if !head.content().starts_with('<') {
            return Err(Error { line: n, message: "a Reaper project starts with `<REAPER_PROJECT`".into() });
        }
        let root = read_chunk(head, n, &mut lines)?;
        let mut after = String::new();
        for (n, line) in lines {
            if !line.content().is_empty() {
                return Err(Error { line: n, message: "something follows the end of the project".into() });
            }
            after.push_str(&line.text);
            after.push_str(line.eol);
        }
        Ok(Rpp { before, root, after })
    }

    /// The file's text: the same bytes it was read from, apart from what was changed.
    pub fn text(&self) -> String {
        let mut out = self.before.clone();
        self.root.write(&mut out);
        out.push_str(&self.after);
        out
    }
}

fn split_eol(raw: &str) -> Line {
    for eol in ["\r\n", "\n"] {
        if let Some(text) = raw.strip_suffix(eol) {
            return Line { text: text.to_owned(), eol };
        }
    }
    Line { text: raw.to_owned(), eol: "" }
}

fn read_chunk(head: Line, at: usize, lines: &mut impl Iterator<Item = (usize, Line)>) -> Result<Chunk, Error> {
    let mut body = Vec::new();
    while let Some((n, line)) = lines.next() {
        let content = line.content();
        if content == ">" {
            return Ok(Chunk { head, body, close: line });
        }
        if content.starts_with('<') {
            body.push(Node::Chunk(read_chunk(line, n, lines)?));
        } else {
            body.push(Node::Line(line));
        }
    }
    Err(Error { line: at, message: format!("the chunk `{}` is never closed", head.content()) })
}

impl Chunk {
    /// A new chunk `<name args…`, to be put into another with `push_chunk`, which indents it.
    pub fn new(name: &str, args: &[&str]) -> Chunk {
        let head = Line { text: format!("<{}", join(name, args)), eol: "\n" };
        Chunk { head, body: Vec::new(), close: Line { text: ">".into(), eol: "\n" } }
    }

    /// Its name, without the `<`: `REAPER_PROJECT`, `TRACK`, `ITEM`, `SOURCE`.
    pub fn name(&self) -> &str {
        &self.head.key()[1..]
    }

    /// What follows the name on its opening line: a track's GUID, a source's kind.
    pub fn args(&self) -> Vec<String> {
        self.head.tokens().split_off(1)
    }

    /// The chunks it holds directly that have this name, in order.
    pub fn chunks<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Chunk> {
        self.body.iter().filter_map(move |node| match node {
            Node::Chunk(c) if c.name() == name => Some(c),
            _ => None,
        })
    }

    pub fn chunks_mut<'a>(&'a mut self, name: &'a str) -> impl Iterator<Item = &'a mut Chunk> {
        self.body.iter_mut().filter_map(move |node| match node {
            Node::Chunk(c) if c.name() == name => Some(c),
            _ => None,
        })
    }

    pub fn chunk(&self, name: &str) -> Option<&Chunk> {
        self.body.iter().find_map(|node| match node {
            Node::Chunk(c) if c.name() == name => Some(c),
            _ => None,
        })
    }

    /// Its lines that are not chunks, in order.
    pub fn lines(&self) -> impl Iterator<Item = &Line> {
        self.body.iter().filter_map(|node| match node {
            Node::Line(l) => Some(l),
            Node::Chunk(_) => None,
        })
    }

    /// What follows `key` on the first of its lines that starts with it.
    pub fn get(&self, key: &str) -> Option<Vec<String>> {
        self.lines().find(|l| l.key() == key).map(|l| l.tokens().split_off(1))
    }

    /// Of every line that starts with `key`, what follows it.
    pub fn get_all<'a>(&'a self, key: &'a str) -> impl Iterator<Item = Vec<String>> + 'a {
        self.lines().filter(move |l| l.key() == key).map(|l| l.tokens().split_off(1))
    }

    /// The first value after `key`, as a number.
    pub fn number(&self, key: &str) -> Option<f64> {
        self.get(key)?.first()?.parse().ok()
    }

    /// Sets the first line that starts with `key` to `key values…`, or adds one at the end of
    /// the lines before its first chunk, where Reaper puts a chunk's own settings.
    pub fn set(&mut self, key: &str, values: &[&str]) {
        let text = format!("{}{}", self.inner_indent(), join(key, values));
        let eol = self.head.eol;
        if let Some(line) = self.body.iter_mut().find_map(|node| match node {
            Node::Line(l) if l.key() == key => Some(l),
            _ => None,
        }) {
            // Its own indentation and line ending stay.
            line.text = format!("{}{}", line.indent(), join(key, values));
            return;
        }
        let at = self.body.iter().position(|n| matches!(n, Node::Chunk(_))).unwrap_or(self.body.len());
        self.body.insert(at, Node::Line(Line { text, eol }));
    }

    /// Adds a line `key values…` at the end.
    pub fn push(&mut self, key: &str, values: &[&str]) {
        let text = format!("{}{}", self.inner_indent(), join(key, values));
        self.body.push(Node::Line(Line { text, eol: self.head.eol }));
    }

    /// Adds `chunk` at the end, indented as this chunk's contents are and ended as its lines are.
    pub fn push_chunk(&mut self, mut chunk: Chunk) {
        chunk.reindent(&self.inner_indent(), self.head.eol);
        self.body.push(Node::Chunk(chunk));
    }

    /// Removes the chunks it holds directly for which `drop` says so.
    pub fn remove_chunks(&mut self, mut drop: impl FnMut(&Chunk) -> bool) {
        self.body.retain(|node| !matches!(node, Node::Chunk(c) if drop(c)));
    }

    fn inner_indent(&self) -> String {
        // The indentation of what it holds already; else two spaces more than its own.
        let held = self.body.iter().map(|n| match n {
            Node::Line(l) => l,
            Node::Chunk(c) => &c.head,
        });
        held.into_iter().next().map_or_else(|| format!("{}  ", self.head.indent()), |l| l.indent().to_owned())
    }

    fn reindent(&mut self, indent: &str, eol: &'static str) {
        let strip = self.head.indent().len();
        let fix = |line: &mut Line| {
            let own = line.indent().len().saturating_sub(strip);
            line.text = format!("{indent}{}{}", " ".repeat(own), line.content());
            line.eol = eol;
        };
        fix(&mut self.head);
        fix(&mut self.close);
        let inner = format!("{indent}  ");
        for node in &mut self.body {
            match node {
                Node::Line(l) => {
                    l.text = format!("{inner}{}", l.content());
                    l.eol = eol;
                }
                Node::Chunk(c) => c.reindent(&inner, eol),
            }
        }
    }

    fn write(&self, out: &mut String) {
        let mut put = |line: &Line| {
            out.push_str(&line.text);
            out.push_str(line.eol);
        };
        put(&self.head);
        for node in &self.body {
            match node {
                Node::Line(l) => {
                    out.push_str(&l.text);
                    out.push_str(l.eol);
                }
                Node::Chunk(c) => c.write(out),
            }
        }
        out.push_str(&self.close.text);
        out.push_str(self.close.eol);
    }
}

fn join(key: &str, values: &[&str]) -> String {
    std::iter::once(key.to_owned()).chain(values.iter().map(|v| quote(v))).collect::<Vec<_>>().join(" ")
}

/// The tokens of one line, its quotes taken off.
pub fn tokens(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = line.trim_start();
    while !rest.is_empty() {
        let first = rest.chars().next().unwrap_or(' ');
        if matches!(first, '"' | '\'' | '`') {
            let inner = &rest[1..];
            // An unclosed quote runs to the end of the line, as Reaper reads it.
            let end = inner.find(first).unwrap_or(inner.len());
            out.push(inner[..end].to_owned());
            rest = inner.get(end + 1..).unwrap_or("");
        } else {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            out.push(rest[..end].to_owned());
            rest = &rest[end..];
        }
        rest = rest.trim_start();
    }
    out
}

/// `text` as a token: bare when it can be, else in a quote it does not hold.
pub fn quote(text: &str) -> String {
    let needs = text.is_empty() || text.contains(char::is_whitespace) || text.starts_with(['"', '\'', '`']);
    if !needs {
        return text.to_owned();
    }
    for q in ['"', '\'', '`'] {
        if !text.contains(q) {
            return format!("{q}{text}{q}");
        }
    }
    format!("`{}`", text.replace('`', "'"))
}
