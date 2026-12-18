//! The two formats on the wire: a chat as each sends it, and a reply as each gives it back.
//! A chat keeps its messages in the format of its connection, the model's own turns as they
//! came, so that what a service sent (a thinking block, an id) goes back to it unchanged.

use crate::connection::Format;
use serde_json::{Value, json};

/// The Anthropic API version the requests are written for.
pub const ANTHROPIC_VERSION: &str = "2026-10-21";
/// The most an answer may be: room for a long one, short enough to come back whole without
/// streaming.
pub const MAX_TOKENS: u32 = 16000;

/// A tool the model may call: its name, what it does, its arguments as JSON Schema.
#[derive(Clone, Debug)]
pub struct Tool {
    pub name: String,
    pub doc: String,
    pub schema: Value,
}

/// A call of a tool in a reply.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub id: String,
    pub name: String,
    pub input: Value,
}

#[derive(Clone, Debug)]
pub struct Reply {
    pub text: String,
    pub calls: Vec<Call>,
    /// The model's turn as it is sent back.
    pub turn: Value,
    /// It stopped at `MAX_TOKENS`.
    pub cut: bool,
    /// The service declined to answer.
    pub declined: bool,
}

/// A conversation with a model, in its connection's format.
#[derive(Clone, Debug)]
pub struct Chat {
    pub format: Format,
    pub system: String,
    pub messages: Vec<Value>,
    pub tools: Vec<Tool>,
}

impl Chat {
    pub fn new(format: Format, system: &str) -> Self {
        Chat { format, system: system.into(), messages: Vec::new(), tools: Vec::new() }
    }

    pub fn user(&mut self, text: &str) {
        self.messages.push(match self.format {
            Format::OpenAi => json!({ "role": "user", "content": text }),
            Format::Anthropic => json!({ "role": "user", "content": [{ "type": "text", "text": text }] }),
        });
    }

    /// The model's turn, before the results of its calls.
    pub fn heard(&mut self, reply: &Reply) {
        self.messages.push(reply.turn.clone());
    }

    /// What each call gave: by the call's id, the words, and whether it failed.
    pub fn results(&mut self, results: &[(String, String, bool)]) {
        match self.format {
            Format::OpenAi => {
                for (id, content, failed) in results {
                    let content = if *failed { format!("Failed: {content}") } else { content.clone() };
                    self.messages.push(json!({ "role": "tool", "tool_call_id": id, "content": content }));
                }
            }
            Format::Anthropic => {
                let blocks: Vec<Value> = results
                    .iter()
                    .map(|(id, content, failed)| {
                        let mut block = json!({ "type": "tool_result", "tool_use_id": id, "content": content });
                        if *failed {
                            block["is_error"] = json!(true);
                        }
                        block
                    })
                    .collect();
                self.messages.push(json!({ "role": "user", "content": blocks }));
            }
        }
    }

    /// Where it is sent, after the connection's address.
    pub fn path(&self) -> &'static str {
        match self.format {
            Format::OpenAi => "/chat/completions",
            Format::Anthropic => "/v1/messages",
        }
    }

    /// The request's body for `model`; `tools` false leaves them out, for a service that
    /// refuses them.
    pub fn body(&self, model: &str, tools: bool) -> Value {
        let tools = if tools { self.tools.as_slice() } else { &[] };
        match self.format {
            Format::OpenAi => {
                let system = (!self.system.is_empty()).then(|| json!({ "role": "system", "content": self.system }));
                let messages: Vec<Value> = system.into_iter().chain(self.messages.iter().cloned()).collect();
                let mut body = json!({ "model": model, "messages": messages, "stream": false });
                if !tools.is_empty() {
                    body["tools"] = tools
                        .iter()
                        .map(|tool| {
                            json!({ "type": "function", "function": {
                                "name": tool.name, "description": tool.doc, "parameters": tool.schema } })
                        })
                        .collect();
                }
                body
            }
            Format::Anthropic => {
                let mut body = json!({ "model": model, "max_tokens": MAX_TOKENS, "messages": self.messages });
                if !self.system.is_empty() {
                    body["system"] = json!(self.system);
                }
                if !tools.is_empty() {
                    body["tools"] = tools
                        .iter()
                        .map(|tool| json!({ "name": tool.name, "description": tool.doc, "input_schema": tool.schema }))
                        .collect();
                }
                body
            }
        }
    }
}

/// A reply's body read: what was said and what was called.
pub fn read_reply(format: Format, body: &Value) -> Result<Reply, String> {
    match format {
        Format::OpenAi => {
            let choice = body["choices"].get(0).ok_or("the reply has no choices")?;
            let message = &choice["message"];
            let text = message["content"].as_str().unwrap_or_default().trim().to_string();
            let mut calls = Vec::new();
            for call in message["tool_calls"].as_array().into_iter().flatten() {
                let function = &call["function"];
                let name = function["name"].as_str().ok_or("a tool call has no name")?.to_string();
                // The arguments are JSON in a string; some servers give the object itself.
                let input = match &function["arguments"] {
                    Value::String(text) if text.trim().is_empty() => json!({}),
                    Value::String(text) => serde_json::from_str(text).unwrap_or(Value::String(text.clone())),
                    Value::Null => json!({}),
                    other => other.clone(),
                };
                let id = call["id"].as_str().map_or_else(|| format!("call_{}", calls.len()), String::from);
                calls.push(Call { id, name, input });
            }
            // Sent back as the service expects it: the content, and the calls as they came.
            let mut turn = json!({ "role": "assistant", "content": message["content"].clone() });
            if let Some(tool_calls) = message.get("tool_calls").filter(|calls| calls.is_array()) {
                turn["tool_calls"] = tool_calls.clone();
            }
            let finish = choice["finish_reason"].as_str().unwrap_or_default();
            Ok(Reply { text, calls, turn, cut: finish == "length", declined: finish == "content_filter" })
        }
        Format::Anthropic => {
            let content = body["content"].as_array().ok_or("the reply has no content")?;
            let mut text = Vec::new();
            let mut calls = Vec::new();
            for block in content {
                match block["type"].as_str() {
                    Some("text") => text.push(block["text"].as_str().unwrap_or_default().trim().to_string()),
                    Some("tool_use") => calls.push(Call {
                        id: block["id"].as_str().unwrap_or_default().into(),
                        name: block["name"].as_str().unwrap_or_default().into(),
                        input: block["input"].clone(),
                    }),
                    _ => {}
                }
            }
            let stop = body["stop_reason"].as_str().unwrap_or_default();
            let text = text.into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n");
            Ok(Reply {
                text,
                calls,
                turn: json!({ "role": "assistant", "content": content }),
                cut: stop == "max_tokens",
                declined: stop == "refusal",
            })
        }
    }
}

/// The models a service lists, by the names a request takes. Both formats answer
/// `{"data": [{"id": …}]}`; Ollama's own list says `models`.
pub fn read_models(body: &Value) -> Vec<String> {
    let listed = body["data"].as_array().or_else(|| body["models"].as_array());
    let mut names: Vec<String> = listed
        .into_iter()
        .flatten()
        .filter_map(|model| model["id"].as_str().or_else(|| model["name"].as_str()).map(String::from))
        .collect();
    names.dedup();
    names
}

/// Where the models are listed, after the address.
pub fn models_path(format: Format) -> &'static str {
    match format {
        Format::OpenAi => "/models",
        Format::Anthropic => "/v1/models?limit=1000",
    }
}

/// What a failed request's body says, as far as it says anything: both formats put it in
/// `error.message`; some servers put a string in `error`.
pub fn error_message(body: &str) -> String {
    let parsed: Option<Value> = serde_json::from_str(body).ok();
    let said = parsed.as_ref().and_then(|body| {
        body["error"]["message"]
            .as_str()
            .or_else(|| body["error"].as_str())
            .or_else(|| body["message"].as_str())
            .map(String::from)
    });
    said.unwrap_or_else(|| body.chars().take(200).collect()).trim().to_string()
}
