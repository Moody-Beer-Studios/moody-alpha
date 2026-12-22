# Moody — product design

A DAW for people who write, record and mix songs in a band. Fast to open, calm to look at,
predictable under your hands, and free enough that the whole band can be on it.

Visual proposal (five screens, light and dark): https://claude.ai/artifact/8hSDRsaHeuMeDoGREc8DJD
Companion documents: [SPEC.md](SPEC.md) · [ARCHITECTURE.md](ARCHITECTURE.md) · [ROADMAP.md](ROADMAP.md)

---

## 1. What Moody is

Cubase has the editing feel but is heavy, expensive and fragile. Reaper has the right engine
ideas (folder routing, actions, scripting, render presets) behind an interface that fights you.
Logic looks good and gets automation right, then hides routing behind buses.

Moody takes **Reaper's model, Cubase's hands and Logic's calm**, and removes everything a
songwriter in a band does not use.

It is built for these jobs, in this order:

1. Catch an idea before it is gone.
2. Write and arrange a song (sections, tempo, click).
3. Record and edit guitars, bass, vocals, MIDI synths and MIDI drums; occasionally a multi-mic kit.
4. Mix and master it.
5. Build the live rig: click, backing stems and MIDI CC automation for pedals.

## 2. Principles

These are the tie-breakers for every later decision.

| # | Principle | What it means in practice |
|---|---|---|
| P1 | **Open before the idea is gone** | Window usable in under a second. Launch → `R` records into a dated idea project. No splash, no project dialog, no blocking plugin scan. |
| P2 | **Never surprise** | Moody never splits an item you did not split (but for a recording and a choice of take, which cut what played at their ends, §7), never fades a gap, never changes pitch because a device changed, never puts files next to your audio. |
| P3 | **One kind of track** | No bus, group, aux or folder *types*. A track holds audio, MIDI and child tracks. A track with children is their bus. |
| P4 | **Everything is an action** | Mouse, keys, palette, macros, scripts, the CLI and the assistant all go through the same named, undoable actions. |
| P5 | **Hands stay on the trackpad** | Two fingers pan, pinch zooms at the pointer, everything else is one modifier away. A mouse is supported, not required. |
| P6 | **Defaults are the product** | It must feel right before the settings are opened. Settings exist, are searchable, and are a text file. |
| P7 | **Opinionated core, open edges** | A small, coherent feature set; themes, keymaps, macros, scripts and device maps are plain files you can hack and share. |

## 3. The window

One window, four zones.

**How the window looks is drawn in the design page**, `docs/design/window-layout/` (a pulled
copy of the artifact named in `CLAUDE.md`): a card per feature with its design and decisions.
The sizes, the visual states, the tables of gestures and the defaults are in
`docs/design/details/<id>.md` (`details/items.md`), and what of each is built in
`docs/design/STATUS.md`. Every pointer gesture, place by
place, is a line of the table in `crates/moody-ui/src/gestures`, which the window goes by;
`docs/design/pointer-gestures.html` is that table as a page, written from it. This document has the rules and
the reasons for them. Where the two disagree about what the app does today, the code
decides and both are mended.

- **Top bar** — tool strip (`1`–`9`), transport, position, tempo/signature, snap.
  **As built:** a row of text: the nine tools by name, a sign for the transport, the
  position, the tempo (a press is a tap), then the signature, the snap grid, the loop and
  the arrangement that plays. There are no toggles in it: the click, the loop and pre-roll
  are keys and settings, and there is no punch toggle, because the range is the punch
  (§7). The page's `#top` proposes buttons.
- **Global tracks** — pinned above the track list: bar ruler, Sections, Signature,
  Tempo, Click. They scroll horizontally with the timeline and never vertically.
- **Track list and timeline** — headers left, lanes right.
- **Lower zone** — six panels, one at a time: Mixer (`⌘1`), Editor (`⌘2`, MIDI and
  audio), Render (`⌘3`), Arrangement (`⌘4`), and Click and Media from the menus
  and the palette. Resizable. None detaches yet; the page's `#lower` proposes which become
  windows and how a panel leaves for one. The timeline
  gives up the room it takes. Its top edge is dragged to resize it (a double click puts the
  default height back), never so far that the timeline has less than 300 points; which panel
  is open and how tall it is are view state, kept in `.moody/view.json`. The Mixer
  (`⌘1`, `view.toggle_mixer`, in the View menu), the Editor (`⌘2`, `view.toggle_editor`, in
  the View menu, or a double click on a MIDI item; §10) and Render (`⌘3`, `render.panel`,
  "Render…" in the File menu) were the first three built.

  **Every panel keeps to the zone's room.** It lays out inside the rect it is given, at
  any height down to the least (273 points: what the shortest mixer strip needs, §11), and
  a list that does not fit — the mixer's strips and fx panels, Render's matrix, settings,
  names and jobs, the click's bars, the Media panel's
  files — scrolls under the wheel or a trackpad, with a thin bar that says where it is.
  All of them scroll the same way (`scroll.rs`): by points, as far as the wheel or the
  fingers move them, which on a trackpad is smooth and shows where one is along the way.
  A line, strip or bar at an edge is cut by it, and only the part of it in sight can be
  clicked; the scroll ends with the last whole at the far edge. (The fx slots inside a
  strip are the exception: a few rows that step a row at a time beside their "N more".) Text too long
  for its room ends in "…" rather than being cut mid-glyph. The window tests hold every
  panel to this with realistic content at the default height and at the least
  (`tests/it/zone.rs`, `Rig::texts_cut_in_lower_zone`).
- **Status line** — current context, device and rate, source-rate summary, CPU.
  **As built (M4).** Notices in the record colour first, then what the last action said,
  then problems with the config files, then the standing state in short pieces: the
  output ("Speakers 48 kHz · 3%": name, rate, load; xruns only when there are any, in the
  record colour), the input once it is open ("in: Mic -43 dB": name and level; its rate
  only when it is not the output's; "latency not measured" until it is), the capture
  held, the last undo step. A click on the output's or the input's piece opens the
  settings window on *Audio* (§12), where the rest is told: channels, buffer, the round
  trip, what a frame costs. The standing state gives way at the right edge when the line
  is full, its last piece first and with "…",
  so a message is never pushed out of the window.

**A lost device** (E-7) pauses the transport where the audio stopped. A recording in
progress ends and keeps what came in, as it does when the input alone goes (the performer
has lost their input, so playback pauses then too). The project stays open and editable,
Space and `R` do nothing while there is no output, and the status line says, in the record
colour, "no audio output — waiting for a device" (or that the input is gone) until it is
back. Moody tries again about once a second; when a device is back the notice goes and the
transport is ready at the same position, but it **never starts playing by itself**: a band
member plugging the interface back in must not be surprised by sound. A lost input leaves
armed tracks armed, their meters fall, and it is opened again by itself once it is back.

Notes and the inspector are not built. The page's `#hiding` proposes the inspector at the
left, beside the headers it is read with; notes stay planned for the right.

The **menu bar** is for finding things: it is built from the action registry, so every
action is in a menu under its context, with its shortcut, greyed out when it does not
apply. Nothing is only in a menu; the palette stays the fast way. What works on one fx or
send, named by its id (bypass, remove, move, a parameter, a send's level, pre/post, mute),
has no line there: it is reached from the mixer strip and its context menu, which name it,
and from the palette. Where an action still needs an argument whose values are known (the
kind of fx to add, the track to send to), the palette offers them to choose from.

A **right click** (or `⌃`-click, without a drag) on an item, comp, take, track header, the
ruler, a section, tempo point, marker or the empty part of a lane opens a context menu of
the actions that apply to what is under the pointer, the same ones the palette would rank
first there. The thing under the pointer becomes the target first, as a plain click would
make it: an unselected item, comp, take or header is selected; one that is selected keeps
the whole selection, which the menu then acts on; on the ruler or the empty part of a lane
the playhead goes there (snapped as a click is), and on a lane the selection ends. A section,
tempo point or signature is picked, and its lines already know which it is. Lines that are
greyed out do nothing and leave the menu open; lines that still need an argument end in "…"
and open the palette on it, as the menu bar's do. While it is open nothing underneath
reacts, and the click that closes it does nothing else.

Any text edited in place (a track name, the tempo, a signature, a section name) opens
with all of its text selected, so typing replaces it and an arrow key keeps it.

### Track headers

A header has two lines. The first is the colour bar, a folder's triangle, the name, which
has all the room up to `M · S · R`, and the buttons; the meter stands at the right edge over
the whole row. A folder has one button more, left of `M`: the switch that has its tracks
edited as one (§8), two items with a cut through both, lit in the colour of the group's bar. The second, under the name, is the input, the pan and the channel format as a sign, one
circle for mono (in the text's colour) and two through each other for stereo (quiet), which a
click switches, as the same sign on the mixer strip does; a track with takes has the
control that shows them under the buttons. Freezing is a line of the header's right-click
menu (since 2026-12-15; it was a button of the second line), and a track or folder that is
frozen has a snowflake before its name, which unfreezes it. A row too low for two lines (under 46 points)
keeps the first line, centred, and the second is neither drawn nor clicked: its controls are
in the context menu and the palette. What does not fit on the second line before the meter,
deep in a tree, is left out the same way: the format first, then the pan, the automation
mode last.

The **pan** of a header is the mixer strip's in small, on every track, folders too: a short
bar lit from its middle to where the track stands, hard left and hard right filling a half.
It is the same value, set by the same action. Dragged sideways it moves as far under the
hand as on the strip (finer with `⇧`), as one undo step that Escape takes back; a double
click centres it. Under the pointer and while it is dragged the bar says the position
instead, in the strip's words (`C`, `L30`, `R100`). As on the strip, and unlike `M · S · R`,
it selects its track and works on it alone: a pan sets a place, and two guitars panned
apart and selected together must not land on one side by a drag on one of them. A pan
with a lane shows where the lane has it and follows the track's automation mode (§8). **The selected tracks are armed** (setting `arm_selected`, on by default): selecting a
track arms it, with the tracks of a folder edited as one (§8), and it is disarmed again
once it is selected no longer. That is no undo step and leaves the project as saved as it
was. `R`, on a header and on a strip, is its own track's alone and selects nothing: it arms
a track that is not selected, which then stays armed wherever the selection goes, and
disarms the selected one until it is selected again. Not while a take is being made, and
never a frozen track; freezing a track armed only by being selected disarms it first.
`⌥↑` / `⌥↓` select the track above the highest selected one or below the lowest, of the
tracks shown, and stop at the first and the last. A click track records nothing: it has no `R` and no input,
with their places left empty so that the rest lines up, and arming it is refused in words
(passed over when other tracks are armed with it; a file that has it armed records nothing
on it). Sub-lanes (takes, automation, CC) are indented under their
track with a quieter header. A track with automation lanes has its automation mode on line
2, after the format (§8). Dragging a header reorders the track, or puts it in a folder
when let go on the middle of another; when it is one of several selected headers they all
go, in their order, as one step. Every track has a height of its own: dragging the lower
edge of a header sets it, for all selected tracks when the header is one of them, and a
double-click there puts it back to the default. The zoom gestures still scale all tracks
together. A double-click in the empty space under the last track, in the lanes or under
the headers, adds a track at the bottom of the list (`track.add`, one undo step), whatever
is selected; the first click of it does what a click there does.

A folded folder hides its children, and a drag of items counts the rows it crosses as they
are shown: from the track above a folded folder to the one below it is two rows, however
many tracks are inside. Dropped on the folder's own row, items go on the folder track itself,
which can hold items like any track (P3); the hidden children are never touched by a drag,
and an item of a hidden child that is still selected moves from the row of its folder.

Every track header has a **level meter** at its right edge, clear of the buttons and the grip:
two thin bars, left and right (one for a mono input), on a scale from -60 dB to 0 dB, drawn
in the hot colour from -6 dB up. A thin line holds the highest level for 1.5 s, and a mark at
the top lights for 2 s after a sample at 0 dBFS. An armed track shows the input channels it
records from (channel 1 when none is set); any other track shows its output after fader and
pan, and a muted one stays empty. Bars jump up at once and fall at 20 dB a second. Take-lane
rows have no meter. The colours are the `meter`, `meter_hot`, `clip` and `meter_back` tokens.
While a take is recorded, its waveform grows in the recording area as it comes in. A stereo item, and a stereo take while it is recorded, is drawn as two waveforms, the left channel in the upper half and the right in the lower, each around its own centre line; a mono item is one, and a row too low for two readable bands draws the channels merged.

A single track can be hidden and shown again without a visibility set. Hidden tracks keep
playing, and the foot of the track list says how many are hidden and brings them back.

**As built (T-10).** *Hide tracks* (`track.hide`, `⌃H`) hides the selected tracks: in the
header's and the strip's context menus, the View menu and the palette. The header has no
control for it: line 2 is kept for what is used while playing, and a hide button on every
row would be one click from losing a track. *Show only the selected tracks*
(`track.show_only`) hides the rest, *Show a hidden track* (`track.show`) offers the hidden
ones by name in the palette, and *Show all tracks* (`track.show_all`, `⌃0`) brings every one
back. A hidden folder hides what is in it; a hidden track inside a shown folder is simply
not there; showing one track inside a hidden folder brings the folder back with only that
track. Folding is apart from hiding: a folded folder's tracks are not counted as hidden,
are still in the mixer, and unfolding never shows a hidden track. What is hidden is view
state, as folding is: no undo step, nothing in the document or the crash journal, and kept
per user in `.moody/view.json` with the folded folders and the set last shown, so a
project opens as it was left. Nothing hidden stays selected: hiding a selected track
deselects it with its items and comps, so no action on "the selected" works on what cannot
be seen, and *Select all items* leaves hidden tracks out; a drag of items counts only the
rows shown, and snapping ignores what is hidden. New tracks are shown. The Render panel
still lists every track: hidden tracks are in the mix and have stems. Arming a hidden track
is allowed (it records, as it plays), and the foot says so.
Hidden tracks are not stepped to by `Tab` and `⇧Tab` (transients), and points picked in an
automation lane whose track is then hidden or folded away are not deleted by Backspace.

The **foot** is a bar pinned under the headers at the bottom of the timeline, so it stays
in sight however the list is scrolled: the background's colour under a line, no colour
bar, no buttons, so it is never taken for a track. It is there while tracks are hidden or a
set is shown. It reads "3 hidden", then how many of them are armed (in the record colour)
or soloed, which would otherwise surprise, and "Show all" at the right; a click anywhere on
it shows all. With a set shown it has a second line above, the set's name, followed by
"changed" once a track has been hidden or shown on top of it (or one added that the set
does not name), so a long name never pushes the count out of sight. The master's and the
monitor's rows under the tracks are hidden the same way, each on its own, and counted with
the tracks. A right click offers
show all, show a track, and the sets.

### Visibility sets

A visibility set is a saved "which tracks are shown" state: *Drums + Gtr L*, *Vocals*,
*Show rig*. Sets are created from the current selection (`⌥⌘V`), listed in the palette and
bound to `⌃1…9`. Hidden tracks keep playing. The mixer follows the same set.

**As built (T-8).** One piece of view state says which tracks are hidden; a set is a named
snapshot of it, the tracks it shows by id (so a rename keeps them), saved in the
document with the project, because a band shares its *Show rig*: saving, updating,
renaming and deleting a set are undo steps and travel with the document; recalling one is
not, any more than hiding is. *Save a visibility set of the selected tracks* (`set.save`,
`⌥⌘V`) makes one of the selected tracks, everything inside a selected folder, and the
folders above a selected track, names it after them ("Drums + Gtr L", "Drums + Gtr L + 2
more"; Tab in the palette gives it a name of one's own), and shows it. `⌃1…9` recall the
first nine by their place (`set.recall` with `set = "1"`…, in the keymap like any binding);
each set has a line in the palette and in the View menu, "Show set “Vocals”", with its key.
*Update*, *rename* and *delete* offer the sets to choose from. Recalling a set replaces
what is hidden: the tracks it does not name are hidden, also tracks made since it was
saved, and the folders above a track it names are shown with it, with their other tracks
hidden. Hiding or showing a track afterwards is a change on top, which the foot shows as
"changed"; *Update a visibility set to the tracks shown* takes it in. *Show all* leaves no
set. Deleting a track takes it out of every set (undo puts it back). The mixer follows
whatever is hidden, set or not; a folder's tinted group holds those of its tracks that are
shown.

## 4. Navigation

| Intent | Trackpad | Mouse | Keys |
|---|---|---|---|
| Pan | two-finger scroll, both axes | wheel = vertical, `⇧`wheel = horizontal, middle-button drag = both | — |
| Zoom time | pinch, anchored at pointer | `⌘`wheel, anchored at pointer | `⌘=` / `⌘-`, also `G` / `H` |
| Zoom track height | `⌥` pinch | `⌥⌘`wheel | `⌥⌘=` / `⌥⌘-` |
| Zoom to selection / back | smart-zoom (two-finger double tap) | — | `Z` (toggle) |
| Fit project | — | — | `⇧Z` |
| Waveform display scale | `⌥⇧` scroll | `⌥⇧`wheel | slider at the timeline's top-right |
| Move by bar | — | — | `[` / `]` |
| Move by 4 bars | — | — | `⇧[` / `⇧]` |
| Move by section | — | — | `⌥[` / `⌥]` |
| Glide the playhead | — | — | hold `⌘[` / `⌘]`; add `⇧` for fast |
| Previous / next transient | — | — | `⇧Tab` / `Tab` |
| Play / stop and return | — | — | `Space` |
| Stop in place | — | — | `Enter` |
| Record | — | — | `R` |
| Select the track above / below | — | — | `⌥↑` / `⌥↓` |

Rules that make it feel right:

- Zoom always anchors at the pointer (or the playhead when driven from keys). Content never
  jumps.
- Scrolling has inertia from the OS; Moody adds none of its own.
- **Two modifiers mean the same thing everywhere:** `⌘` suspends snap, `⇧` makes the
  movement bigger or faster.
- Clicking the ruler moves the playhead. Clicking empty lane space moves the playhead and
  clears the selection. Neither starts playback. The playhead lands on the snap grid;
  `⌘`-click places it exactly.
- **Selecting.** `⇧`-click or `⌘`-click on an item, a comp or a take adds it to the
  selection or takes it out. `⌘` still means no snap in a drag, so a `⌘` press is read on
  release: a click toggles, a drag drags. A drag from empty lane space with the Select tool
  draws a rubber band (the accent, with a faint fill) and selects the items it touches: items
  in track rows, takes in lane rows, comps in the top row of tracks with takes. `⇧` or `⌘`
  adds to what was selected; without them the band replaces it.
- During playback the view follows the playhead by **paging**: it stays still and jumps when
  the playhead nears the right edge, and the playhead comes in near the left one. Where the
  playhead leaves to the left, it comes in near the right edge, never before time zero; but
  when a stop takes it back out of sight, near the left edge, so that playing again does not
  page at once. It never glides.
- Following stops only when a scroll or zoom *ends* with the playhead off screen or past the
  paging line, and resumes as soon as the playhead is back inside, or on play, or when the
  playhead is placed. Scrolling back to earlier material during playback is never fought.
- Track-height zoom keeps the selected track where it is on screen; from the keyboard an
  off-screen selection is centred first. With no selection it zooms around the pointer
  (gestures) or the centre (keys).
- The view cannot get lost: zoom-out stops when the project fills 70% of the view, and
  scrolling stops with at most 30% of the view empty past the content.
- A `⌘`-scroll zoom ends the moment `⌘` is released; the rest of that scroll gesture,
  including its momentum, is discarded.
- Up or away on a `⌘`-wheel zooms out, in time and in height alike. The settings *Invert
  horizontal zoom* (`invert_zoom_horizontal`) and *Invert vertical zoom*
  (`invert_zoom_vertical`), both off, turn one axis round, in the timeline and the Editor.
  A pinch is never turned round: it goes as the fingers do.
- Zoom level and scroll position are per project and restored on open.

## 5. Tools

Number keys pick the tool; the previous tool comes back while a key is *held* (hold `3`,
split, release → back to Select).

| Key | Tool | Does |
|---|---|---|
| 1 | Select | Smart tool, see below |
| 2 | Range | Time range across one or many tracks |
| 3 | Split | Split at pointer (one item, or its edit group's) |
| 4 | Glue | Join adjacent items into one (non-destructive) |
| 5 | Erase | Delete item or note |
| 6 | Mute | Mute item or note |
| 7 | Draw | Takes (swipe or click on a lane to choose), notes, automation points, empty items |
| 8 | Stretch | Drag item edges or warp markers to time-stretch |
| 9 | Listen | Not built: it has a key and does nothing yet |

The page's `#items` has each tool's gestures and every zone's size.

**Smart zones of the Select tool** on an item:

- body → move (`⌥` drag duplicates, `⌃` drag slips the content inside the item; `⌘` suspends snap)
- left / right edge → trim
- top corners → fade in / out handle; once a fade has a length, its handle is at the top
  where the fade ends and takes hold there too. To keep the lanes quiet, a thin curve of the
  fade's shape is drawn only while the pointer is over the stretch the fade covers, and the
  handle only while the pointer is on it. A crossfade stays visible but faint until the
  pointer is on it. A drag on a fade handle sideways sets its length; a drag up
  or down bends its curve, continuously, from the shape it has; a fade stores its bend
  besides its shape. There is a fourth shape, the S-curve (ease in and out), and there the
  drag sets the amount of ease. A
  double-click on a handle (or on the corner of an item that has the fade) cycles that fade's
  shape: logarithmic, equal-power, linear, S-curve, keeping its bend
  **Reaper's fades.** Six more shapes are Reaper's own curves with its curvature as the
  bend (`reaper_linear`, `reaper_fast_start`, `reaper_slow_start`, `reaper_s_curve`,
  `reaper_steep`, `reaper_equal_power`), so that a fade brought from Reaper sounds as it
  did. Reaper does not publish them: `tools/reaper_fades.py` renders them with Reaper and
  checks the formulas against the render, to the last bit of 24. The fade actions take
  them by name; they are not in the double-click's round, which brings one back to
  logarithmic.
- top edge, centre → item gain; a double-click there puts it back to 0 dB, for every
  selected item
- on a take lane → the same zones: items there are worked like any other (swiping is the
  Draw tool's)

The pointer shape changes per zone and the zone lights up before you click, so there is no
guessing. Zones collapse in a sensible order when an item is too small to show them all
(gain first, then fades).

## 6. Tracks, folders and routing

- Dragging a track onto another makes it a child. Children are summed into the parent; the
  parent's FX, fader and automation apply to the sum. That is the whole bus concept.
- A **send** goes from any track to any other track, before or after the fader. An "FX
  return" is just a track that receives sends. A send that would bring a track's signal
  back to it, through sends and folders, is refused.
- **Mute** silences a track's output and all its sends. **Solo** wins over mute; the
  children of a soloed folder are heard; a folder above a heard track passes it, even when
  it is muted; a track that receives a send from a heard track is heard too, unless it is
  muted itself.
- A track has one FX chain, a fader, pan, phase invert, and a channel format
  (mono / stereo / multi) that is switchable at any time.

  **As built (E-8).** A track is mono or stereo; a new one is stereo, and nothing changes
  it by itself (not the first file put on it). A mono track sums what it hears (items,
  children, sends, input) to one channel, left and right halved and added, before its
  polarity and fx; its fader and pan then place that channel with the same law as a
  stereo track's pan: unity at the centre, turning to one side lowers only the other. So
  a mono file sounds exactly the same on a mono and a stereo track through symmetric fx,
  and a project that never set a format plays bit for bit as before. A built-in on a mono
  track gets the channel on both sides and its two sides are summed and halved (a reverb
  is heard folded to mono); a plug-in that offers a mono layout (CLAP
  `audio-ports-config`, VST3 `setBusArrangements`) runs mono, else as the built-ins.
  Switching keeps the chain and every setting: a plug-in is laid out again as the same
  instance (held out of the plan for a frame or two, deactivated and activated with the
  new buses), never made again. The strip shows one circle in the text colour for mono, or two quiet
  ones through each other for stereo, at the right of its output row; a click switches it (on all the selected
  tracks when its track is one), and *Set track channel format* (`track.set_format`) is in
  the Track menu, the strip's context menu and the palette. A mono track's meter is one
  bar. Formats wider than stereo are refused in words: not there yet. Renders: a stem is
  taken after the pan, so a mono track's stem is stereo (and the stems still add up to
  the master); the Render panel's Mono gives a mono file, which for a centred mono track
  is its one channel exactly.
- Hardware outputs are assigned on any top-level track, so Click can go to output 3 for
  the drummer while the mix goes to 1–2.

  **As built (T-5).** A strip has a row under its sends that says where it goes: "→ Master",
  "→ 3–4", or for a track in a folder the folder's name. A click on it (or *Set the outputs
  tracks play to*, `track.set_output`, also in the strip's and the master's context menus)
  lists the device's pairs and single outputs in the palette; one output gets left and
  right halved and summed. A track with outputs of its own leaves the master: it is not in
  the mix, and plays in time with it (delayed as late as the master's output). The master
  can go to other outputs than 1–2. A track inside a folder plays through the folder, so
  setting it is refused in words. Outputs the device does not have play through the
  master (the master on 1–2): the row says so in the record colour, and so does the status
  line ("Click: outputs 3–4 are not on MacBook Pro Speakers (2 outputs); it plays through
  the master"); the document keeps what was set. Renders are of the buses: a track with
  outputs of its own is not in the master file and has its stem like any other.
- *Duplicate track without content* (`⇧⌘D`) copies FX, routing and settings only.
- **Track presets** keep a track's set-up under a name, to start another track from, in
  this song or another: an amp plug-in with its sound, the input the guitar is on, a send
  to the reverb. A preset holds the fx with their settings (a plug-in's state as it is at
  that moment) and bypass, the input, the outputs, the sends, the channel format, the
  polarity, the MIDI input and output, the drum and device maps, the colour, and the
  track's name. Not the items, the automation, the fader and pan, or mute, solo, arm and
  freeze: those are the song's. A folder's tracks are not part of its preset.

  **As built.** *Save track preset* (`track.save_preset`) asks for a name and keeps the set-up
  of the first selected track; a name that is there already is replaced, and the status
  line says which. *Add track from preset* (`track.add_from_preset`) adds a track with it
  under the selection, named as the track it was saved from, and selects it. *Apply track
  preset* (`track.apply_preset`) puts it on the selected tracks in place of their set-up,
  one undo step: they keep their names, items, fader, pan and switches, and the lanes of
  the fx and sends they had go with them. The palette offers the presets by name with their
  fx beside each. The three are in the Track menu, *Save* and *Apply* in the header's and
  the strip's context menus, *Add* in the empty lane's; *Remove track preset*
  (`track.remove_preset`) is in the Track menu and the palette. A send goes to the first
  track of its name, other than the track itself or one whose signal comes back to it;
  where there is none it is not made, and the status line says so. A track inside a folder
  takes no outputs. A plug-in that is not installed comes as its slot does in a project:
  kept with its state, passing the sound. Presets are the user's, as device maps are: a
  JSON file each in `track-presets/` in the config folder (the preset's name, made safe for
  a file name), read again whenever one is saved, added or removed. A file that cannot be
  read is reported with its line where the keymap's problems are, and left out.
- **Freeze** renders the track's FX offline and unloads the plugins; unfreeze restores them.
  The frozen audio lives in the disposable project cache.

  **As built (T-7).** The `F` button of a header (left of `M S R`), *Track ▸ Freeze tracks*
  (`track.freeze`), *Unfreeze tracks* (`track.unfreeze`), the header's and the strip's
  context menus and the palette; the button works on the selected tracks when its track is
  one of them. Freezing renders the track's items through its polarity and fx, offline
  with the plug-ins' own render instances, in the background: the button fills with the
  frost colour as it goes, and a click on it then cancels. Meanwhile the track plays live
  and can be edited; a track changed while it was frozen is not frozen ("changed while it
  was being frozen"). When the file is in, the track is frozen as one undo step ("Freeze
  “Bass”"): the button is lit in the frost colour, its items are edged in it and named
  "· frozen", it plays the file and its plug-ins are unloaded (instances gone, editors
  closed); their panels in the mixer say so and how to bring them back. The freeze point
  is after the fx, before the fader, pan, sends and mute: the mix still works on a frozen
  track. An edit of what the file holds (items, takes, comps, fx and their parameters,
  polarity, arming) is refused as a whole, in the status line: "“Bass” is frozen: unfreeze
  it to change it". Unfreezing is one undo step; the plug-ins load with the settings they
  had. Tracks fed by sends (heard twice), armed tracks and empty ones are not
  frozen, saying why. A frozen track whose file is lost, unreadable or no longer fits it
  plays live (its plug-ins load), its button edged in the record colour, and the status
  line says so; the button then freezes it again. Frozen tracks stay frozen through a save,
  an open and *Open a copy* (their files linked across).

  **A folder** (2026-12-15) freezes with every track inside it, at any depth, and leaves
  the mix as it was. One render writes a file for the folder's own output (the sum of what
  is inside through the folder's polarity and fx, before its fader, pan and sends) and one
  for every track inside that sends to a track outside the folder: that track's output
  before its fader. Frozen, nothing inside is computed and its plug-ins are unloaded; the
  folder plays its file as a frozen track does, and a track that sends out plays its own
  through its fader and pan into those sends alone, so each takes its signal where it did
  and its level, its mute and what it feeds stay live. Everything inside is locked, fader,
  pan, mute and solo too (a solo inside cannot be honoured: the tracks beside it are in
  the same file), and no track comes into the folder or leaves it: "“Kick” is frozen with
  “Drums”: unfreeze it there". The tracks inside show a pale snowflake that names the
  folder. Free are the folder's own fader, pan, mute, solo and sends, and the level, mute
  and lane of a send that leaves it. A track inside frozen on its own plays its file in
  the folder's and is as it was when the folder is unfrozen. Not frozen: a folder with an
  armed track inside, and one that a track outside sends into (what came in would be in
  the file, and its sender is not the folder's to keep still).
- **Folder overview** (built; a rubber band does not take blocks). A folder's row shows what is inside it: a
  block wherever a track under it, at any depth, has an item. A block is in the folder's
  colour, dimmer than an item and without a name, and in it each track inside is one thin
  line in its own colour where it has content, so a folded folder still tells who plays
  where. A block ends at a gap, and where every track that sounds there has an item edge,
  so after a split of a folder edited as one the blocks follow the cuts. It is shown folded
  and open alike; a folder inside has its own overview and is part of the one above.
  - **A block is a handle for the items under it, not an item.** A click selects them all
    (`⇧` and `⌘` as with items); the block is lit when all of them are selected and half
    lit when some are. What works on a selection then works on it: drag (in time only),
    `⌥`-drag, copy, duplicate, delete, split. A selected block has the handles of an item
    with the tool in hand (§5): its edges trim every item that ends on them, its top
    middle is their level, and so on for the other tools, but no fades. A range
    drag on the row is a time selection over all the tracks inside, which it selects; a
    double-click folds or unfolds the folder. The Split, Glue, Erase and Mute tools work
    on all under the block they click. A trim handle works on the items that start or end on
    its side of the block, the level handle on all of them, and two clicks on it put their
    levels back to 0 dB. A block has no fade handles: the items under it start and end
    where they will, and one handle for all their fades would not say which it sets.
  - **It works on all the tracks inside**, whether the folder is edited as one or not
    (§8): that switch says what an edit of one track does, the overview is the folder
    itself. Hidden tracks inside are changed too and the status line says so.
  - **A folder's own items lie on top of the blocks**, a little lower than the top of the
    row on any folder with tracks inside, so that a strip of each block shows above them.
    The lines of the tracks inside keep to that strip while the folder has items of its own.
    A click or drag on the item is the item's; on the strip it is the block's. A selected
    block keeps its outline around its whole shape, also behind an item. An item dropped
    on the folder's row still goes on the folder itself.

## 7. Recording

### Pre-roll and punch

- **Punch = selection.** With a range selected, `R` plays from *pre-roll* before the range,
  drops into record at its start and out at its end. Nothing stops at the end: the
  transport plays on, the track's own audio is heard again, and the input goes on being
  kept behind the take's right edge until the recording is stopped by hand, so a note
  held past the range trims back out however long it rang. With the loop on (`L`) it does not
  drop out: it goes round the range, a take a pass, until it is stopped ("Loop
  recording" under Takes).
- **Stopping** (`Space`) puts the playhead back where playback or the recording started,
  ready for the next attempt; `Enter` stops where the playhead is. Moving the playhead
  while playing (a click in the ruler, a key, a glide) makes that the place Space returns
  to (Beer, 2026-12-10). The setting *Stop
  returns the playhead* (`stop_returns`, on) turns the two round. A recording ends the
  same way with either.
- **Pre-roll** defaults to 2 bars and applies to every recording, punched or not.
- Input is captured from the moment the transport starts, not from the punch point. The
  pre-roll audio sits hidden behind the new item's left edge: drag the edge left to reveal a
  pickup note you played early. Same for a short post-roll on the right.
- **Monitoring** — hearing an armed track's input through its fader, pan and mute — is
  each track's own switch, **off until asked for**: many record while listening to their
  interface's direct output, and a laptop's microphone next to its speakers would feed
  back the moment a track is armed. A track hears its input when it is armed and its
  monitor is on; disarming it by hand switches the monitor off.
  The `monitoring` setting says when: *tape* (the default) hears the input while stopped and, while
  recording, from the punch-in to the punch-out point, exactly where the track's existing
  audio is silenced; during pre-roll, post-roll and plain playback you hear the existing
  take. *Always* hears the input whenever the track is armed. Monitoring is never rendered
  and never recorded: the take is the dry input. When the input runs at another rate
  than the output (a USB interface at 44.1 kHz beside speakers at 48 kHz), the monitor
  path converts it by linear interpolation; the take keeps the input's own rate.

### Takes

**Built** (see the roadmap). This section is the model agreed after four spikes
(`spikes/`, of which `spikes/lanes` is this one).

**There is no comp.** A track has lanes, every recording is an ordinary item on a lane,
and every item says for itself whether it plays. The track's own row shows the result.

- **Lanes belong to the track** and run its whole length. A track always has at least
  one. A lane has a name and a colour of its own and nothing else: its order means
  nothing for what is heard, and there is no main lane. A lane that loses its last item
  goes, and a track left with one lane folds.
- **One flag.** An item plays or it does not: that is the item's mute, the same one the
  Mute tool and `M` set on a track without takes. A take that was not chosen and an item
  that was muted are the same thing.
- **What plays** is the items of all lanes that play, as if they lay on one row. Where
  two overlap in part they crossfade over the overlap, as two items on one lane do
  (§8). Where one lies wholly inside another, the inner one is heard for its length and
  the outer one comes back after it. Where nothing plays there is silence, whatever lies
  muted beneath: nothing comes up to fill a gap.
- **A recording lands on the first lane that is free there**, a new one at the bottom if
  none is, and plays where it lies. What played there is cut at the recording's ends and
  muted; muted pieces beneath it stay whole. A recording that overlaps nothing shares a
  lane with what is there, so a track recorded once from start to end has one lane. A
  copy, a paste, a drop from another track and a flatten land the same way.
- **Choosing is cutting and unmuting.** With the Draw tool, a swipe along a lane makes
  that lane play over the stretch: what played there on other lanes is cut at the
  stretch's ends and muted, and every other lane is cut there too, so that afterwards
  one click on any lane's piece switches that same stretch. A click with the Draw tool on
  a piece (or `⌥`-double-click with the Select tool, or `M` on a selected one) makes it play over its own length and cuts nothing
  on its own lane. A choice only happens where the lane has something, so choosing never
  makes silence.
- **Cuts that say nothing heal.** After a choice, a cut inside the stretch goes where the
  two pieces of a lane carry on from each other and differ in nothing (mute, level,
  rate); a cut at the stretch's ends goes only when that holds on every lane cut there.
  Choosing one take and then the first again leaves the lanes as they were. The Glue
  tool on a piece that plays joins it to the pieces beside it on its lane that play and
  carry on.
- **A cut** is where two playing pieces touch or overlap. In the track's row the line
  between them is one handle: a drag trims both, as far as both recordings reach, and the
  muted pieces that were cut at the same place follow, so that a later click on one of
  them still fits. `⌥`-drag away from the cut makes a crossfade: both pieces reach half
  its length past the cut, an overlap like any other, with the shapes of §8. In a lane's
  own row the same edge trims that piece alone.
- **No crossfade is made unasked.** A cut is a hard cut, with the short ramp every item
  edge has (§8). A playing piece that reaches less than `crossfade_max` past the end of a
  stretch being chosen is taken for a crossfade's overhang: it is trimmed to the end
  instead of cut, and the newly chosen piece takes that reach over.
- **Everything else is the item's own**: move, trim, slip, stretch, split, fades, level,
  copy, delete, to another lane or another track. None of them looks at the lanes or at
  what plays elsewhere, except that an item that is moved or unmuted onto something that
  plays lands as a recording does. Level and timing belong to the piece: choosing another
  take for a word that was turned down does not turn the new one down.
- **Pre-roll and post-roll** (above) are behind the edges of every recording, so a punch
  has something to crossfade with, to move a cut into and to slip over.
- **Loop recording** (R-6) makes one take per pass: with the loop on (`L`), `R` records
  round the range until it is stopped. Each pass overlaps the one before, so each gets a
  lane, and the last complete pass plays. The pass that was cut short by stopping is
  kept as a take on a lane of its own, muted; if it is the only pass, it plays.
- **Hearing one lane** (`S` in the lane's header) plays all of that lane instead of what
  plays, until it is switched off. It is not saved.
- **In the window.** `T` shows or hides the lanes of the selected tracks; a recording
  shows them when it adds a second lane, not before. The track's row shows what plays
  over the track's whole height: in the track's colour while the lanes are hidden, in
  each piece's lane colour while they are shown. Where nothing plays, what lies beneath
  and could is drawn dim there, and can be selected and unmuted there. Slanted lines
  behind the waveform mark where the lanes hold more than one piece, also while they are
  hidden. Under the last lane sits one empty row: a piece dropped there gets a lane of
  its own.
- **A comp as a whole is a selection.** A rubber band from empty space takes what it
  touches on the row and on every lane it crosses; `⌘A` in a track takes everything on
  it; `S` with nothing selected cuts every lane at the playhead, for an exact edge. The
  selection moves, copies, goes to another track and changes level as one.
- **Flatten** (`item.flatten`, `⇧F`) makes one item of what the selection played, in a
  file of its own; the pieces and the muted pieces under them go. The file holds the
  pieces as they are heard (levels, fades, crossfades, direction, stretch), not the
  track's fx or fader, so the track sounds as it did; MIDI becomes one item of the notes
  and controller events heard, at the velocities they were played with. Each track is
  flattened on its own, the tracks of an edit group alike. **Clean up**
  (`lanes.clean_up`) deletes what does not play on the selected tracks and moves what
  plays up to as few lanes as it fits on. Both are one undo step, and nothing else
  deletes a take.
- **Edit groups** (§8): a choice, a cut moved and a clean-up on one track of a group
  happen on all of them, lane for lane, so a drum kit is comped as one.
- **MIDI** is comped the same way (C-7); what differs for notes at a cut is in §10,
  "Comping MIDI".

**What this gives up**, knowingly: pieces multiply (a swipe cuts every lane twice, and
healing only takes back cuts that say nothing); there is no level or fade for a comped
stretch as a whole; and a recording and a choice cut items, which P2 otherwise forbids.
The cuts are never a loss: every piece trims back out over what was recorded, and a cut
between two pieces that carry on is taken back by the Glue tool.

**Settled after the spikes:**

- *A move over what plays.* Up to `crossfade_max` the overlap is a crossfade; beyond it
  the moved piece lands as a recording does: what it covers is cut and muted, not
  trimmed away. (The spike crossfaded over the whole overlap.)
- *A double-click* is the editor's. `⌥`-double-click with the Select tool chooses a
  piece, as the Draw tool's click and `M` do; on a piece that plays already it glues it
  to the pieces beside it that carry on.
- *The first free lane*, not a lane per recording: lanes run the song's whole length, so
  fewer rows is worth more than a lane being one take.

**Settled while building:**

- *A flatten lands on nothing.* It is one item from the start of the first selected
  piece that is heard to the end of the last, with silence where the selection had gaps.
  If something else plays in between (a piece left out of the selection, in a gap or
  inside a selected piece), that would be silenced or would cut the new item in two: the
  flatten is refused, saying to select it too. A piece that only crossfades with the
  first or last selected piece from outside is no obstacle: the new item takes that
  crossfade over.
- *What goes* is the selected pieces that play and every muted piece that lies wholly
  under the new item, selected or not. A muted piece that reaches outside it stays
  whole: a flatten cuts nothing.
- *The edges stay the item's.* The fade in of the first piece and the fade out of the
  last become the new item's fades and are left out of the file, so they are heard once
  and can still be changed. Only a selected piece that carried straight on from one left
  out (a split) gets the short ramp of an edge it did not have.
- *A flatten in the window* renders in the background, as render in place does, and is
  one undo step when its files are read; until then nothing changes, and a track
  changed meanwhile refuses the step and leaves no file. `inplace.cancel` stops it. An
  undone flatten leaves its file in `audio/`, as an undone recording does.
- *A file dropped, an import and a new MIDI item land* as a recording does. Time copied,
  pasted or duplicated (`range.*`, sections) does not: it opens time on every lane, and
  each lane's pieces go back on their own lane, muted ones too, so a comp copied is a
  comp.
- *A new item is never made one with what was there*, whatever it holds: healing after a
  landing leaves the item that landed alone.
- *A split keeps what is heard.* Splitting an item that plays, at a place where a piece
  lying wholly inside it is heard instead, cuts that piece there too; otherwise the later
  half would start inside the piece and be heard from the cut on.
- *What a track plays* is what other tracks go by: align and quantize to a reference
  track, and `Tab`, use the transients of the pieces heard, not of the first lane.

**Settled while building the window:**

- *A lane's colour* is a place in a palette, kept with the lane: the first that no
  other lane of the track has when the lane is added, so that neighbours differ and a
  take keeps its colour when lanes move or go. The palette is the track colours of the
  theme without the one nearest the track's own. A track's first lane has the first.
- *The cut's handle* is the line, five points either side, and the whole of a crossfade
  there. It comes before the edges and fade corners of the two pieces, which are still
  reached in their lanes. A drag moves the cut, and the crossfade with it; `⌥`-drag
  makes the crossfade twice as long as the pointer is from the cut, so back at the cut
  takes it out, as an `⌥`-double-click on it does (on any crossfade: between two items
  of one lane the overlap goes); a double-click cycles its shape (§8). On a track with
  more than one lane no piece is named over its waveform, on the row or in the lanes:
  the lane says which take it is. What was done to a piece ("reversed", "×1.25") is
  still said. A crossfade's two edges are not
  dragged apart in the track's row: that is a trim of one piece, in its lane. Both the
  Select and the Draw tool take a cut.
- *Lanes neither open nor go during a drag.* While a drag changes the project, the rows
  are those of before it: a lane it has emptied keeps its row, bare, and a lane it has
  added takes the place of the empty row. Let go, the empty lane goes, a track left with
  one lane folds and a track that got its second lane shows them.
- *A drop on another track.* On one of its lane rows a piece goes to that lane; on its
  empty row, to a lane of its own; on the track's own row it lands as a recording does,
  on the first lane free there. A muted piece stays muted and goes to a lane that is free
  where it lies, so that it comes to lie under what plays, not over it.
- *The selection goes as one block.* Dragged by one of its pieces in a lane row, the
  other selected pieces of the track go as far in time and each as many lanes from the
  dragged one as it was, on new lanes where there are too few; so a comp dropped on
  another track is that comp. Dragged in the track's own row it moves in time, or to
  another track's row. An edge or a fade dragged in a lane row is that piece's alone,
  also when more are selected; a level drag changes every selected piece by as much.
- *`⌘A`* takes everything on the selected tracks; with none selected, or nothing on
  them, everything there is.
- *A dim piece on the row* is taken by its body only: its edges there may not be its
  own.

**Settled in the last step:**

- *Loop recording.* The loop is the range as it was when `R` was pressed, and `L` does
  nothing until the recording is over. There is no punch-out: the first pass begins at
  the range's start (or where recording dropped in, when the transport was running),
  after the pre-roll, which no later pass has; every later pass is the whole range. The
  input is written to one file that runs on through the passes, and the takes are
  stretches of it, each a loop's length of frames further in (the audio thread says
  where it went round): so a take can be trimmed out into the pass before and after
  it, as into a pre-roll. While it records, the track's row shows the pass being
  played; the takes appear when it is stopped, as one undo step. The stopped pass is
  put under what plays without cutting anything. What is heard meanwhile is as for any
  recording (tape-style: the track is silent, or its input is heard, over the loop):
  an earlier pass is not played back during a later one. A MIDI pass in which nothing
  was played leaves no take (§10).
- *A lane heard alone is on the row.* While `S` in a lane's header is on, the track's
  row draws that lane, all of it, in place of what plays, with no cuts and nothing
  dim: the row shows what is heard. A press there still goes by what the track plays
  without it.
- *A level drag stops where one piece would.* `item.adjust_gain` over a selection
  keeps every piece between −60 and +24 dB, the range a drag of one piece has; a piece
  that was set outside it by number is not pulled in by a move away from it.
- *A split at transients keeps what is heard*, as a split does: a piece lying wholly
  inside an item that is cut at its transients is cut at those places too.

### Capture

Armed inputs are always being buffered. **Capture** (`⇧R`) drops the last few minutes of
what you played onto the timeline, aligned to where the playhead was when you played it.
Works for audio and MIDI. This is the "I wasn't recording" button.

As built (audio; MIDI joins with M5):

- Each armed track keeps the last `capture_minutes` (default 5) of its input, from the
  moment it is armed, whether the transport plays, stands or records. Disarming lets go of
  what it held; arming again starts afresh. The status line says how much a capture
  would bring back ("capture 2:13 (⇧R)").
- What is held is cut into **stretches**: the transport playing on without a jump; or
  standing still in one place. A start, a stop, a seek, a loop going round and a gap in
  the input (lost, reopened) each begin a new one. A stretch shorter than half a second
  (the moment between a stop and the next start) is left out, as is whatever was being
  recorded with `R`, which is a take already.
- A stretch played with the transport running lands where it was heard, compensated for
  the round trip as a recording is. One played while the transport stood still lands at
  the playhead where it stood; moving the playhead while stopped begins a new stretch.
- Every stretch of every armed track becomes an item on it, in its own file in `audio/`,
  oldest first and as one undo step ("Capture"). Over existing material, or where
  stretches overlap (a loop's passes, a pass and what was played while stopped at its
  start), each later one becomes the next take, as a recording does, so the comp plays
  the last one played. Nothing is trimmed: silence stays, and an unwanted take is deleted
  like any other.
- What one capture brought back is not brought back by the next: capturing again brings
  only what was played since.
- Capture changes nothing that is heard: monitoring stays as its setting has it.

### Ideas

Launching Moody without a project opens an untitled idea project that is already autosaving
into `~/Music/Moody/Ideas/2026-11-10 2231/`. Name it later or never.

**As built (S-9…S-12).** A window holds one project; another takes its place, the one
before saved first, playback stopped and its plug-in editors closed. Refused, and said why,
while something still writes into the folder: a recording, a freeze, a render, a relink or
a collect.
- *New project* (`project.new`, `⌘N`): a new idea, with no folder until there is
  something in it, as at a start. A new idea holds one track, *Audio 1*, selected and so
  armed (armed outright when selecting does not arm), so that R records at once (P1); the
  track alone is not something in it.
- *Open…* (`project.open`, `⌘O`): the system's chooser, for a project's folder or its
  document; or the `path` given.
- *Open recent…* (`project.open_recent`, `⌘⇧O`): the recent projects in the palette, the
  latest first, the open one left out: by name, with where each is beside it, an idea as
  such. Type, Enter, open. The list is kept per machine (`settings.json` in the config
  folder), not in a project; a project that is no longer there drops out of it.
- *Save* (`⌘S`) on an idea, a project in the Ideas folder, writes it and asks where it is to
  be kept, in the system's save panel, which starts beside the last project with a place,
  with a name suggested as worktrees get them: an adjective and someone who made sound or
  signals what they are (`affectionate-shannon`, `mellow-moog`), never one taken there.
  The folder moves there whole (recordings, presets, notes, `.moody/`), and is renamed
  after the name given, its document too; its undo steps, the view and what plays stay as
  they were. Cancel keeps it an idea, autosaving among the ideas, and the next *Save* asks
  again. A project with a place is only written. `project.save` with a `path` gives the
  place without asking.
- **A start without a project** (`start_with` in *Files*): `idea` (the default, P1), `last`
  (the project opened last, else a new idea) or `recent` (a new idea, with the recent
  projects over it in the palette; Escape keeps the idea).

## 8. Editing

All editing is non-destructive: items are windows onto immutable source files.

- **Items** have gain, fades, mute, colour, name, and a source offset.
- **Fade shapes** are linear, equal-power and logarithmic, one gain function (in the model)
  for the engine and for the waveform as drawn. A fade of an item or a comp gets the
  logarithmic shape, an even change in loudness (`10^(-3(1-x))`, 60 dB over the fade, bent
  at the silent end to reach exactly 0), when it first gets a length, and keeps its shape
  after; crossfades (overlaps, comp boundaries, those made by a move or trim) are
  equal-power. A fade stored without a shape is equal-power, so older projects sound as
  they did.
- **Crossfades** follow four rules: (1) only where two items overlap on the same lane;
  (2) created automatically only at punch points, comp boundaries, and when you drag one
  item over another; (3) a crossfade is a visible object with its own handles;
  (4) a plain split creates no crossfade, only an inaudible anti-click ramp.
- **Edit groups.** Tracks in a group (typically the children of a Drums folder) receive
  every split, trim, move, stretch and fade together, sample-locked. A switch on the folder
  makes its tracks one; `⌘G` groups any tracks by hand.

  **As built (D-7).** Settled here where the above leaves it open:
  - **A folder edited as one.** A folder's switch (*Edit a folder's tracks as one or each
    alone*, `track.toggle_edit_as_one`: the button left of `M` on its header, the header's
    menu, the Track menu, the palette; an undo step, saved on the folder, offered only on a
    track with tracks inside) makes the tracks inside it one group, named after the folder:
    the mics of a kit, or the dry input beside what the pedal made of it. Every track
    under the folder is in, at any depth; the folder itself, their bus, is not. A folder
    inside it with its own switch on is a group of its own (itself still in the outer
    one), so a track is in the group of the nearest such folder above it, and in one group
    at most. A track moved into the folder is in the group, one moved out is out of it,
    with no further step; fewer than two tracks inside are no group. Nothing groups tracks
    for having been recorded together: the folder says it, where the tracks are.
  - **Armed as one.** Arming a track of such a folder arms all of them and disarming
    disarms all, in the one *Arm or disarm tracks* step; monitoring follows as for any
    armed track. A folder among them (a bus) and a click track stay as they are, and the
    folder itself is armed alone. Groups made by hand are not armed together. While
    groups are suspended each track is armed alone.
  - **By hand.** A group is a named set of tracks kept with the project by id (renames and moves
    keep them; a deleted track drops out), saved, and changed only by undoable actions. A
    track is in one group at most. `⌘G` (*Group or ungroup tracks for editing*,
    `group.toggle`) works on the selected tracks, a folder standing for itself and all it
    holds: none of them grouped makes a new group, named after the folder when one was
    selected alone, else "Group 1"…; some in one group, the others join it; all in one
    group, they leave it (a group of fewer than two goes); spread over two groups is
    refused, naming them. *Take tracks out of their edit group* (`group.remove_tracks`) and
    *Rename an edit group* (`group.rename`) are in the Track menu and the palette.
  - **Where the two meet, the folder comes first.** A track inside a folder edited as one
    is in the folder's group only. A group made by hand lets it go in the step that
    brought the two together (the switch turned on, the track moved into the folder), and
    the status line says so, naming both: "“Snare” left the edit group “Rhythm”: it is
    edited as one with the tracks of its folder “Drums”"; undo brings it back. `⌘G` on a
    track of a folder's group is refused, naming the folder: its group ends at its switch.
    Everything below is the same for either kind.
  - A group is shown by a bar 3 points wide in its colour down the left edge of each of its
    headers, before the indent, so it takes nothing from the name; on tracks next to each
    other the bars run into one bracket. A folder's switch is lit in the same colour, above
    the bar of its tracks. Not yet in the mixer.
  - *Suspend or resume edit groups* (`group.toggle_suspended`, `⇧⌘G`) lets every group go
    for a while, view state like the snap toggle: no undo step, not saved, so a project
    always opens with its groups at work. Meanwhile the bars and the folders' switches are
    hollow and the status line says "edit groups suspended (⇧⌘G)" in the accent colour. No
    modifier does it: `⌘`, `⌥`, `⇧` and `⌃` all have a meaning on a drag already.
  - **Counterparts.** An item's counterparts are the items on the other tracks of its group,
    on the lane in the same place (the main lane, take 1, take 2…), that start and end
    within a microsecond of it (far under a sample at any rate). What they play of their
    files, their gain and their names may differ. Where another track of the group has
    nothing, it takes no part (a tom track silent through a verse). Where it has something
    that does not line up, the edit is refused, naming the track: cutting it to fit would
    split what was not split (P2), and leaving it would break phase. Suspend, line it up or
    take the track out.
  - **What is locked.** Everything that decides where and how an item is heard: selecting
    (a click selects the item and shows its counterparts selected, and a drag on a
    counterpart drags them all), move and nudge (in time only: a group's items stay on
    their tracks, and a drag that crosses rows says so), trim of both edges, split (also the
    Split tool, at the cursor and at transients: every track is cut where the transients of
    the item that was selected are, never at its own), glue, delete and the Erase tool,
    duplicate and `⌥`-drag copy, mute and the Mute tool, slip, fades and their shapes and
    bends, crossfades, reverse, timebase, a swipe and a click on a lane, a cut moved and
    its crossfade, moving and copying takes among the lanes of their track, the order of
    the lanes, and *Clean up lanes*. Not locked: item gain (the mics are balanced by it),
    names, transient sensitivity, *Even out
    item levels*, lane names, hearing a lane alone, and everything of the track itself (fader, pan,
    mute, solo, fx, sends, automation). Range operations work on all tracks already.
  - **Sample-locked.** The window snaps once, on the item under the pointer, and hands the
    action a distance or a place; every track gets the same numbers, so no track is ever
    snapped on its own. An edit one track cannot follow is refused as a whole, naming it:
    a trim stopped by the start of one track's file, a frozen track, a take moved to a track
    outside the group. There are no partial edits. One undo step per edit, as ever.
  - **Out of sight.** A track of a group that is hidden, on its own or by a visibility set
    showing only some of the group, is edited with the rest: phase comes before sight. The
    status line says so as a time edit does ("1 hidden track changed too"). A folder's own
    items and a click track in a group are edited as any track's; a click item has no file,
    so a slip it cannot follow is refused, naming its track.
  - **How it is built** (`moody-core/src/groups.rs`). Each action is declared once, by how
    it finds what it works on: from the selection (the selection's accessors then hand out
    the counterparts as well), from the selected tracks (their groups' tracks join them for
    the action), or from ids in its arguments (the action is run once per track, the ids
    turned into the counterparts', all found before the first run); or free. A test fails
    while an action of the registry is not declared, so a new action has to say. After a
    locked edit, a check compares what it did on each track (places, lengths, the change of
    offset, fades, mute, direction, timebase, pieces made, comps) and refuses the edit if
    the tracks came apart.
- **Transients.** Detected on demand per item and cached. `Tab` jumps between them.
  *Quantize transients* moves them toward the grid with strength %, a maximum shift, and an
  optional reference track; in an edit group it analyses the group and warps all members
  identically to keep phase.

  **As built (D-9).** *Quantize transients* (`item.quantize_transients`, Item menu, item
  context menu, palette) works on the selected items with warp markers at the hits (§8
  says it warps; nothing is sliced). Each hit goes toward the nearest line of a grid (a
  note value, sixteenths by default, with the song's tempo and signatures) or, given a
  reference track, the nearest of that track's hits, by the strength (100 % by default),
  and stays where it is when its target is farther than the maximum shift (50 ms by
  default): a marker holds it there, so the stretch around the hits that move does not move
  it either. In an edit group the hits of all the lined-up items are taken together (a hit
  within 10 ms of an earlier one is that hit: the closest mic decides) and the same map is
  put on every member, each in its own frame; the group check refuses an edit after which
  members that had the same map no longer do. A reversed item has no transients and is
  left out. Transients are found through an item's warp, so they show where they are heard.
- **Stretch.** Warp markers inside the item, edited in the timeline with the Stretch tool.
  Pitch editing of monophonic audio in the timeline is a later milestone; its detector
  and shifter are built (ROADMAP, M7).

  **As built (D-10).** A warp marker is a pair: where in the item it is heard and which
  second of the source plays there; between markers the source plays at a constant
  speed, its pitch kept, and the item's edges act as markers (the first edit of the
  markers pins them, so the audio at an edge stays). The markers are kept in the item's
  *unwarped frame* (its offset plus the time from its start), so moving, trimming,
  splitting, slipping, reversing, comps, takes and range operations keep the audio where
  it was heard without knowing of warping; a split's halves play on into each other. Saved
  only when set, so older projects are unchanged. A piece may play from a quarter to four
  times the source's speed. Musical items still move with the tempo and do not stretch
  (§9). With the Stretch tool (`8`): an edge dragged stretches the whole item (the ratio,
  "×1.25", beside the pointer while dragging; *Stretch item to*, `item.stretch_to`); a click
  in the item adds a marker there, on a transient when transients are shown and one is
  within snap reach (*Add warp marker*); a marker dragged takes the audio under it along
  while its neighbours stay, held where a piece would pass the speed limits, snapped to
  the grid (*Move warp marker*); a drag in the body where there is none adds one and
  drags it, as one step; `⌥`-click on a marker removes it (*Remove warp marker*). *Set
  stretch ratio* (`item.set_stretch`, 1 = as recorded, 2 = twice as long) and *Clear warp*
  (`item.clear_warp`, the start keeps playing what it played) are in the Item menu, the
  item's context menu and the palette with the rest; no keys, as none are named here.
  Markers are drawn with any tool as lines in the accent colour with a small square at
  the foot (transients are thin, in the text colour, notched at the top); the waveform is
  drawn through the map, so what is seen is what is heard; the item says "· ×1.25" after
  its name when stretched as a whole, else "· warped". All of it is locked to edit groups.
  **Varispeed.** An item can play its map as a tape would instead (*Varispeed*,
  `item.toggle_varispeed`, in the same menus): the pitch follows the speed. It is a flag
  on the item, kept when its markers go; the engine reads the source where the map puts
  each frame, through a resampling kernel per piece that is filtered down where the piece
  plays faster than the engine's rate holds, and makes no grains for it. The item says
  "· varispeed". The speed is constant between markers: a tape stop needs a curved piece,
  which there is not yet.
  On a track with takes the tool works on the take under it in its own row (a click adds
  a marker, a drag moves one), as Split, Glue, Erase and Mute do there; in the comp's row
  it takes hold of nothing. In a group with a MIDI track (a trigger beside its mics) a
  warp, stretch, quantize or align of a mic is refused whole, naming the MIDI track and
  `⇧⌘G`: notes cannot be stretched with the audio, and the group would come apart.

  The stretcher is Moody's own (`moody-dsp` `stretch.rs`, behind the `Stretcher` trait):
  WSOLA, planned off the audio thread when the plan is compiled and cached between
  compiles, then played statelessly, two grains of 40 ms overlapping at every output
  sample, so what is heard anywhere depends on that place alone (seeks, block sizes,
  renders, freeze and render in place hear the same samples; one setting for playback and
  renders). Grains are held exactly to the map at its markers and at the source's attacks
  (the transients Moody finds at its default sensitivity), which are played once, where the
  map puts them, and whose first 20 ms are played at the source's own speed: the sustain
  after them takes up the stretch. Between them a grain slides up to 12 ms to line up with
  its neighbours, which keeps notes down to about 42 Hz in phase. An item whose map does not
  stretch is not stretched at all: it plays as before, to the bit. Counterparts in an edit
  group share one plan, made from the sum of their files, so every mic is read at the same
  places and phase is kept; freeze and render in place take the group's other tracks
  along, silent, to make the same plan.

  **Stretched as.** What suits drums and riffs shakes a held chord, whose notes have no
  period in common for a grain to slide by, and roughens a voice. So an item can be
  *Stretch as a voice* (`item.stretch_as_voice`) or *Stretch as held chords*
  (`item.stretch_as_chords`), and *Stretch as any sound* (`item.stretch_as_general`) again:
  in the same menus, locked to edit groups, kept with the item and said after its name
  ("· voice") where it is stretched or transposed. Both are one phase vocoder (`moody-dsp`
  `vocoder.rs`) with frames of 43 ms for a voice and 171 ms for chords: it takes the sound
  apart into partials and carries each on at its own pitch. It begins anew at every attack
  as the source has it, plays the first of it at the source's speed, and hands over to
  the grains just before the next; between attacks too close for a frame there are only
  grains. Its sound is made ahead, off the audio thread, and kept in memory (11.5 MB a minute
  a channel at 48 kHz), then read as a source is; what is made at a place depends on the
  attacks around it alone, so a split or an inward trim plays on from what is made, to the
  bit. An edit group's channels are turned by the same angles, so phase is kept.
- **Range operations.** A range across all tracks can be cut, copied, deleted, duplicated or
  have silence inserted; tempo, signatures, sections, automation and notes ripple with it.

  **As built (D-5).** The time range works on every track, hidden and folded ones too; the
  selected tracks play no part. *Cut time* (`range.cut`, `⌘X`) takes the range out and
  closes the gap, keeping what it took; *Copy time* (`range.copy`, `⌘C`) keeps it and
  changes nothing; *Paste time* (`range.paste`, `⌘V`) opens a gap at the playhead as long as
  what was kept and puts it there; *Delete time* (`range.delete_time`, `⇧⌫`) takes it out;
  *Insert silence* (`range.insert_silence`, `⇧⌘E`) opens a gap as long as the range at its
  start; *Duplicate time* (`range.duplicate`, `⌥⌘D`) puts the range again after itself and
  moves the range onto the copy, so the key goes on repeating it. Each is one undo step, in
  the Edit menu, the palette and the context menus of the ruler and of empty lane space.
  Everything after the place moves by what was taken out or put in, and on either side
  everything plays as it did:
  - An item across an edge is cut there as a split cuts it (no fade at the cut, only the
    engine's anti-click ramp); one inside the range goes. Take lanes the same; the comp's
    segments are cut and moved with them (one the cut is inside closes up around it, one a
    gap opens in is cut in two), and a comp keeps the pieces of its takes (a gap opening
    inside it makes two comps, as a split does). A click region is not cut but shrinks or
    grows, its clicks being the song's; click regions that come to meet with the same
    pattern are one.
  - Automation of every track and of the master keeps its curve on both sides with points
    at the join. A point exactly on the start of the range is the value arriving there and
    stays; one exactly on its end is the value leaving it and moves to the join, so a jump
    on an edge stays a jump. A gap of silence holds the value the lane has at its place.
  - Tempo points move by beats and signatures by bars. A range that is not a whole number
    of bars leaves the bar at the join a length of its own, with a signature of its own
    (half a bar out of 4/4 leaves a 2/4 bar), so that every bar after it starts on the beat
    it did; the status line says which bar ("bar 3 is 2/4 now, so that the bars after it
    keep their beats"). A length no signature writes (not whole 64ths) leaves the bars after
    off their lines, and that is said too. The range is as exact as the Range tool's snap
    made it.
  - A section inside the range goes, one across an edge is cut back, and one the edit is
    inside grows or shrinks; when pasted sections land inside one, it is cut in two around
    them. A marker from the start of the range up to its end is part of it.
  - The bars of their own of click regions are renumbered with the bars, in a copy too.
  - The playhead stays over what it was over. Cut and Delete time clear the range; Paste
    time sets it on what was pasted.
  - What Copy and Cut keep is the stretch on every track, known by the track's id, with its
    take lanes, comps and automation, the sections in it, its tempo and its bars; it is not
    saved. Paste puts each track's part on the track with that id. A track that has gone
    since is left out, and the status line names it; a take lane that has gone comes back
    at the bottom of its track; a track made since only gets the gap. Items, comps and
    sections keep their ids where those are free, so a cut and a paste, or a moved section,
    keep them.
  - A frozen track that the edit reaches (anything of its own at or after the place) refuses
    the whole edit, naming every such track: "“Bass” and “Keys” are frozen: unfreeze them to
    change the time of the song". A frozen track with nothing after the place is not touched.
  - Hidden tracks change with the rest, out of sight, so the status line adds how many did
    ("2 hidden tracks changed too"). A reversed item across an edge is cut from the other
    end of its stretch, as a split cuts it, so what remains plays as before.
  - With no time range, `⌘X`, `⌘C`, `⇧⌫`, `⇧⌘E` and `⌥⌘D` say that they work on a range
    and how to draw one, and `⌘V` with nothing copied says so, rather than nothing: there
    is no clipboard of items (`⌘D` and `⌥`-drag copy items). The real window turns `⌘X`,
    `⌘C` and `⌘V` into clipboard events; outside a text field they are the keys again (a
    known gap: `⌘V` sends nothing when the system clipboard is empty, so the Edit menu's
    *Paste time* is the way then). In a field being typed in they stay the field's.
  - A macro that fails after Copy or Cut time gives back what was copied before.
- **Even out levels.** Select several items → each item's gain moves toward their shared
  loudness by a strength %. Meant for scratch vocals.
- **Render in place.** Render selected items through the track's FX (with tail) to a new take.
  Combined with *Reverse*, this is the reversed-reverb swell, shipped as an example macro.

  **As built (D-8, D-11, D-13).** Each loaded file is analysed once on a thread of its own,
  after its waveform is up, and cached beside the peaks by content hash: its onsets with
  their strengths, and its loudness in 10 ms steps. The onsets are a spectral flux (frames
  of about 43 ms, long enough to hold two periods of a guitar tuned down to A, the largest
  quarter of the bins' rises in decibels over the frame 21 ms before, its neighbours'
  loudest) peaked within 10 ms over the median of the 150 ms around, peaks within 30 ms
  one hit (a strum, a flam), then placed on the attack in the waveform's slope (0.5 ms
  blocks, the biggest jump over the 25 ms before, the first sample a tenth of the way up):
  within a quarter of a millisecond on the test material. An item's *sensitivity* (0–100 %, 60 by default, `item.set_transient_sensitivity`)
  only chooses among the stored onsets, on a logarithmic scale, so it is instant. `⌥T`
  shows them as thin lines with a notch at the top, not where they would be on average
  closer than 6 points; shown, they draw drags and trimmed edges as items' edges do.
  `Tab` / `⇧Tab` step the cursor through those of the selected items (else of the selected
  tracks, else all). *Split items at transients* cuts at each and selects every piece. A
  reversed item has none: its attacks play as cut-offs. Before the first whole frame of
  a file nothing is an onset (the file's edge marks it).
  *Even out item levels* measures each item as heard (fades in, gain out) as BS.1770 gates
  a programme, or the plain mean under 400 ms; the target is the median; strength 100 %
  by default. *Reverse items* (`⌥R`) is a flag: the item keeps its stretch of the source
  and its place, plays it from the end, draws it so and says "· reversed" after its name;
  its trims, splits, glue and comp pieces cut its stretch from the other end, so what is
  left stays where it was heard. The reversed-reverb macro waits for a render in place a
  macro can run (D-12 below).

  **As built (D-12).** *Render items in place* (`item.render_in_place`, the Item menu, the
  context menus of an item, a take item and a comp, the palette; no key, as none is named
  here) renders what each track plays over its selected items (and the takes of selected
  comps) through its polarity and its own fx chain, with the automation of those fx: the
  freeze point, after the fx and before the fader, pan, sends and mute, so those stay live.
  Not through its parent folder's fx, its sends' returns or the master: "through the track's
  FX" is its own chain. A folder's own items go through its fx without its children; a
  track fed by sends is rendered (what the sends bring still goes through the fx live); a
  frozen track ("unfreeze it to render its items in place") and a click track are refused
  in words, and click items are left out. So is a track of an edit group at work ("“Kick”
  is in the edit group “Drums”, whose takes would come apart: suspend edit groups (⇧⌘G) to
  render it in place alone"): a "Rendered" lane on one track of the group would set its
  take lanes apart, so that every later comp swipe there is refused, and rendering every
  track would not line up either, each tail being as long as its own fx ring. Suspended,
  one track renders alone, as any edit then is; groups resumed while it renders, it gets
  nothing and the files go. Items that overlap or touch are one *run*, and a
  run takes in whole whatever the track plays across its edges; each run becomes one item.
  The tail rings on with the items silent, as a render's does, at most 10 s (`TAIL_CAP`),
  and the item ends 2 ms after the last sample above −140 dB (so the anti-click ramp falls
  on silence). Where the tail rings over the next thing the track plays, the run takes
  that in too and is rendered again ("the tail of “Vox” rings over what comes next"): a
  take stands for all of the track at its time. Each run is rendered from its own start
  with the fx afresh, from a project of the track alone at unity; what rang on from before
  the run keeps ringing from the live fx, so the two add up exactly for fx that only add
  (reverb, delay, EQ); a compressor hearing an earlier tail hears it alone afterwards.
  The result is a new take: what was under it on the main lane goes to a take of its own,
  kept as it was, the files of a track go on one new lane named "Rendered", and the comp
  plays them from their start to the end of their tail, with no crossfade at those edges.
  **Not processed twice:** a rendered item is marked (`rendered`, "· rendered" after its
  name) and plays *after* the track's fx (and polarity), read as late as the chain's
  latency, still one channel on a mono track; so the track sounds as it did right after,
  and goes on doing so whatever is done to the fx later, wherever the item is moved or
  copied. A rendered item has no anti-click ramp where it reaches its file's own start or
  end. The render runs in the background as a freeze does (plug-ins' own render
  instances), its progress filling the track's `F` button in the accent colour; a click on
  it, or *Cancel rendering in place* (`inplace.cancel`), stops it and removes what it wrote.
  The project stays editable; a track whose lanes, comps, fx, their automation, polarity or
  format changed meanwhile gets nothing ("changed while it was being rendered in place:
  nothing was changed") and the files go. The files are WAV, 32-bit float, at the rate the
  project plays at, in `audio/` beside the recordings, named after the first item's name or
  the track ("Vox rendered 2026-11-14 1030.wav"): the project's own media, in the Media
  panel and collected with it. Each track's result is one undo step ("Render “Vox” in
  place"); undone, the file stays on disk as a recording's does.

  The reversed-reverb swell is **not** shipped as a macro: a macro runs its steps as one
  synchronous transaction, and render in place is a background render that ends in a
  frame of its own, so it cannot be a step; and the swell also needs the result moved
  earlier by its tail's length, which only the render knows. It needs either a render in
  place that a macro waits for (a step that suspends the macro until its job ends, then
  continues in the same undo step) or a *render in place reversed* option that reverses,
  renders, reverses back and places the swell to end where the item began.
- **Automation.** `A` shows automation lanes under each track. Lanes are named, points are
  drawn with the Draw tool, ranges of automation move with the Range tool, and automation
  follows items when they move (on by default).

  **As built (X-7).** A lane moves one thing of a track: its fader, pan or mute, a send's
  level, or a parameter of an fx in its chain, a built-in's or a plug-in's; the master has
  a lane for its fader. It is added by choosing what it moves (`automation.add`: the palette
  offers the selected track's fader, pan, mute, sends and every parameter of its fx, a
  plug-in's by its own name), and named after it ("Utility · Width", "Send → Reverb"). A
  lane keeps its points in the parameter's own unit and moves between them evenly along its
  control: a level on the fader's law, a frequency by octaves, pan straight; a switch or a
  choice holds until its next point. Two points at one time are a jump. A point can bend
  the way to the next one, from −1 to 1, as a fade's bend does (`x ^ 4^−bend` of the way
  after `x` of the time): above 0 most of the way is made early, below it late, 0 is even.
  With the Select tool, `⌥`-dragging the curve between two points up or down bends it (the
  curve follows the hand, `⇧` for fine), and `⌥`-double-click straightens it
  (`automation.set_bend`). A point keeps its bend when it moves, and a bent segment that is
  cut (a range moved, time rippled, a stretch written over) keeps its shape: exactly before
  the cut, as near as one bend says it after. What a control writes is straight. A lane with no
  points leaves the control's own value playing, drawn as a quiet dashed line. Its row is as
  tall as a take's, under the take rows and the empty one, with a quieter header that names
  it and says its value at the playhead in the control's terms ("−6.0 dB", "L30", the
  plug-in's own text). With the Select tool a click picks a point (`⇧` adds, `⌘` after the
  press), a drag moves the points picked in time and value, a drag from empty space is a
  rubber band over the points of every lane it crosses (`⇧`/`⌘` adds; a band begun in a
  track's row takes the points it holds when no item is in it), points selected in
  several lanes move together, by the same time and the same part of each lane's travel
  (`automation.move_points` with `picks`), and Backspace deletes them all in one step; the
  Draw tool adds a point with a click and draws a stretch with a drag, either way along
  the time: the stretch gets a point on each grid line the hand passed (`⌘`: wherever it
  went), less those a straight line between the others gives back within a point and a
  half on screen, so a ramp is its two ends and a curve a handful of points. `⌥` with the
  Select tool draws as the Draw tool does, except on the curve between two points, where
  it bends. The Erase tool deletes
  the point it is on; the Range tool drags the automation inside the time range, the range
  with it. While a point is dragged or a stretch drawn its value is written beside it. Each
  of these is one undo step.

  A track plays its lanes in one of four modes, chosen on its header (line 2, a word after
  the format; a click steps on: off, read, touch, latch): **off** plays the controls as they
  are set; **read** plays the lanes and the controls follow them, faders, pan, sends and
  parameter rows moving with the playhead, and a control whose lane has points stays with its
  lane (the status line says why); **touch** and **latch** read too, and while the transport
  plays, moving a control writes it: heard at once, drawn over the lane as it is written.
  Touch goes back to the curve when the control is let go (over 0.1 s), latch holds the last
  value until the transport stops. When it stops, all that the pass wrote is one undo step
  ("Write automation"), thinned to the points that shape it. An item moved or copied along
  its track takes the automation over it with it; the setting *Automation follows items*
  turns that off.

  Beside a track's takes control line 2 has room for one more word after the pan: there
  the mode takes the place of the format word (still in the Track menu). An fx parameter with a lane starts
  at its lane's value wherever playback or a render starts, rather than gliding there from
  the fx's own value, so a render of a section from inside a curve is the song's render
  from there (a moving parameter of a built-in follows within its 20 ms glide, so the two
  meet within 0.2 s). A frozen track's file holds its fx lanes exactly; its fader's lanes,
  played live behind no latency, are ramped on a grid of nodes that falls elsewhere than
  the live chain's, which cuts a corner of a curve under −80 dB differently.

## 9. Time: tempo, sections, click

- **Tempo track** holds tempo points (step or ramp) and nothing else. A ramp is even
  per beat or, as a flag on the point (`per_second`), even per second: a straight line
  against time, which is how Reaper's gradual tempo changes run (`tools/reaper_tempo.py`
  renders a click across its ramps and checks that). The lane draws a ramp as it is
  against time, so the one per beat bows and the one per second is straight. A step is drawn as
  a level that jumps at the next point, a ramp as a slope to it, each point with its value
  above it. A point drags sideways to another bar (not onto another point; the first stays
  at the start) and up or down for its tempo, half a bpm a point whatever the lane's
  height, in one undo step; `⌥`-click takes it round step, ramp per second and ramp per
  beat, a double-click types its value, and the Draw tool adds one at the bar and the tempo under the pointer,
  on the lane's scale (lowest point at the foot, highest at the top). The lane is
  resizable, from 20 to 240 points (44 to begin with): the lower edge of its header is a
  grip like a track header's, a double-click on it puts the height back and Escape during
  the drag restores it. Along the lane itself the foot belongs to the points, so only the
  header has the grip. The height is view state, kept in `.moody/view.json`, not an undo
  step.
- **Tap tempo** (`tempo.tap`). A press on the tempo in the top bar is a tap; from the
  second tap of a run on, the tempo point that holds at the playhead is set to the taps'
  pace, in whole beats a minute, over the last eight taps. A run ends after two seconds
  without a tap and is one undo step. With a tempo point picked in the Tempo lane the
  taps set that one; and a press on the field in which a point's value is typed is a tap
  for it too: the field says what was tapped and stays where it is while tapped on.
- **Signature track** is a lane of its own under Sections, as in Cubase, with a height of
  one line that does not change. It holds the time signatures: a click picks one, a drag
  carries it to another bar (`⌥` drag a copy), a double-click types its value or, on
  nothing, adds one at the bar. Tempo and signature are separate points in separate lanes;
  a point holding both, as in Reaper, was weighed and not chosen.
- **Sections track** holds named, coloured regions (Intro, Verse…) and plain markers.
  Dragging a section moves that part of the song on every track; `⌥` drag duplicates it.
  A click on a region picks it and leaves the playhead where it is; a double click sets
  the time range to it (*Set range to section*, `range.from_section`, also in its menu),
  and `⌥`-double-click names it in place. A marker is still named by a double click.

  **As built (D-6).** A region dragged by its body takes its time with everything in it
  (Range operations, §8). While it is dragged, a line in the accent colour down through the
  Sections lane and the tracks, with the section's name beside it ("+ Chorus" for a copy),
  shows where it will land: on the edge of a section nearest the pointer while the pointer
  is over another section or within 16 points of an edge, else at the time under it,
  snapped. Let go there, its time is cut and pasted in there (*Move section with its time*,
  `section.move_to`), the sections after closing up and making room, as one undo step; over
  its own stretch nothing happens, and Escape cancels. `⌥` at the press drags a copy. Its
  edges still resize the section alone, and a marker is dragged alone. *Move section before
  the one before it* (`section.move_earlier`), *after the one after it*
  (`section.move_later`), *Duplicate section with its time* and *Delete section with its
  time* are in the Song menu, the section's context menu and the palette.
  Sections are the columns of the render matrix. A marker is drawn over the sections and
  picked by its flag and pole first, so one inside a section can be moved and renamed.

  **Overlapping regions.** Regions may overlap and nest, as in Reaper (a "Solo" inside
  "Verse 2", a "Part A" over several sections). The lane then grows rows: placed by start,
  the longer first, a region that overlaps an earlier one drops to the first row free
  there, so a region sits above what it holds; with no overlap the lane is one row. A
  marker's flag is in the first row and its pole runs down all of them. Where one region
  is meant at a time (the one under the cursor) it is the innermost: the latest to start,
  then the shortest. A region moved with its time takes along the regions wholly inside
  it; a region that holds it and holds where it lands keeps holding it, any other region
  it lands in is cut in two around it. *Move section before the one before it* and *after
  the one after it* change places with the nearest region beside it inside the same
  regions, and refuse when it or that neighbour lies half over another region.
- **Click track** is a real track with a generated source. Each click region carries a
  pattern: subdivision, accents, sounds, count-in. Zoomed out, a region draws fewer ticks:
  the beats, then the bar starts, then every 2nd, 4th... bar. Patterns can change per bar. Because it
  is a track, the click can be routed to its own output, automated, frozen and exported.
- **As built (M-5, M-6).** A bar can have a pattern of its own: its clicks per beat and
  the level of each click, from 0 (silent) to 1 (an accent, the higher sound). It is kept
  by the song's bar, as the clicks are, so trimming, splitting and moving the region never
  shift it against the music; a copy of an item placed elsewhere does not carry it, while the
  range and section operations (§8) carry it with the bars. A signature
  change that makes the bar longer plays the region's levels past the stored ones; a
  shorter bar plays what fits. Split pieces glue again, each keeping the bars it plays.
  The **click's bars**, a view of the Editor (Song ▸ "Edit the click per bar", the
  click's right click, the palette, or a double click on a click region), show
  the bars of the click region side by side, each click a column as tall as it
  is loud, accents in the accent colour and a silent one a dot. A drag in a bar sets the
  clicks under the pointer, snapped to accent, beat, between and silent (`⌘` any level in
  twentieths), one undo step per drag; the buttons under a bar split its beats in 1 to 4;
  a click on its number moves the playhead there and a double click gives the bar back to
  the region; the Editor's first line sets the region's sound and split. An own bar is outlined in
  the accent. Over the levels lies a pitch lane (`#clickpitch`, 2026-12-21): a drag there
  gives each click it passes a pitch, whole semitones up to an octave from the sound's own,
  and sounds it; an accent without one stays a fifth up, a double click takes a pitch away.
  *Every bar like this one*, in a bar's right click, makes it the region's click. The
  actions are `click.set_bar`, `click.spread_bar`, `click.reset_pitches` and
  `click.reset_bar`. In the lane a silent
  click is a gap. The built-in render preset **Click** renders each click track over the
  song, mono and with no tail; a job of nothing but click tracks hears them even while
  muted (`C`) or while another track is soloed, as the click is switched off in the room
  far more often than it is meant to be missing from its own file.
- Each item is either *musical* (follows tempo changes) or *absolute* (stays at its time).
  Audio defaults to musical position without stretching; MIDI is always musical.

## 10. MIDI

- Piano-roll and drum-grid editors in the lower zone; the drum grid uses a **drum map** to
  name rows.
- `⇧` double-click a note selects every note of that pitch from there to the end of the item.
- Controller lanes are **named**. Names come from a **device map** (a small text file per
  instrument or pedal: CC numbers, names, value labels, program names) and can be overridden
  inline. *CC 69 · Snapshot* reads *Clean, Crunch, Lead*, not 0, 1, 2.
- A MIDI track can target a plugin instrument or a hardware port and channel.

**As built (M5, the foundation: I-1 without its editor).** Settled here:
- **One kind of track** (P3, T-1). A track *takes MIDI* when it has a MIDI input
  (`midi_in`: a port or every port, a channel or every channel); then it records MIDI
  rather than audio, and its header's input says "MIDI" (or the port, cut with "…"), a
  click opening a menu of every port and each port; channels are set with *Set the MIDI
  tracks hear* (`track.set_midi_input`). *Add instrument track* (`track.add_instrument`,
  Track menu and palette) asks for an instrument plug-in, or "No instrument", and makes a
  track hearing every port with the instrument first in its chain. Adding an instrument to
  any track's chain with *Add fx* gives it every port in the same step. Its instrument is
  the first fx of the chain that takes notes and is not bypassed; a track that takes MIDI
  with none that plays is silent, and the status line says so ("“Keys” has no
  instrument: its MIDI is silent"; with several such tracks, how many: "3 tracks have no
  instrument: their MIDI is silent", so that the line keeps room for what was just done).
  There is no built-in instrument. A hardware MIDI output and channel (`midi_out`, I-5)
  takes the instrument's place (below).
- **Notes are in ticks**, 960 to the quarter note: whole numbers, exact on straight,
  triplet and quintuplet grids, and finer than a cable resolves at any usable tempo. An
  item stays a window in seconds onto its notes, as onto a file: its offset (seconds) says
  where the notes' tick 0 lies, so every cut keeps the notes where they are; after each
  edit the core counts the notes from the item's start again, and a tempo change keeps an
  item's start, end and notes on their beats. MIDI is always musical: an absolute timebase
  is refused in words.
- **The content belongs to the item.** A copy shares it until either is changed (copy on
  write); nothing is pooled.
- **A note belongs to the item it starts in.** One starting before an item's start is not
  heard, and one running past its end is cut there, unless the item that follows
  carries on from it. So a split by itself is not heard, as with audio: a note held
  across it sounds on while the two pieces stay together, and ends at the left piece's
  end once the right one is moved, muted, deleted or given another level ("Comping
  MIDI" below); the right piece never sounds it again. A trim hides notes rather than
  deleting them (trimming out brings them back). Range operations cut MIDI items as a
  split does. Notes are not chased: starting
  in the middle of a note does not sound it; controllers, pitch bend, pressure and the
  program (with its bank) are: their last values before the start are sent first.
- **Item actions on MIDI items.** Move, nudge, trim, split, glue (any two MIDI items that
  touch, their notes merged), duplicate, `⌥`-drag, slip (the notes slide inside the item),
  mute, delete, rename, takes, comps and range operations work as on audio. An item's gain
  is heard as velocity (scaled, 1 to 127). Fades, reverse and an absolute timebase are
  refused in words ("MIDI items have no fades: their notes' velocities say how loud they
  play"); crossfades, transients and *Even out levels* pass MIDI items over. Freeze and
  *Render items in place* render through the instrument with the rest of the chain.
- **Note actions**, for the editors to come, each one undo step and in the Item menu and
  the palette: *Add a note*, *Select notes*, *Delete*, *Move* (beats and semitones),
  *Resize* (start and end), *Set note velocity* (to a value and/or by an amount),
  *Quantize* (grid in beats, strength %, ends optional) and *Transpose*. A note is named by
  its item and its place among the item's notes; each action selects the notes it leaves
  (`Selection::notes`). They are free of edit groups: notes are each item's own.
- **Draw tool**: a press on empty space in the row of a track that takes MIDI makes an
  empty MIDI item a bar long there (*Add an empty MIDI item*, `item.add_midi`).
- **Playing.** Notes reach the instrument on their sample; the notes a plan started end
  (note-offs at once) on a stop, a seek, a loop going round, a swap that changes what the
  track plays (an edit, a mute) and at the end of a render's range. Plug-ins are told
  the transport (tempo, signature, position in quarter notes and of the bar, playing, the
  loop): CLAP's `clap_event_transport`, VST3's process context.
- **Live input and monitoring.** An armed track that takes MIDI plays what it hears
  through its instrument at once, whatever the `monitoring` setting, which is about the
  audio input: an instrument cannot be played otherwise, and a synth makes no sound until
  played, so it cannot feed back as a microphone does. Disarming ends the notes held.
- **Recording** MIDI goes with `R` as audio does, in the same "Record" step: from the
  transport's start, the pre-roll's notes behind the item's left edge; a note is placed
  where its player heard the song (the output latency taken off); a note still held when
  the recording ends ends there; over what is there it becomes a take. Tracks that take
  MIDI need no audio input. **Capture** (`⇧R`) keeps the last `capture_minutes` of what the
  armed MIDI tracks hear, each stretch (a run of the transport, or a stand at the
  playhead) from its first message to just past its last.
- The settings window's **Audio** lists the MIDI ports, inputs then outputs; they are
  opened (all of them) once a track takes MIDI.
- Not yet: notes drawn while they are recorded. (The editors, comping, hardware out,
  device maps, controller lanes and export are the sections below.)
- **As built (I-7).** MIDI export is in the Render panel and the File menu (§13, "MIDI
  files"). A `.mid` dropped on the window becomes a MIDI item per track of the file that
  has notes or controllers, from where it is dropped (the playhead when not over a lane):
  the first onto the track it is dropped on when that track takes MIDI, the others onto new
  tracks hearing every port, named after the file's tracks, under it; one undo step
  ("Import MIDI"). *Import…* in the File menu does the same at the playhead, onto the
  selected track. Its ticks are rescaled to 960. A file whose tempo or signatures differ
  from the project's there is asked about in the palette, before anything is imported:
  *Keep the project's tempo and signatures* puts its notes on the song's beats; *Overwrite
  with the file's tempo and signatures* removes every tempo change and signature of the
  project from the bar of the import on and puts the file's in their place (from the
  start, the whole map), in the same undo step, and what is already there follows its
  beats as for any change of tempo. A project with nothing of its own to keep is not
  asked: while its tempo map is still the one it was made with (120 bpm in 4/4) and
  nothing is at or after the place, the file's tempo and signatures are taken with the
  import, in its one undo step, and the status line says so. Only onto a bar line, where
  the file's first bar can start: elsewhere it is not asked and the status line says the
  map is left out. A signature starts a bar. One that stands inside a bar of the file
  (a program whose first bar is a pickup writes all its signatures so) goes to the
  nearest bar line of the file's bars so far, half a bar going on to the next, and the
  status line says how many did: what Reaper does with such a file, measured
  (`tools/reaper_midi_tempo.py`; the bar numbers and signatures are Reaper's for the
  owner's seven files). No bar is cut short, so the bars are not those of the program
  that wrote the file: they are off by its pickup. The tempo changes are placed as
  Reaper places them too: one that stands on a signature goes to the bar line with it;
  one on its own keeps its time in seconds as the file's own map has it, and so stands
  on another beat after a signature that moved. Bar starts are then Reaper's to a fifth
  of a millisecond for all seven files, and an event of the file between a moved tempo and the next can be up to
  a quarter of a second off the time the file's own map gives it, as in Reaper. A tempo
  is taken at the precision the file has: a file holds whole microseconds a beat (90 bpm
  reads back as 89.99995), and of the tempos the file would write the same way the one
  with the fewest decimals is taken, which is the one the program that wrote it had and
  that audio exported beside it runs at. Reaper takes the microseconds literally
  (109.9999 for 110), which is the fifth of a millisecond between the two. Where the
  project goes on at or after the place (items, tempo changes, signatures, key changes,
  sections, markers; the click does not count), the question also offers to insert the
  file as new time, the setlist case of a song put in between two others: *Insert the file
  as new time, rounded up to whole bars* (of the file's own signature, so that what
  follows starts on a bar line) and *…at its exact length*, one answer when the file is
  whole bars as it is. Everything from the place on moves later by that length, as under
  *Insert silence* (the same splice, D-5; an item across the place is cut), the file's
  tempo changes and signatures hold in the new time only (a file with none takes the
  tempo and signature of the place), and after it the project's go on as they were,
  later changes moving along; in the import's undo step. An exact length that is not
  whole bars ends in a bar of its own length (half a bar of 6/8 is a bar of 3/8), which
  the status line says, and what follows starts the bar after it. Where the tempo does
  not differ but the project goes on, the question is *Import over what is there* or the
  insert answers. Keeping what is there is first in every form, so Enter moves nothing;
  Esc imports nothing. The action takes the answer as `tempo` ("project", "file",
  "insert" or "insert-exact"); one import asks once at most, the answer going for every
  MIDI file after it, and files inserted go in one after the other, each after the time
  of the one before, an undo step each. Format 0 and 1 are read,
  running status and note-ons of velocity 0 too; poly aftertouch and system exclusive are
  left out, as the model has no place for them.

**As built (M5, the editors: I-1's piano roll, I-2, I-3).** Settled here:
- **The Editor** is a panel of the lower zone (`⌘2`, `view.toggle_editor`, the View menu;
  a double click on a MIDI item opens it on that item, fitted to its notes). It edits one
  item: the one it was opened on or that was clicked, while it (or one of its notes)
  stays selected; else the earliest selected MIDI item, then the earliest selected audio
  item (below, *Audio in the Editor*). Several items at once are not edited together.
  With nothing suitable selected it says so in words ("Select an item to edit it, or
  double-click one"). On a MIDI item its head
  names the track and the view, and holds *Piano roll* / *Drum grid*, the drum maps (while
  the grid is shown), *Quantize* and its strength (100, 75, 50 %; any other from the
  palette); a button that does not fit the width is left out, not cut.
- **Audio in the Editor (16a, steps 1 to 6).** An audio item has a *gain line*: points
  of level in the item's source time (so they stay with the words when the item is slipped
  or stretched), applied before the item's gain and fades, flat at 0 dB until it has a
  point; the waveform is drawn through it, and in the timeline an item with one shows it,
  thin, on the fader's law. A double click on an audio item or take (or on a fade corner)
  opens the Editor on it in the view last used on its track, Waveform the first time; the
  view per track is kept in `view.json` (`pitch_view`). The *Waveform* view: a level scale
  at the left, a band a channel, the source outside the item faint, transients and warp
  markers; past 4 points a sample the samples joined by a line, past 8 a dot each (zoom
  goes to 16 points a sample; `⌥⌘` wheel zooms the waveform's height, 1–64×, never the
  gain; the wheel alone scrolls time). The gain line is drawn large, 10 points a dB with 0
  dB a little above the middle and the foot as silence, so a point follows the pointer.
  Select drags a point or a segment, 0.1 dB a point (`⇧` held: 0.01, read while dragging), a label by
  the pointer; on the waveform a click places the playhead and a drag selects a stretch,
  which `⌥↑`/`⌥↓` raise or lower by 1 dB (`⇧`: 0.1) and `⌫` puts back to 0 dB, with 10 ms
  ramps (the keys of the velocity and of deleting a note, after a press in the Editor).
  The stretch selects the gain points inside it too (`⇧` or `⌘` at the press adds them to
  those selected), and a click selects a point (`⌘` toggles it, `⇧` toggles it at the press
  with no drag after): a drag on a selected point, or on the line between two, moves every
  selected point by as much, and with points selected and no stretch `⌥↑`/`⌥↓` move them and
  `⌫` removes them. A selected point is drawn larger, in the accent; the selection is
  the view's, not saved nor undone.
  Draw adds a point or draws the line, Erase removes points pressed or passed over, Mute
  mutes the stretch dragged over (5 ms ramps), Split cuts the item and the Editor follows
  the part pressed in; the others work as Select. Each is one undo step, on the item
  (`item.set_gain_line`, `item.raise_gain_over`, `item.reset_gain_over`,
  `item.mute_gain_over`). The item's own handles are on the waveform, larger than the
  timeline's: a fade's corner (18 × 16 at the top of an end) or the dot where it ends sets
  its length, not snapped, and bends it past 6 points up or down, a double click its next
  shape, its curve drawn across the height; the item's gain is a tab at the top in the
  middle with its level in it, 0.1 dB a point, a double click 0 dB. These answer Select,
  Range, Glue and Listen and win over the gain line and the ends. With Stretch a click adds
  a warp marker (on a transient within reach), a drag moves one with its sound or adds one
  and drags it, on the Editor's grid (`⌘` not), and `⌥`-click removes one; each the
  timeline's action, one undo step. The head has *Waveform* | *Pitch* and *Clear gain line*. The
  *Pitch* view finds the pitch of the item's file the first time it is shown on it, on a
  thread of its own (Moody's detector, D-15), saying *Finding the pitch… 40%* meanwhile, and
  keeps it in the cache beside the file's other analysis (`analysis/<hash>.pitch`), so it
  is found once per file. The notes are cut from it (`moody_analysis::notes`) at every gap,
  at a transient inside a sung stretch and where the pitch steps and stays; each is a bar
  on the piano roll's row of its centre (the median of what was sung), 0.3 to 0.8 of
  the row thick by its level (following the rows' zoom, 2 points at least), placed through the item's warp, the pitch as sung drawn through it,
  what has sound and no pitch a faint stroke between. A click on a note selects it (`⇧`,
  `⌘` add or take out) and its name, how far its centre is from it and its vibrato are
  written beside it and beside the note under the pointer (*C4 −45 ct · between B3 and C4 ·
  ±35 ct · 5.5 Hz*); a click elsewhere places the playhead. Under a third of the item sung,
  it says *No single pitch here*. The rows scroll and zoom as the piano roll's. A sung note
  carries seven values, kept on the item by the source second in its middle (`PitchEdits`,
  so they stay on the note when the item moves, and only edited notes are written): Shift
  (±24 semitones), Centre (0–100%, pulls the shifted centre onto its semitone), Vibrato
  (0–200%), Drift (0–100%), In and Out, each an amount (0–200%) and a length (0–300 ms,
  or as sung), and Formant (±12 semitones, the formants moved and not the pitch: up a
  smaller voice). From them a curve of semitones per pitch frame is made
  (`moody_analysis::tune::curve`): each edited note moved from its sung pitch to the pitch
  heard, eased over 20 ms at least between two notes sung legato, so it never steps;
  inside a note, where an end meets the body at other values (In 0% beside a vibrato
  kept), the step is glided away into the body over 30 ms, and an end spread longer than
  it was sung holds the body's vibrato off until it is done. The
  engine plays a tuned item's source through a TD-PSOLA shifter over that curve, then
  through the stretcher when the item is warped; where the curve is 0 the sound is the
  source to the bit. A second curve, of each note's formant (`formant_curve`, eased between
  legato notes as the first), makes the shifter read each grain faster or slower than it
  is laid (`Grain::speed`): its ringing comes out higher or lower while the pitch and the
  length stay, and what is not voiced is played as it is. The actions are
  `pitch.set_notes` (`formant` among its values), `pitch.shift_formants` (in the Pitch view
  a diamond under a selected note's bar: a drag up or down moves the selected notes'
  formants 0.05 semitones a point, 0.01 while `⇧` is held, a double click puts them back; a
  moved note's diamond stays, faint, when it is not selected), `pitch.shift_notes`,
  `pitch.as_sung` and `pitch.correct` (a note within 30 cents of a semitone goes to it,
  in the key or not; one between two goes to the one in the key in force there), each one
  undo step, naming notes by a time inside them; they wait for the notes to be found. In
  the Pitch view a note is drawn on the row it is heard on, with the pitch as heard through
  it and, where it was changed, what was sung faint behind; its label is of what is heard.
  A drag on a note moves the selected notes in pitch, a semitone a row, and in time,
  once dragged more than 3 points sideways, the note pressed starting on the Editor's grid
  (`⌘`, read every frame: to the cent and not snapped; `⇧` held: the direction the pointer
  has gone further), a label saying *B3 · +2 · +0.25 s* (`pitch.move_notes`, one undo
  step). In time the sound is stretched: the notes are taken in runs of neighbours, the
  warp markers at each run's edges and inside it move, and markers at the neighbours' near
  ends (far ends where they touch) stay, so the breaths or notes beside give way and nothing
  else moves; `↑`/`↓` shift them a semitone, `⇧` an octave, `⌥`
  5 cents, `⌥⇧` a cent; `⌫` puts them back as sung; `⌘A` selects every note. An item
  with edits says *tuned* after its name in the timeline, and its file's pitch is found
  as the project opens, so that it is heard tuned without the Pitch view shown (until
  then, as sung). The Pitch view's head has *Wave* (the item's sound drawn faint behind the
  notes, kept in `view.json`), *Correct* with 100/75/50%, *Vibrato* with 100/50/0%, *Ends*
  with 0/50/100/150% and *As sung*, each on the notes selected or, with none, every note
  (`Q`, `V`, `E` and `⌫` the same); Correct's report (*Corrected 2 notes at 100%: G3 A3*,
  or why a note stayed) is the status line. A drag on empty ground selects the notes a
  band touches. The notes are the item's: those found, cut and joined by its edits
  (`PitchEdits.cuts`, `.joins`; `moody_analysis::item_notes`), so an index into them
  shifts after a cut or a join and the selection is kept by the notes' middles. Split
  cuts a note at the click, on the quietest pitch frame within 20 ms, not snapped, each
  piece keeping the note's values and finding its own centre (no piece under 40 ms); a
  cut between notes that touch is a thin line seen with every tool, which Split moves by a
  drag and removes by a double click (the two become one with the first's values), drawn
  whole under the pointer. Glue joins a note with the next, which must touch it. Erase puts
  a note back as sung, Mute mutes it with the gain line. Stretch drags an end of a note
  (inside its last 4 points, on a bar 12 points long or more) in time, snapped (`⌘`: not),
  and stretches the sound to it with warp markers at the note's ends and at the
  neighbour's near end (its far end when they touch). The notes selected have a round
  handle at each end on the line: a drag sets that end of each, up the amount (1% a
  point), away from the note the length (2 ms a point), `⇧` keeping one direction; a
  double click puts that end back as sung. The actions are `pitch.split_note`,
  `pitch.join_notes`, `pitch.move_cut`, `pitch.adjust_ends` and `pitch.stretch_note`.
  Not yet: fades and the gain handle drawn and dragged in the Editor, warp markers moved
  there, *Even out words*, the stretch snapped; a stretch or a move of notes in time in an
  edit group is not shared with the group's other items.
- **The view.** Time is the timeline's (seconds on screen, the project's bars and beats,
  its snap grid following the editor's own zoom, `⌘` suspending snap) with a zoom and
  scroll of its own, not linked to the timeline's; the wheel and pinch work as there
  (`⇧` wheel sideways, `⌘` wheel or pinch zooms time at the pointer, `⌥⌘` wheel or `⌥`
  pinch the rows' height). Rows scroll by points as the lists of §3 do, with a thin bar on
  the right.
  The ruler places the playhead; the playhead is drawn through the notes and velocities
  and pages the view as the timeline does: while playing, and stopped when the playhead
  is moved out of sight. Scrolling the playhead out of sight leaves the view where it was
  put, until the playhead is moved, play starts or it is scrolled back in. Outside the item's window the
  ground is shaded and its edges are lines; notes there (hidden by a trim) are drawn faint
  and cannot be picked.
- **The piano roll**: a keyboard down the left, each C named (middle C, 60, is C4); black
  keys' rows darker, an octave line at each C; notes as bars, the accent stronger the
  harder they are played, the selected ones outlined. A click on a key selects the notes
  of its pitch (`⇧` adds) and sounds it.
- **Notes are heard as they are edited** (setting `hear_edits`, on): a note sounds through
  its track's instrument, armed or not, when it is clicked, when it is drawn, and at each
  pitch a drag or the arrows take it to (the note taken hold of, or the first of those
  selected); a move along the time is silent. It lasts as long as the note, a little
  under a second at most, the one before it ends as it begins, and none of it is recorded
  or captured.
- **Tools** apply as in the timeline. Select: a click selects (`⇧`/`⌘` adds or takes
  out), a drag from empty space is a rubber band, a click there lets go of the notes and
  places the playhead; a drag on a note moves the selected notes in time (snapped) and
  pitch (`⌥` copies), on a note's start or end resizes them; while dragging, a label by
  the pointer says the pitch (or drum) and where (bar.beat.sixteenth). `⇧` double-click
  selects every note of that pitch from the clicked one to the item's end (I-3). Draw: a
  press adds a note a grid step long in the step under the pointer, a drag sets its
  length; inside the item only. `⌥` on empty space draws with any tool that would only
  select there (in the drum grid it paints hits), for a quick note without changing
  tools; on a note `⌥` copies and stretches as before. Erase deletes what it touches; Split cuts a note at the
  snapped pointer; Mute mutes the note it is pressed on, or unmutes it. Stretch stretches
  several selected notes by an end (below) and is Select otherwise. Range, Glue and Listen
  work as Select. Each gesture is one undo step of a note action,
  previewed while dragged so that it is heard while playing.
- **The velocity lane** under the notes: a bar a note at its start. A drag on a bar sets
  that note's velocity to the height; with several selected notes and a selected bar
  dragged, they all change by as much; a label says the value. Where notes start
  together (a chord, several hits on a beat) their bars stand on one another. While any
  note is selected, the bars of the selected notes are drawn last, over the others, in
  full colour with a white cap at the top (the ink of a selected note's outline), and
  the others are dimmed; a muted note's bar is dimmer still. A press takes a selected
  bar first where bars stand together. With nothing selected the lane is as it was.
- **The item's ends** are lines through the ruler and the notes, with a tab in the ruler
  that points into the item. Dragging one trims or lengthens the item as dragging its
  edge in the timeline does (*Trim items*, `item.trim_by`, one undo step; the notes keep
  their place in time, those outside are hidden, not gone; the item becomes the one
  selected): the end is drawn to the edges of other items and the standing playhead
  when one is near, else to the Editor's grid, and `⌘` suspends snap; a label says
  "Start" or "End" and where. An end is taken in the ruler within a few points of its
  line (a click there that does not move still places the playhead), and on the line in
  the notes only where no note is under the pointer and the tool would draw a rubber
  band: a note that starts on the item's start keeps its own handles, and Draw, Erase,
  Split and Mute never take an end there. The pointer shows a resize cursor over an end.
- **Ghosts.** The notes the other MIDI items on the same row play (the item's lane: a
  take's neighbours are the items of that take, never another take's) are shown beside
  the item, in the piano roll and the drum grid: dimmer than a muted note, without an
  outline, over the shade of what is outside the item. They are only shown: no tool,
  rubber band, key or *select all* touches them, a press on one is a press on empty
  space, and the velocity lane has none. A double click on a ghost edits its item (it
  becomes the selected item, as a click on it in the timeline) with the view left where
  it is. In the drum grid a ghost on a pitch that has no row is not shown.
- **Keys**, while the last press was in the editor (the keymap's `when = "editor"`): Delete
  and Backspace delete the selected notes, ↑/↓ a semitone (`⇧` an octave; in the drum grid a row of the map, and twelve, since its rows are not in order of pitch: `note.move` with `rows`), ←/→ a grid step
  (`⇧` a bar; `⌘` a 128th note, off the grid), `⌥←`/`⌥→` select the previous and the next note by time (the lower of a
  chord first; it is heard, and stays at either end), `⌥↑`/`⌥↓` raise and lower velocities, `⌘A` selects every note, `Q` quantizes the selected notes (or all) to the
  editor's grid at the head's strength. A press elsewhere gives the keys back.
- **Stretching several notes (I-8).** With several notes selected, a drag on a selected
  note's end with the Stretch tool (`8`, as an item's edge is stretched in the timeline;
  held, the key borrows the tool) or with `⌥` scales their starts and lengths together:
  the end taken follows the pointer on the grid (`⌘` suspends snap), the other end of the
  selection stays (the first note's start for a right end, the last note's end for a left
  one) and is marked by a line while dragging; the label says the factor and where the
  end is ("×1.50 · 4.1.1"). A plain drag on an end resizes each selected note by as much,
  as before. In the drum grid, where hits have no ends, the Stretch tool on a selected hit
  spreads the hits: the first hit taken, the last one's start stays; any other taken, the
  first one's. *Stretch notes* (`note.stretch`, a factor, and the beat that stays) does it
  from the palette.
- **Velocity tools (I-9)**, on the selected notes in both views: *Raise or lower note
  velocities* (`note.adjust_velocity`; `⌥↑`/`⌥↓` by 1, with `⇧` by 10), *Level note
  velocities* (`note.level_velocity`: to their mean, or part of the way by a percentage)
  and *Tilt note velocities* (`note.tilt_velocity`: the last note up by an amount and the
  first down by as much, or the reverse, evenly between by when the notes start, so the
  middle of their time stays). All are held at 1 to 127. In the velocity lane a drag on a
  selected bar moves all selected by as much, and with `⌥` tilts them: the bar taken
  follows the pointer, the label says the tilt ("Tilt +20"); a bar near the middle, which
  a tilt hardly moves, tilts as one a quarter of the way out would. Notes that start
  together have nothing to tilt between: `⌥` then moves them as without it.
- **Keys the Editor shares with the timeline.** While notes of its item are selected,
  `⌘X` and `⌘C` cut and copy them (*Cut notes*, *Copy notes*), `⌘D` duplicates them right
  after themselves (by the selection's length, as `⌘D` does items; the copies are
  selected), `S` splits them at the cursor, `G` glues those of one pitch and channel into
  one note from the first's start to the last's end, over any gap, with the first's
  velocity, and `M` mutes or unmutes them. With no note selected each keeps its timeline
  meaning. `⌘V` pastes notes when notes were what was copied last, also with none
  selected, else time: there is one clipboard, and a copy of notes empties it of time and
  the reverse. Notes are pasted into the Editor's item with the first at the cursor (where
  the timeline pastes), pitches and distances kept, and become the selection; they are
  kept apart from any item, so they paste into another item's Editor; with the cursor
  before the item it is refused, since they would be hidden. Copies or pasted notes that
  reach past the item's end lengthen the item to hold them, in the same undo step: to
  the bar line at or after the last one's end (as a new item is a bar long), or as far as
  the next item on the track leaves room; only when one would start past that is it
  refused, in words. (Before, the copies past the end were made and hidden, so `⌘D` on
  hits that filled a bar seemed to do nothing.) After the key the Editor scrolls to the
  copies when they are out of sight. In the drum grid `S` says that hits have no length
  to split. Each is one undo step, and refused on a frozen track.
- **Muted notes** (`mute` on a note, saved as the word `muted` on its line): not played,
  live, to a port, in a freeze or a render, nor written to a `.mid`; a comp does not pick
  them up, and the timeline's item does not draw them. In the Editor they are drawn
  dimmed, in the velocity lane too, and are edited as any note. Muting one changes a
  frozen track's key, as any note edit would. Flattening a comp writes what it plays, so
  muted notes of its takes are not in the flattened item.
- **New note actions**: *Duplicate notes* (`note.duplicate_to`, beats and semitones away:
  the `⌥`-drag; `note.duplicate`, right after themselves), *Split notes* (`note.split`, at
  a beat, or at the cursor), *Cut*, *Copy* and *Paste notes* (`note.cut`, `note.copy`,
  `note.paste`), *Glue notes* (`note.glue`), *Mute or unmute notes* (`note.toggle_mute`),
  *Stretch notes* (`note.stretch`), the velocity tools above, *Add notes* (`note.add_many`,
  one pitch at several beats: a painted drum row), and *Set the drum map*
  (`track.set_drum_map`).
- **The drum grid** (I-2): a track that names a drum map (`drum_map` in its properties,
  saved, set with *Set the drum map* or the editor's head, undoable) shows a grid rather
  than a piano roll: rows named by the map in its order, then a row for each other pitch
  that has notes ("D#6 · 87"); hits as diamonds of a fixed width at their start, larger
  and stronger the harder they are played (their length is not shown). Draw on a step
  with no hit adds one (a grid step long, velocity 100), on a hit takes it away; a drag
  paints the row (or clears it, when it began on a hit), one step. Select moves hits along
  and between rows.
- **Drum maps** are their own files, `drum-maps/*.toml` in the config folder (not part
  of the device maps of I-4): a map's rows top to bottom. General MIDI's is built in
  (Kick, Snare, Closed HH…); a file of that name takes its place. *Edit drum maps* opens
  the track's map file, or a new one with this example. A file with mistakes is used as
  far as it goes, and every problem is reported with its line where the keymap's and the
  macros' are; a map that names no notes is left out; a track whose map is gone shows
  General MIDI's rows and says so.

  ```toml
  name = "Studio kit"   # optional: else the file's name

  [[note]]
  pitch = 36            # 0 to 127; 60 is middle C (C4)
  name = "Kick"

  [[note]]
  pitch = 38
  name = "Snare"
  ```
- **Comping MIDI (C-7).** MIDI is comped as audio is (§7): lanes, recordings that land,
  the swipe and the click, cuts moved, a lane heard alone, flatten and clean up, also
  across an edit group of MIDI and audio tracks (a trigger beside its mics). What a
  track plays of its MIDI is defined once, in the model (`Track::played_midi`), and read
  by the engine, by flatten, by the window's rows, by the Editor (for where a note ends)
  and by the `.mid` export. Settled where notes are not sound:
  - **Pieces that carry on are one.** Two playing pieces that touch, hold the same notes
    counted from the same place and have one level (the halves of a split, or what a
    choice or a recording on another lane left on either side) are one for what is
    heard, on whatever lanes they lie: a note held from one into the other sounds on, to
    its own end or the end of the last such piece, and nothing is ended, picked up or
    chased between them. Audio there is bit-exact, and so is this. The cut is heard once
    it says something: one piece is moved, slipped, muted or given another level.
  - **A cut** is where a playing piece ends and one that does not carry on begins. A
    note of the outgoing piece that still sounds ends on it (note-off first, then the
    incoming piece's controllers, then its notes), so nothing hangs and nothing overlaps
    into the incoming piece. A note of the incoming piece that began before the cut is
    not sounded: notes are not chased, as on a seek. Where the two pieces overlap (for
    audio a crossfade) the cut is in the middle of the overlap.
  - **The pickup window.** Before a cut lies a window: from where the incoming item
    starts, where the two overlap, and 20 ms at least between lanes. A note of the
    incoming piece that starts in it is played, from the cut to where it was let go (one
    that had already ended keeps its length, the window's at most): a downbeat played a
    few milliseconds early is not lost to a cut on the grid, which is the job a
    crossfade does for audio. A note of the outgoing piece that starts in the window is
    not started: it would be a blip before the same downbeat. For those 20 ms the
    incoming take is read behind its item's edge: a choice or a recording made that
    edge, on the grid, and what was played is still in the item. Further back, and
    between two items of one lane, what an item hides stays hidden. So with a crossfade
    dragged out at a cut (`lanes.set_cut_fade`) the window is half the crossfade, and
    20 ms at least. The shape means nothing for notes.
  - **Controllers are chased at a cut** between lanes as at a seek, into the incoming
    take's own state: what it last set before the cut (behind its edge too) is sent
    there. What it never set goes back to rest when it is one of those MIDI's "reset all
    controllers" resets (pitch bend to the centre, pressure and modulation to 0,
    expression to 127, the pedals CC 64–69 up) and is left alone otherwise (volume, pan,
    a filter, the program: nothing says what they should be). So a pedal down in take A
    and up, or untouched, in take B is released at the cut, and a bend left bent goes to
    B's value.
  - **A pedal down on both sides** (sustain, sostenuto) is lifted and pressed again at
    the cut: the outgoing take's notes end there rather than ring on under the incoming
    take's pedal, and the incoming take's next notes are still held.
  - **Level is velocity, and there are no fades.** A piece's gain is heard as velocity
    (scaled once, 1 to 127), so two pieces of one take at different levels do not carry
    on. A MIDI item has no fades; an overlap at a cut is only the pickup window.
  - **A track with cuts plays on the project's ticks.** Each event is played on the
    nearest tick counted from beat 0 (at most half a tick, 0.26 ms at 120 bpm, from where
    its own item has it; a track whose items each play whole plays their own ticks).
    That is what lets pieces of takes that started in different places be written into
    one item with nothing heard differently.
  - **Flatten writes what was heard** (§7): one item of the notes, cut and picked up as
    the cuts had them, with the controller events the chase sent written at the cuts, at
    the velocities they were played with, so that the item alone sounds as the pieces
    did. A selection that ends at a cut between pieces that carry on ends a held note
    there: the new item does not carry on into what was left out.
  - **A track being recorded over** is silent there as audio is: a note sounding at the
    punch-in ends on it, and what the controllers were set to meanwhile is sent at the
    punch-out.
  - **A loop's passes.** Recording round a loop (R-6, §7) and capture make a take of each
    pass in which something was played; a pass with no notes and no controller events
    leaves none, so listening to a pass does not silence the one before. A note held
    across the loop point ends where its pass ended (the audio thread says where) and is
    not played again at the start of the next pass.
  - **In the window** a note is drawn as it is played. On the track's row: cut where a
    cut ended it, from the cut where it was picked up, and whole through the pieces it
    is held across. In its lane: from where its take has it, at full strength, so one
    that was picked up starts left of its piece; a note that is not played stays dim.
    The Editor draws a note to where it ends as played (past the item's end where the
    next piece carries on) and a picked-up note, outside the item, at full strength;
    what an item holds where another piece is heard instead is not marked there.
- **Where the Editor meets the rest (the seams pass).** It follows its item by the
  selection, so an item deleted, cut away with its time or undone out of existence leaves
  it saying what it wants, and its keys then change nothing; a split or a glue leaves it on
  a piece that exists, with no note selected that is not there; a move to another track
  renames its head. Hiding a track takes its items' notes out of the selection with the
  items, so the Editor lets go: nothing out of sight is edited. On a frozen track every
  note edit is refused in the frozen track's words. A take is edited as any item, and the
  comp plays the edit. While the palette or a name is typed in, keys are the field's;
  while another panel has the lower zone, they are the timeline's. `⌘X`, `⌘C`, `⌘V`, `⌘D`,
  `S`, `G` and `M` are the notes' while notes are selected and the timeline's otherwise
  (see the keys above).

**As built (I-4, I-5, I-6: hardware out, device maps, controller lanes).** Settled here:
- **Where controller data lives.** A controller lane is an **automation lane of the track**
  (§8, X-7) whose target is a MIDI message: a CC (`cc:69`), the pitch bend (`bend`), the
  pressure (`pressure`) or the program (`program`, with its bank). I-6 says "program change
  and CC *automation* drawn as lanes", and the live rig is the case it is for: a pedal's
  preset and snapshot per song section, with no notes at all, should not need MIDI items
  made to hold three program changes, and a section moved or cut should carry them, as the
  range operations and section moves already carry automation. So lanes are added with
  *Add automation lane*, edited with the Select, Draw, Erase and Range tools, written in
  one undo step each, follow items, and ripple with the time. A track whose automation is
  **off** sends none of them. The controller events a MIDI item holds (recorded, or from an
  editor) stay the item's (they move, split, copy and comp with it, right for a part) and
  play with its notes; they are not drawn in the lanes, which show the track's. A lane and
  an item's events on the same controller both play; the later message wins, and at the
  same time the item's is sent first and the lane's after it, so the lane wins (a `.mid`
  has the lane's alone there). Lanes of what is heard before the fader, an fx parameter
  or a message to the instrument, belong to a frozen or rendered-in-place file: they are
  played into it, a change of them makes it stale, and on a frozen track they cannot be
  changed (the fader's, pan's, mute's and sends' lanes play after the file and stay
  free). Touch and latch are the track's modes and write nothing to a controller lane: no
  control of the window sends a controller.
- **Hardware out.** A track's MIDI goes to its instrument or, once it is given one, to a
  hardware port and channel (`midi_out`, *Set where the tracks' MIDI goes*,
  `track.set_midi_output`): then every message (notes, the items' controller events, its
  controller lanes) goes there **on that channel**, its instrument gets none, and it needs
  no instrument. Live thru follows the instrument's rule: an armed track plays what it
  hears to its port, on its channel, at once (not delayed with the mix: the player hears
  the device itself). The engine stamps each message with the time the listener hears its
  place in the song (the buffer's host time, the output's latency, the mix's latency and
  its frame) and a thread of its own sends it then: `midir` sends at once and takes no
  time ahead. So a pedal switches on the bar line as it is heard, not a buffer early.
  Expected jitter: the thread's wake-up (well under a millisecond on an idle Mac) plus
  CoreMIDI and the cable (a USB MIDI frame is 1 ms); only macOS shares the clock, elsewhere
  a message leaves when it reaches the thread. Nothing hangs: the notes a track started on
  its port are ended (note-offs) on a stop, a seek, a loop going round, a mute, a change of
  what it plays, and when the track leaves the port or the plan; on a stop nothing else is
  sent (no "all notes off": the design asks for none). On every start, seek and loop the
  controllers, the bend, the pressure and the program are **chased**: their last values
  before that place are sent first, the bank and program before the other controllers, so
  that starting at the chorus puts the pedal on the chorus preset and then its snapshot. At
  one time a bank and program also go before other controllers. Freezing or rendering in
  place a track that plays to a port is refused in words ("“Pedal” plays to Helix ch 1: its
  MIDI leaves Moody, so there is no audio to render…"); a mix or stem render hears nothing
  of it. A port that is not there sends nothing, and the status line says so ("“Pedal”
  plays to Helix, which is not there"); outputs are listed again once a second and opened
  again when they change (several tracks on missing ports are one notice: "2 tracks play
  to MIDI ports that are not there"). A frozen track cannot be given a port. In a `.mid`
  a track that plays to a port has every event on the port's channel, with what its
  controller lanes send, and writes no audio whatever is in its chain (§13). MIDI clock,
  MMC and MTC are not in M5.
- **Choosing.** The header's MIDI input menu lists, after the inputs, "→ Instrument" and
  each output port ("→ Helix …"), which then offers its 16 channels in the same place, and
  the device maps ("No device map", "Map: Example pedal"); what the track has is in the
  accent colour. The mixer strip's output row says "→ ch 1 · Helix" for such a track, and
  a click there offers the ports in the palette. *Set the tracks' device map*
  (`track.set_device_map`) is also in the palette. A port chosen with no channel keeps the
  track's, or starts on its map's.
- **Device maps** are TOML files in `device-maps/` in the config folder, one per instrument
  or pedal, the file's name (without `.toml`) its id, which a track keeps
  (`device_map`). They are read again whenever one is saved, added or removed. A file with
  mistakes is used as far as it goes: a controller or program that cannot be used is left
  out and reported with its file and line where the keymap's and macros' problems are (the
  status line); a file that is not TOML reports its line and gives no map. Tables the
  reader does not know (a drum map's) are passed over. Maps are the user's, not the
  project's; a project names its tracks' maps by id and shows numbers where a map is
  missing. Moody has two of its own, which a file of the same id replaces: **General MIDI
  controllers** (`general-midi`: CC 1 Modulation, 2 Breath, 4 Foot controller, 5
  Portamento time, 7 Volume, 8 Balance, 10 Pan, 11 Expression, 64 Sustain, 65 Portamento,
  66 Sostenuto, 67 Soft pedal as switches, 91 Reverb send, 93 Chorus send, the bend and the
  pressure; no programs) and **Example pedal** (`example-pedal`), an example of how a map
  is written with numbers of no real device. No Helix map is shipped: its numbers could not
  be checked against Line 6's documentation here, and a wrong one would be worse than none.

  ```toml
  name = "Example pedal"     # as menus say it; the file's name when left out
  channel = 1                # where the device listens, 1–16: a port chosen starts there

  [[controller]]
  cc = 69                    # or message = "bend" / "pressure"
  name = "Snapshot"
  kind = "stepped"           # "continuous" (the default), "stepped" or "toggle"
  values = { 0 = "Clean", 1 = "Crunch", 2 = "Lead" }   # or ["Clean", "Crunch", "Lead"] from min
  # min = 0                  # the range, when it is not the message's whole one
  # max = 127

  [[controller]]
  cc = 11
  name = "Expression"

  [[program]]
  number = 12                # 0–127, as sent
  bank = 0                   # optional: bank select MSB × 128 + LSB, sent before it
  name = "Big Lead"
  ```
- **Controller lanes.** *Add automation lane* on a track that takes or sends MIDI offers
  first the controllers its map names, by name ("Snapshot", noted "CC 69 · Example
  pedal"), then the program, the bend and the pressure, then the mix's lanes, then every CC
  by number. A lane is named after the map ("CC 69 · Snapshot") or the message ("CC 69",
  "Program", "Pitch bend") and scaled from it: a stepped controller holds whole values over
  its labelled ones, a toggle its least and most ("Off", "On"), a continuous one moves
  evenly over its range, a program lane steps through programs (a value holds the bank
  too: the program alone below 128, else (bank + 1) × 128 + program). *Rename automation
  lane* (`automation.rename`) overrides its name; an empty name names it after its map
  again, and choosing another map renames the lanes still named after the old one. Stepped
  lanes and the program are drawn as **blocks**, one from each change to the next, named
  as the map names the value ("Clean", "Crunch", "Lead"; "12 · Big Lead", a program the
  map does not name by its number), the name kept in sight at the left edge; continuous
  lanes are curves. The header says the value at the playhead the same way. A lane is
  sent on the first channel to an instrument, on the output's channel to a port. A
  continuous lane is read every 5 ms between its points and at each point and sends only a
  changed value: at most one message per controller every 5 ms between points, never the
  same value twice; a stepped one sends its changes. Before its first point a lane holds
  that point's value, sent from the start.

## 11. Mixer and built-in processing

The mixer mirrors the track tree: children sit beside their folder strip inside a tinted
group. Each strip shows an EQ thumbnail, the FX list, sends, pan, phase invert, fader and
meters.

**As built (X-1).** Strips go left to right in track order; a folder's strip comes first in
its group, which is tinted in the folder's colour and reaches out further around the
groups it holds. A folded folder still shows its tracks in the mixer: folding saves room in
the timeline, and the mix still needs those faders. A hidden track has no strip, and a hidden folder takes its
tracks with it (T-10): the mixer follows what is shown (§3, *Visibility sets*). The master is pinned at the right edge,
past a line, and does not scroll; the tracks' strips scroll sideways (trackpad, wheel) when
they do not fit, with a thin bar at the foot saying how far. Every control runs an action,
so undo, the palette and the context menus see what it does; a drag is one undo step.

A strip, top to bottom:

- **Fx list**, a row per slot. The dot at its left bypasses it (green when on, hollow when
  bypassed, and the name is dimmed). A click on the name opens its parameters; a drag moves
  it in the chain, or into another strip's (a track's, a folder's, the master's): a line in
  the accent colour marks the place between the rows, and let go elsewhere on a strip it
  goes last. `⌥` held as it is let go leaves it where it was and puts a copy there
  (`fx.copy`, *Copy fx*, one undo step), beside itself too: the same parameters, bypass
  and, for a plug-in, the state it holds at that moment, in an instance of its own (one
  still loading is copied with the state it loads with). The copy is not automated: the
  source's lanes stay the source's. While `⌥` is held a tag by the pointer says "+" and
  the fx's name; Escape cancels either drag. The monitor's fx are this machine's, not the
  project's: an fx let go there stays, and the status line says why. A right click offers
  bypass and remove. The `+` row after the slots chooses a kind in the palette and adds it
  there (`fx.add`): Moody's
  own first, then every scanned plug-in effect by name with its vendor dimmed beside it,
  found by either as letters are typed; the wheel scrolls the list, and while a scan still
  runs its foot says so (what it finds joins the open list). When a chain has more slots
  than the strip has rows, the wheel over the list scrolls it, and the `+` row says how
  many are out of sight ("3 more") beside a thin bar: scrolling keeps every slot one
  gesture away and the strips the same height, where a row that unfolds them would not.
- **Sends**, a row per send: where it goes and its level, with a thin line for the level.
  A drag sideways sets the level (on the fader's law), a double click puts it at 0 dB; a
  right click offers pre/post fader, mute and remove. A send taken before the fader shows
  its level in the accent. `+` chooses in the palette among the tracks it can send to: not
  itself, nor one whose signal already comes back to it.
- **Pan**: a groove lit from the middle, and the position as text beside it (`C`, `L30`,
  `R100`). Dragged sideways; a double click centres it.
- **ø M S R**: polarity, mute, solo and arm. As on a header, a button of a selected track
  works on all the selected tracks, but `R`, which is its own track's alone and selects
  nothing (§3).
- **Fader** with its dB scale and the meter beside it, drawn on the fader's scale so a level
  is read off the same numbers. The law gives most of its travel to −24…+6 dB, runs to +12
  at the top and to silence (−∞) at the foot. Dragged up and down (finer with `⇧`), a double
  click puts it at 0 dB. `⇧` on any value dragged is read while dragging: what was dragged
  before it went down or up stays, so the value never jumps (`moody-ui/src/finer.rs`). An action takes only finite numbers, so −∞ is stored as −150 dB.
- **Level** as text; a click edits it in place (all of it selected, so typing replaces it):
  a number of dB or `-inf`, set with Enter or a click elsewhere, Escape leaves it.
- **Name** at the foot, in the track's colour over a band of it. A click on it, or anywhere
  on the strip that is not a control, selects the track as its header does (`⌘` adds); a
  selected track's strip has an outline in the accent. A right click is the track's menu.

The fader, pan and level select their track and work on it alone. A track's header has the
pan too, in small (§3): the same value, the same gestures. The headers have no fader of
their own yet; when they get one it is the same value.

**A short zone.** Every strip has the same sections at the same heights, so they line up;
when the zone is too short for all of them, room is given up in a fixed order, the same in
every strip: first the sends fold to one line that counts them ("3 sends") with the `+` at
its end, which still adds one (a right click on the line is the track's menu, which has
*Add send* too; the sends' levels are back when the zone is taller); then the EQ thumbnail
goes; then the fx list shrinks, down to two rows (it scrolls, and says "N more"). Output,
pan, buttons, level and name always stay, and the fader is never shorter than its least
(70 points): the zone's least height is what the shortest strip needs, 273 points. The
monitor strip keeps its fader level with the master's: its fx list scrolls a row at a time
when it does not fit, and in the shortest zone its four buttons stand two by two.

**The detail column.** Whatever is opened from a strip — an fx's parameters, a built-in's
picture and rows, a plug-in's parameters, a monitor fx — opens in one column between the
tracks' strips and the master. One thing is open in it at a time; opening another
replaces it, and a second click on its name or Escape closes it. The master and the
monitor stay where they are beside it, and the tracks' strips give up the width it takes
and scroll: no panel is ever drawn over a strip. The strip whose fx was opened is
scrolled into sight beside it, and the column's head names the fx and whose it is (the
track, the master or the monitor), as it no longer stands beside its strip. It is as wide
as a parameter list (196 points), wider for a built-in whose picture wants the room (an
EQ or analyser 360). Its rows scroll by points; in a short zone a built-in's
picture gets shorter before its rows go out of sight.

**Inline parameters.** A click on an fx's name opens its panel in the detail column: a row
per parameter with its title and value. A number is a groove dragged sideways (`⇧` finer) with a mark at
its default, and a double click goes back to the default; a switch is a button. One undo
step per drag. A second click on the name, or Escape, closes it. This is how `utility` is
used; a built-in's panel is drawn from its parameter descriptions, so a new built-in needs
no drawing of its own.

**A plug-in's panel** is drawn from what the running plug-in says of its parameters: a row
per parameter it does not hide, in its own order, with a heading where its module path
changes (`EQ / Band 1`), its value in the plug-in's own text, and a groove dragged sideways
(`⇧` finer) with a mark at its default; a double click goes back to the default. A stepped
or enum parameter moves by whole values and shows its steps when they are few; one the
plug-in only reports (a meter, a gain reduction) is dimmed and does not react. Setting a
plug-in's parameter is not an undo step (see the host, `moody-plugins`): the project
changes, as with the plug-in's own editor. Values the plug-in changes itself show up
without a click, as the panel is redrawn often while it is open. The list scrolls under
the wheel; when it is longer than the panel a filter field stands at its top, and every
word typed there must begin a word of a parameter's module or name ("band 12 q"). Enter or
Escape leaves the field; a second Escape closes the panel. Above it, **Open editor** opens
the plug-in's own window, as a double click on its name on the strip and the line in its
context menu do (`fx.open_editor`). A slot whose plug-in is missing has a calm mark at the
end of its row, in the meters' warning colour, and its panel says why in the plug-in's
name; it still passes the sound, and can still be bypassed, moved and removed. A plug-in
that is not running because no audio device is open says that instead of showing controls
that would do nothing.

**A plug-in loads in the background:** the window keeps drawing and answering while it does.
Until its instance is ready its slot passes the sound through: its name is dimmed with a
small turning mark where the missing mark would be (the same ring, faint), its panel says
"Loading Test Gain…", and the status line says "Loading plug-ins: 2 of 5". Playing or
recording meanwhile is allowed, and the status line says so first, in the notices' colour
("2 plug-ins still loading — their slots play dry"), so that nobody mixes against a dry
track unknowingly. Its editor answers that it is still loading. A load that fails ends as a
missing slot, with why. Some plug-ins take seconds over a step that must run on the
window's thread (Helix Native, about 1.8 s to initialise); that one frame still waits.

Built in, drawn in Moody's own UI and usable inline on the strip:
**EQ, compressor, gate, limiter, saturator, reverb, shimmer, plate, spring, gated reverb, reverse reverb, convolution, cloud, delay, utility (gain / phase /
width / mono), tuner, spectrum analyser, loudness meter.** The chooser shows each built-in's sort beside
its name (Reverb, Dynamics, Delay…) and finds it by that too: "reverb" finds all eight.

**As built (X-6).** The chooser offers EQ, Compressor, Limiter, Gate, Saturator, Reverb,
Shimmer, Plate, Spring, Gated reverb, Reverse reverb, Convolution, Cloud, Delay, Utility, Tuner, Analyser and Loudness, in that order, before the plug-ins. A built-in's panel has its own
picture under its title and its rows below it, the rows being the whole truth: every value
is there, grouped under headings where it has groups ("Band 2"), scrolled by the wheel when
they do not all fit. A number is dragged on its unit's law (a frequency by octaves, a time
or a ratio by doublings, so 20 Hz–20 kHz is not all at the end of the groove); a click on
the value lets it be typed in place, all selected ("1.5k", "2 kHz", "1.2 s", "4:1", "−6",
"on", the start of a choice's name), set with Enter or a click elsewhere, left with Escape.
A choice (an EQ band's type, a detection) is a button that steps on to the next with each
click. A panel with a picture of frequencies is wider (360 points).

- **EQ**: six bands, each a low cut (12 or 24 dB/oct), low shelf, bell, high shelf, high
  cut (12 or 24) or notch, with frequency, gain, Q and a switch; by default a low shelf,
  four bells and a high shelf, all flat. The picture is the response on octaves (±24 dB)
  with each band's handle in its colour, numbered, over the spectrum of what comes out of
  the EQ while it plays. A handle is dragged for frequency and gain (sideways only for a
  type with no gain), with `⌥` up and down for its Q; the wheel over it sets the Q; a
  double click puts the band back as it came. A drag, or the wheel until it rests, is one
  undo step (`fx.set_params` sets several parameters at once); taking a handle scrolls
  its band's rows into sight. **Each strip's top** is the thumbnail of its first EQ's
  curve; a click opens that EQ, or adds one at the head of the chain and opens it ("+ EQ").
- **Compressor**: threshold, ratio, attack, release, knee, make-up, auto make-up, mix,
  a high-pass on what it listens to (off at its lowest), peak or RMS. The picture is its
  curve, input against output, with the level it hears as a dot on it, and the gain
  reduction as a bar and a number.
- **Limiter**: input gain, ceiling, release; the gain reduction as a bar and a number. It
  looks ahead 1.5 ms, which the mix compensates.
- **Reverb**: size, decay, pre-delay, damping, modulation, low cut, high cut, width, mix,
  freeze; the picture
  sketches how lows and highs die away after the pre-delay.
  Modulation swings each line's length slowly (up to 1.2 ms, each at its own rate under
  1.1 Hz), so a long tail does not ring on its lines' pitches; at 0, the default, the
  reverb is as it was. Freeze makes the network lossless and shuts its input over 20 ms:
  the tail holds, what is played goes past it dry, and thawed it dies at its decay again.
  Frozen, the picture's lines hold flat and it says *Frozen*.
- **Shimmer**: the reverb's network with its wet sound fed back into it through a pitch
  shifter (two taps sweeping a 60 ms line, after Dattorro), so the tail climbs: size, decay,
  damping, pitch (−12, +5, +7, +12, +19, +24 st), shimmer (how much comes back), modulation,
  low cut, high cut, width, mix, freeze. The feedback is scaled by what the network keeps
  so the loop never gains, high-passed at 60 Hz (a shift leaves DC where it is) and soft
  clipped. The picture is the tail over time and pitch: the sound, then each step up later
  and fainter, *+12 st · 45 %* at the top right.
- **Plate**: Dattorro's figure-of-eight tank (1997): dense from the first moment, bright and
  smooth. Decay, pre-delay, size, damping, bandwidth (a low-pass before the plate),
  modulation (the tank's two allpasses swing), low cut, width, mix, freeze. Driven in mono,
  its taps make it wide. The picture is the Reverb's.
- **Spring**: the amp's tank, after Välimäki, Parker and Abel (2010): each spring a loop of
  stretched allpasses (its highs come back after its lows, so each repeat is a chirp), a
  low-pass at 4.5 kHz and a trip. Decay, springs (1 to 3, each its own length and side),
  tension (a trip from 70 ms to 20 ms), drip (how long each chirp is), low cut, high cut,
  mix. Mono in, stereo out. The picture is the repeats as chirps over the first 0.6 s.
- **Gated reverb**: a big room cut off hard: size, decay, note (Off, or a note value on the
  tempo), length (when the note is off; 250 ms), release, threshold, low cut, high cut,
  width, mix. A hit over the threshold, in what comes in, opens the gate in 1 ms and starts
  the length anew; it opens again only once the sound has fallen 6 dB below. No pre-delay,
  so the cut lands on the beat. The picture is the wet sound's level held for the length
  and cut, the room it cut off dashed, *1/8 · 250 ms* at the top right and *Open* while it is.
- **Reverse reverb**: each hit swells up behind it and stops dead a length later: note (Off,
  or a note value on the tempo), length (500 ms, up to 2 s), size, decay, curve (*Swell*, a
  room's tail backwards; *Even*, a straight rise), low cut, high cut, mix. A tail backwards
  is noise rising to its end, so it is that convolved: 384 taps a side over the length, then
  short allpasses the size sets. A swell leading into a note is Render in place and
  Reverse on a copy (§8). The picture is four hits a length apart, each with its swell.
- **Convolution**: what comes in through an impulse response, one of five Moody makes:
  Room, Hall, Church (noise dying away in three bands, the lows longest, with early
  reflections), Plate (the Plate's own response) and Cabinet (a guitar cabinet). Length (how
  much of it, faded at its end), stretch (50 to 150 %), pre-delay, low cut, high cut, width,
  mix. Without latency: a direct head, then partitions of 128 and 2048 in the frequency
  domain. A new response fades out the old tail and in the new over a few blocks. The
  picture is the response's peaks, its name and how long it plays. A WAV of one's own,
  dropped on the picture, is its response (Response: File, `fx.set_file`, an undo step):
  the slot keeps its path, saved with the project; another rate is resampled, more than 10 s
  cut. The file is not yet copied into the project nor relinked with the Media panel.
- **Cloud**: a granular space: grains taken at random from the last seconds of what comes
  in, each windowed, moved by a random step of the pitch chosen and panned, into a small
  room; some go back into what is kept, so a note turns to a haze of itself. Grain,
  density, spread (how far back), pitch (0, ±5, ±7, ±12, octaves), feedback, decay,
  damping, width, mix, freeze. The picture is the grains that sound now as dots.
- **Analyser**: the spectrum across the panel on octaves, with slope (dB/oct around
  1 kHz), averaging and peak hold; a click on it lets go of the held peaks.
- **Loudness** (EBU R 128): integrated loudness large, momentary and short-term as bars
  with −23 LUFS marked, loudness range and true peak; Reset starts it again, and so does
  every start of the transport and every seek, so it measures what was played since.
- **Gate**: threshold, hysteresis (it closes that far under the threshold), range (how far
  it closes; at its least it is silence), attack, hold, release, and a high-pass and a
  low-pass on its key (what it listens to), off at their ends. The picture is the last 3 s:
  the key's level, the threshold and where it closes, its gain over them, and a green band
  along the foot while it was open; *Open* or *Closed*.
- **Delay**: a note value at the tempo where it plays (1/32 to 1/1, dotted and triplet) or
  *Off* for its time in milliseconds, feedback (to 95 %), mix (the dry whole up to 50 %,
  repeats only at 100 %), stereo, ping-pong or mono, and a low cut and a high cut inside the
  repeats. A change of time glides as tape would, never faster than half again. The picture
  is each repeat where it falls, as loud as it is, ping-pong's up for left and down for right,
  with the time it plays named.
- **Saturator**: drive, shape (Tape: tanh; Tube: tanh leaning to one side, for even
  harmonics; Hard: a clip), tone (a tilt around 1 kHz), auto gain, output, mix. Each curve
  is applied by its antiderivative, which keeps most of what folds back away without
  oversampling or latency. The picture is the curve, the part the sound uses brighter,
  with its peak as a dot.
- **Tuner**: reference (A = 415 to 466 Hz) and mute. YIN on the audio thread every 30 ms at
  about 12 kHz finds 30 Hz to 1.5 kHz; the picture is the note with its octave, a needle on
  ±50 cents (green within ±3), the cents and the frequency, and what the note should be. A
  note is held dimmed for a second after the sound goes.

What a built-in measures moves while the sound runs and stands still when it stops: a gain
reduction goes to 0, a spectrum holds, the loudness keeps its readings.

**Monitor section** on the master: mono, dim, swap, and a monitor-FX chain (headphone
correction, reference A/B). Nothing in the monitor section is ever rendered.

**As built (X-8).** A narrow strip right of the master: Dim (−20 dB),
Mono, Swap and Mute as buttons, and the monitor level on a fader of the faders' law, apart
from the master's fader (a double click puts 0 dB back). It works on the master's outputs
only, after the master: not on a track's outputs of its own (the drummer's click is not
dimmed), not on the master's meter, never in a render. Its name band is lit while it
changes what is heard. Gain changes glide over a block. It is this machine's setting
(`settings.json` in the config folder), not the document's, and not an undo step; also in
the Transport menu and the palette (`monitor.toggle_dim` and the rest, `monitor.set_level`).
**Monitor FX**, a first version with Moody's own only: under the four buttons, a row per
fx (a switch that bypasses, the name) and "+ fx", which asks for one of the built-ins.
A click on a row opens its panel in the detail column, where it works as any chain's;
`monitor.add_fx`, `monitor.remove_fx` and `monitor.toggle_fx_bypass` from the Transport
menu and the palette, and the `fx.*` actions on its ids. They run after the monitor
section, on the master's outputs only, and light the strip's name band while one is on.
This machine's (`settings.json`), never the document's, no undo step, never rendered.
Hosted plug-ins are not offered there (their state would have to be kept per machine).

**Audio devices** (`audio.panel`, *Audio devices…* in the Transport menu) opens the
settings window on *Audio* (§12): the output and the input device, the sample rate and the
buffer size, each a list ("System default" or the device's own first, then each device
with its channel count and "in use"), over lines saying what plays and what records now;
why either is not the one chosen is said under the choice. It was a panel of the lower
zone until the window had the same. Also from the
palette (`audio.choose_output`, `audio.choose_input`, `audio.set_rate`, `audio.set_buffer`).
The choice is this machine's and is remembered, and so are the rate and buffer each output
device was last used at, which come back with it. A real device is opened off the window's
thread: the window says "Opening…" meanwhile. A device chosen that fails to open
gives way to the system's default and is not tried again until it is chosen again or goes
and comes back; one that is not connected does the same, and Moody goes back to it, paused,
when it is plugged in again. Changing the device while playing plays on, on the new device;
while recording it is refused. Input monitoring is each track's switch, off until asked
for; how it hears stays a setting (*Recording*).

## 12. Actions, palette, keys, settings

- Every operation is an action with a stable id (`item.split_at_cursor`), a title, a
  context (`arrange`, `midi_editor`, `mixer`, `global`) and typed arguments.
- **Palette** (`⌘K`) searches actions, your macros and settings together, ranks what
  applies to the current context and selection first, shows the shortcut, and lets you bind
  one on the spot.
- **Macros** are ordered lists of actions with arguments, stored as text: `macros.toml` in
  the config folder, next to `keymap.toml`, read again whenever it is saved. *Edit macros*
  opens it, and a new file starts with how to write one and two that work (short fades on
  the selected items; a muted copy of the selected tracks).

  ```toml
  [macro.short_fades]                       # the id is macro.short_fades
  title = "Short fades on the selected items"  # optional: else the name, with spaces for _
  steps = [
    { action = "item.set_fade_in", args = { seconds = 0.005 } },
    { action = "item.set_fade_out", args = { seconds = 0.005 } },
  ]
  ```

  A step is an action's id with its arguments as the palette asks for them, or another
  macro's id. Running a macro runs its steps in order, each against what the steps before
  it left, as **one undo step** named by its title; if a step cannot run, every step is
  taken back and the status line says which step and why ("Tidy: step 4 (Delete items):
  item.delete has nothing to work on"). Only edits of the project can be steps: the
  window's own commands (play, record, panels, tools, zoom, settings) and undo and redo are
  refused with a line saying so, since a macro is one step to undo and they have nothing to
  undo. Macros that call each other in a circle are refused.
  Each macro is in the palette under its title with its `macro.` id beside it, greyed out
  when its first step has nothing to work on (what later steps need only exists once the
  earlier ones have run); in the menu bar's Macros menu under *Edit macros*; and bound to a
  key in `keymap.toml` like an action (`action = "macro.short_fades"`) or with `⌘B` in the
  palette. A file with mistakes is used as far as it goes: each macro that cannot be used is
  left out whole and reported with its line, beside the keymap's and settings' problems.
  Macros are the user's, not the project's; there is no recorder or editor beyond the file.
  The reversed-reverb swell (§8) waits for *Reverse* and *Render in place*.
- **Keymap** is a text file of `key → action` with an optional `when` context.
- **Settings** are searchable, each has a one-line explanation, and the whole set is one
  text file that can be diffed and shared.
- **The settings window** (`⌘,`, `settings.open`, *Settings…*) is a window onto what is
  kept elsewhere and nothing more: your settings and keys in their two files, this
  machine's audio devices, and the open project's own settings. **As built (A-13):** it
  lies over the main window as the palette does, dimming it; Escape or a click beside it
  closes it. A column at the left lists its **places**: the sections of the settings
  (*Appearance*, *Timeline*, *Playback*, *Recording*, *Plug-ins*, *Files*), then *Audio*,
  *Keys* and *Project*. A
  click shows one, Tab goes to the next and `⇧Tab` to the one before, round and round. The
  list at the right starts with the place's heading, which says whose it is and where it is
  kept. `↑` `↓` move the highlight, and a list longer than the window scrolls by points as
  the lower zone's lists do (§3), the least way that shows the highlight whole. The
  palette's list scrolls the same way.
  - **The search** field has the focus when the window opens and goes across every place:
    with text in it the list shows what was found in each place under that place's
    heading, in the order of the column, and the column says beside each place how many
    of its lines were found (a place with none is greyed). A click on a place, or Tab,
    then moves the highlight to the first line found there; the search stays. A setting
    is found by its name, its key or the words of its explanation, a line of Audio or
    Project also by the other names of its command, and all of a place by its name
    ("audio"). The search is stricter than the palette's: every word typed must stand
    somewhere as typed, letter after letter (the palette takes letters in their order,
    which found "rate" in "Group tracks recorded together"). Best first: a word that
    starts a word of the name, then one elsewhere in the name, then in the id, then one
    that starts a word of another name or of the explanation ("rate" is not found in
    "calibrate").
  - *The sections* list every setting of the registry, each in one: its name, its key as
    written in the file, its explanation in full, and its value in a control that fits it.
    A setting of a few values shows them all side by side, the current one lit, and takes
    a click (Enter takes the next); a number or a text is a field that a click or Enter
    opens with its text selected, Enter keeps and Escape leaves. A value the setting
    cannot have is refused with the reason and the field stays open. A setting that
    differs from its default has a dot before its name, says what the default is, and has
    a *Reset* beside it (`⌘R`). The sections are the window's alone: `settings.toml` stays
    flat, in the order it was written in.
  - *Audio* is this machine's (`settings.json`, never `settings.toml` or the project).
    First **Now**, which only tells and is read again while the place shows: what plays
    (device, rate, outputs, buffer), the load and the xruns, what is recorded from (device,
    rate, inputs, level, the round trip once measured) and the window's own cost
    (`ui … ms` a frame, `start … ms`). The status line has the short of it, and a click
    there comes here (§3). Then **Devices**: the
    output device, the input device, the sample rate, the buffer size, the measured
    round-trip latency with *Measure*, and the MIDI inputs and outputs, which are listed
    and not chosen (a track takes every port, or the one its input menu names). Under
    the output device is what the status line says of a device that is not the one
    chosen; under the input device, that it is not connected. A click or Enter on a value opens a list under it
    (`↑` `↓`, Enter, a click; Escape closes it), which is the list the palette gives for
    the line's command, written small beside its name (`audio.choose_output`,
    `audio.choose_input`, `audio.set_rate`, `audio.set_buffer`, `audio.measure_latency`),
    and choosing runs that command: there is one way of opening a device. *Reset* puts
    back the system's default or the device's own. What the status line says of it (a
    device that would not open, the latency measured) is said at the window's foot too.
    `audio.panel` (*Audio devices…*) opens the window here; the lower zone has no Audio
    panel any more.
  - *Project* is what the document holds as settings of the project rather than as its
    content: its name and folder (told, with *Reveal*), its sample rate
    (`project.set_rate`: the rate it is rendered at when a render names no other; left to
    the audio files it is the rate most of them have) and the master's outputs
    (`track.set_output`). They are changed through their actions, so each change is an
    undo step and is saved with the project as any edit is. There are no per-project
    overrides of your settings.
  - *Keys* lists every action, window command and macro with the key that runs it (a key
    that only works in the editor says so), found by title, id, other names or the key as
    the file writes it ("cmd+s"). Enter or a click on the key waits for the next key
    pressed and binds it. A key that already does something is not taken: the window says
    what it does, in the timeline and in the editor, and only pressing it again moves it
    (A-3). *Remove* (`⌘U`) takes the key away: a binding of the file goes with its line, a
    built-in one is turned off there (`action = "none"`). *Reset* (`⌘R`), there when the
    key is not the built-in one, takes out of the file the action's own bindings and
    whatever the file put on its built-in keys. Bindings with arguments (`[`, `]`, the
    sets) and actions that need arguments are the file's alone.
  - Every change of a setting or a key is written to `settings.toml` or `keymap.toml` the
    way the palette writes it, comments and order kept, and read back from it; the window
    keeps no value of its own, so a file saved in an editor while it is open, a device
    chosen from the palette or an edit undone shows in it at once (a file within half a
    second). What cannot be used in the files is listed above the window's foot, up to
    three lines.
- **On macOS (A-14)** *Settings…* is in the application's own menu under *About*, at `⌘,`,
  and the bar ends with a **Help** menu, registered as the application's help menu, so the
  system puts its search of every menu's items at its top and opens it with `⌘?`. Help
  holds *Command palette*, *Edit settings* and *Edit key bindings*: the three ways to find
  or change what a menu does not show. `⌘?` is the one key with `⌘` that the window does
  not take before the menus see it (§3, the menu bar). The menu model has both as menus of
  their own, "Moody" and "Help", for a menu bar of another system to place as it sees fit.
- **About Moody** (as built) takes the place of the system's own panel at the top of the
  application's menu, and is in the palette ("licences", "credits", "version"). It lies
  over the window as the settings window does, in its frame: Moody's version in the head
  beside a filter, the open-source components Moody is built on in a column at the left
  (name, version, the licence it is taken under), and the chosen one at the right: what it
  is published under, where it comes from, and the full text of each licence it is taken
  under, the notice those licences ask to go with Moody. Typing filters by every word of
  name or licence ("zlib", "objc mit"); ↑ ↓ choose, Page Up and Down scroll the text,
  Escape or a click beside it closes it. The notices are written from Cargo.lock by
  `tools/licences.sh` (cargo-about) and held to it by `tools/check.sh`, so the window
  lists what the build has.

## 13. Render

A matrix of **sources × ranges** (see the *Render* artboard). Sources are the master, any
track or folder (stems), the click, and MIDI tracks. Ranges are the whole song, the current
selection and each section. Every tick is a file; a filename pattern with a live preview
shows what will be written. Presets are files, saved per project or globally. The same
preset runs headless: `moody render song.moody --preset "Stems"`. Rendering runs in the
background while you keep working.

**As built (N-1…N-5, N-7, N-8, E-5).**

- **A stem** is what one track hands on: its items, its children, and what the sends to it
  bring, through its own fx, fader and pan, as it is heard in the mix. Every other track
  still runs, so what reaches the track (a send into a return, say) is as in the mix; only
  the way to the master bus is shut for all but it. A track inside a folder is taken at its
  own output, not through the folder. What its sends feed is in the stem when the track
  they go to is part of it (a return inside the same folder) and otherwise not. So the
  stems of the top-level tracks, taken *before the master*, add up to the master bus (a
  test holds this, folders, sends and fx included); *through the master* puts each through
  the master's fx and fader on its own. A render hears mute and solo as they were when it
  started. A click track is a track, so the click is a stem like any other (M-6).
- **Ranges**: the song runs from 0 to the end of the last item; a section is cut exactly,
  with no ramp at either end, so that the sections of a song put end to end are the song;
  the selection is the window's. Markers are points, not stretches: they have no column.
  The **tail** is rendered after each range with the items silent, so only fx ring on: by
  default the longest tail the fx report, at most 10 s; typed, any number of seconds. The
  graph starts afresh at each range: a reverb does not carry in what came before it.
- **Files**: WAV (16, 24-bit, 32-bit float) and FLAC (16, 24). 16-bit is dithered (TPDF,
  one step each way); 24-bit is not unless asked. Each file's noise starts from a seed made
  of what it is of (its source and range), so the same file is the same bytes from the
  window and from `moody render`, and stems added together do not add up the same noise.
  Stereo or mono (left and right halved and added). The rate is the project's — the rate
  it records at, or before it has recorded, the rate most of its audio files have, or
  48 kHz; never the device's, which `moody render` does not have — or 44.1, 48, 88.2 or
  96 kHz: the graph runs at that rate, sources through the long resampler (E-5), plug-ins
  prepared for it and told they render offline. Each file is measured as it is written
  (BS.1770 integrated loudness and true peak) and the jobs list says it beside its name,
  in the record colour when the peak is over 0 dBTP. MP3 is not there: no encoder in pure
  Rust under a licence Moody can take was good enough to trust.
- **Names** come from a pattern, `{project} - {source} - {range}` to begin with; the
  tokens are `{project} {source} {range} {date} {rate} {bits} {format} {n}`. The names
  shown change with each key as the pattern is typed, with the tokens listed over them;
  one not known stays in the names as typed and is said over them in the record colour
  ("Not a token: {sorce}"). Characters no disk takes become `-`. A render never writes
  over a file: a name that is taken, on disk or by another file of the job, gets the next
  number ("Bass 2.wav") and says so beside it ("name taken", "named twice"), and a file
  that turns up under it while it renders pushes it on again. A file is written under a
  hidden name (`.Bass.wav.part`) and given its own only when whole, by a hard link, which
  takes a name only when it is free (a disk without hard links gets a rename); cancelled,
  failed or stopped by a quit, the hidden file is removed. Names too long for the panel
  give way in the middle, where they are alike. Files go to `Renders` in the project's
  folder unless the settings say another folder.
- **Presets** are TOML files, a project's in `presets/render/` beside the document (they go
  with a copy of the project; `.moody/` may be thrown away) and global ones in
  `render-presets/` in the config folder. A preset names its files by what they are
  (`master`, `all-stems`, `click`, `track:<name>` over `song`, `selection`, `sections`,
  `section:<name>`, or single cells), so it serves any project. A project's preset saved
  from the panel adds each track's and section's id (`track:Bass#0190…`): found by it
  first, a renamed one is still found, and in another project the name serves. "Master",
  "Stems" (every top-level track over the song, before the master) and "Click" are built
  in; a file of the same name takes their place, and a project's a global one's. The
  same names reach `moody render --preset`.
- **The panel** (`⌘3`): the matrix (sources down, the track tree indented with a folder's
  rows tinted in its colour; ranges across, a section's colour under its name), where a
  click ticks a cell, a row's name the whole row and a column's head the whole column; the
  settings as rows of buttons (format, bits, rate, dither, stems before or through the
  master, channels, MIDI, plug-ins), the tail and the name pattern typed in place, a preset loaded or saved
  from the palette; and on the right the Render button with the count, the names it will
  write (a tick that cannot render says why instead, in the record colour), and each job
  with its bar, a cross to cancel it, and once done its files, each with its loudness and
  *Reveal* (the Finder). The ticks and settings are kept with the project in
  `.moody/render.toml` (a preset of single cells, by id) as they change, and come back
  when it is opened; a project opened with none starts from the master over the song. An
  idea gets its folder when the panel opens, as at its first save, so that the names shown
  are the ones written.
- **In the background** (N-7): a job holds its own copy of the project, the audio and the
  plug-ins' settings as they were when it started; edits, undo and saving go on meanwhile
  and do not change it, and nothing waits for it. Quitting while one runs is held back
  once, with a word in the status line; quitting again stops it (the files done stay, the
  one being written is removed). Moody has one project open at a time; a job started
  before *Open a copy* goes on writing into the first project's folder.
- **Plug-ins**, the row *Plug-ins*: *Reuse playing* (the default) or *Own copies*. A
  plug-in can hold gigabytes (a drum sampler's kit), and one made again for a render holds
  them twice. So by default a render runs the instances that play: the engine lends each
  to it once its audio thread is out of it, and the render runs them just as they play
  (not told they render offline, not activated again) and hands them back when it is done.
  So the file is what playback sounds like: on a song with Helix Native and EZdrummer 3,
  Helix reports one latency when first activated and its true one (16 samples more) only
  when activated again, and a fresh EZdrummer drops the hit at 0; a render with its own
  copies has both, a reused one neither. Playback stops when such a
  render starts and waits for it: Space, recording and a latency measure say so in the
  status line instead, and the job says "waiting for the playing plug-ins" while it waits
  for them (another such render has them, say: those go one after another). A slot with
  no instance that plays (one still loading) gets its own. *Own copies* makes every
  plug-in again for the render with the settings the playing one has, and playback goes
  on meanwhile. While a recording runs, a render that would reuse them does not start,
  and says so. Freeze, flatten and render in place make their own
  (they run while playback goes on); `moody render` has none playing and makes its own.
  Measured on that song (two Helix Native and an EZdrummer 3 in helpers), reusing them kept
  Moody at 3.3 GB while it rendered; own copies took it to 6.4 GB.
- **Settling**: a sampler made for a render goes on loading its samples after it says it is
  loaded, and drops the hits it renders before then (Kontakt 8 with a drum kit; a fresh
  EZdrummer 3's lost hit at 0). Neither format tells when it is done, so a render's own
  instance waits until its helper's memory has held still for a moment, the setting
  *Settle before rendering* (`plugin_settle`, section *Plug-ins*: 0.25 s by default, 0
  starts at once), and for no longer than a minute. The job says "loading plug-ins"
  meanwhile; `moody render` reads the setting too, and `--settle SECONDS` overrides it.
  Reused instances have long been loaded and do not wait.
- **Warming**: before the first block of a render, freeze, flatten or render in place,
  every plug-in hears a few silent blocks with the transport stopped, as one that plays
  has heard before it is lent: a fresh EZdrummer 3 plays the notes of its first blocks
  late, and a hit on the render's first frame came 21 ms late.
- **Commands**, in the File menu and the palette: *Render…* (the panel), *Render master*,
  *Render stems of selected tracks*, *Render with preset…*, *Render the ticked files*,
  *Cancel the render*, *Load render preset…*, *Save render preset as…*.
- **Headless**: `moody render PROJECT [--preset NAME] [--source …] [--range …] [--format]
  [--bits] [--rate] [--dither] [--tail] [--mono] [--through-master] [--pattern] [--out]
  [--strict]` prints the files it wrote, one a line, and progress on standard error; it
  exits with 1 when a file was not written and 2 when it could not start. It renders the
  project as the window would open it: what the crash journal holds (a crash's, or the
  unsaved changes of a Moody that has it open) is read in, never written. Plug-ins load
  from the scan's cache (scanned again first when the cache lacks one the project uses);
  a missing one is reported and its slot rendered dry, unless `--strict`. There is no time
  selection without a window. The window and it start every job from the same code
  (`render::prepare`, `moody_plugins::headless`), and a test renders the same presets
  both ways, WAV and FLAC, dithered, stems, a section, another rate, mono and an unsaved
  change, and compares the files byte for byte (N-8).

**As built (N-6, I-7: MIDI files).**

- **The choice** is a setting of the panel and of a preset, the row *MIDI*: *No .mid*
  (the default), *Also .mid* (a cell whose source has MIDI writes a `.mid` beside its
  audio) or *Only .mid* (no audio is rendered). Presets write it as `midi = "also"` or
  `"only"` (left out for no, so older presets read the same), `moody render` takes
  `--midi no|also|only`. A track's `.mid` holds it and the tracks under it that have MIDI:
  MIDI items, or controller lanes with something in them (a pedal's track may have no
  item at all); the master's holds every track with MIDI. A track with MIDI and nothing to
  play it here (it plays to a hardware port, whatever is in its chain, or no plug-in in
  its chain is not bypassed; and no audio, click or children of its own, no sends into
  it) has no audio to render: its cell
  writes its `.mid` whatever the setting says, never a file of silence, and its name in the
  panel says why ("plays to hardware: no audio"; `moody render` prints it). A row of a
  track with MIDI says *MIDI* after its name.
- **Names** come from the same pattern, `{format}` reading `mid`, with the same numbering
  ("name taken", "named twice") and the same hidden name until whole. The file is
  deterministic (no date or tool inside), so the window and `moody render` write the same
  bytes; the N-8 test holds `.mid` files to that too.
- **What is in it** (`moody_model::smf`, `render::midifile`): a Standard MIDI File, format 1
  always (one track exported too: the tempo is then in track 0 for every reader), 960
  ticks to the quarter as the model, no running status, note-offs as note-offs with their
  release velocity. Track 0 has the project's name, the tempo (a ramp as steps a 32nd note
  apart that keep its time), the signatures, and a marker for each section's and marker's
  start, by name; each track is a chunk named after it, its events on their own channels,
  or, for a track that plays to a hardware port, all on the port's channel, as they are
  sent there. At one tick: note-offs, then a program (its bank select pair before it), then
  the other controllers, then note-ons, as playback sends them. A track's controller lanes
  (§10) are written as playback sends them: a stepped lane's changes, a continuous lane's
  values every 5 ms where it moves, a program with its bank, none while the track's
  automation is off; where a lane and an item's event set the same controller on one tick
  the file has the lane's, which wins on the port. What is written is what plays: the comp across takes,
  each item's window (notes before it left out, notes past its end ended there), muted
  items and lanes left out, item and comp gain as velocity, overlapping items both; a
  note on a comp boundary belongs to the lane playing at its start. Track mute and solo
  do not leave a track's notes out: they are the mix's. A range is cut and counted from its
  start; the controllers, bend, pressure and program set before it (by items or by lanes)
  are written at its start, as playback chases them; a note begun before it is not, as playback does not.
- **Export MIDI of the selected tracks…** and **Export MIDI of the project…** (File menu
  and palette) are renders of `.mid` files only over the song, named by the panel's
  pattern: a file per selected track with MIDI, or the master's. They ask for a folder with
  the system's chooser, which opens in the render folder; given a `folder`, they write
  there. No plug-in is loaded for a job of `.mid` files only.

## 14. Comments

A comment can be attached to a point in time, a range, an item or a track. Comments are threaded,
carry an author and timestamp, show as pins in the timeline and as a list in a window of its
own (the design page's section *Comments*), and can be resolved. They are stored append-only
next to the project so two band members adding comments through a synced folder do not
conflict. (A note, in Moody, is a MIDI note.)

- **As built: the file, the model and the actions (steps 1 and 2).** `comments.jsonl`
  beside the document holds a line for each thing that happened: a conversation started on
  something with its first message, a reply, an edit, a resolve, a reopen, a delete, and a
  move. Each line has an id of its own (UUIDv7) and names its conversation and its author
  (an id, and the name written under); the conversations are worked out from all the lines
  in the order of their ids, never of the file, so two files' lines merge to the same
  conversations in either order, a line read twice counts once, and one that cannot be read
  is skipped and counted (`moody_model::Comments`). A conversation is on items (the pin on
  the first), a track, a section or marker, a bar or a stretch in ticks of the timeline (on
  the beat, so a tempo change leaves it in place), or the song. It follows what it is on: a
  split adds the second piece, a glue the item glued onto, and *Insert silence*, *Delete
  time*, *Cut* and *Paste time* move a comment on time as they move a marker (a stretch
  whose time all went is a bar), *Moving a section* takes the comments on its bars along;
  each as a `move` line after the edit, which the undo step remembers so that undo and redo
  write the old place back. Applying an arrangement leaves them on their bars. A comment is
  never an undo step; a deleted item's conversation stays, and undo gives it its item back.
  Only the author edits or deletes a message, only the starter a conversation. The actions
  are `comment.add` (on the selected items, else the time range, else the bar at the
  playhead, or what it names), `comment.reply`, `comment.edit`, `comment.resolve`,
  `comment.reopen`, `comment.delete`, `comment.next` and `comment.previous` (the open ones
  with a place in time; the playhead to it, and it opens), working on the open conversation
  (`View::conversation`) when none is named. The session hands out the lines written
  (`take_comment_lines`) for the frontend to append at once (`Store::append_comments`).
- **As built: pins and the conversation (step 3).** A pin, the kit's bubble (`kit/comment.rs`),
  sits in an item's lower right corner and on a track after its name, the name giving way;
  one for each conversation open, and for the one open. A click on it opens the conversation
  with any tool and selects and moves nothing; a `⌃`-press is still the item's menu. The
  conversation lies over the window under its pin, 300 points wide: what it is on and where,
  *Resolve* (or *Reopen*) and the cross; the messages, who and how long ago, the newest at the
  foot; a field that has the keys, Enter sending and Escape closing. A press beside it closes
  it and goes on; what was typed in an existing one is kept until the project closes. While
  it is open its items have a dashed edge, a bar a line down the lanes, a stretch a wash.
  `⌥C` and *Add comment…* open the field on what is selected where the pin will be, and
  nothing exists until the first message is sent. Who writes is *Your name* in Settings
  (`comment_name`, the account's when empty) under an id kept on this computer
  (`comment_author`). The window appends the lines to `comments.jsonl` in the frame they are
  written, an untitled project once it has a folder, and reads them when a project opens.
- **As built: the Comments lane (step 4).** A fifth global lane under Sections, shown and
  hidden as the others are, hidden until a comment on time is added or opened. A comment on a
  bar is a pole there, one on a stretch a band over it, each with its pin and its first words
  while there is room; a section's has its pin at its end in the Sections lane. A click on a
  pin opens its conversation; a click on the empty lane places the playhead; a double click
  opens a new comment there, on the range when the place is in it, else on that place
  (`comment.add` with `on` `"here"`, which the lane's menu runs too). `comment.add`'s words
  are optional: without them the window opens the field.
- **As built: the list (step 5).** *Comments* is a window of its own (`comment.window`, `⌘5`,
  the View menu), drawn inside the main one where the system gives no second window. Filters
  *Open*, *Resolved* and *All* with their counts decide what it lists and which pins the
  timeline draws (the resolved ones pale). The rows lie in the order of the song (the song's,
  the tracks', then by time, what is on something deleted last); a click on one moves the
  playhead there, selects what it is on, brings it into view and opens the conversation at its
  pin in the main window. At the foot *Add comment*, *On the song* and *Pins*, which is *Show
  or hide comments* (`view.toggle_comments`): every pin and the Comments lane go. What was
  read is kept with the view (`.moody/view.json`): per conversation the newest line when it
  was last open. One somebody else wrote in since is *new*: its pin has the red dot, its row
  says so, and the status line has a piece, *2 new*, that opens the list.
- **As built: a message's menu and the top bar's switch (step 6).** A right click on a message
  in the open conversation: *Edit message* and *Delete message* on one's own, *Delete
  conversation* for whoever started it. *Edit message* puts the words in the field
  (`comment.edit` with no words), Enter keeps the change and Escape not. The top bar has *Show
  or hide comments* left of the palette's button, lit while they are shown, with a red dot
  while somebody else wrote.
- **As built: names in messages (step 7).** `@` in the field lists who can be named: whoever
  has written in the project but the one writing, narrowed by what is typed after it; Enter or
  Tab takes the line chosen, the arrows choose, Escape puts the list away. A name is kept in
  the words as its author's id (`@{id}`), so it reads as the name they last wrote under and
  is drawn in the accent; the session marks `@Name` so whatever sends the words (the field,
  the actions) agrees (`moody_model::mark_names`). A conversation where somebody else named
  you since it was last open, in a new message or a changed one, is *new*, and its row says
  *new · names you*. The assistant is named the same way (§16).

## 15. Arrangements

A project is one timeline: one set of tracks, one mix. An **arrangement** is a named,
ordered list of that timeline's sections (§9), a section as often as wanted. A project
keeps several beside the timeline as it lies, which is always there and needs no entry.
This gives:

- song structures tried against each other while a demo is being written (a second
  chorus doubled, the bridge left out), without moving anything,
- a setlist: each song a section, an arrangement the order of a show,
- a choice in the render and in the `.mid` export: an arrangement is rendered as it would
  play (O-9).

It replaces the earlier plan of several timelines in a project, one placed in another as
an item: those need a mix of their own each, or a second way to share one, and what a
timeline placed in another puts out (which part of it, through whose master) has no answer
that is not a bounce. An arrangement has neither question.

**Playing one** (O-4). With an arrangement chosen, playback runs through its entries in
order and stops after the last. At the end of an entry the playhead jumps to the start of
the next; to everything on a track that is a jump of the transport as any other:

- what a plug-in still holds (a reverb's tail, a delay) rings on over the jump, as it does
  when the transport is moved by hand: only what goes into the track jumps,
- a note that is held at the jump is ended there; none is left hanging,
- the tempo, the signature, automation and controllers take the values they have at the
  place jumped to (controllers are chased as at any start),
- two entries that follow each other on the timeline play through with no jump at all.

**Applying one** (O-8) rebuilds the timeline in the arrangement's order with the range
operations of §8, as one undo step: the sections are copied with their items, tempo,
signatures, automation and notes, and what no entry names is left out. It is a tool for
the time when a song's structure is still moving, so it does its best where a clean
answer does not exist and says what it did: an automation curve cut at a section's edge
keeps its value at the cut and loses its shape across it, an item that crosses an edge is
split there. The arrangement applied becomes the timeline as it lies; the others still
name their sections and stay usable.

The arrangements are kept in the project, by the sections' ids: renaming or moving a
section changes no arrangement, deleting one takes its entries out.

**As built (O-3, O-4, O-8).** The actions are `arrangement.new` (the sections as they lie:
the regions that are not inside another, which then is chosen), `.duplicate`, `.rename`,
`.delete`, `.add_entry` (a section by id or name, or the one under the cursor, at a place
or after the last), `.remove_entry`, `.move_entry`, `.choose` and `.apply`: in the Song
menu and the palette, with a line per arrangement ("Play arrangement “Live”") and *Add
section to arrangement* in a section's own menu. Which one plays is the view's, kept in
`.moody/view.json`, not an undo step. With one chosen:

- each section's block says where it plays in it, after its name ("2·3"), and a section
  it leaves out is pale; the bar at the top says "plays Live", and while it plays which
  entry it is in ("plays Live · 2 of 5"),
- Space plays from the playhead when that is in one of its sections (the first entry of
  it), else from its first entry; after the last it stops as Space stops,
- at a jump the items fade out and in over 1.5 ms, the ramp a cut item gets, so that it
  plays as it would applied,
- round a looped range and while a take is made the timeline plays as it lies, and the
  bar says nothing of the arrangement.

Applying takes entries that follow each other on the timeline as one stretch, so nothing
is cut between them. The first of each section keeps its id and the others get their own;
the arrangement applied names the sections as they then lie, and the timeline as it lies
is chosen. A key change comes with its section, and the key in force where a stretch
begins is set where it lands. A frozen track refuses it, as it does every change of time.

**Rendered (O-9).** An arrangement is a range of the render: a column of the Render
panel after the sections, `arrangement:<name>` and `arrangements` in a preset and for
`moody render`, `{range}` in a file's name its name. The render follows the same
stretches as playback, jumping on the frame with the same fades, so a file is as long as
the arrangement plays, with the tail after its last section; stems and frozen tracks are
rendered as for any range, and what the fx hold rings on over a jump. Its `.mid` is each
stretch as a range's `.mid`, one after another: a note held at a jump ends there, the
controllers and the program are written again where a stretch begins, and the tempo and
the signature where they differ from what went before.

**The Arrangement panel** (`⌘4`, *Arrangements* in the Song menu), in the lower zone, as
Cubase's arranger has its chain beside its events. The row on top chooses what plays,
*Timeline* (as it lies) or an arrangement by name, and has *New*, *Duplicate*, *Rename*
(the name is asked in the palette), *Delete* and *Apply* for the one shown. Under it two
lists: at the left the entries of the arrangement that plays, each with its place, its
section's colour, name and length, its count between a minus and a plus, and a cross
that takes it out; at the right the project's sections. A double click on a section adds
it after the last entry; dragged into the list it takes the place a line shows; an entry
is dragged to another place the same way, and Escape lets go of a drag. A click on an
entry puts the playhead on its section. The head of the list says how many sections play
and how long that is, and while it plays the entry being played is lit.

An entry plays as many times as its count says, 1 to 99 (`arrangement.set_repeats`, and
`times` of `arrangement.add_entry`): each time round is a jump back to the section's
start. It is written with the entry (`{ "section": …, "times": 3 }`; an entry that plays
once is its section's id alone). A section's block in the Sections lane says a repeated
entry as "3×2". Applying makes each time round a section of its own.

## 16. Assistant

Moody talks to models itself, on this computer or hosted, and exposes itself as an MCP server
with the same tools, so an assistant outside reads the project, runs analyses and calls
actions as the one inside does. (Until 2026-11-26 Moody embedded none and left it to MCP: but
hosted models are often the more capable ones, and naming the assistant in a comment should
need nothing else running.) Two rules:

- An assistant's edits arrive as a **proposal**: a ghost overlay in the timeline that you
  audition, then accept or discard. Accepting is one undo step.
- Anything useful that does not need a model is a normal action. *Align timing to track* is a
  deterministic transient match; the assistant just knows when to reach for it.

  **As built (O-7).** *Align timing to track* (`item.align_to_track`, Item menu, item
  context menu, palette) moves the selected items by the one offset that lines up the most
  of their hits with the reference track's (within 3 ms, searched within 500 ms either
  way, then refined to the median of what is left between the pairs: to the sample on a
  copy of the same audio), then, unless `local` is off, pulls each hit still off its partner
  by up to 20 ms onto it with a warp marker, as quantize does toward a reference track. One
  undo step; an item is not aligned to its own track; in an edit group the members move and
  warp together. It reads hits only, so a DI and a mic line up by their attacks, not by
  cross-correlating the waveforms.

- **Where it is, what it is sent** (the design page's section *Comments*, "The assistant").
  It is *@Moody* in a comment, whichever model answers. A connection is a name, a format, an
  address, a model and a key. Two formats cover the services: *OpenAI-compatible* (chat
  completions with tools as functions: Ollama, LM Studio, llama.cpp, vLLM, and OpenAI,
  OpenRouter, Mistral, Groq, Gemini's compatible address) and *Anthropic* (the Messages
  API). It is sent text, never audio: what the conversation is on, described, and an
  analysis of it; more through tools. A hosted connection asks before it is first used.

  **As built: the connections (step 8).** `moody-assistant` holds them: `Connection`,
  `Connections` (kept in `assistant.toml` beside the settings: name, format, address,
  model, and whether a hosted one was agreed to or refused tools), the requests and
  replies of both formats (`wire`: a chat keeps its messages in its connection's format,
  the model's turns as they came, so a thinking block or a call's id goes back unchanged),
  sending over `ureq` with the platform's certificates, a local address straight and a
  hosted one through the environment's proxy, on a thread of its own (`Pending`), and the
  keys through `keyring` in the system's keychain under *Moody* and the connection's id
  (`Keys`; in the tests a store in memory, and a stand-in service, so no test reaches the
  network or the keychain). A service that refuses tools is asked again without them.
  Local is told from the address: loopback, a name ending `.local`, a private IPv4.
  Settings › Assistant shows one connection at a time: which (the one in use is the one
  *@Moody* asks), *New connection* from a known place with its address filled in or an
  address of one's own, then its name, format, address, model (typed, or one of the list
  *Test* fetched; with none chosen *Test* takes the first), key (typed as dots, shown as
  its last four), *Test* (*12 models · answered in 0.4 s*, or why not) and *Remove*, which
  takes its key from the keychain too. The `assistant.` commands do each, in the Song menu
  and the palette.

  **As built: asking it (step 9).** *Moody* is first in the `@` list, saying *the
  assistant: it answers here*, or *no connection: Settings › Assistant*. Its author id is
  written into Moody (`moody_model::ASSISTANT`), the same on every computer, and is always
  called *Moody*. A message naming it, sent from the field, asks the connection in use: with
  the conversation (names as they read) and what it is on described with its analysis
  (`moody_assistant::describe`: the items with their track, place in bars and beats,
  length, gain, fades and warps; per audio item its loudness bar by bar, its hits and how
  far each is from the nearest sixteenth, and the sung notes with their cents where the
  pitch was found; a MIDI item's notes; on a bar, a stretch or a section, every item
  playing there; on the song, its tempo, signature, key, sections and tracks), under a
  system prompt that says what it is (`ask::SYSTEM`). While it works its line in the
  conversation says what it is looking at, with *Stop*. A hosted connection not agreed to
  asks first, in the same place: *This sends the conversation and a description of …, as
  text and no audio, to api.anthropic.com.*, *Send* (agreed for good, kept in
  `assistant.toml`) or *Not now* (nothing sent). The answer is a reply by Moody with the
  connection's name in the line (`via`), drawn *assistant · via Claude · now*, written on the
  computer that asked; a failure (nothing answers, a key refused, an empty answer, a
  declined one) is said in the conversation and the status line and writes nothing. A
  reply that does not name it asks nothing.

  **As built: its tools and proposals (step 10).** It is given four tools
  (`moody_assistant::tools`, which `moody mcp` gives too): `describe` (the song),
  `analyse` (an item by id or name, a track from one bar to another, or what the
  conversation is on), `actions` (the actions a proposal can name, found by words or by
  group, with their arguments: those that are an undo step, not the comments'; asked for
  nothing, only the groups, a count and two titles each, so an assistant outside does not
  read 250 titles before it knows what it looks for) and `propose` (an action
  by id, its arguments, the items it acts on, by default the conversation's, and a line
  saying what it does). The tools run in the window on the song as it is, between one
  request and the next, at most eight rounds; while they run its line says which (*is
  analysing Gtr 1…*). A proposal is checked against its action's parameters before it is
  kept, and goes in the answer's line (`Proposal`). Under the answer: *Proposes: Lower the
  item by 3 dB*, *Audition* and *Apply*. *Apply* selects its items and runs the action as
  every action runs: one undo step, and an `applied` line by whoever applied it (*Applied by
  Ann · now: …*); once only. *Audition* applies it and plays from the conversation's place,
  and when playback stops (its button is *Stop* meanwhile) takes it back with nothing left
  to redo (`Session::take_back`). One whose item is gone or whose action is not there says
  why and cannot be applied. A service that refuses tools is asked without them from then
  on and answers without proposals.

  **As built: the ghost and `moody mcp` (step 11).** While a conversation is open whose
  newest proposal can still be applied, the lanes show it as it would leave them: it is run
  on a fork of the session (`Session::fork`, `Session::proposed`: a copy of the song with the
  analyses, no undo, nothing told to the engine), worked out again when the song changes, and
  the items it changes, moves or adds are drawn where they would be, washed and outlined in
  the accent with a dashed line, their waveform or notes as they would be, tagged *proposed*;
  one it removes is hatched where it is, tagged *removed*. Nothing takes the pointer. Not
  while it is auditioned, when the lanes have it for real, and not once applied. What is not
  an item (a tempo, a track's fader) is not drawn; its line in the conversation says it.
  `moody mcp PROJECT` serves the same tools over the Model Context Protocol on standard input
  and output (`moody_assistant::mcp`; protocol versions 2024-11-05 to 2025-11-25): `describe`,
  `analyse` and `propose` naming the conversation they are for, `actions`, and three more,
  `conversations` (the open ones, those waiting for Moody first, each with its id, what it is
  on, its messages and its proposals' message ids), `reply` (an answer by Moody, via the
  client's name, with the proposal made there) and `apply` (a proposal, by its message or the
  newest not applied; only when someone asked for it). While a window has the project open,
  and its lock, the window listens on 127.0.0.1 and writes the port and a token to
  `.moody/window.json` (`moody_assistant::relay`); `moody mcp` sends every call there, where
  it runs on the song as it is, unsaved changes and all, and says it is there every two
  seconds. `apply` there is what *Apply* does: one undo step, with a line *Applied by Moody
  via Claude Code*. With no window, `moody mcp` works on the files: the song as last saved
  and the comments as they are, read again when they change, the audio analysed as the
  window does from the same cache (a pitch only where the window found it); `apply` takes
  the project's lock, applies and saves, as no undo is kept. A window that has let go of the
  project says so and runs nothing, and the call is run on the files; one that stops
  answering mid-call is said to have, and nothing is run twice. The window reads
  `comments.jsonl` again within a second of another program adding to it. While a client is
  connected and the window has no connection of its own, *@Moody* is not a failure: the
  conversation says *Moody · assistant · through Claude Code*, *It answers when Claude Code
  reads the comments.*, until the answer comes. MCP is asked, it does not watch: the
  question waits until the client is told to read the comments. Nothing is rendered through
  it, and no action is run but a proposal's: an assistant's change is a proposal.

## 17. Look

- Flat, quiet chrome; colour belongs to the content. One accent (amber) for playhead,
  selection and active toggles; red is reserved for recording.
- Each track has one colour from a balanced palette; items are a tint of it with the
  waveform in the full colour.
- Inter for the interface, a monospace face for numbers that change.
- Dark and light ship together and are the same tokens file with different values.
  A theme is that one file.

## 18. Not in scope

Notation, video, surround, clip launching, a sample library or bundled instruments beyond a
basic poly synth and drum sampler, VST2, cloud accounts or real-time collaboration.
