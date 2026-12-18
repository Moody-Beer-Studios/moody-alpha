use moody_assistant::{Connection, Connections, Format, is_local, shown};

#[test]
fn a_connection_on_this_computer_or_network_is_local_and_any_other_is_hosted() {
    for local in [
        "http://localhost:11434/v1",
        "http://127.0.0.1:1234/v1",
        "http://[::1]:8080/v1",
        "http://studio.local:8000/v1",
        "http://192.168.1.20:11434/v1",
        "http://10.0.0.2/v1",
    ] {
        assert!(is_local(local), "{local}");
    }
    for hosted in
        ["https://api.anthropic.com", "https://openrouter.ai/api/v1", "http://8.8.8.8/v1", "https://localhost.example.com"]
    {
        assert!(!is_local(hosted), "{hosted}");
    }
}

#[test]
fn the_connections_are_written_without_keys_and_read_back_as_they_were() {
    let mut ollama = Connection::new("Ollama", Format::OpenAi, "http://localhost:11434/v1/");
    ollama.model = "a model".into();
    let mut claude = Connection::new("Claude", Format::Anthropic, "https://api.anthropic.com");
    claude.agreed = true;
    let connections = Connections { used: Some(claude.id.clone()), list: vec![ollama.clone(), claude.clone()] };
    let text = connections.text();
    assert!(!text.contains("key ="), "{text}");
    let (back, problems) = Connections::parse(&text);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(back, connections);
    assert_eq!(back.list[0].address, "http://localhost:11434/v1", "the slash at the end is not kept");
    assert_eq!(back.used().map(|c| c.name.as_str()), Some("Claude"));
}

#[test]
fn a_connection_moody_cannot_read_is_left_out_and_said() {
    let text = "[[connection]]\nid = \"a\"\nname = \"Odd\"\nformat = \"telegraph\"\naddress = \"x\"\n\
                [[connection]]\nid = \"b\"\nname = \"Fine\"\nformat = \"anthropic\"\naddress = \"https://api.anthropic.com\"\n";
    let (back, problems) = Connections::parse(text);
    assert_eq!(back.list.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Fine"]);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert_eq!(back.used().map(|c| c.name.as_str()), Some("Fine"), "with none named the first is used");
}

#[test]
fn a_new_name_gets_a_number_when_it_is_taken() {
    let connections =
        Connections { used: None, list: vec![Connection::new("Ollama", Format::OpenAi, "http://localhost:11434/v1")] };
    assert_eq!(connections.fresh_name("Ollama"), "Ollama 2");
    assert_eq!(connections.fresh_name("Claude"), "Claude");
}

#[test]
fn a_key_is_shown_as_dots_and_its_last_four() {
    assert_eq!(shown("sk-abcdefgh1234"), "••••1234");
    assert_eq!(shown("ab"), "••••ab");
}
