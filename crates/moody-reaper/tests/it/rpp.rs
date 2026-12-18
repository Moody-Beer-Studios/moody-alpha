//! Reading and writing the text of an `.rpp`.

use moody_reaper::{Chunk, Rpp, quote, tokens};
use std::path::Path;

fn file(name: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files").join(name)).unwrap()
}

#[test]
fn a_file_read_and_written_unchanged_is_the_same_bytes() {
    let made = ["env", "fx", "items", "lanes", "midi", "mix", "tempo"].map(|n| format!("reaper/{n}.rpp"));
    for name in ["small.rpp".to_owned(), "crlf.rpp".to_owned()].iter().chain(&made) {
        let text = file(name);
        assert_eq!(Rpp::parse(&text).unwrap().text(), text, "{name}");
    }
}

#[test]
fn a_byte_order_mark_and_blank_lines_at_the_end_are_kept() {
    let text = "\u{feff}<REAPER_PROJECT 0.1\n  TEMPO 120 4 4\n>\n\n";
    assert_eq!(Rpp::parse(text).unwrap().text(), text);
}

#[test]
fn chunks_and_their_lines_are_found_by_name() {
    let rpp = Rpp::parse(&file("small.rpp")).unwrap();
    assert_eq!(rpp.root.name(), "REAPER_PROJECT");
    assert_eq!(rpp.root.args(), ["0.1", "7.27/macOS-arm64", "1732896000"]);
    assert_eq!(rpp.root.get("TEMPO").unwrap(), ["120", "4", "4"]);
    let tracks: Vec<_> = rpp.root.chunks("TRACK").collect();
    assert_eq!(tracks.len(), 2);
    assert_eq!(tracks[1].get("NAME").unwrap(), ["Kick in"]);
    let item = tracks[1].chunk("ITEM").unwrap();
    assert_eq!(item.number("POSITION"), Some(2.0));
    assert_eq!(item.chunk("SOURCE").unwrap().args(), ["WAVE"]);
    assert_eq!(item.chunk("SOURCE").unwrap().get("FILE").unwrap(), ["Audio/Kick in.wav"]);
    let markers: Vec<_> = rpp.root.get_all("MARKER").collect();
    assert_eq!(markers.len(), 3);
    assert_eq!(markers[2][2], "Say \"hi\"");
}

#[test]
fn tokens_are_split_at_spaces_and_their_quotes_taken_off() {
    assert_eq!(
        tokens(r#"NAME "Kick in" 'a "b"' `c 'd' "e"` "" bare"#),
        ["NAME", "Kick in", "a \"b\"", "c 'd' \"e\"", "", "bare"]
    );
    assert_eq!(tokens("  PT 0 120   1"), ["PT", "0", "120", "1"]);
    assert_eq!(tokens(r#"NAME "never closed"#), ["NAME", "never closed"]);
}

#[test]
fn a_token_is_quoted_only_when_it_has_to_be_and_with_a_quote_it_does_not_hold() {
    assert_eq!(quote("Drums"), "Drums");
    assert_eq!(quote(""), "\"\"");
    assert_eq!(quote("Kick in"), "\"Kick in\"");
    assert_eq!(quote("Say \"hi\""), "'Say \"hi\"'");
    assert_eq!(quote("It's \"the\""), "`It's \"the\"`");
    assert_eq!(quote("\"x"), "'\"x'");
    // All three: backticks become ', as Reaper writes it.
    assert_eq!(quote("a`b'c\"d e"), "`a'b'c\"d e`");
    for text in ["Drums", "", "Kick in", "Say \"hi\"", "It's \"the\""] {
        assert_eq!(tokens(&format!("NAME {}", quote(text)))[1], text);
    }
}

#[test]
fn a_change_alters_only_its_own_line() {
    let text = file("small.rpp");
    let mut rpp = Rpp::parse(&text).unwrap();
    let track = rpp.root.chunks_mut("TRACK").nth(1).unwrap();
    track.set("NAME", &["Kick out"]);
    track.chunks_mut("ITEM").next().unwrap().set("POSITION", &["4"]);
    let written = rpp.text();
    let changed: Vec<_> = text.lines().zip(written.lines()).filter(|(a, b)| a != b).collect();
    assert_eq!(changed, [("    NAME \"Kick in\"", "    NAME \"Kick out\""), ("      POSITION 2", "      POSITION 4")]);
}

#[test]
fn a_line_or_chunk_added_is_indented_and_ended_as_its_neighbours_are() {
    let mut rpp = Rpp::parse(&file("crlf.rpp")).unwrap();
    let mut item = Chunk::new("ITEM", &[]);
    item.push("POSITION", &["1.5"]);
    let mut source = Chunk::new("SOURCE", &["WAVE"]);
    source.push("FILE", &["Audio/Gtr 1.wav"]);
    item.push_chunk(source);
    let track = rpp.root.chunks_mut("TRACK").next().unwrap();
    track.set("VOLPAN", &["1", "0"]);
    track.push_chunk(item);
    assert_eq!(
        rpp.text(),
        "<REAPER_PROJECT 0.1 \"7.27/win64\" 1732896000\r\n  TEMPO 96 3 4\r\n  <TRACK\r\n    NAME `It's \"the\" one`\r\n    \
         VOLPAN 1 0\r\n    <ITEM\r\n      POSITION 1.5\r\n      <SOURCE WAVE\r\n        FILE \"Audio/Gtr 1.wav\"\r\n      >\r\n    \
         >\r\n  >\r\n>\r\n"
    );
}

#[test]
fn a_track_removed_takes_its_whole_chunk() {
    let mut rpp = Rpp::parse(&file("small.rpp")).unwrap();
    rpp.root.remove_chunks(|c| c.name() == "TRACK" && c.get("NAME").is_some_and(|n| n[0] == "Drums"));
    let again = Rpp::parse(&rpp.text()).unwrap();
    assert_eq!(again.root.chunks("TRACK").count(), 1);
    assert!(!rpp.text().contains("PEAKCOL"));
}

#[test]
fn a_file_that_is_not_a_project_says_where_it_goes_wrong() {
    assert_eq!(Rpp::parse("").unwrap_err().line, 1);
    assert_eq!(Rpp::parse("hello\n").unwrap_err().line, 1);
    let open = Rpp::parse("<REAPER_PROJECT 0.1\n  <TRACK\n    NAME x\n>\n").unwrap_err();
    assert_eq!((open.line, open.message.as_str()), (1, "the chunk `<REAPER_PROJECT 0.1` is never closed"));
    assert_eq!(Rpp::parse("<REAPER_PROJECT 0.1\n>\nTEMPO 1\n").unwrap_err().line, 3);
}
