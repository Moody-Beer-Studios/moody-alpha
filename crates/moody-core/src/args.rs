//! Typed action arguments. An action declares its parameters; whoever runs it (a key
//! binding, the palette, a script) passes a JSON object, which is checked against the
//! declaration and completed with defaults before the action sees it.

use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Number,
    Bool,
    Text,
}

/// A default value. A parameter without one is required.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lit {
    Num(f64),
    Bool(bool),
    Text(&'static str),
}

#[derive(Clone, Copy, Debug)]
pub struct Param {
    pub name: &'static str,
    pub doc: &'static str,
    pub kind: Kind,
    pub default: Option<Lit>,
    /// What the palette calls it; empty is the name, in words.
    pub label: &'static str,
}

impl Param {
    pub const fn num(name: &'static str, doc: &'static str, default: Option<f64>) -> Self {
        let default = match default {
            Some(n) => Some(Lit::Num(n)),
            None => None,
        };
        Self { name, doc, kind: Kind::Number, default, label: "" }
    }

    pub const fn text(name: &'static str, doc: &'static str, default: Option<&'static str>) -> Self {
        let default = match default {
            Some(t) => Some(Lit::Text(t)),
            None => None,
        };
        Self { name, doc, kind: Kind::Text, default, label: "" }
    }

    pub const fn flag(name: &'static str, doc: &'static str, default: Option<bool>) -> Self {
        let default = match default {
            Some(b) => Some(Lit::Bool(b)),
            None => None,
        };
        Self { name, doc, kind: Kind::Bool, default, label: "" }
    }

    /// Called `label` where people read it, as the palette's fields.
    pub const fn labelled(self, label: &'static str) -> Self {
        Self { label, ..self }
    }

    /// What people read it as: its label, or its name with spaces and a capital.
    pub fn title(&self) -> String {
        if !self.label.is_empty() {
            return self.label.to_string();
        }
        let word = |(n, w): (usize, &str)| match w {
            "db" => "dB".to_string(),
            "bpm" | "fx" | "id" => w.to_uppercase(),
            _ if n == 0 => w.chars().take(1).flat_map(char::to_uppercase).chain(w.chars().skip(1)).collect(),
            _ => w.to_string(),
        };
        self.name.split('_').enumerate().map(word).collect::<Vec<_>>().join(" ")
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Value {
    Num(f64),
    Bool(bool),
    Text(String),
}

/// Checked arguments: every declared parameter is present and has the declared type.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Args(BTreeMap<&'static str, Value>);

impl Args {
    /// Checks `given` (a JSON object, or null for "no arguments") against `params`.
    pub fn parse(params: &[Param], given: &serde_json::Value) -> Result<Args, String> {
        let empty = serde_json::Map::new();
        let given = match given {
            serde_json::Value::Null => &empty,
            serde_json::Value::Object(map) => map,
            _ => return Err("arguments must be an object".into()),
        };
        if let Some(unknown) = given.keys().find(|k| !params.iter().any(|p| p.name == k.as_str())) {
            return Err(format!("unknown argument \"{unknown}\""));
        }
        let mut args = BTreeMap::new();
        for p in params {
            let value = match (given.get(p.name), p.default) {
                (Some(v), _) => match (p.kind, v) {
                    (Kind::Number, serde_json::Value::Number(n)) => n.as_f64().filter(|n| n.is_finite()).map(Value::Num),
                    (Kind::Bool, serde_json::Value::Bool(b)) => Some(Value::Bool(*b)),
                    (Kind::Text, serde_json::Value::String(s)) => Some(Value::Text(s.clone())),
                    _ => None,
                }
                .ok_or_else(|| format!("argument \"{}\" must be a {}", p.name, kind_name(p.kind)))?,
                (None, Some(Lit::Num(n))) => Value::Num(n),
                (None, Some(Lit::Bool(b))) => Value::Bool(b),
                (None, Some(Lit::Text(t))) => Value::Text(t.into()),
                (None, None) => return Err(format!("argument \"{}\" is required", p.name)),
            };
            args.insert(p.name, value);
        }
        Ok(Args(args))
    }

    /// A number argument. Panics if the action did not declare it: that is a bug in the
    /// action, not bad input.
    pub fn num(&self, name: &str) -> f64 {
        match self.0.get(name) {
            Some(Value::Num(n)) => *n,
            _ => panic!("action reads undeclared number argument \"{name}\""),
        }
    }

    pub fn flag(&self, name: &str) -> bool {
        match self.0.get(name) {
            Some(Value::Bool(b)) => *b,
            _ => panic!("action reads undeclared flag argument \"{name}\""),
        }
    }

    /// Whether the action declared `name`.
    pub fn has(&self, name: &str) -> bool {
        self.0.contains_key(name)
    }

    pub fn text(&self, name: &str) -> &str {
        match self.0.get(name) {
            Some(Value::Text(t)) => t,
            _ => panic!("action reads undeclared text argument \"{name}\""),
        }
    }
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Number => "number",
        Kind::Bool => "true or false",
        Kind::Text => "text",
    }
}
