//! The connections to models (Settings › Assistant): each a name, a format, an address and a
//! model, kept in `assistant.toml` beside the settings. Keys are never in the file: they are
//! in the system's keychain under the connection's id (`keys.rs`).

use std::path::Path;
use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, value};

/// What a service speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// Chat completions with tools as functions: the local servers (Ollama, LM Studio,
    /// llama.cpp, vLLM) and most hosted ones (OpenAI, OpenRouter, Mistral, Groq, Gemini's
    /// compatible address). The address ends where `/chat/completions` would follow.
    OpenAi,
    /// The Messages API, for Claude. The address is the host: `/v1/messages` follows.
    Anthropic,
}

impl Format {
    pub const ALL: [Format; 2] = [Format::OpenAi, Format::Anthropic];

    /// As the file has it.
    pub fn key(self) -> &'static str {
        match self {
            Format::OpenAi => "openai",
            Format::Anthropic => "anthropic",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Format::OpenAi => "OpenAI-compatible",
            Format::Anthropic => "Anthropic",
        }
    }

    pub fn of_key(key: &str) -> Option<Format> {
        Format::ALL.into_iter().find(|format| format.key() == key)
    }
}

/// A place a connection usually goes to, offered by *New connection*.
#[derive(Clone, Copy, Debug)]
pub struct Known {
    pub name: &'static str,
    pub format: Format,
    pub address: &'static str,
}

/// The places offered, local ones first.
pub const KNOWN: &[Known] = &[
    Known { name: "Ollama", format: Format::OpenAi, address: "http://localhost:11434/v1" },
    Known { name: "LM Studio", format: Format::OpenAi, address: "http://localhost:1234/v1" },
    Known { name: "llama.cpp", format: Format::OpenAi, address: "http://localhost:8080/v1" },
    Known { name: "vLLM", format: Format::OpenAi, address: "http://localhost:8000/v1" },
    Known { name: "Anthropic", format: Format::Anthropic, address: "https://api.anthropic.com" },
    Known { name: "OpenAI", format: Format::OpenAi, address: "https://api.openai.com/v1" },
    Known { name: "OpenRouter", format: Format::OpenAi, address: "https://openrouter.ai/api/v1" },
    Known { name: "Mistral", format: Format::OpenAi, address: "https://api.mistral.ai/v1" },
    Known { name: "Groq", format: Format::OpenAi, address: "https://api.groq.com/openai/v1" },
    Known { name: "Gemini", format: Format::OpenAi, address: "https://generativelanguage.googleapis.com/v1beta/openai" },
];

#[derive(Clone, Debug, PartialEq)]
pub struct Connection {
    /// Made once, kept through renames: the keychain's entry is under it.
    pub id: String,
    pub name: String,
    pub format: Format,
    pub address: String,
    /// As the service lists it; empty until one is chosen.
    pub model: String,
    /// A hosted one was agreed to: its first use asked, and *Send* was pressed.
    pub agreed: bool,
    /// The service refused tools: it is asked without them, and answers without proposals.
    pub no_tools: bool,
}

impl Connection {
    pub fn new(name: &str, format: Format, address: &str) -> Self {
        Connection {
            id: uuid::Uuid::now_v7().to_string(),
            name: name.into(),
            format,
            address: address.trim().trim_end_matches('/').into(),
            model: String::new(),
            agreed: false,
            no_tools: false,
        }
    }

    /// The host and port of the address, as said to someone: `localhost:11434`.
    pub fn host(&self) -> String {
        host_of(&self.address)
    }

    /// This computer or this network: nothing said to it leaves for a service elsewhere.
    pub fn is_local(&self) -> bool {
        is_local(&self.address)
    }
}

pub fn host_of(address: &str) -> String {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    host.rsplit_once('@').map_or(host, |(_, host)| host).to_string()
}

/// Told from the address alone: the loopback names and addresses, a name ending `.local`,
/// and the private ranges of IPv4.
pub fn is_local(address: &str) -> bool {
    let host = host_of(address);
    let name = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(v6).to_string(),
        None => host.rsplit_once(':').map_or(host.as_str(), |(name, _)| name).to_string(),
    }
    .to_ascii_lowercase();
    if name == "localhost" || name.ends_with(".localhost") || name.ends_with(".local") || name == "::1" {
        return true;
    }
    match name.parse::<std::net::Ipv4Addr>() {
        Ok(ip) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        Err(_) => false,
    }
}

/// The connections and which one `@Moody` asks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Connections {
    pub list: Vec<Connection>,
    /// The id of the one in use. With none named, the first.
    pub used: Option<String>,
}

impl Connections {
    /// What `path` holds; a file that is not there is none. Lines that cannot be read are
    /// left out and said.
    pub fn load(path: &Path) -> (Connections, Vec<String>) {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(_) => return (Connections::default(), Vec::new()),
        };
        Connections::parse(&text)
    }

    pub fn parse(text: &str) -> (Connections, Vec<String>) {
        let mut problems = Vec::new();
        let doc: DocumentMut = match text.parse() {
            Ok(doc) => doc,
            Err(err) => return (Connections::default(), vec![format!("assistant.toml: {}", err.message())]),
        };
        let used = doc.get("use").and_then(|item| item.as_str()).map(String::from);
        let mut list = Vec::new();
        if let Some(tables) = doc.get("connection").and_then(|item| item.as_array_of_tables()) {
            for (n, table) in tables.iter().enumerate() {
                let text = |key: &str| table.get(key).and_then(|item| item.as_str()).unwrap_or_default().to_string();
                let flag = |key: &str| table.get(key).and_then(|item| item.as_bool()).unwrap_or(false);
                let Some(format) = Format::of_key(&text("format")) else {
                    problems.push(format!("assistant.toml: connection {} has no format Moody knows", n + 1));
                    continue;
                };
                let id = text("id");
                if id.is_empty() || list.iter().any(|c: &Connection| c.id == id) {
                    problems.push(format!("assistant.toml: connection {} has no id of its own", n + 1));
                    continue;
                }
                list.push(Connection {
                    id,
                    name: text("name"),
                    format,
                    address: text("address"),
                    model: text("model"),
                    agreed: flag("agreed"),
                    no_tools: flag("no_tools"),
                });
            }
        }
        (Connections { list, used }, problems)
    }

    pub fn text(&self) -> String {
        let mut doc = DocumentMut::new();
        if let Some(used) = &self.used {
            doc["use"] = value(used.as_str());
        }
        let mut tables = ArrayOfTables::new();
        for c in &self.list {
            let mut table = Table::new();
            table["id"] = value(c.id.as_str());
            table["name"] = value(c.name.as_str());
            table["format"] = value(c.format.key());
            table["address"] = value(c.address.as_str());
            table["model"] = value(c.model.as_str());
            if c.agreed {
                table["agreed"] = value(true);
            }
            if c.no_tools {
                table["no_tools"] = value(true);
            }
            tables.push(table);
        }
        if !tables.is_empty() {
            doc.insert("connection", Item::ArrayOfTables(tables));
        }
        format!("# Moody's connections to models. The keys are in the system's keychain, not here.\n{doc}")
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, self.text())
    }

    /// The one `@Moody` asks.
    pub fn used(&self) -> Option<&Connection> {
        self.used.as_ref().and_then(|id| self.get(id)).or_else(|| self.list.first())
    }

    pub fn get(&self, id: &str) -> Option<&Connection> {
        self.list.iter().find(|c| c.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut Connection> {
        self.list.iter_mut().find(|c| c.id == id)
    }

    /// A name no other connection has, from `name`: "Ollama", "Ollama 2".
    pub fn fresh_name(&self, name: &str) -> String {
        let taken = |candidate: &str| self.list.iter().any(|c| c.name.eq_ignore_ascii_case(candidate));
        if !taken(name) {
            return name.to_string();
        }
        (2..).map(|n| format!("{name} {n}")).find(|candidate| !taken(candidate)).unwrap_or_default()
    }
}
