# Moody — roadmap

Each milestone ends in something you can use on a real song. Requirement ids refer to
[SPEC.md](SPEC.md).

## M0 — Prove the two risky things

Two throwaway spikes, about a week each.

1. **Feel.** A timeline with fake items and real waveforms: two-finger pan, pinch zoom at
   the pointer, smart zones, 100 tracks × 2 000 items at display refresh rate, cold start
   under a second. This decides the UI toolkit.
2. **Sound.** A headless engine that plays files of mixed sample rates through one CLAP
   plugin to the default device, survives a device-rate change, and records an input with
   measured latency compensation.

Exit: both feel right, or the stack choice in ARCHITECTURE §2 is revisited.

Status: **done (2026-11-11); the stack stands.** The feel spike is in `spikes/feel` and has
been tuned by hand. The sound spike is in `spikes/sound`; its headless checks pass, and
playback, rate changes, recording and loopback latency were checked by hand on the built-in
audio and on a Helix Floor. Its README lists the findings M1 has to act on.

## M1 — Sketchpad

*Launch, hit R, capture an idea, edit it a little.*

Model, action registry, undo, project folder, peaks cache. Multi-input recording, playback
with per-source resampling, items (move / trim / split / fades / gain), tools on number
keys, navigation, palette, keymap file, idea projects.

Requirements: B-1…B-3, B-5, B-7, E-1…E-4, T-1, R-1, R-9, D-1, D-2, D-4, D-14, M-7, A-1…A-3, A-6, S-1…S-3.

Status: **done**, in seven steps; what it left open is below each. Built headless and
tested (`cargo test` at the repository root):

- `moody-model`: document types, ids, the primitive edits with their inverses, and the
  JSON format.
- `moody-core`: the action registry with typed arguments, transactions, undo / redo, and
  the first item, track, cursor and selection actions.
- `moody-dsp`: the position-based resampler from the sound spike.
- `moody-engine`: compiles a composition into a plan (faders, pans, mutes and solos
  through the track tree, item gain and fades), plays it on the default output device,
  follows device and rate changes, loops, and renders offline. Try it with
  `cargo run --release -p moody-engine --example play -- spikes/sound/media/*.wav`.

- `moody-ui` and the `moody` binary: the feel spike's timeline on the real project, with
  real waveforms. Smart-zone drags (move, trim, fade, gain, slip), the Select, Split,
  Erase and Mute tools, selection, undo and redo, track mute / solo / arm, play from the
  playhead, and audio files dropped on the window. A drag is previewed live through the
  action it will become, and ends as one undo step. Run it with
  `cargo run --release -p moody -- spikes/sound/media/*.wav`.

- Project folders: a project is a folder with a `.moody` document, written in one step
  so a crash never leaves half of one. Projects save themselves a second after the last
  change, and an untitled one gets a dated folder in `~/Music/Moody/Ideas` the first time
  there is something to keep. Open one with `moody "path/to/Project"`.
- `moody-analysis`: waveform peaks, cached in the OS cache directory under the content
  hash of the audio file. Audio is opened on worker threads, so a project opens at once
  and its waveforms fill in.

- Recording: `R` records the armed tracks from the playhead, and `R` or Space stops. With
  no track armed, `R` makes an armed track first, so launch → `R` records (B-2). The
  input device is open while a track is armed. Each armed track writes its own 32-bit
  float WAV into `audio/` at the input's rate, on a worker thread, with the header brought
  up to date every second. A take is placed from the callback timestamps of the two
  devices and their reported latencies, and what was captured before the playhead stays
  behind the item's left edge. Each track header shows its input; a click on it
  opens a menu of the input device's channels and stereo pairs. The device itself is the
  system's default input.

- Latency: `⇧⌘L` plays four bursts of noise, records them and finds how late they come
  back. The round trip is stored per pair of devices and rates in the settings file
  (`~/Library/Application Support/Moody/settings.json`) and used to place every recording
  from then on (B-7). Until a pair has been measured, the latency the devices report is
  used. (Since 2026-12-22 that is the device's and its stream's on macOS, within 0.7 ms on
  a MacBook's speakers and headphones; before, cpal's figure put such takes 26 to 30 ms late.)

Recording work still open: the transport cannot be moved while recording (it can loop:
loop recording, R-6, came with takes as lanes). Input monitoring, the waveform while
recording and take lanes came in M2.

Engine work still open: devices that are not 32-bit float, and the audio workgroup.
Audio is read from disk while playing since 2026-12-08 (ARCHITECTURE §7): sources are
files mapped into memory, decoded once into the audio cache where they must be, and a
reader thread has what plays next in memory before the audio thread reads it. Still open
there: the cache is never cleared, a stereo float WAV is copied into it (not read as it
lies), frozen files are still decoded into memory, and how the reader does on a slow disk
with a real device is not measured.

- Editing: `G` and the Glue tool join pieces that were split from one item and still sit
  together, the reverse of a split. Moves, trims, splits and the playhead are drawn to
  item edges, and drags to a standing playhead, when one is within 8 points; otherwise to
  the grid. `⌘` suspends both.

- Keys: every key goes through one table of bindings. The built-in ones can be added to
  and replaced in `keymap.toml`, next to the settings file: `[[bind]]` with `key`,
  `action`, and optionally `args` and `when`. `action = "none"` turns a key off. Keys are
  matched by their place on the keyboard and named as on a US layout. The file is read
  again when it changes, and what cannot be used in it (an unknown action or key,
  arguments the action does not take, a key bound twice) is listed in the status line
  (A-3). Escape is not bindable.

- Palette: `⌘K` lists every action and window command with its id and key. Typing
  filters by letters in order, in the title, the id or one of the action's other names
  ("new" finds *Add track*); what has something to work on right now comes first, and
  with nothing typed, what was run last. Enter runs, Tab asks for the arguments, and `⌘B`
  binds the highlighted entry to the next key pressed, writing it to `keymap.toml`; a key
  that already does something is only taken when pressed a second time (A-2).

Window work still open: the Listen tool (`9`) is listed but does nothing. `G` joins only
pieces of one item; other items are made one by `item.flatten` (`⇧F`, M2), which renders.
Keys and palette: bindings to mouse gestures, and binding an action together with
arguments from the palette (the file can). The transport, tools and view are commands of
the window, not actions of the core, so scripts will not reach them until they move.

Storage choices made here: imported files are referenced where they are, not copied (the
"collect" action of M3 copies them in); only recordings will live in `audio/`. Undo history
is not kept across sessions.

M1 is complete in its seven steps; what each left open is listed above. Draw and Stretch
came in M2 and M5.

## M2 — Record a song

*Track guitars, bass and vocals to a click and comp them.*

Tempo and signatures, sections, click track, pre-roll, punch from selection, take lanes and
comping, crossfade rules, folders, journal and crash recovery, settings, themes.

Requirements: B-4, B-6, E-7, T-2, T-6, T-9, R-2…R-6, R-8, C-1…C-6, C-8, D-3, D-16, M-1…M-4, A-5, A-7, A-10…A-12, S-4…S-6.

Status: **built**; what it still needs is at the end of the list. Tried by hand and found
working: pre-roll, punch, post-roll, signatures in the tempo lane, take lanes and their
handles. The rest of what is listed here has only been tested headless:

- Tempo (M-1, M-2): a composition has a tempo map — tempo points that step or ramp, and
  time signatures per bar — instead of one tempo. The grid, ruler and snapping follow it.
  `tempo.set`, `tempo.remove_point`, `tempo.move_point`, `tempo.set_signature`,
  `tempo.move_signature` and `tempo.remove_signature`
  keep every musical item on its beat; `item.set_timebase` makes an item absolute. The
  Tempo lane under the ruler shows the points (steps as steps, ramps as slopes) and
  edits them in place: a point drags to another bar and up or down for its tempo,
  `⌥`-click switches it between step and ramp, and the Draw tool adds one. The
  signatures have a Signature lane of their own above it, as in Cubase, and the Tempo
  lane's height is dragged from the lower edge of its header.
  *Decision:* positions are stored in seconds and musical items are re-placed when the map
  changes, rather than stored as rational beats as ARCHITECTURE §5 says. Revisit with MIDI.
- Sections (M-3): named, coloured regions and markers in a lane under the ruler. Drag to
  move or resize, double-click to rename or add; `⌥]` / `⌥[` jump between them, `⌥M` adds
  a marker. Dragging a section's body moves the song with it since M4 (D-6). Regions may
  overlap and nest: the lane grows a row for each level (DESIGN §9).
- Click (M-4): an item's content is audio or a click pattern (subdivision, accents, one of
  three synthesised sounds), so the click is an ordinary track. `C` adds the click track
  or mutes it. No count-in of its own: the click plays during pre-roll like any track.
  No per-bar patterns yet beyond splitting the region.
- Recording (R-2, R-3, R-4): `R` starts `pre_roll_bars` (default 2) before the punch-in
  point and captures from there; the item begins at the punch-in with the pre-roll hidden
  behind its left edge. With a time range, `R` punches in at its start and out at its end.
  `post_roll` seconds are kept behind the right edge of every take.
- Range tool (`2`): draws a time range in the lanes or on the lower half of the ruler;
  `L` loops it.
- Tracks (T-6, T-9): `track.duplicate`, `track.duplicate_empty` (`⇧⌘D`), `track.move`,
  `track.set_colour`; double-click a name to edit it; `⇧`- and `⌘`-click select several
  tracks and header buttons then act on all of them. `⌥`-drag duplicates items.
- Crash safety (S-4, S-5, B-6 for edits): every change is appended to `.moody/journal` as
  the primitive edits that made it, and replayed onto the saved document when the project
  is opened after a crash. *Decision:* the journal records edits, not action ids as
  ARCHITECTURE §9 says, because actions depend on the selection and cursor. A journal
  written by an older build with another item shape is not replayed.
- Format (S-6): the document was at format 4 here, migrated on open with the original
  kept as `<name>.v<n>.moody.bak`. It is at format 6 now, and older formats are not read
  while Moody is unreleased (M6).
- Settings (A-5): `settings.toml` next to the keymap, read again when it changes. Each
  setting has a one-line explanation, is listed in the palette as "Setting: …" and can be
  changed from there. So far: `theme`, `snap_distance`, `autosave_delay`, `glide_grace`,
  `track_height`, `pre_roll_bars`, `post_roll`. Measured latencies stay in `settings.json`.
- Themes (A-7): dark and light are built in; `themes/<name>.toml` overrides tokens and is
  applied when it changes. Tried by hand (2026-11-18): switching themes works, and the
  light theme looks decent.
- Zoom, scroll and playhead are kept per project in `.moody/view.json`.
- Takes and comping (R-5, C-1…C-6), *replaced by "Takes as lanes, no comps" below: there
  are no comps or main lane now*: a track's first lane is its main lane and further
  lanes are takes. A recording over existing items moves them to a take lane of their own
  and becomes the next take. The takes that belong together are a **comp**: a stored object
  with its own level and fades over those of its takes, selected, moved, split, glued and
  deleted as one thing in the track's top row. Inside it, ranges choose which take plays,
  with a crossfade (20 ms equal-power by default) at each boundary. `T` shows the lanes.
  The Draw tool (`7`) swipes over a lane to choose it; the Select tool moves, trims and
  fades takes like any item, to another lane or to the empty row under the last one, which
  makes a lane. A lane that loses its last item goes. `comp.flatten` turns the comp into
  ordinary items. Takes can be renamed, muted and auditioned from their row; reordering
  and the boundary fade are palette actions only. `⌥`-drag copies a take; a take or a
  whole comp drags to another track, a comp merging with one it lands on; the comp's
  fades are drawn faintly over its take rows.
- Crossfades (D-3): where two items overlap on a lane, the earlier fades out and the
  later fades in over the overlap; that overlap is the crossfade, drawn as an object whose
  edges and body drag and whose shape cycles on a double-click. A move or trim that
  overlaps a neighbour makes an equal-power crossfade, and one by more than
  `crossfade_max` (default 50 ms) trims the one underneath. Item and comp fades are
  drawn as a curve with a handle at their end; new ones are logarithmic, and a double-click
  on the handle cycles the shape. A split makes no crossfade; any item edge without a fade gets a 1.5 ms
  ramp unless the audio simply continues. An item wholly inside another still sums with
  it.
- Folders (T-2): drag a track header onto another to make it a child, between two to
  reorder; a parent's fader, pan and mute apply to the sum of its children, and it folds.
- Lock (ARCHITECTURE §9): a project that another Moody on this machine has open opens
  read-only and offers "Open a copy": a sibling folder with the audio hard-linked.
- Opening (B-4): a 60-track, 1 800-item project shows its timeline in 0.04 s in a release
  build (0.3 s in debug); peaks follow. A test guards it.
- Text fields (palette, names, lane values) have a caret with word and line moves.

M2 is built, loop recording (R-6) with takes as lanes below. Tried by hand (2026-11-18):
recording on a real device, several tracks armed at once from different inputs, works.
What M2 still needs on real devices (the Helix, a microphone): a device unplugged for
real, how monitoring sounds and drifts, the feel of the meters, and loop recording (see
"What is left" below).

### From hands-on use

What using it turned up ([OBSERVATIONS.md](OBSERVATIONS.md)), placed where it will be
done. (Two groups are done already: small fixes to editing, and fades and the tempo lane.
Decided from the second: a Signature lane and a Tempo lane of their own, as in Cubase,
rather than one point holding both as in Reaper; done.)

**The session at the instrument** (M2) — together with R-6, R-8 and E-7 above, since all of
it shares the path from the audio thread to the window. None of it waits for someone at
the instrument: a simulated device (an output that keeps time and an input that plays a
known signal) runs the same path in tests and in the app, and the real devices are tried
by hand afterwards.

- Done: a level meter on every track, output while playing and input while armed, with a
  peak hold and a clip mark. A folder shows its loudest child until it has a bus (M3).
- Done: the waveform drawn while recording.
- Done: the simulated device. `MOODY_DEVICE=sim` runs the app on it.
- Done: a lost device (E-7) pauses the transport, keeps what was recorded and never
  starts playing by itself when the device is back. The simulated device can be
  unplugged from the palette.
- Done: input monitoring (R-8): off (the default), tape and always. Not ramped where it
  switches at the punch-in point. An input at another rate than the output is now
  converted.
- Done: a stereo item is drawn as two waveforms, one per channel.
- Done: items dragged across a folded folder land on the track under the pointer.

**Finding things without the palette** (M2) — the band will not start from `⌘K`:

- Done on macOS: a menu bar built from the action registry (A-10), the system's own. The
  keys beside the items are only shown: the keymap still handles them, so a text field
  keeps `⌘A`. Windows and Linux have no menu bar yet (M6).
- Done: context menus on a right click or `⌃`-click (A-11). `⌃`-drag still slips an item's
  content, so a `⌃`-click opens the menu at its release when it did not move. Renaming from
  a menu goes through the palette.
- Done: text fields open with all of their text selected (A-12).
- Done: a height per track, by dragging the lower edge of its header (T-9); a double-click
  there puts it back. Kept per project in `.moody/view.json`, not an undo step.

**Comps and fades, second round** (M2): done (C-8 take boundaries stay put, D-16 fades bend and the S-curve).

**Takes as lanes, no comps** (M2): done, all four steps. Replaces
"Takes and comping" above with the model of DESIGN §7 (R-5, C-1…C-9), agreed after the
four spikes in `spikes/`. In steps, each leaving the check clean:

*As built so far.* The document is format 6: lanes of items, no `comp[]`, no `comps[]`,
no lane mute, no main lane. `Track::played` and `Track::played_midi` are the unmuted items
of all lanes on one row. The spike's operations are in `moody_model::takes` with its tests
and random sessions, and are the actions `lanes.activate` (swipe), `lanes.choose` (click,
or glue on a piece that plays), `lanes.move_cut`, `lanes.set_cut_fade`, `lanes.clean_up`,
`lane.move_item`, `lane.copy_item`, `lane.rename`, `lane.move`, `lane.audition`,
`lanes.toggle` and `lanes.toggle_all`, across an edit group lane for lane. A recording, a
capture and a render in place land (`Track::land`); an item moved, copied or unmuted over
something that plays crossfades up to `crossfade_max` and lands beyond it. `comp.*` and
`take.*` are gone. In the window the lanes show with `T` (and by themselves when a
recording adds a second one), their items are worked as any item, the Draw tool swipes and
clicks, a lane's header has `S` to hear it alone, and the track's row draws what plays.

*Step 2, as built.* `item.flatten` (`⇧F`, the palette, the Takes menu, the menus of an
item and of a take) makes one item of what the selected pieces of each track played: audio
rendered in the background to a file in `audio/` (`moody_engine::flatten`), MIDI merged at
once, all tracks one undo step, an edit group's tracks alike, a frozen track refused. The
track sounds the same before and after to 2e-6 of full scale in the offline render
(`moody-engine/tests/it/flatten.rs`): the pieces' levels, fades, crossfades, direction and
stretch are in the file, the outer fades stay the new item's own, and the track's fx,
fader and pan go on acting on it. Where something else plays among the selected pieces it
is refused rather than silenced (DESIGN §7, "Settled while building"). A file dropped or
imported on a track (audio and `.mid`) and a new MIDI item land as a recording does, with
an overlap of up to `crossfade_max` left as a crossfade; time copied, pasted and
duplicated needs no landing, since it opens time on every lane and puts each lane's
pieces, muted ones too, back on their own lane. Swept for what still took the first lane
for the track: a split of an item that plays under another piece cuts that piece too, so
that the same is heard; align and quantize to a track, and `Tab`, go by what the track
plays; a new item is never glued to what was there, and two copies of one MIDI clip no
longer count as carrying on. Tests guard time cut, put in and duplicated, a section
duplicated, a tempo change, glue, reverse, stretch, clean up across an edit group and the
frozen key on tracks with several lanes and muted pieces, and the scenarios of
`spikes/SCENARIOS.md` run through the actions (`moody-core/tests/it/scenarios.rs`: G1–G3,
V1–V6).

*Step 3, as built.* The track's row draws what plays over its whole height: in the
track's colour while the lanes are hidden, in each piece's lane colour while they are
shown. A lane keeps a place in the palette of lane colours (`Lane::colour`, written with
the lane; format 6 still, since a file without it reads as before and takes the lane's
place among the lanes). Where nothing plays, what lies muted beneath is drawn dim on the
row with its name (`Track::beneath`) and is clicked, banded and unmuted there; faint
slanted lines behind the waveform mark where the lanes hold more than one piece
(`Track::stacked`), also while they are hidden. The line between two playing pieces in
the row is the cut's handle, with the Select and the Draw tool: a drag is
`lanes.move_cut`, `⌥`-drag `lanes.set_cut_fade`, a double-click on the crossfade
cycles its shape; it lights up under the pointer, down through the lanes. `⌥`-double-click
on a piece chooses it. A rubber band takes the row and every lane it crosses, `⌘A` what
is on the selected tracks, a level drag changes every selected piece by as much, and a
drag of one selected piece takes the others along as one block, to other lanes and to
another track, where a drop on the track's own row lands as a recording does
(`lane.move_item` with the lane `"free"`). During a drag no row moves: a lane it empties
goes, and lanes it adds show, when it is let go. The scenarios run through the window's
gestures (`moody-ui/tests/it/window/scenarios.rs`: G1–G3, V1–V6), and `look.rs` keeps two
looks of it. What was settled on the way is in DESIGN §7, "Settled while building the
window". Not built of what the spike had: a selection dragged between lanes on a track
of an edit group takes only the dragged piece's counterparts along. (The row shows a lane
heard alone since step 4.)

*Step 4, as built.* **MIDI at a cut** (DESIGN §10, "Comping MIDI", rewritten as one
account). Two playing pieces that carry on from each other (they touch, hold the same
notes counted from the same place, at one level) are one for what is heard, on whatever
lanes: a note held across is one note, heard whole, and nothing is picked up, dropped
or chased between them (`takes::carries_on`, used by `Track::played_midi`); that holds
for a plain split too, which until now ended the note. Two overlapping MIDI pieces are
cut in the middle of the overlap, and the pickup window is from the incoming item's
start to that cut, 20 ms at least between lanes; for those 20 ms the incoming take is
read behind its item's edge, since a choice or a recording made that edge. The row, the
lanes and the Editor draw a note as it is played (the Editor did not read
`played_midi` before); the engine, flatten and the `.mid` export read it as they did.
**Loop recording** (R-6): with the loop on, `R` records round the range until stopped.
The engine writes one file through all passes and says to the frame where each pass
begins in it (`Take::passes`; ARCHITECTURE §7); MIDI comes back as a take per pass. The
window lands the passes in order as one undo step (`moody_core::passes`,
`add_loop_recordings`): each on a lane, the last complete one playing, the stopped one
kept muted under it (playing if it is the only one). Pre-roll comes before the first
pass only. Checked on the simulated device: the passes are a loop's length of frames
apart, also for a loop that is not a whole number of frames long, and the offline
render of the track is the last complete pass to the sample
(`moody-engine/tests/it/loop_record.rs`; through the window in
`window/transport.rs` and `midi.rs`). **Small gaps closed**: `item.split_at_transients`
cuts a piece lying wholly inside the item too, as `split` does; `item.adjust_gain`
keeps every piece within −60 to +24 dB; the track's row shows a lane that is heard
alone.

*What is left.* During a loop recording the earlier passes are not shown, nor heard, until
it is stopped. A selection dragged between lanes on a track of an edit group still takes
only the dragged piece's counterparts along. To try by hand, since the rig does not play and
has no devices: loop recording on the real interface (that the passes line up with what was
played, with the measured round trip; how stopping feels with the post-roll; a loop of a bar
at an odd tempo), tape monitoring round a loop, loop recording MIDI from a real keyboard (a
chord held over the loop point, a pass listened to without playing), and comping a MIDI part
by ear (a cut under a held note or a held pedal, an early downbeat at a cut, a crossfade
dragged out at a cut).

1. *The model.* `Track::played` (audio and MIDI) is the unmuted items of all lanes, with
   the crossfade of an overlap and the rule for one piece inside another. `comp[]`,
   `comps[]`, a lane's mute and the main lane go, with their ops; the engine, the render,
   freeze and the export read the new `played`. A new format; no migration (the projects
   in the Ideas folder are converted by a script, once).
2. *Landing and choosing.* A recording, a paste and a drop land on the first free lane and
   cut and mute what played; swipe, click, heal, the overhang rule, a cut moved, a
   crossfade at a cut, hearing one lane, flatten and clean up as actions, also across an
   edit group. `comp.*` and `take.*` go. The spike's model tests and its random sessions
   come over with `spikes/lanes/src/model.rs`.
3. *The window.* The track's row draws what plays (track colour folded, lane colours
   open), the dim pieces where nothing plays and the slanted lines; the Draw tool's swipe
   and click, the cut's handle, the rubber band over lanes, drops on lanes, the empty row
   and other tracks. The comp's row, level and fades go. The scenarios of
   `spikes/SCENARIOS.md` become window tests.
4. *MIDI at a cut* (§10) and loop recording, checked against the new model. Done.

**Later milestones**:

- Done in M3, with the outputs and the monitor section: choosing the input and output
  device in the app, each output device's rate and buffer remembered, as measured latency
  is.
- Done in M4, with visibility sets (T-8): hiding and showing single tracks (T-10), from the
  context menus, the View menu, the palette and `⌃H`; the foot of the track list counts
  them and brings them back (DESIGN §3).

- M4, with edit groups (D-7): tracks recorded together are grouped, so an edit to one
  applies to all; a setting, on by default. (Since M6 a switch on their folder instead.)
- M4, with macros (A-4): mouse gestures and scrolling go through the keymap, modifiers
  and directions included (`⌘`-scroll to zoom, either way round). A window listing every
  action with its key, where keys are set; the palette's `⌘B` is the only way now.
- M6, with the manual: a line of explanation per action in the palette, and a link to
  its page. Settings already have the line.
- Undecided: the view scrolling smoothly under a standing playhead instead of jumping a
  page. Worth trying once the page jump is in; it depends on steady frame times.

## M3 — Mix it

*Finish a rough mix without leaving Moody.*

Mixer, CLAP and VST3 hosting with background scan, PDC, sends, phase, outputs, freeze, first
built-ins (EQ, compressor, limiter, reverb, utility, analyser, loudness), monitor section,
master and stem render, per-bar click patterns and click export, media relink and collect.

Requirements: E-5, E-6, E-8, T-3…T-5, T-7, X-1…X-3, X-5, X-6 (first set), X-8, N-1, N-2, M-5, M-6, S-7, S-8.

**This is the first version worth giving to the band: they need their plug-ins (X-2, X-3).**

**Done**, on the simulated device and with test plug-ins only:

- The mix path: every track is a bus with an fx chain, sends (pre or post), polarity
  and a master; delay compensation across tracks, folders and sends (E-6, T-3, T-4).
- The mixer in the lower zone (`⌘1`), mirroring the track tree (X-1).
- CLAP hosting (X-2): scan in a helper process, cached, in the background (X-5);
  plug-ins in fx chains, saved with the project and rendered; their parameters in the
  mixer and their own editors in windows.
- VST3 hosting (X-3), behind the same host as CLAP and tested the same way: the scan reads
  factories without making instances; a plug-in installed in both formats is offered twice,
  with its format beside its vendor. The scan of this machine's VST3 folder lists Element
  FX, Helix Native, Surge XT Effects and the rest; no real VST3 plug-in has been loaded yet.
- The built-ins (X-6): utility, EQ, compressor, gate, limiter, saturator, reverb (with
  modulation and freeze), shimmer, plate, spring, gated reverb, reverse reverb, convolution (Moody's own responses, or a WAV dropped on its picture), cloud, delay, tuner, analyser and loudness meter, each drawn in the mixer's panel with a live readout; an EQ thumbnail on
  every strip; values typed in rows; several parameters set as one step (`fx.set_params`).
- Render of the master and stems to files (N-1, N-2, E-5), from the Render panel in the
  lower zone (`⌘3`) and headless (`moody render`): a matrix of sources over the song, the
  selection and each section; WAV and FLAC at the project's rate or another, the graph at
  that rate with the long resampler; dither for 16-bit; a tail from the fx; names from a
  pattern, never over a file; presets as TOML files; in the background, cancellable, its
  plug-ins its own instances, rendered offline. The click renders as a stem (M-6 in part).
  MP3 at 128 to 320 kbps (constant), through rusty_mp3 (pure Rust, Apache-2.0): no rate
  above 48 kHz (88.2 and 96 halved), no dither, gapless, its loudness and peak read as it
  decodes again. A blind test against LAME at 192 and 320 kbps told them apart by nothing.
- Outputs per track (T-5): a top-level track, or the master, to device outputs of its own
  (pairs or single), from the strip's output row; outputs the device lacks play through
  the master and the window says so; renders are of the buses (a routed track is out of
  the master file, its stem is there).
- The monitor section (X-8, first part): Dim, Mono, Swap, Mute and a monitor level on a
  strip beside the master, machine settings, never rendered.
- Choosing the output and input device, the rate and the buffer in the app (the Audio
  panel, `audio.panel`, since moved into the settings window, and the palette), remembered
  per machine with each device's rate
  and buffer; real devices opened off the window's thread; a device that fails or goes
  falls back to the default and says so.
- Click patterns per bar (M-5): accents, levels, silent clicks and a split per bar, kept by
  the song's bar number and following signature changes, in a Click panel and through
  `click.set_bar` / `click.reset_bar`. A built-in "Click" render preset, which hears the
  click though it is muted (M-6; the click to its own output is a track's output).
- Missing media shown offline and listed in the Media panel; relink from a folder or a
  chosen file, by name, length and content hash, in the background and cancellable (S-7).
  Collect into `audio/`, one undo step, the copies kept on undo (S-8).
- Channel formats (E-8, mono and stereo): a mono track sums to one channel before its fx
  and is placed by its pan; built-ins run as a pair and are summed; plug-ins that offer
  mono buses run mono, laid out again as the same instance with their settings kept. The
  strip's output row says and switches it (`track.set_format`); a mono meter is one bar.
  A project with no format set renders bit for bit as before. A frozen track refuses a
  change of format.
- Freeze (T-7): the `F` button in a track's header, menus, context menus and palette; the
  track rendered in the background with its plug-ins' render instances (progress in the
  button, cancellable), then played from `.moody/freeze/` before its fader, its plug-ins
  unloaded and not loaded on open; frozen and live null, latency included; edits of what
  the file holds refused in words; one undo step each way, plug-in settings intact; a
  lost or stale file plays live and says so; kept through save, open, *Open a copy* and
  renders (`moody render` too).
- Monitor FX (X-8), first version: Moody's built-ins in a chain on the monitor strip,
  after the monitor section, this machine's, edited in the mixer's panels, never rendered.

**Tried by hand (2026-11-18)**: real plug-ins and their editors work, a CLAP one and a VST3
one: Helix Native and EZdrummer 3 were used effectively, and resizing an editor works.

**Needs trying by hand**: typing in a real plug-in editor's fields, and Space from an
editor; the feel of faders and scrolling in the mixer; listening to renders
(dither, rate conversion, a stem through the master) and a render of a heavy session while
playing; how each built-in sounds, and the feel of the EQ handles, ⌥- and wheel-Q and the
rows' drag laws; the click's accents and silent beats by ear and dragging levels in the
Click panel; the file chooser and Finder drops for relink. Freezing a heavy real plug-in
(time it takes, a real plug-in's offline mode, its editor closing as it unloads, its
settings back on unfreeze); whether the `F` button reads well beside `M S R`; a monitor EQ
by ear on headphones.

**Next**: tracks wider than stereo (the rest of E-8: buses of any width, outputs beyond
pairs, multi-channel plug-in layouts); hosted plug-ins on the monitor chain; the rest of
X-6 (presets, true peak in the limiter, a loudness reading for renders).

**Known gaps in what is done**: a plug-in's tweaks are not undo steps; editor window places
are not saved; copy and paste in a plug-in's text fields probably does not work. VST3:
sidechain buses get silence (transport and notes came with M5). Closed since: the playhead,
takes, captures and recorded notes go by what is heard through latent fx; a stopped
transport lets the fx ring out; a fader, pan, mute, solo or bypass changed by hand glides
over 10 ms (ARCHITECTURE §7). Left of those: a send's level and mute, a mute under fader
automation, and a muted folder's own items still switch hard; a latent fx switched in or out
moves its track in time for the 10 ms; a note played within the fx's latency after the loop
point lands just before the next pass's start; a seek while it plays and the loop's
return still cut what was playing (what comes after a seek fades in). A start and a stop
in the middle of a sound are faded since (5 ms in, 10 ms out). Not heard by ear yet: the
listening pack (`moody-engine/tests/it/listen.rs`) is there to be listened to.
Renders: the render thread is lowered in priority on macOS only (the rest is in M4).

**Needs trying by hand (devices)**: a real device plays and records (tried by hand,
2026-11-18: several tracks armed from different inputs); the rest of the device thread's
paths have only been compiled and reasoned about. Choosing the Helix and the built-in
speakers, back and forth while playing; a click to 3–4 on the Helix; unplugging the Helix
while playing and plugging it back; a rate the Helix does not offer; buffer sizes; how long
an open takes; Dim, Mono, Swap and the monitor level by ear (does a gain change click).

**Known gaps (click, media)**: a bar's pattern does not travel with a copy of the item
made elsewhere (`item.duplicate`, an ⌥-drag; range and section operations carry it since
M4); a paint drag stays in one bar; offline items in take lanes are not hatched;
renders do not warn about offline files; after undoing a relink the offline mark only
returns on the next open.

**Known gaps (channel formats)**: no tracks wider than stereo; a plug-in passes its input
through for a frame or two while it is laid out again.

**Known gaps (freeze)**: tracks fed by sends, folders a track outside sends into and armed
tracks are not frozen (folders freeze since 2026-12-15, DESIGN §6); a
frozen file is rendered from 0 and holds up to ten seconds of tail, cut back to where it
falls silent; a render of a range past which a frozen track has audio plays its file on
into the tail rather than only its fx's tails; frozen files no track uses are never
deleted; a tempo change refuses when it would move a frozen track's items; the header's
name has 22 points less room for the button.

**Known gaps (devices, outputs, monitor)**: the monitor FX take Moody's built-ins only
(a plug-in there would need its state kept per machine and its own instance); their
latency is not compensated and there is no A/B of chains. No meter on the monitor strip, no
metering per output. Outputs are pairs and singles, no more channels at once (E-8 will
need it). Devices are known by name: two of one name are one. The simulated devices run
only at 48 kHz. The list is polled once a second while a device is wanted rather than
told by the system.

**Put off until it hurts**: a heavy plug-in still stalls the window while it loads (Helix
Native: about 0.6 s when added, cause not found, and 1.9 s in its own `initialize`, which
VST3 wants on the window's thread). Loads are spread over frames and shown, but only
hosting plug-ins in a separate process (ARCHITECTURE §8) takes the stalls away.

## M4 — Edit like you mean it

*Tighten a multi-mic drum take and rearrange the song.*

Automation lanes, range and section operations, edit groups, transient detection, level
matching, render in place, reverse, macros, visibility sets, render matrix with presets,
background and CLI render, capture.

Requirements: T-8, T-10, R-7, D-5…D-8, D-11…D-13, X-7, A-4, N-3…N-5, N-7, N-8.

**Status**: every requirement of M4 is built and merged, on the simulated device and test
plug-ins only; nothing of M4 itself has been tried on a real device, with real plug-ins or
by ear (playing, recording and real plug-ins as such have been since: see M2 and M3). What
each part leaves open is under its own "Known gaps" below, and what needs hands and ears
under "Needs trying by hand". Not shipped: the reversed-reverb swell macro (a macro cannot
wait for a background render), a mode control on the mixer strip, a timeline row for the
master's automation.

**Done first**: the room of the three places every feature lands on is budgeted. The
track header has two lines (name, `M S R` and meter; then input, `F`, format and the takes
control, in rows of 46 points and up), and later controls are placed on line 2. A mixer
strip gives up room in a fixed order (sends fold to a line, the EQ thumbnail goes, the fx
list shrinks to two rows) and the fader keeps its least height, which makes the lower zone
273 points at its least. Every lower-zone panel stays inside its room and scrolls (by
points, cutting what is at its edges), guarded by `tests/it/zone.rs`; fx, EQ and monitor fx open in one column left of the
master. A click track has no arm button or input and is never recorded onto.

**Done (render, N-3…N-5, N-7, N-8)**, on the simulated device and test plug-ins only:

- N-8 is a property a test holds: the window and `moody render` start every job from the
  same code (`render::prepare`; everything `moody render` does after its arguments is
  `moody_plugins::headless`), and the same presets rendered both ways (FLAC and WAV,
  16-bit dithered, master and stems, the song, sections, 44.1 kHz from 48, mono, through
  the master, fx, an unsaved change) are the same bytes. What could make them differ is
  gone: the rate with none named is the project's (its recording rate, or that of most of
  its files, or 48 kHz), never the device's; `moody render` reads what the crash journal
  holds (read only), as the window opens it. Dither is seeded per file from its source and
  range, so stems no longer share their noise.
- N-7: a job holds its own copy of the project, audio and plug-in settings; a test edits
  (moves an item, a fader, mutes and undoes, saves) while it runs and finds the files the
  same bytes as those of the untouched project. Quitting during a render is held once,
  then stops it; nothing is ever half-written under its own name (hidden `.part` file,
  then a link that takes only a free name, or a rename on disks without links).
- N-3: the matrix of the master, every track and folder and the click over the song, the
  selection and every section; cells, rows and columns; many files a run; scrolled by
  whole rows and columns inside the zone (`zone.rs` with sixteen sections, a long pattern
  and a finished render, at the default and the least height). Markers are points and
  have no column (decided).
- N-4: the names change with each key while the pattern is typed, with the tokens over
  them; a mistyped token is said in the record colour; a numbered name says why ("name
  taken", "named twice"); the field shows the stretch around the caret when the pattern
  is longer than it; long names give way in the middle.
- N-5: presets per project and global (the project's wins on a name), saved from the
  panel with ids for its tracks and sections so a rename does not lose them, the same
  names for `moody render --preset`. The panel's ticks and settings are kept in
  `.moody/render.toml` and come back when the project is opened.
- Each rendered file's loudness (integrated LUFS, true peak) in the jobs list, in the
  record colour over 0 dBTP.

**Known gaps (render)**: no ramp where a range cuts an item (a section is cut exactly, as
DESIGN says; a ramp would belong in the processor); the time selection cannot be rendered
headless; the preset last loaded is not kept with the panel's state; hidden `.part` files
of a killed render are not cleaned up; MIDI (N-6) is not there; an MP3 has no tags (title,
artist, artwork) and no variable bitrate.

**Needs trying by hand (render)**: a long render while editing and playing a heavy
session (does the window stay smooth); quitting with ⌘Q during a render (the app menu's
Quit may end the process without the window being asked, leaving only a hidden `.part`);
rendering to an exFAT stick; listening to dither, and the loudness readings against a
meter one trusts; typing a long pattern.

**Needs trying by hand (layout)**: scrolling by points with a trackpad, in the lists of the
lower zone, the settings window, the palette and the editor's rows; the two-line header in
a long session, and at depth three where the format word gives way.

**Done (which tracks are shown, T-8, T-10)**:

- Hiding the selected tracks (`⌃H`, context menus, View menu, palette), showing one by name,
  showing only the selected, showing all (`⌃0`, or a click on the foot of the track list).
  View state like folding: no undo step, kept in `.moody/view.json` with the folded folders,
  which are kept there now too. The engine compiles the document, which holds no view, so
  hidden tracks play, solo and record as before (the core test asserts the document and
  its revision do not change).
- Visibility sets in the composition: saved from the selection (`⌥⌘V`), recalled by
  `⌃1…9`, by a palette line and a View menu line each, updated, renamed and deleted as undo
  steps; "changed" once hidden or shown on top. Ids survive renames; deleted tracks drop out.
- The mixer, select all, drags across rows, snapping and the selection follow what is
  shown; the Render panel lists every track. Automatic track colours go by a track's place
  among all tracks in the timeline as in the mixer, so hiding or folding others no longer
  changes them.

**Known gaps (which tracks are shown)**: the mixer does not say that strips are hidden (the
foot of the track list does); on Windows and Linux `⌃1…9` and `⌃H` are the command key's and
lose to `⌘1`/`⌘3` where those are bound (M6); a set's place, not the set, has the key, so
deleting the first set moves the keys of the others; in the shortest timeline a two-line
foot can cover part of the last row's header when scrolled to the end.

**Needs trying by hand (which tracks are shown)**: `⌃1…9` with macOS's Mission Control
shortcuts for desktops turned on (they take `⌃1…9` first); whether "changed" reads well
enough, and whether a click anywhere on the foot showing all is too easy to hit while
reaching for the last header.

**Done (automation, X-7)**, on the simulated device and with test plug-ins only:

- Lanes of a track's fader, pan, mute, sends' levels and every parameter of its fx,
  built-ins and hosted CLAP and VST3 plug-ins, and of the master's fader; saved in the
  project, documents without them read and written byte for byte as before; each edit an
  action with undo (`automation.add`, `remove`, `set_mode`, `add_point`, `set_point`,
  `move_points`, `set_bend`, `delete_points`, `write`, `clear_range`, `move_range`, `toggle`), in the
  Automation menu, the context menus of a lane and a header, and the palette.
- Played on the audio thread without allocating or locking: values taken every 64 frames
  from where the transport was placed and gains ramped frame by frame between them, so a
  render and playback in blocks of any size give the same frames (tested); an fx's
  parameters set at the same nodes, a built-in through `set_param` (it glides), a plug-in
  through its parameter events. Each lane acts on the sound it is drawn over: it is read as
  late as the latency of the fx before it (and of the tracks feeding it), so a mute drawn at
  1 s mutes at 1 s behind a latent plug-in. Renders play it: they compile the same plans.
- The window: `A` shows the lanes under their tracks, below the take rows; points drawn,
  picked, dragged, deleted and erased; a stretch drawn; the automation of the time range
  dragged with the Range tool; values written as text while dragged and in the lane's
  header at the playhead; the mode on the header; faders, pan, sends and parameter rows
  following the lanes as they play.
- Touch and latch from the mixer's fader, pan, sends and parameter rows (built-ins' and
  plug-ins'): heard at once through a value the engine holds, written once a frame, one undo
  step when the transport stops, thinned.
- Items moved, duplicated or copied along their track take the automation over them along
  (a setting turns it off). A frozen track refuses changes to the lanes of its fx, which
  its file holds; its fader, pan, mute and sends' lanes stay free.

**Needs trying by hand (automation)**: writing with touch and latch on a real fader with a
trackpad and a mouse, and how a pass sounds where it starts and ends (the return to the
curve over 0.1 s); zipper noise, by ear, on fast gain, pan and EQ moves and on a real
plug-in's parameter; drawing a stretch and dragging points at many zoom levels; whether the
mode word reads well beside the format, and the dashed line of an empty lane.

**Known gaps (automation)**: the master's lanes play and are written from its fader but have
no row in the timeline; a hosted plug-in's own editor does not write automation (its
gestures are reported, but not taken as a touch yet); the mixer strip has no mode row (the
header and the context menu have it); a track with takes shown has its mode on line 2 in
place of the format word. While a pass loops, what it wrote is not heard on the next lap:
the lane changes when the transport stops. Automation does not follow items moved to another
track or between lanes, trims or tempo changes (its points are in seconds); it does ripple
with the range and section operations (D-5, D-6). A plug-in's own processing latency is not
added to when its parameter changes. No copy and paste of points (a range operation carries
them). A muted folder whose mute is automated does not pass a soloed child as a muted folder
does. A built-in's picture (the EQ's curve, the strip's thumbnail) and the `M` buttons show
the document's values, not the lanes'.

**Done: macros (A-4).** `macros.toml` in the config folder, read again when saved: named
lists of actions with arguments, or of other macros, run in order as one undo step and
taken back whole when a step fails, with the step and the reason on the status line
(`moody-core` `Macros`, `Session::run_plan`; tests in `tests/it/macros.rs` of both crates).
In the palette with their `macro.` id, greyed out when the first step has nothing to work
on; in a Macros menu; bound to keys like actions. Mistakes in the file are reported by line
and the rest is used. A new file starts with two working examples.

**Done: range and section operations (D-5, D-6).** On the time range, across every track:
*Cut time* (`⌘X`), *Copy time* (`⌘C`), *Paste time* (`⌘V`, a gap opened at the playhead),
*Delete time* (`⇧⌫`), *Insert silence* (`⇧⌘E`) and *Duplicate time* (`⌥⌘D`), each one undo
step, in the Edit menu, the palette and the context menus of the ruler and empty lanes
(`moody-core` `ripple.rs`, `moody-model` `ripple.rs`). All are one splice: at a place a
stretch is taken out and another put in. Items on every lane are cut at the edges as a split
cuts them; take lanes, the comp's segments and the comps (`Comp`) go with their takes; the
automation of every track and the master keeps its curve on both sides with points at the
join; tempo points move by beats and signatures by bars, and a range that is not whole bars
gives the bar at the join a signature of its own, said on the status line, so every bar
after keeps its beats; sections and markers ripple; click regions' bars of their own are
renumbered, in copies too. The clipboard holds the stretch by track id: a track gone since is
left out and named, a lost take lane comes back. A frozen track the edit reaches refuses it,
naming every such track. A section dragged by its body moves its time with everything in it
to the section edge (or time) a line in the accent colour shows, `⌥` a copy, Escape cancels;
*Move section before / after the one before / after it*, *Duplicate* and *Delete section
with its time* are in the Song menu, the section's menu and the palette. Tested in
`moody-core` (each kind of thing at, before, after and across the edges; undo bit for bit;
delete then insert silence, cut then paste at the same place; frozen tracks; a gone track;
odd bars), `moody-engine` (a render after deleting 2 s is the render before with those 2 s
taken out, within 1e-6 away from the 256 frames around the cut) and the window (keys, the
ruler's and the section's menus, a section drag with its indicator, Escape and ⌥).

**Known gaps (range and section operations)**: where a tempo ramp runs into the place of an
edit and the tempo on the other side differs, the ramp now ends at that tempo, so its bars
before the place shift a little (steps and ramps elsewhere are kept exactly). No range over
some tracks only: DESIGN has the range across all tracks. The clipboard is not shared
between projects or kept when the window closes. A section drag does not scroll the view:
it lands on what is on screen. The drop indicator at the very start of the song puts the
name over the first section's.

**Needs trying by hand (range and section operations)**: dragging sections about with a
trackpad and a mouse (do the 16 points of pull to an edge feel right); `⌘X`, `⌘C` and `⌘V`
in the real window with the menu bar there; listening across the cuts of a delete and a
paste on real material, and a bar of 2/4 left by half a bar deleted against the click.

**Known gaps (macros)**: only edits of the project can be steps, not the window's commands
(transport, panels, tools, settings); a macro takes no arguments of its own; macros are
global, not per project; the reversed-reverb swell is not shipped (see render in place
below); the file is parsed in `moody-ui`, so the CLI and scripts do not read it yet.
**Done: capture (R-7), audio only**, on the simulated device (DESIGN §7 "Capture" as
built). `transport.capture` (`⇧R`, the Transport menu, the palette) puts what the armed
tracks played in the last `capture_minutes` (default 5) on them as takes, one undo step.
The rings live on the recorder's worker, not the audio thread: it copies each armed
track's channels out of the input buffers it already takes, so the callback does no more
than before. A ring is made when a track is armed (or the input opens) and dropped when it
is disarmed: 4 bytes a frame a channel, 11.5 MB a minute for a mono track at 48 kHz, so
57.6 MB mono and 115.2 MB stereo for five minutes, the pages taken only as it fills. Where
the transport was is noted per buffer from the output's syncs (the processor now also
sends one where a loop goes round inside a buffer), so a stretch is placed to the frame;
what is played while stopped lands at the window's playhead, which the engine is told of
(a seek would reset every fx). Tests: sample-exact against the simulated input over a wrap of the ring, stopped,
playing, per loop pass, armed part-way, a lost input, a recording left out, no allocation
on the audio thread, and `⇧R` in the window. *Decision:* in memory rather than spilled to
a temp file as ARCHITECTURE §7 says: five minutes of a few tracks fits, and nothing is
written until asked for.

**Known gaps (capture)**: (MIDI is captured since M5.) A change of the input's rate or
channel count, or of `capture_minutes`, drops what was held; so does disarming. Stretches
are not trimmed of silence, so a long wait with the transport stopped comes back as a long
take. The files are written on the window's thread when asked for (five minutes of stereo is
about 115 MB, a short stall).
Capturing is refused while recording.

**Needs trying by hand (capture)**: on a real device (the Helix, a microphone): that a
captured take lines up with what was heard as a recording does, with the measured round
trip; how long the write stalls the window with several armed tracks; whether takes for
what was played while stopped are wanted or mostly noise.

**Done: transients, even out, reverse (D-8, D-11, D-13).** `moody-analysis` finds onsets
(spectral flux in decibels, placed on the attack in the waveform) and loudness steps per
file, in the background, cached by content hash beside the peaks; tests on synthesized
clicks, decaying sines, noise bursts, quiet hits after loud ones, close hits, a held
vibrato tone and a kick/snare/hat pattern under noise find every hit within 0.25 ms and
nothing else. Sensitivity per item is applied at display time. `⌥T` shows markers, `Tab`
/ `⇧Tab` step through them, drags and trims snap to them when shown, *Split items at
transients* cuts at them; `moody_core::transients::of_item` is what quantize (D-9) and
edit groups (D-7) start from. *Even out item levels* (median of gated loudness as heard,
strength %). *Reverse items* (`⌥R`): a flag the engine plays by reading the stretch
backwards from memory (no allocation, renders and freeze included; the freeze key
changes with it); waveform drawn back to front; trims, splits, glue and comps keep what
is heard in place. All in the Item menu, the item context menu and the palette.

**Known gaps (transients, levels, reverse)**: a reversed item shows no transients; a
file is analysed on load whether or not transients are wanted, at normal priority; the
markers' "too dense" rule is an average, so a close flam can draw two lines a few points
apart; the markers are not drawn while the analysis is pending and nothing says it is;
the sensitivity has no control on the item, only the action; loudness is measured from
the file, not through the track's fx; the reversed-reverb macro is not shipped (see
render in place).

**Needs trying by ear and by hand (transients, levels, reverse)**: the detector on real
multi-mic drum takes (bleed in the overheads and room mics), on picked and strummed
guitar and on bass; whether 60 % is the right default; Tab with a trackpad user's habits;
reversed items heard across a split or a comp boundary; evening out scratch vocals by ear.

**Done: the M4 features together.** Each pair that meets was read on both sides and has a
test where it meets (`moody-ui` `tests/it/window/seams.rs`, `moody-core` `tests/it/document.rs`
with a project written by the model before M4, and tests beside each feature's own). Fixed:
range operations cut reversed items from the wrong end (heard after a delete, cut, paste
or duplicate across one); a macro that failed after Copy or Cut time kept the new copy;
`Tab` stepped to hidden tracks' transients; Backspace deleted picked automation points of a
track hidden since; an automated fx parameter glided from the fx's own value at every start
of playback and of a render (a section's render from inside a curve began off it); the
real window's `⌘X`/`⌘C`/`⌘V` arrive as clipboard events, which the timeline dropped; the
range keys said nothing with no range or nothing copied; the action's message was pushed
off the right of a full status line; a track with takes had no mode control. The status
line says how many hidden tracks a time edit changed. A test holds that no two built-in
keys share a chord (`⌃1`…`⌃9` against `⌘1`/`⌘3` off macOS is the known exception) and
the visibility sets have a group of their own in the View menu.

**Known gaps (the M4 features together)**: `⌘V` sends nothing in the real window when the
system clipboard holds neither text nor an image (egui turns it into a paste of what is
there), so *Paste time* is then only in the Edit menu and the palette. On a full status line
the standing state is cut with "…", which can hide the capture held and the undo title. A
built-in's automated parameter follows a moving curve within its 20 ms glide, so a section
rendered from inside a moving curve meets the song's render only after about 0.2 s. A
frozen track's fader lanes are ramped on a grid the live chain shifts by its latency
(differences under −80 dB at corners of a curve).

**Needs trying by hand (the M4 features together)**: `⌘X`, `⌘C`, `⌘V` in the real window
with text and with nothing on the system clipboard, and in a track name being typed.
**Done: edit groups (D-7)** (DESIGN §8 "Edit groups", as built). Groups of tracks by id in
the composition, saved and undoable: `⌘G` on the selected tracks or a folder makes,
extends or dissolves one; take out, rename; tracks recorded or captured together became
one in the Record step (setting `group_recorded`; gone since M6, where a folder's switch
says it). A bar down the left edge of the
headers shows them, hollow while `⇧⌘G` suspends all groups (view state; the status line
says so). Every action is declared locked by selection, by tracks or by its id arguments,
or free (a test keeps the list complete); a locked edit reaches the counterparts (same
lane place, same start and length within 1 µs) and is checked afterwards, so an edit one
track cannot follow (a trim past its file, a frozen track, something that does not line
up) is refused as a whole, naming the track. Gain and comp level stay per track. Proved
by a seeded run of 900 edits on a kit with takes (move, trim, split, slip, fades, delete,
duplicate, glue, mute, reverse, gain, comp swipes, take moves, with undo and redo) after
which every track's items and comps are the same to the bit, and by an engine render of
two grouped tracks of one noise file in opposite polarity that stays below 10⁻⁶ after 200
edits while one sample of slip makes it loud. Window tests: drag, drag across rows, trim
and fade handles, the Split tool, a comp swipe on one track's take, a click selecting the
counterparts, suspended drag, the refusal said.

**Known gaps (edit groups)**: the mixer shows no group; there is no "group of the selected
item" selection of tracks; a group made by hand is not a folder's property, so moving
tracks out of a folder keeps them grouped (a folder edited as one, M6, is the other way);
items stacked exactly on each other (a copy dropped on its original) on several tracks
are paired by what they play and how, and an edit there may be refused where it would be
safe; *Split items at transients* asks for the transients of every item reached, though
it cuts by the selected one's; `crossfade.set` and the item context menu's actions work
through the same locks, but the crossfade handles are tested in the core only; automation
of the tracks follows their items as each track's setting has it, which can differ; a
click track can be grouped (a slip there is refused, naming it).

**Needs trying by hand (edit groups)**: a real multi-mic drum take (kick in and out,
snare top and bottom, hats, toms, overheads, room) tightened end to end: whether the
refusals come where they make sense and read well, whether the bar reads as a group at
a glance beside the tracks' colour bars, whether `⇧⌘G` is found and remembered; the
reach of a click on a counterpart while other things are selected; by ear, a comp swipe
and crossfades across the kit (the snare's bleed in the overheads stays in phase).
**Done: render in place (D-12)**, on the simulated device and test plug-ins only (DESIGN
§8 "As built (D-12)"). `item.render_in_place` renders what a track plays over its selected
items, run by run, through its polarity and own fx chain (with their automation) and a
tail of up to 10 s cut where it falls below −140 dB, in the background with the plug-ins'
render instances (`moody_engine::inplace`, `moody_ui::inplace`); the result is a new take
lane "Rendered" the comp plays with no crossfade at its edges, the original kept on a take
of its own, one undo step per track (`moody_core::add_rendered`). A tail that rings over
the next thing on the track takes it in and renders again. *Decision:* a rendered item is
flagged and played after the track's fx (`PlanTrack::post`, read as late as the chain's
latency, mono kept mono), so nothing is processed twice and nothing depends on the user
bypassing anything. Files go to `audio/`, named after the item or track. Progress and
cancel in the `F` button and `inplace.cancel`; a track changed meanwhile gets nothing and
the files go. Tests: the song renders the same before and after, within 2·10⁻⁶, with a
reverb (tail), a compressor with an EQ and reverb (and a later item left alone), a
reversed item, an automated utility, a mono track, a tail taking in the next item, and a
render rendered again (`moody-engine` `inplace.rs`); playback on the simulated device the
same within 10⁻⁶ through the CLAP and the VST3 test gain with 300 samples of latency
(`moody-plugins`); the take's lanes, comp, flag, file and undo (`moody-core`); and in the
window, the take, the comp, the sound, undo, the menus, a cancel from the `F` button
leaving no file, and an edit meanwhile discarding the render (`moody-ui` `inplace.rs`).

**Known gaps (render in place)**: the reversed-reverb swell is not shipped as a macro: a
macro cannot wait for a background render, and the swell needs the result moved earlier by
its tail (see DESIGN). A run starts its fx afresh: a compressor or limiter that heard an
earlier item's tail ringing into the run sounds slightly different there; where a run
starts or ends at a split from its neighbour, the neighbour now gets the 1.5 ms anti-click
ramp at that edge. A plug-in's settings changed while it renders are not noticed (as with
freeze). Several tracks are separate undo steps. The progress fill shows nothing while the
render's plug-in instances are still being made. The rendered item cannot be told to play
through the fx again (no action to clear the flag). A rendered file undone stays in
`audio/` as a recording does. A track of an edit group at work is refused (its lanes
would come apart from the group's): a group's tracks cannot be rendered together into
takes that line up.

**Needs trying by ear (render in place)**: a real reverb and delay plug-in's offline mode
and tail; that the comp switching at the render's edges with no crossfade never clicks on
real material; a long run on a heavy session (time, the `F` button's progress).

## M5 — MIDI and time

*Program drums, play synths, drive the pedal, fix timing.*

MIDI recording and editors, drum maps, device maps and named CC lanes, hardware MIDI out,
MIDI export, warp markers and stretch, transient quantize, align to track.

Requirements: C-7, D-9, D-10, I-1…I-7, N-6, O-7.

**Status.** Everything M5 names is built and tested without a device: MIDI items, instrument
tracks and instruments hosted in CLAP and VST3, MIDI input, thru, recording and capture; the
Editor (piano roll, drum grid, drum maps); comping MIDI; MIDI to hardware ports, device maps
and controller lanes; warp markers, the Stretch tool, quantize transients and align to
track; MIDI files out of the Render panel, `moody render` and the export actions, and in by
drop. A pass over where these six pieces meet each other and M4 is below ("The seams of
M5"). **Little of it has been tried on a real device, with a real keyboard, on the Helix, or
by ear**: nearly every claim rests on the simulated ports and device, the workspace's own
test plug-ins and offline renders; each feature lists what needs hands and ears. Tried by
hand since (2026-11-18): EZdrummer 3 as an instrument, the drags in the Editor, and stretch
quality by ear (decent enough for now). Not tried: loop recording, real keyboards and MIDI
out. Not shipped: a device map for the Helix (its numbers could not be checked here;
"Example pedal" shows the format); Signalsmith Stretch (the stretcher is Moody's own WSOLA
behind a `Stretcher` trait, see the decision under warp markers); MIDI clock, MMC and MTC;
an audio editor; controller data of items drawn or edited anywhere.

### The MIDI foundation (I-1 without its editor)

**Done**: MIDI items in the model (notes and controller events in ticks of 960 to the
quarter, a line of text each in the document; content owned per item, copy on write),
every item action on them or refused in words, the note actions the editors will call
(add, select, delete, move, resize, velocity, quantize with strength, transpose), the
Draw tool's empty MIDI item; instrument tracks (*Add instrument track*, a track's MIDI
input on its header); instruments hosted in CLAP (notes as CLAP notes or MIDI by the note
port's dialect, controllers as MIDI) and VST3 (note events on the event bus, controllers
through `IMidiMapping` at the block's start), and both told the transport (CLAP's
transport event; VST3's process context, which had none); sample-accurate delivery with
no hanging notes on stop, seek, loop, mute or swap, controllers and programs chased;
freeze and render in place through the instrument; MIDI ports through `midir` and
simulated ones; thru to armed instruments; recording (compensated for the output latency,
pre-roll hidden, takes) and capture of MIDI; notes drawn in the timeline; the Audio
panel's MIDI ports; the scan tells instruments from effects and the fx chooser shows them
as a group of their own.

**Known gaps (foundation)**: notes are not drawn while they are recorded; live MIDI is
played at the start of the next block (up to a buffer late) rather than at its time; a
VST3 instrument gets controllers once a block and no program changes; poly aftertouch and
sysex are dropped; the capture line of the status line counts MIDI only while an audio
input is open; a stretch of captured MIDI starts at its first message, not where its run
began. (The piano roll, controller lanes, device maps, MIDI out, export and MIDI comping,
which this piece left open, are the entries below.)

**Needs trying by hand**: real keyboards and controllers through CoreMIDI (that `midir`'s
timestamps share the host clock with the audio device's, which placement relies on; a
time over a second off is taken as "now"); more real instruments than EZdrummer 3, which
works (tried by hand, 2026-11-18): CLAP and VST3 synths and samplers, their dialects, VST3
event buses, `IMidiMapping`, program changes; the feel of
playing through thru at the buffer sizes used, and whether recorded notes land where they
were played by ear; ports plugged in while running (listed again once a second).

### The MIDI editors (I-1's piano roll, I-2, I-3)

**Done**: the Editor in the lower zone (`⌘2`, the View menu, a double click on a MIDI
item), fitted to the item on opening: a piano roll (keyboard, ruler on the project's
grid, notes shaded by velocity, the playhead paging, the item's edges with hidden notes
faint) and a drum grid for tracks that name a drum map (rows named by the map, hits as
diamonds); Select (click, `⇧`/`⌘`, rubber band, move in time and pitch with snap, `⌥`
copy, resize either end, a label of pitch and position while dragging), Draw (a note a
grid step long, or as long as dragged; in the grid, toggling and painting hits), Erase,
Split; `⇧` double-click (I-3); the velocity lane; keys (delete, nudge by grid or bar,
semitone or octave, `⌘A`, `Q` at the head's strength); zoom and scroll as the timeline's,
rows whole. Drum maps as `drum-maps/*.toml` with General MIDI built in, chosen per track
(saved, undoable), problems reported with their line. New actions *Copy notes*, *Split
notes*, *Add notes*, *Set the drum map*. Tests: the actions and the track's map in
`moody-core`; map parsing in `moody-ui`; a window test for each gesture, key and tool in
both views, the undo steps, opening by `⌘2` and double click, map rows from a file and a
broken one reported, and the zone kept at its least height with 256 notes.

**Known gaps (editors)**: one item at a time; no audio editor (built since, see M7); velocity bars of notes that
start together stand on one another (the tallest shows, the selected ones over the rest);
the Editor's view is not linked to the timeline's and is not kept in the view file; its keys
are not listed with the palette's shortcuts (which show the timeline's); no step input, no
controller lanes in the editor; a drag that would put a note past the item's start keeps it
there hidden rather than refusing.

**Needs trying by hand (editors)**: the feel of dragging and drawing notes with a
trackpad and a mouse, wheel and pinch zoom in the editor (the timeline's ⌘-release
swallow is not copied), whether a 10-point row and the head's buttons suit real parts,
editing while playing through a real instrument (heard at the next plan swap), and
drum maps for real kits.

### Comping MIDI (C-7)

**Done** (DESIGN §10 "Comping MIDI", as built). An audit of every take
and comp action on MIDI takes, then the fixes. What a track plays of its MIDI is defined
once (`moody_model::Track::played_midi`, with `Played::range` for a stretch of it) and read
by the engine's plan, *Flatten comp*, the window and the export. At a comp boundary a
held note ends on the boundary, the crossfade's length is the pickup window for a note
played early in the incoming take, controllers, bend, pressure and program are chased
into the incoming take's state (a pedal down on both sides is lifted and pressed again),
a comp's level is velocity and its fades are refused in words, and *Flatten comp* leaves
one item that renders to the same samples. Edit groups of MIDI and audio tracks are
comped as one. Capture ends a note held across a loop point with its pass. Before this the
foundation cut MIDI pieces as audio (half a crossfade past the boundary: notes of both
takes overlapped for 10 ms, a note of the outgoing take could start after the boundary,
nothing was chased), flattened a MIDI comp into overlapping pieces that did not sound the
same, took a comp fade on MIDI takes that was never heard, refused an item fade in a
group of MIDI and audio tracks, and handed captured loop passes out by position, not by
when they were played. Tests: `moody-model`
(the comp's stream, a range of it, audition, recorded over), `moody-core` (one per action
on MIDI takes with its undo; the group of a trigger and a mic), `moody-engine` (renders
through the test instrument: note-offs and onsets on the boundary's frame, the pickup
window, the chase, the pedal, the program; flatten sample for sample, with takes off the
grid and boundaries anywhere; three seeded runs of thirty random comp edits, each step
flattened and compared to the sample with no note left sounding; the loop point),
`moody-ui` (swipe, boundary drag, the take buttons, move and copy among rows, the comp's
level and corners, the mixed group; the look in both themes).

**Known gaps (comping MIDI)**: comps are gone since "Takes as lanes, no comps" (M2), and
with them the gaps of a comp's handles, fades and main lane; what is left holds at a cut
between lanes (DESIGN §10). Notes are not chased at a cut (a pad held from before the cut
in the incoming take is not sounded; the pickup window reaches back only to the incoming
item's start, or 20 ms). Where there are cuts, MIDI plays on the project's ticks, up to
half a tick from where its item has it. Poly aftertouch is not chased (it is dropped at
input).

**Done: four fixes to takes and comps, from a review by reading** (each with a test that
failed first):
- A `.mid` across a comp boundary holds what plays there: the export reads
  `Track::played_midi` as the plan does (the note picked up on the boundary, the chased
  controllers, the pedal lifted and pressed again), where it had its own reading of the
  pieces from before C-7. The range is still cut in ticks by the export itself.
- A half of a split comp that is moved takes what of the comp's ranges lay within it and
  no more (`comp::ride` cut a range by its midpoint and lost up to half of what a half
  played). The split itself stores no cut: the range runs on over the take's audio.
- *Flatten comp*, and any other way a track loses its takes, works the comp's level and
  fades into a main-lane item that played whole inside the comp too (it came out 6 dB
  louder under a comp at −6 dB, and the fade out went onto the take before it).
- A change of tempo leaves a comp range over an absolute take where it is (it went with
  the beats while its audio stayed, so another stretch of the take was heard, or none).
- The main lane plays through a comp whose edge is a rounding error from a comp boundary
  (the test for it had no tolerance where the cut at the edge has one).

**Known gaps (takes and comps, from the same review)**: the fades of a comp are gone with
the comps (`comp::clip` and the main lane no longer exist). Not checked again with lanes:
whether a tempo change moves a cut in a *musical* audio take by its beat while the audio
under it is not stretched, so that another stretch of the take is heard.

**Needs trying by ear (comping MIDI)**: whether 20 ms is the right default window for a
real player's early notes, and whether a picked-up chord played from the boundary sounds
right on a sampled piano; the pedal lifted and pressed again at a boundary on instruments
with slow releases or half-pedalling; the resets (expression to 127, modulation to 0) on
real synths and on the Helix; comping a played part by ear against audio takes in a
group.

### Hardware MIDI out, device maps, controller lanes (I-4, I-5, I-6)

**Done** (DESIGN §10, as
built). A track plays to a port and channel in place of its instrument (header menu, strip
output row, `track.set_midi_output`), thru included; messages are stamped with the time the
listener hears them (buffer time, output latency, mix latency) and sent from a thread of
their own, since `midir` 0.11 sends only at once; note-offs on stop, seek, loop, mute,
swap and when a track leaves its port; controllers, bend, pressure and the program chased
on start, seek and loop, bank and program first. Device maps in `device-maps/*.toml`
(controllers with kinds, ranges and value labels, programs with banks, a channel), read
live, problems with their lines on the status line, unknown tables passed over; Moody's
own "General MIDI controllers" and "Example pedal". Controller lanes are track automation
lanes of a CC, the bend, the pressure or the program: named from the map, renamed, chosen
by name, stepped ones and programs drawn as named blocks, continuous ones as curves thinned
to at most a message per 5 ms with no repeats; ranges and section moves carry them. Tests:
`moody-engine` (`midi_out`: exact bytes and times of notes, CC, bend, a program with its
bank on the port's channel; output and mix latency; the chorus chased; a loop chased back;
note-offs on stop, seek, mute, leaving the port and another channel; 148 messages for a
sweep; automation off; an offline render silent; the simulated output's thru and song; a
missing port; a CC lane on an instrument), `moody-core` (`controllers`: port, channel and
map each one undo step and refused in words; lanes named and scaled from a map, held to
labelled values, renamed; the map's labels and program values; a section moved and a
range cut and pasted carry the pedal's changes; the document round trip), `moody-ui`
(`controllers`: the header menu's port, channel and map; a lane chosen by name and drawn
as named blocks with positions through the layout; a program lane; renaming; a curve's
value while dragged; a map file with mistakes; the strip's row and the freeze refusal; a
song's lanes under its sections; the parser's own maps).

**Known gaps (MIDI out, maps, lanes)**: the controller events inside MIDI items are not
drawn or edited in lanes (the editors' business); no per-lane channel (a lane plays on the
output's channel, or the first for an instrument); toggles step through every value
between off and on rather than snapping; device maps are the user's, none per project;
no Helix map is shipped (its numbers could not be checked offline); the strip's output
row cuts a long port name; outside macOS a message leaves when it reaches the sending
thread, up to a buffer early; a ring of 8 192 messages from the audio thread drops what
does not fit; MIDI clock, MMC and MTC are not built (not in M5).

**Needs trying by hand (MIDI out)**: the Helix (or any pedal) on a real port: does it
switch presets and snapshots on the beat as heard, at the buffer sizes used, and what
jitter the thread and USB really give; hot-plugging the pedal while a song plays (listed
again once a second, opened again, the status line while it is gone); whether the pedal
wants the program before or after its snapshot CC when both fall on one beat (Moody sends
the program first); a real synth on a port, notes and bends.

**This completes the live-rig use case: click, stems and pedal automation from one project.**

### Warp markers, quantize transients, align to track (D-10, D-9, O-7)

**Done: warp markers and stretch (D-10)** (DESIGN §8 "Stretch", as built). Markers on audio
items in their unwarped frame, saved only when set; the Stretch tool (`8`): edges stretch
the whole item with its ratio shown, a click adds a marker (on a shown transient), a drag
moves one or adds and moves one, `⌥`-click removes one; *Set stretch ratio*, *Clear warp*;
markers drawn as accent lines with a foot, the waveform drawn through the map.
*Decision:* the stretcher is Moody's own WSOLA in `moody-dsp` behind a `Stretcher` trait,
not Signalsmith Stretch: the crate is not in the offline registry here, it would need a C++
build and a new dependency (CLAUDE.md asks first), and a streaming stretcher gives
different samples depending on where playback started. Grains are planned when the plan is
compiled (about 4 ms per second of audio, release build), cached between compiles, and
played statelessly (two grains per sample: about 0.03 % of a core per mono stream at
48 kHz on equal rates), with no latency and no allocation on the audio thread; one setting
for playback and renders. An unstretched map is not stretched: bit-identical. Tests:
`moody-dsp` (unity to the bit, pitch kept within 0.2 % at ×0.5…×2 for 110 Hz–2 kHz with the
level within 1 dB, attacks placed within 2 samples and played once, exact lengths, stereo
sharing one plan, no seam where the ratio changes, the same grains for any part asked for),
`moody-model` (map and inverse, split, trim, move, saved, refused when it does not rise),
`moody-engine` (unwarped and slip-only maps null to the bit, pitch on 48 kHz and 44.1 kHz
sources, split halves and a render from the middle equal the whole to the bit, reversed is
the forward render backwards to the bit, grouped tracks in opposite polarity cancel to 0,
a warped grouped track freezes to within 10⁻⁵ of live), `moody-core` (the actions, limits,
undo, group), `moody-ui` (edge drag with the ratio text, click, marker drag, body drag,
`⌥`-click, the waveform through the map, the menus).

**Done: quantize transients (D-9)** (DESIGN §8 "Transients", as built). Warp markers at the
hits, toward a grid of a note value or a reference track's hits, strength %, maximum
shift (hits beyond it held); in an edit group decided once from the hits of all members
and the same map put on all. Tests: synthetic hits with known offsets land within 0.5 ms of
the grid at 100 %, halfway at 50 %, beyond the maximum stay; a reference track; a kit whose
room mic hears each hit 3 ms late gets the same map and keeps its 3 ms; an engine render of
a drum pattern has its onsets within 0.5 ms of the grid; two grouped tracks in opposite
polarity still cancel to 0 after a quantize; the palette in the window.

**Done: align timing to track (O-7)** (DESIGN §16, as built). The offset most hits agree on,
to the sample on a copy of the same audio, then each hit pulled onto its partner with a
marker (up to 20 ms, `local` on by default). Tests: a copy 1 234 samples late found within
half a sample; wobbling hits pulled within 0.5 ms; a stray hit does not pull the offset; a
group moves together; its own track and a track with nothing refused.

**Done: the stretcher retuned (2026-12-21)**. Measured on Beer's guitar takes, a drum
render and a band recording, the stretcher's own attack finder missed most hits (5 of the 16
transients of a low guitar, 1 of 42 in 8 s of the band), and its ±6 ms search was too short
for a guitar tuned down to A. Now: the transients of `moody-analysis` (found a chunk at a
time by the engine, kept between plans, and the same for the halves of a split), grains of
40 ms, a search of ±12 ms with a pull towards the map, and the first 20 ms after an attack at
the source's speed. At ×1.25 the spectrum is 20 to 35 % nearer the source's on guitar, drums
and band, and a synthetic bass wobbles by 0.05 dB (was 4.2); speech is about 10 % further
off.

**Done: stretched as a voice or as held chords (2026-12-22)**. A phase vocoder between the
attacks (`moody-dsp` `vocoder.rs`, `item.stretch_as_…`; DESIGN has how). Over ×1.1 to ×1.6, a
synthetic held chord wobbles by 0.4 dB (3.9 in grains) and a sung line's spectrum is half as
far from the source's; speech is a third nearer over short frames. Strums, a low guitar and
a mix are about as in grains, their attacks a little softer: *any sound* stays the default.
Making it takes 30 to 40 ms a second of sound on two cores, so a five-minute take first
stretched so is heard after about ten seconds (as it was before, meanwhile).

**Known gaps (warp, quantize, align)**: stretched as any sound, polyphonic material
stretched far from 1 can warble (stretch it as held chords), and a strong slow-down (toward ×2) can let a little of an
attack sound early through the grain before a marker; a marker inside a held tone may make
one small phase step there. A plan is made on the thread that compiles the plan: the first
compile after a warp edit of a long item takes a moment (about a quarter second for a
minute). Edit-group counterparts share a plan only when their files have the same rate.
Trim limits use the map's extrapolation past its outer markers, so a warped item can be
trimmed out to where it plays the source's ends at the outer speed. Snap to warp markers
is not offered, and markers have no context menu of their own (the palette and `⌥`-click
remove them). A render from a time between samples hears a grain weight a fraction of a
sample off (under −60 dB). Align uses hits, not waveforms, so its accuracy is the transient
detector's (within a sample on identical audio, within 0.25 ms on test material); it
finds one offset per item, not drift. Freeze and render in place keys do not include the
group's other tracks, whose maps change with the frozen one's anyway (group lock).

**Needs trying by ear (warp, quantize, align)**: stretch quality was found decent enough
for now (by ear, 2026-11-18) and is to come back to later. Not gone through one by one: real
drums (multi-mic kits quantized with the group, bleed in the overheads and room), picked
and strummed guitars, bass, and vocals, at small ratios (quantize, ±5 %) and large
(×0.5, ×2); whether 24 ms grains are the right size; marker drags with a trackpad;
whether quantize defaults (16ths, 100 %, 50 ms) and align defaults suit real takes; a DI
lined up with its amp mic.

### MIDI files (I-7, N-6)

**Done** (DESIGN §13 "MIDI files", §10).
A Standard MIDI File writer and reader in `moody-model` (no dependency): format 1, 960 PPQ,
no running status written (read), note-offs with release velocity, the conductor with
tempo (ramps as steps), signatures, section and marker names. A `.mid` holds what plays
(comps, windows, mutes, gain as velocity, overlaps), a range cut and rebased with its
controllers chased. The render's *MIDI* setting (no, also, only; presets, `--midi`); a
track playing to hardware with no instrument writes its `.mid` and no audio; names,
numbering and N-8 as for audio. *Export MIDI of the selected tracks…* and *…of the
project…* with the system's chooser. A `.mid` dropped on the window imports as MIDI
items; *Import…* in the File menu brings audio and `.mid` files in from the chooser at the
playhead, as a drop does. While files are dragged over the timeline, a ghost of each item,
and of each new track's row, shows where they would land; the pointer is asked of the
system then, as winit reports no pointer moves during a drag from the Finder. A file with
a tempo map of its own is asked about, onto a bar line: its map overwriting the project's
from there on, in the import's undo step, or the project's kept (a project still on the
tempo map it was made with, with nothing after the place, takes the file's unasked; a
signature inside a bar goes to the nearest bar line, as in Reaper); and where the project goes
on after the place, it can be inserted as new time instead (whole bars or its exact
length; D-5's splice with the file's tempo slice), several files one after the other: a
setlist built from exported songs. Tests: byte-exact files written out by hand (header, conductor, a note, the order at
a tick, bank before program, VLQ edges 0/127/128/16383/16384…), a song through a file and
back, files of other programs (running status, velocity-0 offs, format 0, another PPQ),
what a track exports against what the test instrument hears (windows, trims, mutes, gain,
overlap, a comp across takes), a range with chased controllers, rebased ticks and its own
tempo map, a ramp's steps keeping its time, a structural walk of a rendered file, the
names (`.mid` beside `.wav`, hardware alone, taken, twice), the window's panel, export
actions and drop, the same bytes from the window and `moody render`, the zone at its least.

**Known gaps (MIDI files)**: a note held across a range's start is not in the range's
file (as playback does not chase notes); a range starting mid-bar puts the file's bars
off the song's; signatures with a beat unit that is not a power of two are rounded up to
one; the device map's names are not written (a file has numbers); a track that takes MIDI
with only an effect plug-in in its chain and no port counts as having an instrument and
renders silence as audio (one that plays to a port writes its `.mid` alone, whatever is in
its chain); a song of controller lanes and nothing else has no length, so *Song* refuses
it as empty (a range or a section works); a continuous controller lane is written as
playback sends it, a message every 5 ms where it moves; where an item's controller event
and a lane set the same controller on the same tick the file has the lane's alone (on the
port the item's is sent first and the lane's wins); the jobs list shows a `.mid` as
written, the reason it has no audio is said only in the names before the render.

**Needs trying by hand (MIDI files)**: open exported files in another DAW and in a
notation program (Logic, Reaper, MuseScore, Dorico): tempo changes and ramps, signatures,
markers, track names, programs with banks, and a section's file lining up when placed at
its bar; drag in `.mid` files from other programs (drum loops, General MIDI songs of
format 0 and 1); the chooser for *Export MIDI…*.

### The seams of M5

**Done**: a pass over where the six pieces of M5 meet each other and M4, a test at each
meeting point (`m5_seams` in `moody-core` and `moody-ui`, `strict` in `moody-plugins`,
and tests added to the engine's `midi`, `midi_out`, `midifile`, `freeze` and `ripple`).
What was wrong and is fixed:
- **A frozen or rendered-in-place instrument lost its controller lanes.** The freeze and
  the render in place kept only the lanes of fx parameters, so a bend, a CC or a program
  drawn as a lane was not in the file, the freeze's key did not see it change, and it
  could be edited on a frozen track. Lanes that are heard before the fader (fx parameters
  and messages to the instrument, `AutoTarget::in_chain`) are now in the file, in its key,
  and refused on a frozen track; so is giving a frozen track a hardware port.
- **Controller lanes were not in a `.mid`**, and a pedal track with lanes and no items
  had no `.mid` at all: the live rig's programs and snapshots could not be exported. They
  are written as playback sends them (chased at a range's start), a track that plays to a
  port writes every event on the port's channel, and counts as having no audio whatever
  is in its chain. The writer puts a program (with its bank) before the other controllers
  of its tick, as playback does; it wrote them after.
- **The Editor went on editing an item of a hidden track**, its keys changing notes out
  of sight: hiding a track takes its notes out of the selection, as it takes its items.
- **Several silent instrument tracks pushed the message off the status line**: one notice
  says how many ("3 tracks have no instrument: their MIDI is silent"), and one how many
  play to ports that are not there.
- **The Stretch tool did nothing on a take's row**: it now works on the take under it (a
  click adds a marker, a drag moves one), as Split, Glue, Erase and Mute do there.
- **A warp edit of a mic grouped with a MIDI trigger was refused with "only audio items
  have warp markers"**, though an audio item was edited: a refusal that comes from a
  counterpart now names its track and says how to go on (`⇧⌘G`).
- **A number in the document could read back one bit off** (`serde_json` without
  `float_roundtrip`): an item split at a hit or a warp marker saved and opened was not the
  same number. The document now reads back to the last bit.
- **The test plug-ins are strict about the host**, as real plug-ins are (Surge XT's
  effects logged the host asking for a note port that is not there, fixed in a8126ed with
  no test): both count an index out of bounds, a call on the wrong thread or in the wrong
  state (processing while not active or not started, setting up while active), events out
  of order, past their block or for a port or parameter that does not exist, and blocks
  that do not fit; every test of `moody-plugins` and every window test with plug-ins asks
  for none when it ends. The CLAP gains have the note-ports extension with no port, so
  the old bug fails the host's tests when put back. The host was found to behave everywhere
  else.
- **Three tests failed on a busy machine**: the scan's "hangs" timeout of 3 s (now 15 s,
  which only the bundle that hangs meets) and a count of frames for an offline render
  with its own instances (now a deadline for a render that hangs).

Found fine, with a test: every stretch, quantize and align action on a MIDI item or a
selection of MIDI and audio (refused in words, or the audio alone changed); note edits on
a frozen track (refused); the Editor through its item's deletion, split, glue, move to
another track, deleted time and undo, on a take of a comp (the comp plays the edit), and
its keys beside the palette's and a name's field and the other panels of the zone; a comp
of takes on a port track (the port gets what `played_midi` says, the chase at the
boundary, no note left); a tempo change and a solo elsewhere on a port track; a lane and
an item's event on one controller at one time (the item's, then the lane's, every time);
a banked program through duplicated, cut and pasted time and a copy of its track;
controller lanes following items; macros of the new actions; warped items across deleted,
cut, pasted and duplicated time and copied (to the sample outside the cut's ramp); a comp
across warped takes, one reversed, frozen and rendered in place (within 10⁻⁵ of live); an
audio and an instrument track recorded together (grouped, lined up, one undo step) and
captured together under an open Editor.

**Known gaps (seams)**: with only the MIDI item of a group of a trigger and its mics
selected, *Split at transients* is refused (notes have no transients; select a mic); warp,
stretch, quantize and align on a mic of such a group are refused whole (the notes cannot be
stretched with the audio): suspend the group. (In the Editor `⌘X`, `⌘C`, `⌘V`, `⌘D`, `S`,
`G` and `M` were the timeline's; they are the notes' now while notes are selected, and notes
have a mute: DESIGN §10.) Flattening (`item.flatten`) leaves muted notes out: it keeps what
is heard. Touch and latch write nothing to a controller lane (no control of the window sends
a controller); the modes are the track's and are not refused. Not covered by a test of its
own: a tempo change under a warped item with a musical timebase, section moves of warped
items (range operations are), the lower zone's grip while the Editor is switched for another
panel.

## M6 — Open it up

*Make it shareable and hackable.*

Comments, arrangements of sections (played, applied and rendered), JSON-RPC API, Lua scripting, MCP server with proposals,
remaining built-ins, AU hosting, FX chain and track templates, Windows and Linux polish.

Requirements: X-4, X-6 (rest), X-9, A-8, A-9, O-1…O-6, O-8, O-9.

Done before the arrangements: a project is one timeline (DESIGN §15), its tempo, sections,
master and tracks at the top of the document (format 5; older formats are not read).

### Arrangements (O-3, O-4, O-8, O-9)

**Done**: arrangements in the document, played, applied and rendered (DESIGN §15, *As
built* and *Rendered*).
- The model: `Arrangement`, a name and the sections played by id, in `ProjectProps`
  (written only when there are any, so no new format). `Arrangement::legs` gives the
  stretches it plays, entries that follow each other on the timeline as one.
- The core (`arrangements.rs`): the nine `arrangement.` actions; the entries of a section
  that is gone go at the end of every transaction, in its undo step; `apply` is a splice
  that empties the song and a paste for each stretch, one undo step.
- The engine: `Engine::set_route` takes the stretches and the processor jumps from the
  end of one to the start of the next on the frame, as a loop goes round, and stops after
  the last (`Cmd::Route`, `Cmd::Leg`); what the fx hold rings on, a held note ends.
- The window: Song menu, palette, a section's menu, the places on the sections' blocks
  and the bar at the top. Looked at in the rig: the blocks ("Intro 1", "Chorus 2·3", a
  pale "Outro") and the bar ("plays Live · 2 of 3").

- The render: `Range::Arrangement`, a column of the Render panel and a range of presets
  and `moody render`. A file of one carries its stretches (`Planned::route`) and the
  offline processor follows them as the transport does; `midifile::song_of_route` joins
  the `.mid` of each stretch. Looked at in the rig: the columns "Live" and "Radio edit"
  after the sections, and the name "… - Master - Live.wav" in what will be written.

- The Arrangement panel (`arrpanel.rs`, `Lower::Arrangement`, `⌘4`): the entries beside
  the sections, drags, counts, the row that chooses and applies. Entries repeat
  (`Entry::times`). Looked at in the rig: at rest with the entry that plays lit, a section
  dragged in with its line and its ghost, and the timeline chosen with its hint.

**Left**:
- The panel shows the arrangement that plays: one cannot be changed while another plays.
- Flattening into a new project, and steps to the next and previous entry (with set and
  show mode, M7).
- Recording while an arrangement plays: a take is made on the timeline as it lies.
- A track's latency compensation at a jump is the loop's: a track read behind the
  transport loses that much of the end of a stretch.

- A signature in an arrangement's `.mid` is written where its stretch begins, so after
  a stretch that is not whole bars the bar lines of another program are off from there.

**Needs trying by hand**: an arrangement's `.mid` opened in another DAW; how a jump sounds on real material (the listening pack has a
sine across one, `listen-arrangement/jump.wav`, beside the same cut with no fades), a
reverb's tail over a jump, whether "2·3" on a block is read at a glance, and the panel's drags (their feel, a list
longer than the zone under the wheel).

### Comments (O-1, O-2)

Designed on the design page (section *Comments*), built in its steps.

- Done (2026-11-26): the file and the model, and the actions (steps 1 and 2; DESIGN §14).
  `comments.jsonl` beside the document, a line for each thing that happened, read in the
  order of the lines' ids so that two files merge in either order; conversations on items,
  a track, a section, a bar or a stretch (ticks) or the song, following splits, glues and
  the range operations as lines of their own that undo writes back; `comment.add`,
  `.reply`, `.edit`, `.resolve`, `.reopen`, `.delete`, `.next`, `.previous`.
- Done (2026-11-26): pins on items and headers and the conversation at a pin (step 3; DESIGN
  §14): `⌥C` opens the field on what is selected, Enter sends, a click on a pin opens it with
  any tool, Resolve takes the pin away; your name in Settings; the lines appended as written.
- Done (2026-11-26): the Comments lane (step 4; DESIGN §14), a fifth global lane for the
  comments on a bar and on a stretch, with a section's pin at its end; a double click there
  opens a new one.
- Done (2026-11-26): the list (step 5; DESIGN §14), the Comments window (`⌘5`) with its
  filters, in the order of the song, a row going there; *Show or hide comments*; what was read
  kept in `.moody/`, the red dot on a pin and *N new* in the status line.
- Done (2026-11-26): a message's menu (edit, delete, and the conversation's delete) and the
  top bar's *Show or hide comments* (step 6; DESIGN §14).
- Done (2026-11-26): names in messages (step 7; DESIGN §14): `@` in the field lists who has
  written, a name is kept as its author's id, and a conversation that names you is new and
  says so in its row.
- Done (2026-11-26): the assistant's connections (step 8; DESIGN §16): Moody talks to models
  itself, local and hosted, in two formats, over `ureq`, the keys in the system's keychain
  (`keyring`); Settings › Assistant makes, tests and removes them.
- Done (2026-11-26): asking it (step 9; DESIGN §16): *@Moody* in a message asks the
  connection in use about what the conversation is on, sent as text with its analysis; a
  hosted connection asks first; the answer is a line by Moody, a failure is said and writes
  nothing.
- Done (2026-11-26): its tools and proposals (step 10; DESIGN §16): `describe`, `analyse`,
  `actions`, `propose`; a proposal is an action with its arguments, checked, shown under the
  answer with *Audition* (applied while it plays, then taken back) and *Apply* (one undo step,
  and a line saying who applied it).
- Done (2026-11-26): the ghost and `moody mcp` (step 11; DESIGN §16): a proposal is drawn in
  the lanes as it would leave them, worked out on a fork of the session; `moody mcp PROJECT`
  gives an assistant outside the same tools over MCP, with `conversations`, `reply` and
  `apply`. While the window has the project open it serves the calls on 127.0.0.1
  (`.moody/window.json`): the song as it is there, `apply` one undo step, and *@Moody* with no
  connection of the window's own says it waits for that client; with no window, `moody mcp`
  works on the files and `apply` saves. Not tried with a real client (Claude Code, Claude
  Desktop): the protocol is tested against the built binary and the window in the rig.

### From hands-on use

- Done: a settings window (A-13) at `⌘,`, over the main window as the palette is: the
  settings and the keys, searched, changed, bound, removed and put back to their defaults
  in place, each change written to `settings.toml` or `keymap.toml` and read back from it
  (DESIGN §12). Left: bindings with arguments and a `when` are still made in the file only;
  the window is not a window of the system's own, so it cannot be moved beside the project.
- Done: the settings window has places to go to by looking, in a column at its left: the
  settings in sections (*Appearance*, *Timeline*, *Recording*, *Files*), *Audio* (the
  devices, rate, buffer and measured latency of this machine, through the `audio.`
  commands), *Keys*, and *Project* (name, folder, sample rate with the new
  `project.set_rate`, master outputs: undo steps, saved with the project). The search goes
  across all of them (DESIGN §12). Left: per-project overrides of user settings are not
  decided; measuring latency from the window was not tried with real devices.
- Done: the settings window's search is strict (every word as typed, names before ids
  before explanations): "rate" finds 6 lines, not 67 keys. The status line is short: the
  output and the input a piece each, xruns only when there are any, `ui … ms` and
  `start … ms` gone from it; a click on either piece opens the settings window on *Audio*,
  whose new **Now** group tells the rest. The lower zone's Audio panel is gone and
  `audio.panel` opens the window on *Audio* (DESIGN §3, §12). Left: xruns were only seen
  from the simulated device; the pieces' hover and the level's movement want real hands
  and a real input.
- Done on macOS: *Settings…* in the application menu and a Help menu registered with the
  system for its menu search (A-14). The menus as built were read back from the running
  app. Tried by hand (2026-11-18): the Help menu and its search work. Other systems'
  menus are decided when their menu bars are.
- Done: projects from within the app (S-9…S-12, DESIGN §7 *Ideas*). *New project* (`⌘N`),
  *Open…* (`⌘O`) and *Open recent…* (`⌘⇧O`, the recent projects in the palette: type,
  Enter, open) in the File menu, each in place of the project open, which is saved first.
  The setting *A start without a project*: a new idea (the default), the project of last
  time, or the recent projects over a new idea. *Save* on an idea asks where to keep it and
  moves its folder there, undo steps and all, a name such as `affectionate-shannon`
  suggested; Cancel keeps it an idea, and every *Save*
  asks again until it has a place. Settled: "the projects of last time" is the one
  project, as a window holds one (several: M7). Left: the choosers (open and save panels)
  were not tried by hand, only their paths through `path` in the tests; nor a move across
  disks; an *Open recent* submenu in the menu bar is not there (the palette is).
- Project templates: *Save as template* keeps a project's set-up (tracks, routing, fx,
  tempo, sections; with or without its items, to settle) to start other songs from, and a
  new project can be started from one, in the File menu and in the start window of the
  entry above.
- Done: track presets (DESIGN §6), M6's "FX chain and track templates" as asked for by
  hand. A track's set-up (its fx with their settings, input, outputs, sends by the name of
  the track they go to, format, polarity, MIDI, maps, colour and name; not its items,
  automation, fader, pan or switches) saved under a name in `track-presets/` of the config
  folder, and put on a new track or in place of the selected tracks' set-up, one undo
  step. Left: a folder with its tracks as one preset (a kit); the name asked for when
  saving starts empty, not as the track's. Not tried: a third-party plug-in's state through
  a preset (the tests use the built-ins), and whether the commands are found where they
  are.
- Folder overview (DESIGN §6; not hurried): a folder's row shows blocks for the items of
  the tracks inside it, folded and open, each track a thin line in its colour. A block is
  a handle for the items under it: a click selects them, and a selected block has an
  item's handles for the tool in hand (trim, level and the rest, not fades), working on all the tracks
  inside. A folder's own items lie on top, a little lower, so the block behind stays in
  reach. In three steps: drawing only (done); select, move, copy and delete (done); the handles, split
  and the range selection (done).
- Done: a folder's tracks edited as one (D-7): a switch on the folder's header (also in its
  menu, the Track menu and the palette; an undo step, saved on the folder) makes the
  tracks inside it an edit group through the same code as a group made by hand, and
  arming one of them arms all, for a kit or for the dry input beside the pedal's output.
  A track is in the group of the nearest such folder above it; the folder comes before a
  group made by hand, which lets the track go and says so. The setting *Group tracks
  recorded together* and the grouping on record and capture are gone (DESIGN §8). Left:
  the mixer shows no group; arming together was not tried with a real device (the Helix's
  dry and processed inputs), nor whether the switch is found and read at a glance.
- Done: pan on the track itself, a small pan in the track's header that is the mixer
  strip's (DESIGN §3). Tried by hand (2026-11-18): the drag feels fine.
- Done: an `⌥`-drag of an fx in the mixer copies it with its settings to another strip or
  place in a chain (`fx.copy`, DESIGN §11). Not tried with third-party plug-ins.
- Done: a punch plays on past its end and keeps the input behind the take's right edge
  until it is stopped; `Space` stops and puts the playhead back, `Enter` stops in place
  (the setting `stop_returns` turns them round). Mono takes flatten to a mono file. The
  Editor follows a playhead that is moved or plays out of sight.
- Done: `⌥↑` / `⌥↓` move the track selection, and the selected tracks are armed (the
  setting `arm_selected`); `R` is its own track's alone and selects nothing (DESIGN §3).
  The arrows move hits along the rows of the drum grid. The header shows the channel
  format as one circle or two. Tried by hand (2026-11-18): `⌥↑` / `⌥↓` with the selected
  tracks armed work fine.
- Done: a double-click in the empty space under the last track, in the lanes or under
  the headers, adds a track at the bottom (DESIGN §3). Not tried by hand.
- A place for the project's own settings is in the settings window (*Project*); it holds
  little yet. Thought of, not decided: a folder for recordings relative to the project;
  bringing imports to a project's default format (but a project forces none today).
  Decided against for now: per-project overrides of the user's settings, and a panel of
  quick toggles (snap, click, ripple) as Reaper has: first see how far it gets without.
- A display of useful shortcuts for the place the pointer is in (A-15).
- The manual as a website (A-16). Needs a site generator: an install to agree on first.
  The guide on ducking will show what Moody still lacks for it.
- MIDI: stretching several selected notes (I-8) and velocity tools on a selection (I-9):
  done (DESIGN §10). The Stretch tool or `⌥` on a selected note's end stretches the
  selection; raise, lower, level and tilt are actions, `⌥↑`/`⌥↓`, and an `⌥`-drag in the
  velocity lane. Tried by hand (2026-11-18): the drags feel fine.
- The Editor, from trying it: a duplicate or a paste past the item's end lengthens the
  item; selected notes' velocity bars are drawn over the others; the item's ends are
  dragged in the Editor; the neighbouring items' notes are shown as ghosts (DESIGN §10).
  `⌘D` with notes selected still duplicates the item when the last press was outside
  the Editor: whether that should be so is open.
  Import and export of `.mid` are done (I-7, M5): export from the menu, import by drop or *Import…*.
- Done (2026-12-01): the sound of MPEG files imports, by drop or *Import…*: MP3 and MP2
  (`.mp3`, `.mp2`), MPEG-1 and MPEG-2 video (`.mpg`, `.vob`) and, on macOS only, MPEG-4 and
  QuickTime (`.mp4`, `.m4a`, `.mov`). The engine reads WAV only, so the file is converted to
  a 32-bit float WAV in the project's `audio/` (S-2), off the window's thread, and that is
  imported. MPEG audio is decoded by rusty_mp3, in the build already for MP3 renders; AAC
  by the system's decoder, as no AAC decoder of a licence Moody takes exists. Not there:
  AAC on Windows and Linux (Media Foundation would do on Windows), transport streams
  (`.ts`, `.mts`), AC-3 sound. Not tried by hand. Which kind a file is, its first bytes
  say (WhatsApp writes MPEG-4 or MP3 sound as `.mpeg`). `moody import-reaper` converts a
  `<SOURCE VIDEO` (and an MP3) the same way into the new project's `audio/`.

## M7 — Later

Pitch editing (D-15), plugin sandboxing, parallel and anticipative processing, set / show
mode built on arrangements, several projects open at once.

- Parallel processing (2026-12-08): tracks whose feeders are done run side by side on a
  pool of audio threads, the same to the bit as on one (ARCHITECTURE §7); renders too,
  on a pool of their own (`render::timing`: 48 tracks of EQ, compressor and reverb, 10 s,
  3.02 s on one thread, 1.65 s on two, 0.97 s on four). Measured in a Linux container only
  (four cores, `parallel::timing`, a song of 69 tracks of EQ, compressor and reverb on the
  simulated device): 2 130 to 2 260 µs a block of 256 frames on one thread, 620 to 670 µs
  on four, 3.4 times faster. Not yet on a Mac, nor at a small buffer on a real device.
- Anticipative processing (2026-12-08): the tracks nothing live reaches are rendered up to
  200 ms ahead into rings on a thread of their own, and the device's callback runs only
  what must answer at once (ARCHITECTURE §7): sends, faders, pans, mutes and meters, the
  buses and the master, and the tracks that are armed, heard, played live or have an fx
  window open. The same to the bit as every track live, through a loop, a route, a seek
  and an edit after the rings; an fx edit is heard within the horizon. A stop is heard at
  once by default, the tails of the fx rendered ahead cut; or, set so, it is made by the
  renderer where it has got to, heard up to the horizon late, and rings out as live to the
  bit. A track armed while playing goes live without a gap; a
  renderer that falls behind leaves its tracks silent and counts the misses
  (`Load::misses`). On the simulated device (`ahead::timing`, 69 tracks, 64 frames): 615 µs
  a callback with every track live, 76 µs with the rest rendered ahead. On by default on a
  real device, 200 ms ahead (2026-12-08); Settings › Audio has *Render ahead* (Off, 50,
  100, 200 ms) and *When playback stops* (Stop at once, Let effects ring out), this
  machine's. A reverb switched back in on a rendered track no longer sounds brighter than
  live: an fx switched in hears its input glide in (it rang with a step, which live was
  hidden by the sine's zero crossing). Not yet heard on a real device: whether a start or a
  seek waits noticeably for the first rendered blocks (50 ms at most), and how an edit to
  a rendered track's fx heard up to 200 ms late feels.

- Pitch editing (D-15): its tools are built, Moody's own, in `moody-dsp::pitch`
  (2026-11-25). `detect` reads a monophonic sound into a track, a frequency or unvoiced
  every few milliseconds with how sure it is: the YIN difference function, candidate
  periods with their probabilities, and one path through them over time with a voiced and
  an unvoiced state, as pYIN does (within 3 cents on sines and bright tones at 44.1, 48
  and 96 kHz, no octave errors with a weak or missing fundamental, silence and noise
  unvoiced; about 17 ms for a second at 48 kHz). `marks` puts one on every period's peak;
  `Psola` plans grains from the marks and a curve of semitones over time and plays them
  statelessly, as the stretcher does: the length and the formants stay, what is unvoiced
  is played as it is, and unshifted the sound comes back to the bit (±12 semitones within
  2 cents, a vibrato pulled flat within 3). The listening pack has a sung phrase shifted
  and pulled to its notes (`listen::a_sung_phrase_*`). The editor is built too
  (2026-11-25, DESIGN *Audio in the Editor*, design page section 16a): the Editor's Pitch
  view, the notes found from the track, tuned, cut, joined, stretched and moved in pitch and
  time. A formant shift of its own is heard (2026-11-26, design page section 16a, *A
  formant shift per note*): a seventh value of a note, ±12 semitones, a second curve that
  reads each grain faster or slower than it is laid, so that the envelope moves apart from
  the pitch (`pitch.set_notes`'s `formant`, `pitch.shift_formants`; the listening pack's
  `listen::a_sung_phrase_with_its_formants_moved`), set by a diamond under a selected note in
  the Pitch view. Left: better large shifts (past an octave PSOLA thins; a phase vocoder with the envelope kept
  would be the next shifter behind `Shifter`).

- Several projects open at once (asked for 2026-11-20): a window per project, so that one
  can be looked at, copied from or played beside another. Until then a window holds one
  project and *New project*, *Open…* and *Open recent…* take its place (M6); with this,
  the setting *A start without a project* can reopen all the projects of last time (S-10).

### Plug-ins in helper processes

A plug-in hosted in a process of its own, so that loading it, its editor and its crashes
stay out of Moody's window (the spike in `spikes/host` measured it; ARCHITECTURE §8). Built
in stages behind a switch, and since 2026-11-19 what the app does: each plug-in in a helper,
which is the app run again; `MOODY_PLUGIN_HOST=process` hosts in Moody's process as before.
What each stage says of the switch is how it was built:

- Stage 1, audio and loading: done. A CLAP or VST3 plug-in loads, plays
  (stereo and mono, bit for bit as in process), takes parameters, notes and the transport,
  restarts, and saves and restores its state through a `moody-host` of its own; Moody's
  process never loads its library, and a load holds no frame up. A helper that dies gives
  silence at once and is reported. Known gaps: no editor (stage 2, below);
  no reload after a crash (the slot is silent until it is removed and put back, or the
  project opened again, with the settings last stored); the helper's audio thread is not
  in the audio device's workgroup, so on a real device a plug-in in a helper runs slower
  than in process until that lands; a helper that hangs is silent but not reported;
  renders and freezes hosted in process (since done, below); macOS 14.4 and later only. Tried once
  outside the tests (2026-11-19): Helix Native (VST3), Surge XT Effects and Surge XT (CLAP)
  each loaded in a helper without a step of the load taking over 0.3 ms, with the
  parameters and the size of state they have in process; the two effects gave over 400
  blocks of noise the frames they give in process, bit for bit (the instrument was given
  no notes). Not tried: a real device (only the simulated one and tests), the app itself
  with the switch on, and whether three quarters of a block is the right patience.
- Stage 2, the editor: done. The editor opens in a window of the
  helper's, which clicking makes the active app (the spike's `app` mode, tried by hand on
  2026-11-19: typing in the editor's fields, Space passed on to the transport and hiding
  with Moody all worked there; a panel that takes keys without activating left both apps
  active at once and at times hid the editor on a click, and is not built). `Plugins` opens,
  places, remembers and closes it as it does one of its own; Space and the keys with ⌘ the
  plug-in does not use come back to Moody, which runs them through its keymap; the editors
  go off the screen once neither Moody nor a helper has been the active app for 150 ms.
  Helix Native's editor opened this way, off the screen, drew all of itself into a picture.
  Known gaps: a plug-in's own floating window is not hidden with the others; in-process
  editors still hide when a helper becomes active; the window's shortcuts run from an
  editor as if the timeline had the keys (a key that is the MIDI editor's alone does not).
  Tried by hand (2026-11-19) in the running app on a real device: the editor opens in
  front with the keyboard, typing goes to its fields, Space and the ⌘-shortcuts reach
  Moody, the editor hides with Moody and returns with it, two editors, full screen and the
  remembered place all work, and plug-ins sound as soon as each has loaded. Not tried:
  Moody's window fully covered by the other app when the editors are to go (the hide needs
  a frame of the window), and another Space.
- Stage 3, a helper that died or hangs: done. A plug-in whose
  helper dies is silent from the next block, the user is told once, and it is loaded again
  by itself in a new helper with the last settings Moody has of it, its slot showing as
  loading meanwhile and its editor opening again where it was. Moody keeps a copy of the
  state of every plug-in in a helper, asked for 0.3 s after its settings last changed (at
  the latest 2 s after they first did) and never waited for; a save while a helper is
  down writes that copy. A plug-in whose helper dies three times within a minute stays
  stopped until its slot is made again. A helper that lives but gives no block it was
  asked for, or whose main run loop does not turn, for 5 s is reported once as not
  responding, shown so on its slot and not killed; the report is taken back when it answers
  again (a helper answers while its plug-in sits in a dialog of its own). A load a helper
  has been at for 3 minutes is reported likewise and waited for: while it loads a helper
  cannot be told from one that hangs, and big sample instruments load for minutes. Known
  gaps: what changed in the 0.3 to 2 s before a death is lost (and all of a change that
  the plug-in never reports); a helper is asked whether it still answers only while the
  window draws, so a hang is noticed when the window next comes round, five seconds on; a
  plug-in that does not respond can only be got rid of by removing its slot. Not tried: a
  real plug-in crashing (the tests kill and stop the helpers of the test plug-ins), and how
  the messages read in the status line in the middle of work.
- Stage 4, the device's workgroup: done. While a real device
  plays, the audio thread of every helper is in that device's IO workgroup, follows when
  another device plays or the stream is opened again, and leaves when nothing plays; one
  loaded again after a death joins too. Moody's audio thread looks for a helper's answer
  for up to 200 µs before it sleeps. `MOODY_HOST_LOG=1` prints, about once a second, how
  hard the audio callback works and for each plug-in in a helper whether its thread is in
  the workgroup and what its blocks cost (the plug-in's work, the hop; mean and worst).
  Tried once by hand, without opening the device (2026-11-19): the default output
  device's workgroup was read, handed to a helper, joined by its audio thread and left
  again. Tried by hand on a real device (2026-11-19, the MacBook's speakers, 512 frames
  at 48 kHz): EZdrummer 3 and two Helix Native each in a helper, every helper's audio
  thread in the device's workgroup from its first line of the log; the hop 13 to 21 µs a
  block on average and never over 63 µs (a block is 10 667 µs), against work of about
  500 µs for EZdrummer and 1 000 to 1 500 µs for each Helix Native; no dropouts. Changing
  to Bluetooth headphones stopped playback, and Space played on. Against the same project
  in process (`MOODY_PLUGIN_HOST=process`), with the callback's mean taken a second at a
  time over the same two stretches of the song: 2 458 to 2 525 µs a block in process and
  2 568 to 2 620 in helpers in the first, about 3 710 and 3 760 in the second (34.8% and
  35.2% of the time). So three plug-ins in helpers cost 50 to 110 µs a block more, which is
  their three hops and half a percent of the block; the plug-ins work no slower there. No
  dropouts either way. Seen once in the helper run: a hop of 2 450 µs (a helper's thread
  woken late), which made the worst callback 5 475 µs against 4 207 in process; at 512
  frames nothing was heard of it, at 64 it would be a silent block. Not measured: a buffer
  of 64 frames (the spike: 87 µs in a helper against 86 in process for Helix Native, the hop
  about 10 µs), and how often a helper wakes that late.
- On by default: done (2026-11-19), after the trial above. The app runs itself as the
  helper (`moody --moody-host`), not a `moody-host` beside it, which an earlier build may
  have left there older than the app.
- Renders in helpers: done (2026-11-19). A render to files, a freeze, a flatten and a
  render in place make their instances in helpers when the project's are, and so does
  `moody render` (as `MOODY_PLUGIN_HOST` says); the render waits for every block, a helper
  that gives one nothing back fails the file instead of leaving a gap, and a cancel ends
  the helpers. Tried on a copy of a song of 2 min 6 s with EZdrummer 3 and two Helix
  Native (`moody render`, the master and four stems): 140.6 s in helpers against 137.5 s
  in process. In process the EZdrummer stem came out silent, twice; in helpers it has
  drums from the first second, none missing at the start (listened to, 2026-11-19). The guitar stem through Helix Native
  is not the same twice even in process (−60 dB RMS apart), and the helper's is as near
  (−102 dB). Not tried: a real plug-in that crashes mid-render.
- A render's files of a range in one pass: done (2026-11-19). The master and the stems
  that do not go through the master share one pass of the graph (ARCHITECTURE §7); the
  same song as above took 33 s instead of 140.6 s, its click stem byte for byte as before.
  EZdrummer 3 is not the same twice either (a stem of it alone rendered twice differs).
- A render that reuses the playing instances: done (2026-11-20). The render's own helpers
  of that song took 3.2 GB beside the playing ones (EZdrummer 3 2.0 GB, each Helix Native
  650 MB), more than some machines have to spare. So a render from the panel now borrows
  the instances that play (the row *Plug-ins*: *Reuse playing*, the default, or *Own
  copies*), and playback waits for it (DESIGN §13, ARCHITECTURE §8). Freeze, flatten and
  render in place still make their own. Tried in the window on a copy of that song (the
  simulated device): rendering the master, Moody and its helpers stayed at 3.29 GB with
  *Reuse playing* (three helpers), and went to 6.37 GB with *Own copies* (six). Found
  then: Helix Native reports a latency of 0 when it is first activated, and 16 samples
  only when it is activated again after it has played; it never says its latency
  changed. Its true latency is 16: through an empty preset (the template "New Preset"
  put into its state in place of the song's) it gives the sound back unchanged and 16
  samples late, to −145 dB. Not a preset still loading: activated after 6 s it still
  reports 0. So a reused instance is no longer told it renders offline, nor laid out
  again: it is not activated again, and renders as it plays. Tried again: the reused
  master and the own copies' agree to −51 dB past the first second (Helix in time with
  playback both ways), and the reused one has the kick and hi-hat at 0 that a freshly
  made EZdrummer 3 drops (in the own copies' render, and in `moody render`'s).
- A render waits for its own plug-ins to load their samples: done (2026-11-20). Neither
  EZdrummer 3 nor Helix Native uses VST3's `IProgress` (tried: neither calls it, nor asks
  what the host supports). Measured on a song of Kontakt 8 with a drum kit, the helper's
  memory every 50 ms beside a 2-second clip rendered from fresh instances started at
  different moments: its memory jumps to 1.1 GB while its state is set, then grows to
  1.97 GB in 0.45 s (2.2 s the first time, from disk) and holds still. Begun before that,
  the render had wrong hits (silence at once; from the third sixteenth on at 0.4 s); after
  it, it was the same as one begun 6 s later to −137 dB. Told it renders offline, Kontakt
  waits for part of the load, not all: begun at 0.15 s, the first hit was 6 dB down. Disk
  reads told nothing once the files were cached, and its CPU less clearly than its memory.
  So a render's own instance now waits until its helper's memory has held still for
  0.25 s (the setting
  *Settle before rendering*, `--settle` for `moody render`), a minute at most (DESIGN §13,
  ARCHITECTURE §8). `moody render` of that song: with no wait the first hit was silent once
  and 1 dB off the next time; with the wait two renders agree to −137 dB. EZdrummer 3 with
  no wait lost its first hit once in two renders; with it, never. Not measured: a cold load
  (`sudo purge` first), which only grows slower.
- A render's fx hear a few silent blocks before its first: done (2026-11-20). With the
  wait, a fresh EZdrummer 3's hit on the song's first frame still came 1024 frames late
  (two blocks of 512), and on time with the drums 1 s later. Warmed with one silent block
  it came 501 frames late; with four, on time (to 5 frames of the one 1 s later), its
  first 100 ms 10 dB louder. Two blocks were not tried.
- Later: asking every helper of a block before waiting for any (four Helix at once took
  half the time of four in a row in the spike); the platforms other than macOS; whether
  freeze, flatten and render in place should reuse the playing instances too.

### Ideas, after everything else

Not planned and not in the SPEC: worth a look once the rest is in, and only then decided.

- Audio to MIDI (thought of 2026-11-20): a recording made into MIDI items beside it, in
  its timing, the audio untouched; a guitar line into a synth, a demo's drums onto a kit
  plug-in. [dettato](https://github.com/kobimusic/dettato) is one way (from its README,
  not tried): offline, polyphonic, a track per instrument and drums of their own, with
  velocity, no pitch bend; Apache-2.0 code and weights (part of the training data is
  non-commercial). Four networks, 113 MB of weights in fp32 on Hugging Face, in Python
  with PyTorch. Run as an external tool or brought into Rust (ONNX), or a smaller
  one-line model in its place: all open.
- Undo history kept with the project (observed 2026-11-24): a choice of the user's whether
  a project is saved with its undo history, so a session can be reopened and stepped back.
  Today the history is not kept across sessions (a storage choice of M1). Where the choice
  lives (per project or a preference), where the history is stored and how large it may
  grow: all open.
- A test for every gesture (thought of 2026-11-24): the table of gestures knows which of
  its lines a window test has run (`MOODY_GESTURES_SEEN`, the last column of
  `docs/design/pointer-gestures.html`). 218 of the 758 lines a handler answers are run by
  none and are held by the code alone. A rig test for each, zone by zone, and then a check
  that fails when a line is added without one.
- LFOs on plug-in parameters (asked for 2026-11-26): "support for LFOs to modulate
  parameters of plugins". Not for now, but on the list.
- A sampler, slicer and drum machine (asked for 2026-11-26): a (simple) instrument of
  Moody's own, with "a special editor for that just like Fruity Loops has for creating
  beats", a step grid.
- Tablature and drum notation (asked for 2026-11-26): "(guitar) tablature and drum
  notation right inside Moody (plus printing that to PDF). Then it would be able to
  completely replace our GP + Reaper setup."
- A guitar recording made into tab (thought of 2026-11-26): not only the notes but the
  string and fret of each, and the techniques. Notes first (single lines: the detector,
  onsets and notes of `moody-analysis`; chords: a model such as Basic Pitch, Apache-2.0,
  or TabCNN, licence unknown, through ONNX), best from the DI the Helix records beside the
  amp. Then the string: what the sound says (the inharmonicity of each string, fitted to
  the user's guitar from a few notes played on each; where the string was plucked, from
  the harmonics it lacks) weighed against what a hand can play (the cheapest path through
  the possible frets, as a Viterbi over position shifts, stretches and one note a string).
  Bends, slides, hammer-ons, vibrato and harmonics read from the pitch curve and the
  onsets. GuitarSet (a string and fret for every note) to measure against. Builds on the
  tablature above and on Audio to MIDI; single DI lines first.
- Other DAWs' projects in, open formats out (asked for 2026-11-26): import Cubase and
  Reaper projects, "and export to certain open formats".
- A laptop's mic with its speakers on (asked for 2026-11-26): record with the laptop's mic
  while listening through its speakers, and have the recording automatically filter out
  what the laptop played back (echo cancellation).
- A punch-in that finds its first note (asked for 2026-11-26): after a punch-in, Moody
  finds the transient of the first note played near the punch-in point and moves the start
  of the item to it, "so that I don't have to go in later and manually do that myself". An
  option. The transient detector of D-9 is there to build on.
- Tracks aligned to a reference track (asked for 2026-11-26): "align timing of different
  tracks toward a reference track (such as the drums) and provide some settings for how
  much to conform to the reference track". Much of it is in M5 (quantize transients toward
  a reference track's hits with a strength and a maximum shift, D-9; align to track, O-7):
  first try those on real takes and see what is missing.

---

## Open decisions

Recommendations are given; none of them blocks M0.

| Decision | Recommendation | Why |
|---|---|---|
| Stack | **Decided: Rust with a GPU-drawn UI** | Owns the model, fast start, hackable. C++ / JUCE / Tracktion is quicker to a first song but not to *this* design |
| Licence and price | Undecided; until then every dependency is one a closed-source Moody could ship (2026-11-25) | The most limiting choice keeps every other open. `deny.toml` holds the licences to a permissive list (no GPL, LGPL or MPL); the stretcher and the pitch tools are Moody's own. `Cargo.toml` still says GPL-3.0-or-later, as the first recommendation was |
| Scripting language | Lua in-process, any language over JSON-RPC | Start-up cost and size; revisit if you would rather script in Python |
| Project document | One JSON file | Simple and diffable. Splitting per track only matters if two people edit one project at once, which is out of scope |
| Name | Keep *Moody* | Short, memorable, the binary name `moody` is pleasant to type |
