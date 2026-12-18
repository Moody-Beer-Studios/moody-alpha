# Moody — specification

Testable requirements. Behaviour is described in [DESIGN.md](DESIGN.md); structure in
[ARCHITECTURE.md](ARCHITECTURE.md). The **M** column is the milestone from
[ROADMAP.md](ROADMAP.md) in which the requirement must pass.

Every requirement must be reachable as an action and covered by a headless test unless
marked *(UI)*.

## 1. Budgets

| Id | Requirement | M |
|---|---|---|
| B-1 | Cold start to an interactive window ≤ 1.0 s on a 2020-or-newer laptop, with 300 plugins installed | 1 |
| B-2 | Launch → recording on an armed track in ≤ 2 user actions, no dialogs | 1 |
| B-3 | Timeline pans and zooms at display refresh rate with 100 tracks and 2 000 items visible | 1 |
| B-4 | Opening a 60-track project shows the timeline in ≤ 2 s; missing peaks fill in afterwards | 2 |
| B-5 | No allocation, lock or file I/O on the real-time thread (enforced by a debug-build check) | 1 |
| B-6 | A crash at any moment loses ≤ 1 s of recorded audio and no completed action | 2 |
| B-7 | Round-trip latency reported to the user and compensated on recorded items to within 1 sample | 1 |

## 2. Audio engine and devices

| Id | Requirement | M |
|---|---|---|
| E-1 | Sources of any sample rate play at correct pitch and duration on a device of any rate | 1 |
| E-2 | Changing device or device rate while a project is open changes neither pitch nor item positions, and does not require a restart | 1 |
| E-3 | The project stores no sample rate other than a record / render preference | 1 |
| E-4 | Recorded files store the rate they were recorded at; it is shown in the item inspector | 1 |
| E-5 | Offline render uses a higher-quality resampler than playback | 3 |
| E-6 | Plugin delay compensation across tracks, folders and sends | 3 |
| E-7 | A lost device pauses the transport, keeps the project open, and resumes on reconnect or re-selection | 2 |
| E-8 | Mono, stereo and multi-channel tracks; channel format switchable without losing FX | 3 |

**Acceptance for E-1/E-2:** a 44.1 kHz, 10.000 s, 440 Hz sine rendered through engines at
44.1, 48 and 96 kHz measures 10.000 s ± 1 sample and 440 Hz ± 0.01 Hz in every case.

## 3. Tracks and routing

| Id | Requirement | M |
|---|---|---|
| T-1 | One track type; any track can hold audio, MIDI and child tracks | 1 |
| T-2 | Children sum into their parent; the parent's FX and fader apply to the sum | 2 |
| T-3 | Send from any track to any track, pre- or post-fader, with level | 3 |
| T-4 | Per-track phase invert | 3 |
| T-5 | Per-track hardware output assignment | 3 |
| T-6 | Duplicate track with and without content | 2 |
| T-7 | Freeze / unfreeze from the track header, a folder with the tracks inside it; frozen tracks unload their plugins | 3 |
| T-8 | Visibility sets: save, recall, bind to keys; mixer follows | 4 |
| T-9 | Track colour, name, and a height of its own set by dragging the header's lower edge; multi-select edits apply to all selected | 2 |
| T-10 | Hide and show single tracks; hidden tracks keep playing, and the track list says how many are hidden and brings them back | 4 |

## 4. Recording

| Id | Requirement | M |
|---|---|---|
| R-1 | Record one or many armed inputs simultaneously | 1 |
| R-2 | Pre-roll of N bars or seconds for all recording, default 2 bars | 2 |
| R-3 | Punch in/out from the current range selection | 2 |
| R-4 | Audio during pre-roll and a short post-roll is captured and recoverable by trimming the item outward | 2 |
| R-5 | Recording over existing items lands on a lane that is free there; what played is cut at the recording's ends and muted, and loses no audio: every piece trims back out | 2 |
| R-6 | Loop recording creates one take per pass | 2 |
| R-7 | Capture: retrieve the last ≥ 5 minutes of armed input, audio and MIDI | 4 |
| R-8 | Input monitoring modes: off (default), tape-style, always | 2 |
| R-9 | Untitled projects autosave into the Ideas folder without prompting | 1 |
| R-10 | Once analysed, a recorded take's seams move to just before the attack nearest each punch point (within half a sixteenth, either side), as an undo step of its own; the punch-in stays the take's anchor, so a snapped move keeps it on the grid | 5 |
| R-11 | Once analysed, a recorded take's gain matches it to the loudness of what played over its stretch before it (else of what plays within a second beside it), gated as BS.1770, when they differ by 0.5 to 12 dB; as an undo step of its own, after R-10's | 5 |
| R-12 | Playing free: a first recording made with the click off, onto an empty timeline, has the grid fitted to it once analysed (its first beat starts a bar, a bar line on every bar played, or one tempo when it keeps time), as an undo step of its own; any take's menu fits it again (half, double, steady, a beat later). Nothing moves: only the grid changes | 5 |

## 5. Takes and comping

| Id | Requirement | M |
|---|---|---|
| C-1 | Take lanes shown / hidden per track and globally | 2 |
| C-2 | A swipe on a lane makes that lane play over the stretch: what played there is cut and muted, and every lane is cut at the stretch's ends, so one click switches it afterwards | 2 |
| C-3 | The cut between two playing pieces is draggable in the track's row; it trims both and the muted pieces cut there, and never moves audio | 2 |
| C-4 | A crossfade at a cut is the overlap of the two pieces, its length and shape editable; none is made unasked | 2 |
| C-5 | There is no comp object: what plays is the unmuted items of all lanes. Only `item.flatten` and `lanes.clean_up` delete takes | 2 |
| C-6 | Lanes can be renamed and heard alone; a take is an item and is muted, moved (to another lane or track), copied and deleted as one | 2 |
| C-7 | Comping works identically for MIDI | 5 |
| C-8 | Cuts that say nothing heal: choosing a take and then the first again leaves the lanes as they were | 2 |
| C-9 | The track's row shows what plays, what lies muted where nothing plays, and where the lanes hold more than one piece | 2 |

## 6. Editing

| Id | Requirement | M |
|---|---|---|
| D-1 | Non-destructive items: move, trim, split, glue, slip, mute, gain, fades, colour, name | 1 |
| D-2 | Unlimited undo / redo; one action, macro, script or accepted proposal = one step | 1 |
| D-3 | Crossfades only exist where items overlap, per the four rules in DESIGN §8 | 2 |
| D-4 | Snap to grid, items, markers, transients; grid follows zoom; `⌘` suspends snap | 1 |
| D-5 | Range operations across all tracks: cut, copy, paste-insert, delete time, insert silence, duplicate; tempo, signatures, sections, automation and comments ripple | 4 |
| D-6 | Sections can be dragged to rearrange the song | 4 |
| D-7 | Edit groups apply every edit sample-locked to all members | 4 |
| D-8 | Transient detection per item, cached, adjustable sensitivity, visible markers | 4 |
| D-9 | Quantize transients: strength %, max shift, reference grid or reference track; phase-locked within an edit group | 5 |
| D-10 | Warp markers and time-stretch in the timeline | 5 |
| D-11 | Even out item levels: target = median loudness of selection, strength % | 4 |
| D-12 | Render items in place through track FX with tail, to a new take | 4 |
| D-13 | Reverse item (non-destructive) | 4 |
| D-14 | Waveform display scale, independent of gain | 1 |
| D-15 | Monophonic pitch display and editing in the timeline | 7 |
| D-16 | Fade curves bend continuously: dragging a fade handle up or down sets how strongly its shape curves. A fourth shape, the S-curve (ease in and out), whose amount of ease is set the same way | 2 |
| D-17 | A split near where a note begins in an audio item cuts just before its attack (within half a sixteenth, either side), so no note is cut in two; the later piece keeps the point asked for as its anchor, so a snapped move keeps it on the grid. An unsnapped split (`⌘`) and `⌥S` cut exactly | 5 |
| D-18 | Remove silence: the selected items, or every audio item of the selected tracks, are cut where they are quiet (40 dB under the item's loudness) for 0.3 s or more, and the quiet pieces are taken out; each piece keeps 20 ms before its sound and 100 ms after, faded. An edit group's tracks are cut alike, kept where any is heard. One undo step | 5 |

## 7. Time

| Id | Requirement | M |
|---|---|---|
| M-1 | Tempo track with step and ramp points; time signatures per bar | 2 |
| M-2 | Items have a musical or absolute timebase | 2 |
| M-3 | Sections track: named, coloured regions and markers | 2 |
| M-4 | Click as a track source with per-region pattern: subdivision, accents, sounds, count-in | 2 |
| M-5 | Click pattern can differ per bar | 3 |
| M-6 | Click routable to its own output and renderable as a stem | 3 |
| M-7 | Navigation by bar, 4 bars, section, marker, transient | 1 |

## 8. MIDI

| Id | Requirement | M |
|---|---|---|
| I-1 | MIDI items, recording, quantize, piano-roll editor | 5 |
| I-2 | Drum-grid editor with drum maps | 5 |
| I-3 | `⇧` double-click selects all notes of that pitch from the clicked note to the item end | 5 |
| I-4 | Named controller lanes; names from device maps, overridable per lane | 5 |
| I-5 | MIDI track output to plugin or to hardware port + channel | 5 |
| I-6 | Program change and CC automation drawn as lanes with value labels | 5 |
| I-7 | MIDI export per track and for the whole project; a `.mid` imports as MIDI items, over what is there or inserted as new time with its own tempo | 5 |
| I-8 | Several selected notes stretch together: dragging the end of the selection scales their starts and lengths | 6 |
| I-9 | Velocity tools on the selected notes, in the piano roll and the drum grid: raise or lower all, level them out, tilt them (more or less slope from first to last) | 6 |

## 9. Mixing

| Id | Requirement | M |
|---|---|---|
| X-1 | Mixer mirroring the track tree | 3 |
| X-2 | CLAP hosting | 3 |
| X-3 | VST3 hosting | 3 |
| X-4 | AU hosting (macOS) | 6 |
| X-5 | Background, crash-proof, cached plugin scan that never blocks start-up | 3 |
| X-6 | Built-in EQ, compressor, gate, limiter, reverb, delay, utility, tuner, spectrum analyser, loudness meter, with inline UI | 3 → 6 |
| X-7 | Automation lanes for every parameter; read / touch / latch; `A` toggles lanes | 4 |
| X-8 | Monitor section: mono, dim, swap, monitor FX; excluded from every render | 3 |
| X-9 | FX chains and track templates saved as files | 6 |

## 10. Actions and customisation

| Id | Requirement | M |
|---|---|---|
| A-1 | Every user-visible operation is a registered action with id, title, context, typed args | 1 |
| A-2 | Command palette: fuzzy search, context-ranked, shows shortcut, run-with-options, bind key | 1 |
| A-3 | Keymap file with contexts; conflicts reported, never silent | 1 |
| A-4 | Macros: ordered actions with args, stored as text, appear in the palette | 4 |
| A-5 | Settings searchable, each documented, stored as one text file, applied live | 2 |
| A-6 | Number keys select tools; holding a number selects temporarily | 1 |
| A-7 | Themes as a tokens file, hot-reloaded; dark and light shipped | 2 |
| A-8 | Lua scripts register actions | 6 |
| A-9 | JSON-RPC API exposing the action registry, queries and change events | 6 |
| A-10 | Menu bar built from the action registry: every action is in a menu with its shortcut, greyed out when it does not apply | 2 |
| A-11 | Context menus: a right click or `⌃`-click on an item, comp, take, track header, ruler, section, tempo point, marker or empty lane lists the actions that apply to it | 2 |
| A-12 | A text field opened for editing has all of its text selected, so typing replaces it | 2 |
| A-13 | A settings window over the settings and keymap files: search, change a setting, bind a key, with the files still the truth | 6 |
| A-14 | On macOS, *Settings…* in the application menu at `⌘,`, and a Help menu with the system's menu search at `⌘?` | 6 |
| A-15 | A display of the useful shortcuts for where the pointer is (timeline, editor, mixer), shown and hidden with one key | 6 |
| A-16 | A manual as a website: every feature of the window described, and guides on deeper subjects (ducking, for one) | 6 |

## 11. Render

| Id | Requirement | M |
|---|---|---|
| N-1 | Render master to WAV / FLAC / MP3 with bit depth, rate, dither, tail | 3 |
| N-2 | Stems for any set of tracks or folders | 3 |
| N-3 | Matrix of sources × ranges; ranges from sections and selection | 4 |
| N-4 | Filename pattern with tokens and a live preview | 4 |
| N-5 | Presets as files, per project and global | 4 |
| N-6 | MIDI tracks render to `.mid` in the same run | 5 |
| N-7 | Rendering runs in the background; the project stays editable | 4 |
| N-8 | `moody render` produces bit-identical output to the GUI for the same preset | 4 |

## 12. Comments, arrangements, assistant

| Id | Requirement | M |
|---|---|---|
| O-1 | Comments on time points, ranges, items and tracks; threaded; resolvable. Called comments, not notes: a note is a MIDI note | 6 |
| O-2 | Comments stored append-only so concurrent additions from two machines merge | 6 |
| O-3 | Arrangements: a named, ordered list of the project's sections, a section as often as wanted; several per project, beside the timeline as it lies | 6 |
| O-4 | An arrangement plays without being applied: playback jumps from the end of one entry to the start of the next | 6 |
| O-5 | MCP server exposing describe, query, analyse, run action, propose, render | 6 |
| O-6 | Proposals render as a ghost edit, can be auditioned, and apply as one undo step | 6 |
| O-7 | `item.align_to_track` works with no model present | 5 |
| O-8 | Applying an arrangement rebuilds the timeline in its order, as one undo step; what cannot be kept whole (an automation curve or an item across a section's edge) is done as well as can be and said | 6 |
| O-9 | The render and the `.mid` export take an arrangement as what to render, beside the whole project, the sections and the selection | 6 |

## 13. Storage

| Id | Requirement | M |
|---|---|---|
| S-1 | A project is a folder; the document is text with stable ordering | 1 |
| S-2 | Moody writes nothing into `audio/` except recordings and imports | 1 |
| S-3 | Peaks and analysis are stored outside the project by default, keyed by content hash | 1 |
| S-4 | Deleting all caches and `.moody/` loses no user work | 2 |
| S-5 | Action journal replays after a crash | 2 |
| S-6 | Document format is versioned; older projects migrate forward on open, originals backed up | 2 |
| S-7 | Missing media is reported in one list with relink-by-folder | 3 |
| S-8 | "Collect" copies external media into the project for sharing | 3 |
| S-9 | *New project* from within the app, beside *Open…* | 6 |
| S-10 | A setting says what a start without a project gives: the project or projects of last time, a new idea, or the list of recent projects | 6 |
| S-11 | An idea that was never given a place asks where to store it on its first *Save*, and moves there; until then it autosaves in the Ideas folder as now (R-9) | 6 |
| S-12 | A list of recent projects with a filter as the palette has: type, Enter, open | 6 |

## 14. Platforms

macOS (Apple silicon and Intel) first. Windows and Linux build from the first milestone and
are tested from M3. Trackpad gestures must be first-class on macOS and on Windows precision
touchpads.

## 15. File formats (sketch)

Keymap:

```toml
[[bind]]
key = "]"
action = "transport.move_by_bars"
args = { bars = 1 }

[[bind]]
key = "shift+doubleclick"
when = "midi_editor"
action = "notes.select_same_pitch_to_end"
```

Macro:

```toml
[macro.reverse_reverb_swell]
title = "Reverse reverb swell"
steps = [
  { action = "item.reverse" },
  { action = "item.render_in_place", args = { tail = "4s", to = "new_take" } },
  { action = "item.reverse" },
  { action = "item.align_end_to_original_start" },
]
```

Device map:

```toml
name = "HX Stomp"
[cc.69]
name = "Snapshot"
values = { 0 = "Clean", 1 = "Crunch", 2 = "Lead" }
[cc.1]
name = "Wah position"
```

Click pattern:

```toml
subdivision = "1/8"
accents = [1.0, 0.3, 0.6, 0.3, 0.6, 0.3, 0.6, 0.3]
sound = "woodblock"
count_in_bars = 2
```

## 16. Traceability to THOUGHTS.md

| From the notes | Covered by |
|---|---|
| Folder routing, no separate groups | T-1, T-2 |
| Action list, context shortcuts, custom actions, scripting | A-1…A-4, A-8, A-9 |
| Render presets, batch render, better UI | N-1…N-8 |
| Click source item | M-4…M-6 |
| Searchable settings | A-5 |
| Zoom / pan / click / play feel | B-3, DESIGN §4 |
| Takes; no unrequested slicing | R-5, C-1…C-6 |
| Auto-crossfade hit and miss | D-3 |
| Peak files next to audio | S-2, S-3 |
| Take lanes, numbered tools, bracket navigation | C-1, A-6, M-7 |
| Shift double-click note selection | I-3 |
| Freeze button (since 2026-12-15 a line of the header's menu, and a snowflake before a frozen track's name) | T-7 |
| Mixer view | X-1 |
| In-timeline pitch and stretch | D-10, D-15 |
| Transient quantize, group editing | D-7…D-9 |
| Waveform scale slider | D-14 |
| Automation with `A` | X-7 |
| Visible-track configurations | T-8 |
| Duplicate track without content | T-6 |
| Punch from selection, pre-roll incl. punched parts | R-2…R-4 |
| Tempo, click, marker tracks | M-1…M-6 |
| MIDI tracks, named CC | I-1…I-7 |
| VST support | X-2, X-3 |
| Move / insert whole sections | D-5, D-6 |
| Non-destructive, undo | D-1, D-2 |
| Batch export audio and MIDI | N-2, N-3, N-6 |
| Sample-rate independence | E-1…E-5 |
| Sensible defaults | P6, B-2 |
| Built-in EQ, compressor, limiter, reverb, analyser | X-6 |
| Headless render / CLI | N-8 |
| MCP, AI actions | O-5…O-7 |
| Multi-platform | §14 |
| Context-aware palette | A-2 |
| Comments on items and ranges | O-1, O-2 |
| Phase invert; mono switch not rendered | T-4, X-8 |
| Render item with FX; reversed reverb | D-12, D-13 |
| Arrangements of sections, for song structures and setlists | O-3, O-4, O-8, O-9 |
| Level matching of split items | D-11 |
| Themable, hackable | A-7, ARCHITECTURE §12 |
| Trackpad friendly, clean, quick to start | B-1…B-3, §14 |
