//! Standard MIDI Files (I-7): the bytes written for small cases, written out by hand here;
//! variable-length quantities at their edges; a song through a file and back is the same
//! song; files of other programs (running status, note-ons of velocity 0, another PPQ,
//! format 0) read as they mean.

use moody_model::smf::{Event, Part, Smf, Song, vlq};
use moody_model::{Clip, Control, ControlKind, Note, PPQ};

fn vlq_of(n: u32) -> Vec<u8> {
    let mut out = Vec::new();
    vlq(n, &mut out);
    out
}

fn note(at: i64, len: i64, pitch: u8, vel: u8, ch: u8, off_vel: u8) -> Note {
    Note { at, len, pitch, vel, ch, off_vel, mute: false }
}

fn control(at: i64, ch: u8, kind: ControlKind, value: u16) -> Control {
    Control { at, ch, kind, value }
}

#[test]
fn variable_length_quantities_are_right_at_their_edges() {
    assert_eq!(vlq_of(0), [0x00]);
    assert_eq!(vlq_of(127), [0x7f]);
    assert_eq!(vlq_of(128), [0x81, 0x00]);
    assert_eq!(vlq_of(960), [0x87, 0x40]);
    assert_eq!(vlq_of(16383), [0xff, 0x7f]);
    assert_eq!(vlq_of(16384), [0x81, 0x80, 0x00]);
    assert_eq!(vlq_of(2_097_151), [0xff, 0xff, 0x7f]);
    assert_eq!(vlq_of(2_097_152), [0x81, 0x80, 0x80, 0x00]);
    assert_eq!(vlq_of(0x0fff_ffff), [0xff, 0xff, 0xff, 0x7f]);
}

#[test]
fn one_note_is_written_byte_for_byte() {
    let song = Song {
        title: "T".into(),
        tempo: vec![(0, 120.0)],
        signatures: vec![(0, 4, 4)],
        markers: Vec::new(),
        tracks: vec![Part { name: "P".into(), clip: Clip::new(vec![note(0, 960, 60, 100, 0, 64)], Vec::new()) }],
        len: 960,
    };
    #[rustfmt::skip]
    let expected: Vec<u8> = vec![
        b'M', b'T', b'h', b'd', 0, 0, 0, 6,
        0, 1,       // format 1
        0, 2,       // two tracks: the conductor and the part
        0x03, 0xc0, // 960 ticks to the quarter note
        b'M', b'T', b'r', b'k', 0, 0, 0, 25,
        0x00, 0xff, 0x03, 1, b'T',                   // the sequence's name
        0x00, 0xff, 0x58, 4, 4, 2, 24, 8,            // 4/4, 24 clocks a click, 8 32nds a quarter
        0x00, 0xff, 0x51, 3, 0x07, 0xa1, 0x20,       // 500 000 µs a quarter: 120 bpm
        0x87, 0x40, 0xff, 0x2f, 0,                   // the end, a beat on
        b'M', b'T', b'r', b'k', 0, 0, 0, 18,
        0x00, 0xff, 0x03, 1, b'P',
        0x00, 0x90, 60, 100,                         // note-on
        0x87, 0x40, 0x80, 60, 64,                    // a note-off, with its release velocity
        0x00, 0xff, 0x2f, 0,
    ];
    assert_eq!(song.to_bytes(), expected);
}

#[test]
fn at_one_tick_offs_come_first_then_controllers_with_the_bank_before_its_program_then_notes() {
    // No running status: every channel message has its status, even one like the last.
    let clip = Clip::new(
        vec![note(0, 480, 60, 90, 1, 0), note(480, 480, 60, 91, 1, 127)],
        vec![
            control(0, 1, ControlKind::Program { bank: Some(130) }, 5),
            control(0, 1, ControlKind::Cc(7), 100),
            control(480, 1, ControlKind::PitchBend, 16383),
            control(480, 1, ControlKind::Pressure, 33),
        ],
    );
    let song = Song {
        title: String::new(),
        tempo: vec![(0, 96.0)],
        tracks: vec![Part { name: String::new(), clip }],
        len: 0,
        ..Song::default()
    };
    let bytes = song.to_bytes();
    #[rustfmt::skip]
    let conductor: Vec<u8> = vec![
        b'M', b'T', b'r', b'k', 0, 0, 0, 16,
        0x00, 0xff, 0x03, 0,                         // no title
        0x00, 0xff, 0x51, 3, 0x09, 0x89, 0x68,       // 625 000 µs: 96 bpm
        0x87, 0x40, 0xff, 0x2f, 0,                   // ending where the part ends
    ];
    assert_eq!(&bytes[14..14 + conductor.len()], &conductor[..]);
    #[rustfmt::skip]
    let part: Vec<u8> = vec![
        b'M', b'T', b'r', b'k', 0, 0, 0, 48,
        0x00, 0xff, 0x03, 0,                         // a name, empty
        0x00, 0xb1, 0, 1,                            // bank MSB (130 = 1 × 128 + 2)
        0x00, 0xb1, 32, 2,                           // bank LSB
        0x00, 0xc1, 5,                               // the program, after its bank
        0x00, 0xb1, 7, 100,                          // the volume, after the patch it is for
        0x00, 0x91, 60, 90,                          // the note, after its patch
        0x83, 0x60, 0x81, 60, 0,                     // 480 on: the first note ends first,
        0x00, 0xe1, 0x7f, 0x7f,                      // the bend, at its top,
        0x00, 0xd1, 33,                              // the pressure,
        0x00, 0x91, 60, 91,                          // then the same pitch again
        0x83, 0x60, 0x81, 60, 127,
        0x00, 0xff, 0x2f, 0,
    ];
    assert_eq!(&bytes[14 + conductor.len()..], &part[..]);
}

#[test]
fn a_song_through_a_file_is_the_same_song() {
    let keys = Clip::new(
        vec![
            note(0, 960, 60, 100, 0, 64),
            note(0, 960, 64, 1, 0, 0),
            note(240, 1, 127, 127, 15, 127),
            note(1920, 3840, 0, 64, 9, 10),
            note(1920, 480, 0, 65, 9, 64),
        ],
        vec![
            control(0, 0, ControlKind::Program { bank: Some(16383) }, 127),
            control(0, 0, ControlKind::Program { bank: None }, 3),
            control(0, 9, ControlKind::Cc(0), 4),
            control(10, 0, ControlKind::Cc(64), 127),
            control(20, 0, ControlKind::PitchBend, 0),
            control(30, 0, ControlKind::PitchBend, 8192),
            control(40, 3, ControlKind::Pressure, 127),
            control(5000, 0, ControlKind::Cc(64), 0),
        ],
    );
    let drums = Clip::new(vec![note(100_000, 120, 36, 110, 9, 64)], vec![control(99_999, 9, ControlKind::Cc(121), 0)]);
    let song = Song {
        title: "Night Bus".into(),
        tempo: vec![(0, 120.0), (3840, 96.0), (7680, 150.0)],
        signatures: vec![(0, 4, 4), (3840, 6, 8), (6720, 7, 16)],
        markers: vec![(0, "Intro".into()), (3840, "Verse · 1".into())],
        tracks: vec![Part { name: "Keys".into(), clip: keys }, Part { name: "Drums".into(), clip: drums }],
        len: 120_000,
    };
    let back = Song::from_bytes(&song.to_bytes()).unwrap();
    assert_eq!(back, song);
}

#[test]
fn files_of_other_programs_read_as_they_mean() {
    // Format 0 at 480 ticks: running status, a note-on of velocity 0 for an off, a note
    // held to the end of the track, a tempo and a bank select that is only an MSB.
    #[rustfmt::skip]
    let body: Vec<u8> = vec![
        0x00, 0xff, 0x03, 3, b'S', b'e', b'q',
        0x00, 0xff, 0x51, 3, 0x09, 0x27, 0xc0,        // 600 000 µs: 100 bpm
        0x00, 0xb2, 0, 3,                            // a bank MSB alone, then
        0x00, 0xc2, 9,                               // a program
        0x00, 0x92, 60, 100,
        0x00, 64, 90,                                // running status: another note-on
        0x83, 0x60, 60, 0,                           // 480 on: velocity 0 is an off
        0x00, 0xa2, 64, 20,                          // poly aftertouch: left out
        0x00, 0xf0, 2, 0x7e, 0xf7,                   // a sysex: left out
        0x00, 0x82, 0x7f, 0x7f,                      // an off with nothing on
        0x83, 0x60, 0xff, 0x2f, 0,                   // the end, at 960; 64 still held
    ];
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk".to_vec();
    bytes.extend((body.len() as u32).to_be_bytes());
    bytes.extend(&body);
    let song = Song::from_bytes(&bytes).unwrap();
    assert_eq!(song.title, "Seq");
    assert_eq!(song.tempo, vec![(0, 100.0)]);
    assert_eq!(song.len, 1920, "rescaled from 480 to {PPQ}");
    assert_eq!(song.tracks.len(), 1);
    let part = &song.tracks[0];
    assert_eq!(part.name, "Seq");
    assert_eq!(part.clip.notes, vec![note(0, 960, 60, 100, 2, 64), note(0, 1920, 64, 90, 2, 64)]);
    assert_eq!(
        part.clip.controls,
        vec![control(0, 2, ControlKind::Cc(0), 3), control(0, 2, ControlKind::Program { bank: None }, 9)],
        "an MSB alone is a controller, as it plays"
    );

    // What is not a file is said, not read.
    assert!(Song::from_bytes(b"RIFF....").is_err());
    assert!(Song::from_bytes(b"MThd\0\0\0\x06\0\x01\0\x01\xe7\x28").unwrap_err().contains("SMPTE"));
    let whole = Song { tracks: vec![Part::default()], ..Song::default() }.to_bytes();
    assert!(Smf::read(&whole[..whole.len() - 2]).unwrap_err().contains("ends inside"), "a track cut short inside an event");
}

#[test]
fn the_raw_layer_keeps_what_it_does_not_understand() {
    let smf = Smf {
        format: 1,
        ppq: 96,
        tracks: vec![vec![
            (0, Event::Meta(0x7f, vec![1, 2, 3])),
            (5, Event::Sysex(0xf0, vec![0x7e, 0x7f, 0xf7])),
            (5, Event::Channel(vec![0xa0, 60, 1])),
            (200, Event::Meta(0x2f, Vec::new())),
        ]],
    };
    assert_eq!(Smf::read(&smf.write()).unwrap(), smf);
}
