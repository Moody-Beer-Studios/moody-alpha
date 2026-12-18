//! The kit: the window's components, drawn the same way in every zone, as the design page
//! has them (`docs/design/details/`: `icons.md`, `mouse.md`, `headers.md`,
//! `mixer.md`, `top.md` and `status.md` say what each looks like). A zone lays out its own rects and
//! asks the kit to paint into them.
//!
//! The rules, so that the kit stays one thing an agent can build from:
//!
//! - A component only paints. It never reads the pointer, the keys or egui's responses:
//!   the zone takes its pointer from `pointer.rs` (`App::pointer_in`), names the place in
//!   the table of gestures, and passes what follows from it as a `State` (`State::at`
//!   does the common case). So a component cannot answer a press behind the table's back.
//! - What is on, a value, a level, is the caller's to pass. A component holds nothing
//!   from one frame to the next.
//! - Sizes are the design page's, as constants beside the component that uses them, and
//!   colours are the theme's fields: no number or colour of the design is typed in a zone
//!   for something the kit draws.
//! - Where a value maps to a place (a knob's angle, a fader's travel), the component has
//!   the mapping both ways, so the zone's drag and the drawing agree.
//! - `sheet.rs` draws every component in every state. A new component gets a row there;
//!   `tests/it/kit.rs` renders it in both themes for anyone to look at.
//!
//! What is here, and where the design page has it:
//!
//! | Component | File | Section | Status |
//! |---|---|---|---|
//! | `Icon` | `icon.rs` | `icons` | as built |
//! | the bold and the italic faces (`font::bold`, `font::italic`) | `font.rs` | Track Headers Compared `#try` (M S R) | as built |
//! | `HeadIcon`, the fx rack, the io arrows: a track header's own drawings | `icon.rs` | Track Headers Compared `#try` | as built; `Pin` ready to adopt |
//! | `State`, `Look` | `state.rs` | `mouse` | as built |
//! | icon button, letter button (M S R ø F), icon with a label, a group's ground | `button.rs` | `mouse`, `top`, `headers` | as built |
//! | chip, icon_chip (a word or a count on a ground) | `button.rs` | `headers` | ready to adopt: the headers that used them are gone |
//! | a header's buttons: an icon, the input of an armed track, the automation's mode word, `+n`; the ground a group of them rests on (`Theme::head_group`) | `button.rs` | Track Headers Compared `#try`, refined in `docs/design/track-controls` | as built |
//! | the chain's switch: the dot beside a header's fx button, and with its word at the top of the fx list; the polarity's button of the io list | `button.rs` | Track Headers Compared `#try` | as built |
//! | eye, fold triangle, count, close, window, cancel, bypass switch | `button.rs` | `hiding`, `takes`, `lower`, `plugins` | as built |
//! | track chip (an fx window's bar: the track's dot and name) | `button.rs` | `plugins` | as built |
//! | word on a panel's line (Render's settings, the Editor's keys); in a group (Shown and Path, the click's sounds); a count (the click's splits) | `button.rs` | `lower`, `panels` | as built |
//! | form: a box, choices, push buttons, a panel's primary button | `form.rs` | `rest`, `panels` | as built |
//! | pan knob | `knob.rs` | Track Headers Compared `#try`, `mixer` | as built |
//! | fader with its meter in the travel (a strip); a groove and a cap (the monitor strip) | `fader.rs` | `mixer` | as built |
//! | level block: a header's meter and volume in one, its thin form, and in a list with its value in it (`value_in`) | `level.rs` | Track Headers Compared `#try` | as built |
//! | level meter | `meter.rs` | `mixer` | as built |
//! | labelled value, a value being typed, a filter | `value.rs` | `top`, `hiding` | as built |
//! | an automation row's header: its dot, the mark after its name, the snowflake of a frozen row, the cross, the words of the add row; the value's bar with its text; a name on as many lines as fit | `button.rs`, `value.rs` | Track Headers Compared `#try` (`autoRows`) | as built |
//! | menu: frame, line, lit line, separator, heading | `menu.rs` | `rest` | as built, but see `menu.rs` on the lit line |
//! | menu: a header's list on its darker ground (`raised`), its things (`rest`, `raised_lit`) | `menu.rs` | `replace` | as built |
//! | menu: a line that opens a submenu (`more`), the submenu beside it | `menu.rs` | `menus` | as built |
//! | menu: the filter typed at its top (`query`), a line it found (`found`) | `menu.rs` | `menufilter` | as built |
//! | tooltip | `tooltip.rs` | `mouse` | as built |
//! | a comment's pin | `comment.rs` | `comments` | as built |
//! | what `⌥` will do, a badge beside the pointer | `pencil.rs` | `tools` | as built |
//! | the status line's pieces and message | `status.rs` | `status` | as built |
//! | a parameter's row (a built-in's, a plug-in's), a switch's or a choice's | `param.rs` | `plugins`, `mixer` | as built |
//! | the pad a drum part's sections are placed on, a section's dot, the line through them | `pad.rs` | `follow` | as built |
//! | a colour swatch to choose, ringed when in force or under the pointer | `swatch.rs` | `info` | as built |
//! | the trackpad cut into pads, a pad lit by a hit, one chosen, one empty | `trackpad.rs` | `trackpad` | as built |

pub(crate) mod button;
pub(crate) mod comment;
pub(crate) mod fader;
pub(crate) mod font;
pub(crate) mod form;
pub(crate) mod icon;
pub(crate) mod knob;
pub(crate) mod level;
pub(crate) mod menu;
pub(crate) mod meter;
pub(crate) mod pad;
pub(crate) mod param;
pub(crate) mod pencil;
pub mod sheet;
pub(crate) mod state;
pub(crate) mod status;
pub(crate) mod swatch;
pub(crate) mod tooltip;
pub(crate) mod trackpad;
pub(crate) mod value;

pub(crate) use icon::Icon;
pub(crate) use state::{Look, State};
pub(crate) use tooltip::tooltip;
