use moody_assistant::wire::{read_models, read_reply};
use moody_assistant::{Chat, Format, Tool};
use serde_json::json;

fn chat(format: Format) -> Chat {
    let mut chat = Chat::new(format, "You are Moody.");
    chat.tools.push(Tool {
        name: "analyse".into(),
        doc: "Analyses an item".into(),
        schema: json!({ "type": "object", "properties": { "item": { "type": "string" } }, "required": ["item"] }),
    });
    chat.user("@Moody is the bass late?");
    chat
}

#[test]
fn an_openai_compatible_request_has_the_system_first_and_tools_as_functions() {
    let body = chat(Format::OpenAi).body("m", true);
    assert_eq!(body["model"], "m");
    assert_eq!(body["messages"][0], json!({ "role": "system", "content": "You are Moody." }));
    assert_eq!(body["messages"][1], json!({ "role": "user", "content": "@Moody is the bass late?" }));
    assert_eq!(body["tools"][0]["type"], "function");
    assert_eq!(body["tools"][0]["function"]["name"], "analyse");
    assert_eq!(body["tools"][0]["function"]["parameters"]["required"][0], "item");
    assert!(chat(Format::OpenAi).body("m", false).get("tools").is_none(), "without tools there are none");
}

#[test]
fn an_anthropic_request_has_the_system_apart_its_most_tokens_and_tools_with_a_schema() {
    let body = chat(Format::Anthropic).body("m", true);
    assert_eq!(body["system"], "You are Moody.");
    assert_eq!(body["max_tokens"], 16000);
    assert_eq!(body["messages"][0]["content"][0], json!({ "type": "text", "text": "@Moody is the bass late?" }));
    assert_eq!(body["tools"][0]["input_schema"]["required"][0], "item");
    assert!(body.get("temperature").is_none(), "the API version refuses a temperature");
}

#[test]
fn an_openai_compatible_reply_gives_its_words_and_its_calls_and_their_results_follow_it() {
    let reply = json!({ "choices": [{ "finish_reason": "tool_calls", "message": {
        "role": "assistant", "content": "Let me look.",
        "tool_calls": [{ "id": "call_1", "type": "function",
            "function": { "name": "analyse", "arguments": "{\"item\":\"Bass 1\"}" } }] } }] });
    let reply = read_reply(Format::OpenAi, &reply).unwrap();
    assert_eq!(reply.text, "Let me look.");
    assert_eq!(reply.calls.len(), 1);
    assert_eq!(reply.calls[0].input, json!({ "item": "Bass 1" }));
    let mut chat = chat(Format::OpenAi);
    chat.heard(&reply);
    chat.results(&[("call_1".into(), "late by 12 ms".into(), false)]);
    let body = chat.body("m", true);
    assert_eq!(body["messages"][2]["tool_calls"][0]["id"], "call_1");
    assert_eq!(body["messages"][3], json!({ "role": "tool", "tool_call_id": "call_1", "content": "late by 12 ms" }));
}

#[test]
fn an_anthropic_reply_gives_its_words_and_its_calls_and_is_sent_back_as_it_came() {
    let reply = json!({ "stop_reason": "tool_use", "content": [
        { "type": "thinking", "thinking": "", "signature": "abc" },
        { "type": "text", "text": "Let me look." },
        { "type": "tool_use", "id": "toolu_1", "name": "analyse", "input": { "item": "Bass 1" } } ] });
    let read = read_reply(Format::Anthropic, &reply).unwrap();
    assert_eq!(read.text, "Let me look.");
    assert_eq!(read.calls[0].id, "toolu_1");
    let mut chat = chat(Format::Anthropic);
    chat.heard(&read);
    chat.results(&[("toolu_1".into(), "no such item".into(), true)]);
    let body = chat.body("m", true);
    assert_eq!(body["messages"][1]["content"], reply["content"], "the thinking block goes back unchanged");
    assert_eq!(
        body["messages"][2]["content"][0],
        json!({ "type": "tool_result", "tool_use_id": "toolu_1", "content": "no such item", "is_error": true })
    );
}

#[test]
fn a_reply_cut_short_or_declined_says_so() {
    let cut = json!({ "stop_reason": "max_tokens", "content": [{ "type": "text", "text": "The bass" }] });
    assert!(read_reply(Format::Anthropic, &cut).unwrap().cut);
    let declined = json!({ "stop_reason": "refusal", "content": [] });
    assert!(read_reply(Format::Anthropic, &declined).unwrap().declined);
    let cut = json!({ "choices": [{ "finish_reason": "length", "message": { "content": "The" } }] });
    assert!(read_reply(Format::OpenAi, &cut).unwrap().cut);
}

#[test]
fn the_models_a_service_lists_are_read_from_either_list() {
    assert_eq!(read_models(&json!({ "data": [{ "id": "a" }, { "id": "b" }] })), ["a", "b"]);
    assert_eq!(read_models(&json!({ "models": [{ "name": "c" }] })), ["c"]);
}
