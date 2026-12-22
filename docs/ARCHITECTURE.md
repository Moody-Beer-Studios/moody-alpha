# Moody — architecture

How the design in [DESIGN.md](DESIGN.md) is built. Library names are recommendations to be
confirmed by the M0 spikes in [ROADMAP.md](ROADMAP.md); the structure does not depend on them.

## 1. Shape

```
                 ┌──────────── frontends ────────────┐
                 │  GUI      CLI      MCP    scripts │
                 └──────────────┬────────────────────┘
                                │ actions (typed, named, undoable)
                        ┌───────▼────────┐
                        │   moody-core   │  document, actions, undo journal
                        └───┬────────┬───┘
              immutable     │        │   analysis jobs
              snapshots     │        │   (peaks, transients, loudness)
                    ┌───────▼──┐  ┌──▼────────┐
                    │  engine  │  │  workers  │
                    │ (RT)     │  └───────────┘
                    └───┬──────┘
             devices ◄──┴──► plugin hosts (CLAP, VST3, AU)
```

One rule holds the whole thing together: **the only way to change a project is to run an
action against the core.** The GUI has no private path. This is what makes the CLI, macros,
scripting, MCP, undo and crash recovery the same feature.

## 2. Stack

**Decided (2026-11-10): Rust, with a GPU-drawn UI.** The individual libraries below are
still to be confirmed by the M0 spikes.

| Part | Choice | Why |
|---|---|---|
| Language | Rust | Real-time safety without a GC, one binary, fast start, good cross-platform story |
| Audio / MIDI I/O | `cpal`, `midir` | CoreAudio, WASAPI/ASIO, ALSA/JACK/PipeWire behind one API |
| Plugin hosting | CLAP first (directly on `clap-sys`), then VST3, then AU | CLAP is the simplest to host well; VST3 is required; AU for Mac-only plugins |
| File decode / encode | `hound` (WAV), `rusty_mp3` (MPEG audio, and MP3 renders), the system's decoder for AAC (macOS), `flacenc` | Pure Rust where possible; no copyleft (symphonia is MPL) |
| Resampling | own windowed-sinc, read by position | Per-source, real-time and offline qualities; no state, so seeks and rate changes cannot drift (sound spike) |
| Time-stretch | Moody's own in `moody-dsp`: WSOLA, and a phase vocoder made ahead for a voice and for held chords (Signalsmith Stretch, MIT, was the plan) | Builds with no C++ and no new dependency; stateless playback gives the same samples wherever playback starts and keeps an edit group's mics in phase; swappable behind `Stretcher` |
| Pitch | Moody's own in `moody-dsp::pitch`: detection in the spirit of pYIN, a mark on every period, TD-PSOLA | No library and no licence to weigh; planned then played statelessly, as the stretcher; unshifted it gives the input back to the bit; swappable behind `Shifter` |
| UI | `wgpu` + immediate-mode toolkit (`egui`) with custom-painted timeline, mixer and editors | Fastest path to a custom canvas with pinch / smooth scroll; the UI is replaceable because it only speaks actions |
| Scripting | Lua (`mlua`) in-process; JSON-RPC for everything else | Tiny, instant start; external tools use any language |
| Text formats | JSON for the project, TOML for user-edited files | Diffable, hand-editable where it matters |

The alternative considered and rejected was **C++ with JUCE and Tracktion Engine**: it would
give recording, plugin hosting, tempo and rendering almost for free and reach a usable DAW
months sooner. The cost is a heavier, harder-to-hack codebase, a GPL/commercial dependency
at the centre, and an engine whose model (track types, clip semantics) is not Moody's.
Revisit only if the M0 spikes fail.

## 3. Modules

| Crate | Responsibility | Depends on |
|---|---|---|
| `moody-model` | Document types, ids, time types, (de)serialisation, migrations | — |
| `moody-core` | Action registry, contexts, undo journal, selection, project I/O, autosave | model |
| `moody-engine` | Graph compile, RT process, transport, recording, PDC, offline render | model |
| `moody-dsp` | Built-in processors, resampler, stretch, meters, click generator | — |
| `moody-plugins` | Scan (out of process), CLAP / VST3 / AU hosting, state, editor windows | dsp, model, engine, core |
| `moody-analysis` | Peaks, transients, loudness, pitch; cached by content hash | — |
| `moody-assistant` | Connections to local and hosted models in two formats (OpenAI-compatible, Anthropic) over `ureq`, keys in the system's keychain, the assistant's descriptions and tools, shared with MCP | core, analysis |
| `moody-log` | The log file of a run of the window (`~/Library/Logs/Moody/moody.log`, the last five runs kept), stderr led into it when there is no terminal | — |
| `moody-report` | Crash reports for Sentry: a panic, or on macOS the system's report of a crash, kept on disk with the end of the log, the home folder written `~`; sent only when the person chooses Help → Send the crash report | log |
| `moody-api` | JSON-RPC server over a local socket; MCP server on top of it | core, assistant |
| `moody-script` | Lua runtime bound to the action registry | core |
| `moody-ui` | Windows, timeline, mixer, editors, palette, theming | core |
| `moody` | The binary: `moody` (GUI), `moody render`, `moody run`, `moody mcp` | all |

`moody-core` + `moody-engine` run with no window. Everything is tested headless against a
null audio device.

## 4. Document model

```
Project
├─ sources[]        id, path, content hash, sample rate, channels, length
├─ tempo map        points (step | ramp), signatures
├─ sections[]       name, colour, range
├─ arrangements[]   name, the sections played in order (by id)
├─ master           fader, fx[], output, automation[]
├─ sets[]           visibility sets: name, the tracks shown (by id)
├─ groups[]         edit groups made by hand: name, the tracks edited as one (by id);
│                   a folder's tracks are one by a switch on the folder
├─ keys[]           changes of key, by bar
├─ tracks[]         tree; each: name, colour, format, input, output, fx[], sends[],
│   │               fader, pan, phase, frozen
│   ├─ lanes[]      id, name, colour (a place in the palette); at least one, in an order
│   │               that means nothing for the sound
│   │   └─ items[]  source ref | MIDI (notes, events in ticks) | click pattern
│   │               position, length, offset, gain, fades, mute (whether it plays),
│   │               warp markers, timebase
│   └─ automation[] target, name, points
├─ notes → stored separately
├─ render presets (refs), device maps (refs)
└─ format version
```

Decisions:

- **Stable ids everywhere** (UUIDv7). Actions refer to ids, never to indices.
- **Sources are immutable.** Editing never rewrites an audio file.
- **Takes are lanes, and there is no comp** (DESIGN §7, "Takes"). A track plays the
  unmuted items of all its lanes as if they lay on one row: `Track::played` (and
  `Track::played_midi`) is the one place that says it, read by the engine, the render,
  freeze, the window and the export. On that row the item that started last is heard: a
  partial overlap crossfades over the overlap, a piece wholly inside another is heard
  for its length and the outer one comes back after it, and nothing fills a gap. A lane
  has a name and nothing else; there is no main lane, and an item's mute is the one flag
  for "does not play". A recording and a choice of take cut items at their ends and mute
  what played (`moody_model::takes`: `land`, `activate`, `choose`, `heal`, `move_cut`,
  `set_cut_fade`, `clean_up`): the one exception to P2, and never a loss of audio, since
  every piece trims back out over what was recorded. Those operations work on a copy of
  the track; the core turns the difference into the primitive edits (`Txn::set_lanes`),
  so they undo, journal and replay like any other.
- **A flatten is exact by construction** (`Track::flat`, `Track::put_flat`,
  `moody_engine::flatten`, `moody_core::flatten`). The model says what the selected
  items play (the pieces of `played`, cut and crossfaded) and puts the new item in
  their place only if `played` then gives the same for everything else and the item
  whole. The engine renders those pieces as they are, each layer of pieces that do not
  lie over one another on a track of its own (put on one row again they would not always
  be heard the same), with no ramp or fade at the two outer edges: those are the new
  item's, applied when it plays. The file begins and ends on a frame of the timeline and
  the item starts that part of a frame into it, so every piece is read at the same frames
  of its source as in playback.
- **One timeline a project.** Arrangements (DESIGN §15) are lists of its sections, not
  timelines of their own: there is one set of tracks and one mix. The timeline's fields
  are the project's own, at the top of the document (format 5; the formats before it kept
  them in a list of compositions and are not read). Format 6 took the comp out of the
  track; nothing was released before it, so format 5 is refused in words too.

## 5. Time

- Musical positions are stored as exact rationals of a beat; absolute positions as seconds
  (f64). Nothing is stored in samples.
- The tempo map converts both ways, including through ramps.
- Each item has a timebase: `musical` or `absolute`. Position and, optionally, length follow
  it.
- The engine converts to device samples at the last moment, per block.

## 6. Sample rate

- The **device** has a rate. Each **source** has its own, read from the file. The project
  has only a *preference* for recording and rendering (default: follow the device).
- Every source is read through a resampler from its rate to the engine rate. Equal rates
  bypass it.
- Real-time uses a fast sinc; offline render and freeze use a long one.
- A device or rate change rebuilds the graph and re-prepares plugins. Positions are in
  seconds and beats, so nothing moves and nothing changes pitch.
- Regression test, run in CI: the same 44.1 kHz file rendered through engines at 44.1, 48
  and 96 kHz has identical duration and pitch.

## 7. Engine

- The track tree compiles to a flat, topologically sorted processing list; a new list is
  swapped into the real-time thread atomically. The RT thread never locks, allocates or
  touches disk.
- Recording runs on an I/O thread with ring buffers. It writes continuously and flushes
  headers periodically, so a crash loses at most a second.
- **Sources are read from disk, not decoded into memory** (`media.rs`). A source's samples
  are 32-bit floats in a file mapped into memory, a channel after the other, so that every
  reader (the resampler, a warp's grains, the tuner, the analysis) has a channel as one
  slice and reads anywhere in it; the system keeps resident only what is read. A mono
  float WAV, as a mono take is recorded, is that already and is mapped as it lies when it
  lies in the project's folder, which only Moody writes (S-2). One elsewhere (a REAPER
  project's, opened in place) could be rewritten or cut short by another program while
  mapped, which crashes the process, so it is treated as anything else: anything else (two
  channels frame by frame, samples as integers, MPEG audio) is decoded once into the audio
  cache (§9) and that is mapped; opening the project again decodes nothing.
  Twenty four-minute stereo files open in 1.6 s the first time and at once after that,
  with a few megabytes resident where decoding them held 1.9 GB. Sound made in memory (a
  generated one, a frozen file, a test's) is the same `Audio`. Not chosen: reading a
  stereo WAV as it lies through a view that steps over the other channel. It cost the
  resampler little (1 to 14 % in a measure), but every reader takes a slice, so all of
  them would change; it would save the cache's copy of stereo float files.
- **The audio thread never waits for the disk** (B-5): a page of a mapped file not in
  memory would be read by whoever touches it first, so the reader thread (`reader.rs`)
  touches first. Ten times a second it has in memory what every playing item reads from
  half a second behind the playhead to two seconds ahead (a warp's, a varispeed's and a
  tuned item's reads followed through the same maps the processor reads by), and the same
  from a loop's start and each stretch of a route. A seek, a start and a new plan while
  playing ask for their place first and wait for it, 50 ms at most, so a start never feels
  late. The playhead found outside what was read is counted, and so is a wait that ran
  out: `Engine::load().late_reads`, beside the xruns. An offline render reads on its own
  thread and may wait. The simulated device stepped by hand has no clock: the reader runs
  on the thread that steps it.
- Folder tracks sum children; sends are extra edges; plugin delay compensation is solved on
  the graph.
- Signal flow per track: items + monitored input + children + received sends → polarity →
  fx chain → pre-fader sends → fader, pan, mute → post-fader sends → meter → the parent's
  bus, or the master. Master: sum → master fx → master fader → output. The compile orders
  tracks so that every track comes after all that feed it; a send that would close a loop
  is refused by the edit (and left out of a document that has one anyway).
- Delay compensation: each fx reports its latency when it is made, and a plug-in again when
  it is restarted; every input of a bus is delayed up to the latest one (delay lines on a
  track's way out and on sends; a track's own items are simply read later). A render drops
  the total latency from its start.
  Playback is late by it, so the engine tells the rest where the song is *heard*
  (`Processor::heard`: the transport less the latency, never before where it started): the
  playhead and what automation writes go by that, a stop leaves the transport there, the
  recorder is told of each buffer as reaching the device that much later (so takes,
  loop passes and captures land where their player heard the song), and a recorded note
  is placed that much earlier.
- A stopped transport rings out: items end, and the graph runs on until its outputs have
  been under −100 dB for two seconds (the gap between two echoes), a minute at most. A
  seek while stopped resets nothing (Space puts the playhead back), a start resets all.
  Fx that only measure (`Fx::only_measures`: the analyser, the loudness meter) sit the
  ringing out, so that they go on showing what played.
- A gain changed by hand glides: a track's fader, pan, mute and solo (and the master's
  fader) move by at most unity in 10 ms, from where the audio thread had got to, which
  it keeps per track across plans (`Meter::gain`); an fx switched in or out is crossfaded
  with its input over as long (`PlanFx::wet`) and starts afresh once it is out. A muted
  track's items stay in the plan (`PlanTrack::own`) and play on for that glide only. A
  start takes every level at once.
- The transport of a device's processor is soft (`Processor::soften`): a start, and a
  seek while playing, fade the items in over 5 ms; a stop is told as standing at once
  (`standing`) while the items read on, fading out over 10 ms, and the transport is put
  back when they are done. The fades go by the place in the song an item is read at
  (`Edge`), not by when: a track read later to wait for latent fx comes in from the place
  of the start (nothing before it sounds) and goes out at the place of the stop, so all
  tracks do so together at the output, and a track rendered in place as the same track
  live. A stop therefore reads on for the graph's latency and the fade, also when the
  transport is moved meanwhile. Only items fade, not what is heard live nor the fx, and
  only what the start cuts into fades in: an item or a click that begins at the start or
  after it keeps its attack. A render's processor is not soft, so a render's
  first and last frames are exact.
- Fx instances and delay lines belong to their ids (`Rack`) and survive plan swaps, so an
  edit while playing resets nothing; parameter changes reach the running instance through
  `set_param` as the plan is swapped in. They are made and dropped off the audio thread.
  While stopped, not monitoring and not ringing out the graph does not run; a start, or
  a seek while it plays, resets every fx and delay line, which keeps renders deterministic.
- What an fx measures for the window (a gain reduction, a spectrum, a loudness) goes out
  through a `Readout` (moody-dsp): a few `f32` values and a ring of the latest samples,
  all atomics, made off the audio thread with the instance and handed out once by
  `Fx::readout` (a default method returning none, so hosted plug-ins are untouched). The
  audio thread only stores into it, so it never waits nor allocates; the rack keeps it
  beside the instance by `FxId`, so it lasts across plan swaps and restarts, and the window
  asks `Engine::fx_readout(id)` each frame. A render's instances fill theirs and nobody
  reads them. Spectra are made in the window from the ring (`moody_dsp::spectrum`, an FFT
  of its own), so the audio thread pays nothing for a picture nobody looks at; loudness
  needs every sample, so the meter measures on the audio thread and leaves its readings.
  The way back (a loudness meter's Reset) is a counter in the readout the processor looks
  at each block, and in `idle` while the graph is stopped.
- Built-ins (`moody_dsp::fx`): EQ (Simper's trapezoidal SVF sections, the RBJ cookbook's
  responses), compressor (Giannoulis, Massberg and Reiss), look-ahead limiter (sliding
  minimum and moving average, 1.5 ms of latency, which the graph compensates as any
  other), FDN reverb (Jot and Chaigne), analyser and loudness meter (BS.1770-4, EBU Tech
  3341/3342, in `moody_dsp::loudness`, which a render can use too). Their parameters
  glide or fade, `reset` clears their state, `prepare` recomputes for a new rate, and
  nothing in `process` allocates (the engine's no-allocation test runs them all).
- Capture (`capture.rs`): the recorder's worker copies each armed track's channels from
  the input buffers it takes in into a ring of its own, made off the audio thread when the
  track is armed, and notes per buffer, from the output's syncs, where the transport was
  (playing, standing, recording); `Engine::capture` hands the stretches out as files. In
  memory, not spilled to a temp file as first planned: a few tracks' five minutes fit.
- Loop recording (R-6): the transport goes round the loop inside a buffer, to the frame,
  and the audio thread says so in a sync that carries where it had got to. The recorder's
  worker writes on in the one file and notes, for each time round, the frame from which
  the transport was at the loop's start again (`Take::passes`): the first by where frame
  0 is taken to be, every later one as many frames further as the output played of the
  pass, so the passes are a loop's length apart to the frame whatever the clock stamps
  say. A recording MIDI track gets the pass's end among its events and is handed back as
  a take per pass. The window cuts the file into passes (`moody_core::passes`) and lands
  them as one step (`add_loop_recordings`): items of one source.
- Offline render is the same graph driven faster than real time with the best resampler;
  the monitor section is simply not part of that graph. A render to files
  (`moody_engine::render`) compiles a plan of its own from a snapshot of the project (a copy
  of the document, the decoded audio shared) at the file's rate with `Quality::Offline`,
  and runs it on a thread of its own at a lower priority (on macOS, QoS utility) with a
  processor of its own: playback is never touched and never waits. The master and every
  stem of a range that does not go through the master come from one pass of the graph:
  the processor keeps, beside the mix, each stem track's own output (what it gives its bus
  after its fader, and what it sends straight to the master), which is what that track
  alone on the master bus would be; each file drops its own latency from its start. The
  master's fx run in a pass only when it writes the master. A stem through the master is
  a *tap* with a pass of its own: that track's output goes straight to the master bus,
  every other way to it is shut, and the master's fx and fader run on it alone. Items
  fall silent at the end of the range, so only fx ring through the tail. Each file of a
  pass is written on a thread of its own as the blocks come (hound for WAV, flacenc a
  frame at a time for FLAC), under a hidden name, and given its own (a hard link, so
  never over another file) only when whole; a cancel or an error removes them. On a song
  of 2 min 6 s with three third-party plug-ins in helpers, the master and four stems took
  33 s in one pass, 140.6 s a pass each.
- Device outputs (T-5): a top-level track with an output of its own goes to a bus of its
  own after the master's (one per distinct output, `Plan::hardware`), reached as late as
  the master's output, so every output plays in time. The compile is told the device's
  channel count: outputs it does not have go to the master (the master's to 1–2). A
  render's compile has no device, so such a track is never in the master file; its stem
  taps it as any other. The processor writes the master and each output bus into the
  device's interleaved channels, a pair as left and right, one channel as their halved sum.
- Channel formats (E-8): `TrackProps.format` (`ChannelFormat`, mono or stereo, not written
  for stereo). Buses stay stereo pairs; a mono track's bus is folded to its left (halved
  sum) after its own content is added, run through its chain with `Fx::process_mono` (the
  right as the spare), and copied to both sides before the fader and pan. `process_mono`'s
  default feeds the channel to both sides of `process` and halves their sum; a hosted
  plug-in overrides it to use its mono buses. `Fx::set_channels` asks a processor for one
  or two channels before `prepare`: the rack asks each new instance what it can, records
  it, and when a track's format changes holds an instance that can follow out of the
  plans; `Engine::tick` finishes it through the restart path (`set_channels`, `prepare`)
  once no plan holds it. Wider formats would need buses of any width (processor,
  delay lines, the `Fx` trait, plug-in layouts, outputs beyond pairs, meters, renders).
- The monitor section (X-8) is not in the plan: a `Listen` (gain, mono, swap) sent to the
  processor as a command, applied to the master's outputs after the meter, gain gliding
  over a block. A render never sees it. The monitor fx are: `Engine::set_monitor_fx` puts
  the slots on the engine's rack (`Rack::listen`), each compile makes them into
  `Plan::listen_fx`, and the processor runs them after the `Listen` on the master's
  outputs, while it mixes. A render's graph has a rack of its own, so it never has them.
  Their latency is not compensated (nothing else is on that path).
- Freeze (T-7, `freeze.rs`): a frozen track (`TrackProps::freeze`: a file id and a key)
  compiles to one item of its file from 0, its `frozen` flag letting it ring past a
  render's range; its fx are not asked of the rack, so their instances (plug-ins too) go
  when the plan that held them comes back; no polarity, no monitor. The file is rendered
  as a job of a project of that track alone at unity through no master (`freeze::job`),
  32-bit float, ten seconds of tail cut back to the last sample above −140 dB when read:
  the render drops the track's latency, so the file is aligned with the timeline and the
  rest of the mix is compensated as for a track without latency (frozen and live null).
  The key is a hash (FNV-1a) of its lanes, polarity, fx without plug-in state, its
  files' content hashes and, for click items, the tempo. `freeze::stale` and a file that
  cannot be read leave a track live: `freeze::heard` is the project without their freeze,
  which the window hands the engine and renders, and `moody render` builds with
  `freeze::load`. A render's plug-ins (`RenderPlugins`) skip frozen tracks'. Edits are
  refused in `Session::transact` (`moody-core/src/frozen.rs`), from the transaction's ops.
  A frozen folder (`Freeze::taps`) holds all inside it. Its job is the folder with its
  tracks, every send that leaves it replaced by one send before the fader from each such
  track to a track of the job's own; the folder and those tracks are the stems of one
  pass, so each file has the latency of its own way out dropped. A plan is compiled from
  `freeze::iced`'s copy of the project: a track inside is frozen to its tap's file (or to
  none), keeps only its sends that leave the folder, loses every send that reaches it,
  and its way out goes to a bus no one sums (`Compiler::nowhere`). So it runs no fx and
  plays no item, and its fader, pan, mute and their lanes act on the tap as they did
  live. The key of a folder adds, for each track inside, what else its files hold.
- Devices (`devices.rs`): a `DeviceList` of outputs and inputs (name, channels, rates of
  the usual ones, buffer range, default) and a `Choice` (output, input, rate, buffer by
  name; `None` follows the system), resolved by `pick`, which falls back to the default
  and says why. Real devices live on a thread of their own (`moody-devices`): listing,
  starting and stopping streams, opening inputs. The engine sends it jobs and takes the
  answers in `tick`, so the window never waits on CoreAudio; a start carries a number so
  that stale answers are dropped. The processor goes to that thread at the first open and
  stays there; plans it lets go of come back to the main thread to be dropped (plug-ins).
  A device in use that leaves the list, or a chosen one that comes back, is a change as
  E-7 has it: paused, reopened. Lists are asked for once a second while a device is
  wanted. The simulated devices (`sim::SimSpec`) stand for a list of their own (2, 4, 8
  outputs, one that fails, one that is pulled), answer at once, and are what the tests
  drive.
- MIDI (`midi.rs`, `midi_io.rs`): a track's instrument is the first fx whose instance
  takes notes (`Fx::takes_notes`, asked by the rack when it makes it). The compile puts
  each track's notes and controller events as heard (the pieces that play) into the plan in
  seconds, sorted; the processor hands each block's share to the instrument with its
  frame (`Fx::notes`, frames counted from a sub-block's start where automation cuts the
  block) and every fx the transport (`Fx::transport`). It keeps which notes it started on
  each instance (by the instance, across plans) in fixed tables and ends them after a
  start, stop, seek, loop or a swap that changed the track's events (a hash of them);
  starting chases controllers and programs from the plan. The MIDI ports (`midir`, or the
  simulated ones on the simulated device's clock) push onto one ring the audio thread
  reads each callback: armed instruments play it at frame 0 (a plan with one runs while
  stopped), and every message goes back on another ring with the transport position its
  player heard (`pos + (t − output latency − buffer time)`), which the main thread keeps for
  the recording and for capture. No allocation or lock on the audio thread.
- Tracks on several threads (`pool.rs`, 2026-12-08): a track no longer adds into the
  buses it feeds. Each connection (its way out, each send) writes a slot of its own, and
  the bus it goes to sums its slots when its turn comes, in the order the tracks added to
  it one after another (`plan::Graph`: by track, sends before the fader, those after, the
  way out), so a mix is the same to the bit on one thread or many, and as before the pool
  (checked against master's renders and stems). What each instrument and port gets is
  gathered first on the device's thread (`MidiRt` keeps one owner). Then a track whose
  feeders are done goes on a lock-free ready list (a count per track of feeders still to
  do, made with the plan; places taken in turn), and the device's thread and the pool's
  workers take tracks off it until all are done; the master and the device outputs come
  after, on the device's thread. A track runs `run_track`: only its own bus, slots, stem,
  cells and a thread's own scratch (`Lane`). The workers are made with the engine
  (`Threads`: `MOODY_AUDIO_THREADS`, or the fast cores; `Engine::set_threads`, 1 for every
  track on the device's thread), join the device's workgroup and take its period as their
  real-time constraint on macOS, spin 30 µs after a block and then sleep (std's park). The
  workers are woken only when the last block's tracks took 100 µs or more; below that the
  device's thread mixes alone. A panic in a track on any thread still lets the block end,
  then silences it as before. The bus, slot and MIDI room is the processor's `Scratch`,
  sent ahead of a plan that needs more, so a plan swap allocates nothing on the audio
  thread. A render (`render::run_on`) makes a pool of its own on its thread, so the
  workers take its lower priority, and shares out every block however little it holds:
  its files are the same to the bit on any count (`render::a_render_on_four_threads_…`).
  Not yet measured on a Mac.
- Rendering ahead (`ahead.rs`, anticipative processing, 2026-12-08): a track nothing live
  reaches (nothing feeds it, and it is not armed, heard, played from MIDI thru or to a port,
  recorded over, played from the trackpad or the window, nor has an fx window open:
  `PlanTrack::live`, `Graph::ahead`, `Engine::set_live_tracks`) is rendered by a second
  processor, the renderer, on a thread of its own with a pool of its own, up to the horizon
  ahead (`Engine::set_anticipate`, in ms, 0 off: 200 on a real device, `ahead::DEFAULT_MS`,
  and off on the simulated one, where tests hear edits at once; `MOODY_ANTICIPATE_MS` says
  otherwise, and the window's setting *Render ahead*, this machine's, wins over both). Each start makes a
  session: a ring per track, holding its signal after its fx and before its sends and
  fader. The device's processor (the consumer) reads a track's block from its ring and
  then runs its sends, fader, pan, mute and meter live, so these answer at once, as every
  bus, folder and the master do. The renderer cuts its blocks as the device does (its
  buffer, the loop's end, the route's turns) and publishes each as a record (epoch,
  offset, length, the transport's place, where its frames are); the consumer plays the
  frames of its block where the records say the transport was there too (a block may span
  or split records, for a device that hands over a shorter buffer now and then), else the
  track is silent for the block: a miss, counted in `Load::misses`. A start, a seek, and a
  loop, route or leg changed while playing begin an epoch: the consumer tells the renderer
  where its transport stands (a `Snap`, behind a sequence lock) and a start or a seek waits
  for its first blocks, 50 ms at most; on the stepped simulated device the renderer is
  called in the callback instead, so it is never late and a test hears what an always
  punctual renderer gives. Each fx has one owner: the renderer takes a session's tracks
  when the consumer hands it over at the start (after the renderer let go of the session
  before), and gives one back at a block boundary (armed, played from the window, its
  editor opened: `WANT`, `RELEASED` at a frame of the rings); the consumer plays the ring up
  to that frame and the track live from it, within the block if need be, so the hand-over
  has no gap and its fx carry on as they were. A track goes from live to rendered only at
  the next start. Played ahead, what is heard is the live mix to the bit
  (`ahead::playback_rendered_ahead_is_playback_live_to_the_bit_*`). What follows from it:
  an edit of what a track renders (its items, its fx, a bypass, a lend or restart of an fx)
  is heard up to the horizon late; a mute or a solo is heard at once (after the ring,
  gliding as live; unmuted, the fx of a rendered track hold what its items played
  meanwhile, where live they heard silence). A stop is one of two (`StopMode`,
  `Engine::set_stop_mode`, the setting *When playback stops*). `Instant`, the default, is
  heard at once, as live: the consumer stands where it was stopped and fades what the rings
  play out after their fx with the items (`STOP_SECS`), so the tails of the fx rendered
  ahead are cut, where those of the fx run live ring out
  (`ahead::a_stop_by_default_is_heard_at_once_*`). `RingOut` is made by the renderer: the
  consumer asks it to stop where it has got to (`Session::ask_stop`), plays the rings on to
  that offset, the horizon at most, and stands there at the same frame, so the items fade
  out and the fx ring out from what was heard and nothing after, the rings with them, until
  the consumer's quiet rule ends the ringing (`ring_over`), to the bit a stop made live at
  that place (`ahead::a_stop_letting_effects_ring_out_*`); the cost is that it is heard up
  to the horizon late. A seek meanwhile (Space) is kept for the moment it stands; a start
  meanwhile stops at once, as `Instant` does (and as when the renderer does not answer
  within the horizon), and starts afresh. A route's end is the same frame for both
  processors, whichever the mode. An fx switched in or out hears its input glide with its
  output (`processor::ease`): switched out it is reset, and switched back in it would hear
  the signal begin mid-wave, a step a reverb rings with brightly; live the switch fell on a
  sine's zero crossing by luck, and the horizon moved it off
  (`ahead::a_reverb_switched_back_in_*`). The readouts of their fx (meters inside a plug-in, an analyser) run early
  by up to the horizon. No allocation, lock or
  file I/O on the device's thread; the renderer keeps to the same rules (its blocks run
  under the same check: `engine_no_alloc`), and the device's thread never waits for it.
  Renders (`render::run_on`) do not render ahead. Measured on the stepped simulated device
  (`ahead::timing`, a song of 69 tracks, a buffer of 64 frames, the engine's dev profile in
  a Linux container): 615 µs a callback with every track live, 76 µs with those that can
  rendered ahead, and 547 µs a callback's worth spent by the renderer. Not yet on a Mac.

## 8. Plugins

- Scanning happens in a helper process, incrementally, in the background, cached. A plugin
  that crashes during scan is marked and skipped; the app is unaffected and start-up never
  waits for it.
- The helper is `moody-scan`, beside the app; where it is missing (`cargo run -p moody`)
  the app runs itself as the helper (`moody --moody-scan <bundle>`). The cache sits with
  the peaks in the cache folder. Start-up shows the cached results at once.
- Formats: CLAP and VST3 so far, AU (macOS) to come. Each is a backend behind two traits in
  moody-plugins (`handle.rs`): `Backend`, the main-thread half (`PluginHandle` holds a boxed
  one), and `AudioHalf`, the `Fx` the engine runs (`PluginFx`). Nothing above them knows
  the format; the document, the scan and `fx.add` (`clap:<id>`, `vst3:<class id>`) name it.
  Built-in processors implement the same `moody_dsp::fx::Fx` and need no window: their UI
  is drawn by Moody.
- VST3 (the `vst3` crate's bindings; the host is Moody's): a scan reads the factory's class
  infos and makes no instance (a sampler is slow to make, and some show licence dialogs), so
  an instrument is told by its sub-categories and the buses are learnt at the first load; a
  plug-in that turns out to be no effect then is treated as missing, with the reason. Values
  in `ParamInfo` are VST3's normalised ones, times the step count when there are steps, so
  the mixer's panel drags evenly and steps by one without knowing the format; it shows the
  plug-in's own text. Values go to the controller at once and to the processor as parameter
  changes in its next block (a block of no frames while stopped, and before a restart);
  what the processor reports goes to the controller in `tick`, as VST3 leaves to the host.
  The slot's state is the component's and the controller's in a small container (`MVS3`,
  a version, then each as a length and bytes); CLAP's states are the plug-in's own bytes.
- Loading is in the background of the window (`load.rs`, `PluginLoad`). When the engine
  asks for a slot's instance and there is none, a load starts and the slot passes the sound
  through. A worker thread opens the library: `dlopen`, and the module's entry and factory
  (CLAP's `init` and `get_factory`, which CLAP lets any thread call; VST3's `bundleEntry`
  and `GetPluginFactory`, which VST3 gives no thread). What the formats keep to the main
  thread is cut into phases, one per frame and never two loads in one frame (the window
  syncs twice a frame but ticks the plug-ins once): CLAP creates,
  then `init`s; VST3 creates the component, `initialize`s it, then makes and connects the
  controller; then the slot's state is restored. The `tick` after that the engine compiles
  again and takes it, activating it (`prepare`) and compensating its latency. Measured on
  Helix Native (warm): entry 1.1 s and factory 0.55 s on the worker; `createInstance` 0.06–
  0.2 s, `initialize` 1.8 s and state 0.05 s on the main thread, each a frame of its own;
  a second instance shares the module. A load whose slot leaves the project is given up; a
  ready one the compile does not ask for (its track was frozen meanwhile, say) goes, its
  state kept. A save writes a loading slot's state only when it is newer than the document's; a
  render waits for the loads (`wait_for_loads`); an editor of a loading slot says so.
- In the document a plug-in is an fx kind of its own: format, id, name (so a missing one
  can be shown) and its state in base64. Moody never reads the state, so a plug-in that is
  not installed, or not an effect, or fails to load, keeps its slot and state byte for
  byte, and the slot passes the sound through.
- `Plugins` (moody-plugins) lives on the main thread and owns every plug-in's main-thread
  handle; the engine gets the audio half through its fx factory, which is not `Send`: the
  compile thread is the plug-ins' main thread, and activation (in `prepare`) asserts it in
  debug builds. The factory never loads: it hands over an instance that has loaded, or
  starts a load and answers none. A slot whose id a document repeats gets an instance once. Handles whose audio half is gone (dropped with the last plan that held it,
  on the main thread) are let go of in `tick`.
- Settings live in the running instance; the slot's state is a copy, written before every
  action and every save (so duplicates and copies carry it) without an undo step. A change
  in a plug-in marks the project changed but is not an undo step, and undo never changes a
  plug-in's settings. A slot that leaves the plan keeps its last state for when it comes
  back.
- A restart (asked for, or a new latency) takes the instance out of the plan; once the
  audio thread has given back every plan that held it (its `Arc` is the rack's alone) it is
  prepared again on the main thread and put back with its new latency. The slot passes the
  sound through meanwhile, a few blocks.
- While the graph is stopped plug-ins still take parameter changes: the audio thread calls
  `Fx::idle`, which flushes them.
- A render to files runs the instances that play, by default (`Instances::Playing`): a
  plug-in can hold gigabytes, and a second instance holds them again. The engine lends one
  (`Engine::lend_fx`, `Rack::lend`) as it restarts one: it leaves the plans compiled from
  then on, its slot passing the sound, and is handed over once the audio thread has given
  back every plan that held it, with a stand-in left in its cell, and with how it is laid
  out (`Layout`). `Plugins::tick` serves a render's `Loan` a slot at a time, one render's at
  a time, and has a helper's audio thread leave the device's workgroup. The render's rack
  takes a lent instance as it is laid out (`Rack::laid_out`) instead of trying it with one
  and two channels, and it is not told it renders offline: either would activate it again,
  and it is to render as it plays (a plug-in may report another latency once activated
  again: Helix Native does). At the engine's rate preparing it changes nothing. Once the
  render is over they are taken out of its rack (`Rack::take`) and handed back
  (`Engine::return_fx`). One that comes back to a slot that has gone, or has another instance
  by now (its helper died and it was loaded again), is dropped; one a render lost is
  forgotten, so that its slot is made again. Nothing should play meanwhile, so the window
  holds Space, recording and the latency measure while a render borrows.
- Or a render makes a second instance of every plug-in with the running one's state
  (`Instances::Own`), so it leaves playback alone. Freezes, flattens and renders in place
  always do. A render to files (`RenderPlugins`, `RenderTask` in moody-plugins) makes them
  as the engine's loads are made, a main-thread
  phase per frame and only in a frame whose own loads have none, tells each it renders
  offline (CLAP's `clap.render`, VST3's `kOffline` in `setupProcessing` and `process`),
  activates them on the main thread as the plan is compiled, and runs them on the render's
  thread; the plan comes back to the main thread to be dropped, and the handles after it.
  Where the project's plug-ins are in helpers, so are a render's, each in a helper of its
  own (below).
  `Plugins::render` (tests, tools) makes them at once on the calling thread, offline too.
- Editors (`clap.gui` and VST3's `IPlugView`, macOS only so far): Moody embeds the plug-in's
  view (Cocoa, an `NSView` parent) in an `NSPanel` of its own, made by moody-plugins (`window/mac.rs`) on
  the main thread; a plug-in that only floats gets its own window. The panel floats above
  Moody's window while Moody is active and hides while it is not; it can become key, so
  keys go to the plug-in first, and a plain Space it does not use comes up the responder
  chain to the panel and plays or stops. An editor is created when opened and destroyed
  when closed, and the handle closes it before it lets go of the instance, so no window
  outlives its plug-in; a restart keeps it, a new instance for the slot reopens it. Where
  each slot's window was is kept for the session, not in the project. VST3 cannot say
  whether it has an editor without making one, so the button shows until it says it has
  none; a size a VST3 view asks for is met in the next `tick`, as CLAP's are.
- Timers (`clap.timer-support`) fire from `tick`; while an editor is open the window ticks
  at their rate, but not more often than every 30 ms, and what editors ask for wakes it.
  `clap.posix-fd-support`, which Linux editors also need, is not hosted.
- AppKit runs on the main thread only, so the editor tests are binaries without libtest's
  harness that run on it, with the windows made but kept off the screen.
- A plug-in can be hosted in a helper process instead; see below.

### Plug-ins in a helper process

The app hosts each plug-in of a project in a helper process of its own, so that loading it,
and its crash, stay out of Moody's process, which never loads its library.
`MOODY_PLUGIN_HOST=process` as the app starts hosts in Moody's process instead, to measure
against or to have a plug-in under a debugger; a `Plugins` that is not told
(`Plugins::set_hosting`) hosts in process too, which is what the tests do unless helpers are
what they test. It is a third backend behind `Backend` and `AudioHalf`
(`moody-plugins/src/remote/`), so `Plugins`, the engine and the window do not know. macOS 14.4
and later only so far; elsewhere plug-ins are hosted in process. Stages 1 to 4 of the
roadmap's plan: audio and loading, the editor, what is done about a helper that dies or
hangs, and the device's workgroup.

- The helper is the app run again (`moody --moody-host`, `HelperConfig::itself`), so that it
  is never older than the app that asks it, as a `moody-host` left beside it by an earlier
  build could be. `moody-host` is the same helper as a binary of its own, for the tests,
  which cannot run themselves as one. It hosts the plug-in with moody-plugins' own
  in-process hosting: `PluginHandle` on its main thread, which runs AppKit's run loop and takes up Moody's asks
  from it as they arrive, and `PluginFx` on an audio thread of its own. It ends when told to
  quit or when its stdin closes, which is when Moody is gone, however it went.
- **The control channel** is lines of JSON, asks down the helper's stdin and answers and
  news up (a copy of) its stdout; what the plug-in prints goes to stderr. It carries the
  load (with the slot's state, restored in the helper), `prepare` and `set_channels` of the
  audio half (on the helper's main thread, as the formats want; Moody's main thread waits
  for the answer, up to 30 s, then gives the helper up), a parameter set from the window,
  texts, state, and as news what the helper's `tick` reports: restart, latency, rescans,
  dirty state, the plug-in's own parameter changes. Numbers cross as their bits.
- What the window reads every frame never waits: the parameters, their values, the latency
  and the channels are kept on Moody's side. The helper tells the values that changed (it
  reads them all about 30 times a second, and before it answers a `prepare` or a restored
  state); a value set from the window is held as set until the helper tells what the
  plug-in made of it, and news older than a set is dropped, so a control never jumps back.
  A value's text is asked for once and kept until the plug-in rescans; the first ask waits
  for the helper, 100 ms at most, and a helper that was that slow is not waited for again
  until it answers.
- **The block** is shared memory (`shm_open`, about 150 KB, locked in memory) holding one
  call of the audio half at a time: the audio in place (stereo, or one channel), and the
  calls made since the last one in their order: parameter values and resets, the notes of
  the block with their frames, the transport. Two words in it are futexes
  (`os_sync_wait_on_address`): Moody's audio thread counts one up and wakes the helper's,
  which plays the block and sets the other. `idle` is a call across with no audio, made
  at once when values, resets or the transport wait, and otherwise once in 50 ms (for what
  the plug-in asks for itself, and its tail): a stopped transport idles every buffer, which
  woke every helper hundreds of times a second for nothing. Neither side allocates or locks
  in this.
- **The deadline.** `Fx::process` is given none, so the audio thread waits as long as its
  patience (`Patience`), which `Plugins::tick` keeps at what the engine's device asks:
  three quarters of the device's block on a real device (a helper that took the whole block
  has missed it anyway, and the rest lets the block that goes without it still be in time),
  and ten seconds on the simulated one, which keeps no time and is stepped by tests. A
  block the helper was not done with in time is silent, and until the helper has caught up
  it is not asked again: those blocks are silent at once. The notes of blocks not asked for
  go with the next that is, so a note's end is not lost; values and resets wait likewise.
- **A helper that dies** is seen at once (the audio thread looks every 2 ms of a wait, and
  a thread waits for the process): its slot plays silence, not the dry sound, and the user
  is told once why. `Plugins` then loads the plug-in again in a new helper, through the
  path every load takes (`PluginLoad`, a job, the slot shown as loading) with the last
  settings Moody has of it. The dead instance stays in the plan, silent, until the new one
  is ready; then the engine is told to let go of it (`Engine::forget_fx`) and the compile
  that follows asks the factory for the slot's instance as for a new slot. An editor that
  was open opens again where it was. A plug-in whose helper dies three times within a
  minute is not loaded again: it stays silent and shows as missing with the reason, until
  its slot is made again (removed and put back, or the project opened again).
- **The copy of the state.** So that a death loses little, Moody holds the state of every
  plug-in in a helper: asked for 0.3 s after its settings last changed (what the plug-in
  reports as dirty, a parameter it changed, one set from the window), and at the latest 2 s
  after they first changed while they keep changing. The ask is not waited for: the answer
  is taken in a later `tick`. The copy is what `store_states` writes when the helper is
  down or does not respond, what a reload starts with, and what a render takes then.
- **A helper that lives and gives nothing** is not killed, as its plug-in may be busy. Two
  things tell: its audio thread has not done the block it was asked for, and its main run
  loop does not answer a ping, which the helper answers from the loop itself, also while a
  plug-in runs the loop inside a call (a dialog of its own). After 5 s of either
  (`HelperConfig::stall`) the plug-in is reported once as not responding and its slot shows
  it; the report is taken back when it answers again. Meanwhile nothing waits for its
  state or its editor, and no read of a state is waited for longer than those 5 s. Pings go out only while the window draws. A load cannot answer pings, so one that
  a helper has been at for 3 minutes (`load_stall`; sample instruments load for long) is
  reported likewise and still waited for.
- A load holds nothing up: the process is started and asked from a thread of its own, and
  `PluginLoad::step` only looks whether it has answered.
- **The editor** is a window of the helper's, made by the same code as one of Moody's own
  (`PluginHandle::open_editor` in the helper, `window/mac.rs`) and dressed there for an
  app that is hardly ever the active one: the panel floats, does not hide when its app
  deactivates, comes to the front regardless of it, and has the collection behaviour to
  show over a full-screen window and to come to the Space in use. The helper is an
  accessory app (no Dock icon, no menu bar); a click in its editor makes it the active
  app, so what is typed goes to the editor's fields. Opening is waited for as in process;
  before it asks, Moody yields being the active app to the helper
  (`yieldActivationToApplication`), which then activates itself, as macOS wants of a
  background app that is to take the keyboard.
- Moody's side keeps what the window asks every frame (whether there is an editor, whether
  it is open, where its window is, its title) and is told what changes: the user moved or
  closed the window, the plug-in hid or showed its editor, Space it did not use
  (`Tick::space`), and the keys with ⌘ it did not use (`Tick::keys`, written as the keymap
  writes them), which have no menu bar to go on to in a helper: the window runs them
  through its keymap as its own. ⌘W closes the editor's window. An editor whose helper
  dies is reported closed.
- **In front or not.** The panel floats above every app's windows, so it must go when the
  user is in neither Moody nor an editor. Each helper tells Moody when it becomes or stops
  being the active app; the window tells `Plugins` each frame whether Moody is
  (`set_app_active`); once neither has been for 150 ms (a hand-over from one to another
  passes through neither) `Plugins` tells every helper to take its editor off the screen,
  and to put it back, without taking the keyboard, when one is again. That news wakes the
  window, which may not be drawing in the background, and `editor_wake` has it come round
  when the 150 ms are over.
- Tests cannot reach a window of another process, so the helper answers two asks for them:
  what the window is like and holds, with a picture of its content (`editor_look`, which
  also serves to look at a third-party editor), and what hands would do to it
  (`editor_try`). A helper keeps its editors off the screen when its host does
  (`keep_editors_off_screen`).
- **The workgroup.** macOS runs a real-time thread fast only when it knows the thread works
  toward an audio deadline: a device's IO thread is in the device's workgroup, and a
  helper's audio thread outside it ran two and a half times slower in the spike
  (`spikes/host/README.md`). So the engine reads the workgroup of the device it plays
  through when the stream starts (`kAudioDevicePropertyIOThreadOSWorkgroup`; cpal keeps
  the device's CoreAudio id to itself but gives its UID, which CoreAudio translates back),
  on the device thread, and `Engine::workgroup` has it while a real device plays.
  `Plugins::tick` hands it to every helper when it is another than before (another device,
  the stream opened again, none while nothing plays) and to each helper that arrives, one
  loaded again after a death among them. It crosses as a mach port: every helper checks a
  name in with the bootstrap server as it starts (`moody.host.<pid>`), Moody looks it up
  and sends the workgroup's port there, without waiting, and says so on the control
  channel; the helper makes its own handle of the workgroup from the port and its audio
  thread joins it between blocks, having left the one it was in, and leaves before it
  ends. A word in the block says which workgroup that thread is in. CoreAudio marks the
  device's intervals itself; Moody only hands the workgroup on. On the simulated device
  and elsewhere nothing happens.
- Moody's audio thread looks for the helper's answer without sleeping for up to 200 µs
  (never more than a quarter of its patience) before it sleeps on the futex: a quick helper
  has answered by then, and waking from a sleep cost the spike 5 to 10 µs. An idle call,
  which no audio waits for, sleeps at once.
- **What it costs** is counted for every block: the helper's audio thread stamps when it
  had the ask and when it was done, and Moody's audio thread adds up the plug-in's work
  and the hop (the rest of what it waited), a few stores a block. With `MOODY_HOST_LOG`
  set, Moody prints about once a second how hard the audio callback worked since the last
  line (share of the time, mean of a block) and, for each plug-in in a helper, whether its
  helper's audio thread is in the device's workgroup and the mean and the worst of its
  work and its hop since the last line. The callback's line is printed in process too
  (`MOODY_PLUGIN_HOST=process`), which is what a helper run is measured against.
- **Renders** (to files, freezes, flattens, renders in place, `moody render`) make their
  instances where the project's are: in helpers, each in one of its own. The render's
  thread waits for every block however long it takes, up to `HelperConfig::RENDER` (a
  minute), and the helper, told it renders offline, runs its audio thread at the render
  thread's class (utility), not in real time. Every block the helper does not give back,
  late or gone, is counted, and the render's thread asks after every block of the graph
  (`moody_engine::render::Watch`, from `Backend::watch`): the file being written fails with
  why, and so do those after it, so a render never has a gap. A cancel kills the render's
  helpers, so that one that hangs does not hold it up. A helper whose instance plays and is
  lent to a render is waited for as long as a render's own (`set_rendering`), its audio
  thread left in real time, and counts only the blocks it misses from then on; it is not
  killed on a cancel, so one that hangs then holds the cancel up to a minute. On the same
  song as above (two Helix Native and an EZdrummer 3), a render's own helpers took 3.2 GB
  at their peak beside the playing ones: EZdrummer 2.0 GB, each Helix 650 MB, the render
  itself 50 MB.
- **A render's own instance settles** before its graph is compiled (`RenderPlugins`,
  `Settle`): once loaded, its helper's footprint (`proc_pid_rusage`, as Activity Monitor
  counts it) is read every 25 ms until it has changed by less than 2 MB for the settle
  time (`Plugins::set_render_settle`, the setting `plugin_settle`), or for a minute at
  most. A sampler loads its samples on a thread of its own after `setState` returns, and
  its memory grows until they are in: Kontakt 8's helper went from 1.1 to 1.97 GB in
  0.45 s (2.2 s from a cold disk), growing at every reading, and a render begun before
  that had wrong hits. VST3's `IProgress` would say so, but neither Kontakt nor EZdrummer
  uses it; disk reads do not tell (a load from the file cache reads nothing), and its CPU
  tells less clearly (half a core while it read from disk). Its memory before `setState` returns does pause (half
  a second at 1.1 GB), which is why the reading starts after. An instance in Moody's own
  process is not waited for: the process's memory is everyone's.
- **Each render pass warms its fx** (`Processor::warm`, after `start_render`): four silent
  blocks with the transport stopped where it starts, so that its first block is not the
  first an instance processes. A fresh EZdrummer 3 plays the notes of its first process
  calls late: a hit at a render's first frame came 1024 frames late (after one warm block,
  501), and on time after four. A playing instance had long been warm.
- Not there yet: asking every helper of a block before waiting for any, so that plug-ins
  in helpers run side by side. Of
  the editor: a plug-in's own floating window (a CLAP editor that cannot be embedded) is
  not hidden with the others, and editors of plug-ins hosted in Moody's own process still
  hide by themselves when a helper becomes the active app. The tests join workgroups made
  without a device; that a real device's is read, handed over and joined was seen by hand
  (2026-11-19, ROADMAP M7). Not measured yet: what the same plug-in costs in process on
  that device, at a buffer of 64 frames.

## 9. Storage

```
Night Bus/
├─ Night Bus.moody       project document (JSON, stable key order)
├─ audio/                recordings; immutable; "<track> <timestamp>.wav"
├─ comments.jsonl        comments, append-only
├─ presets/              render presets (presets/render/*.toml), project-local device maps
├─ Renders/              rendered files
└─ .moody/               disposable: journal, autosaves, freeze files, lock, window.json
```

- **Peaks and analysis never sit next to audio.** They live in the OS cache directory keyed
  by content hash (`~/Library/Caches/Moody/…`), so they survive moving the project and are
  shared between projects. A setting can place the cache in `.moody/` for people who sync a
  folder with bandmates and want to avoid recomputing.
- **Decoded audio** is there too (`audio/<content hash>.f32`, `AudioCache`): the samples of
  each source that cannot be mapped as it lies (§7), 32-bit float, a channel after the
  other behind a small header. A file is written under a hidden name and renamed when
  whole, and never written again, so a mapped one never changes under the engine. It is
  as large as the source would be as 32-bit float; nothing clears the cache yet.
- Deleting `.moody/` or the cache loses nothing but time.
- **Journal.** Every action is appended to `.moody/journal` before it is applied. After a
  crash the journal is replayed onto the last saved document. Autosave is a periodic
  snapshot that truncates the journal.
- A lock file names who has the project open; a second opener gets read-only or "open a
  copy". *Open a copy* (palette, File menu, named in the read-only notice) writes the project
  as it is open, with changes not saved, to "<name> copy" beside the original ("<name> copy
  2" and on), and opens that, editable and with a lock of its own. Recordings never change
  after they are written, so those in `audio/` are hard-linked, not copied: no bytes, no
  disk. A file that cannot be linked is referred to in the original's folder by its absolute
  path, and the status line says so. Notes, presets and the view come along; `.moody/` does
  not, but for the files of frozen tracks (linked, or copied).
- **Frozen files** (T-7) are `.moody/freeze/<id>.wav` (`Store::freeze_dir`): cache, as
  they can be made again from the document, which keeps the plug-ins' states. A lost one
  leaves its track playing live until it is frozen again (a frozen folder has several, and
  plays live whole when one is lost). Files no track uses any more are
  not cleaned up yet.
- **Offline media, relink and collect (S-7, S-8), as built.** A source is offline when its
  file cannot be read, or reads with another rate, channel count or length than the
  document recorded. Its items are drawn hatched in the clip colour with "· offline"
  after the name; the status line names what is missing and the Media panel (lower zone,
  File ▸ Media files) opens itself if the zone is free. The panel lists the files items
  use (unused sources are left out), each offline (with why), outside the project, or in
  it. Relink looks through a folder (or the folder of one chosen file) on a thread of its
  own, up to 12 folders deep, skipping hidden entries and links: a file is taken for a
  missing one with the same name and the same rate, channels and length (in its header),
  preferring one with the same content hash; under another name only with the same hash.
  A file chosen for a line (dropped on the panel after clicking the line, or picked with
  the system's chooser) must have the same rate, channels and length. A file of the same
  name and length but other bytes is taken and said so; its new hash is kept. Collect
  copies the files from outside the folder that items use into `audio/`, under their own
  names or the next free one ("kick 2.wav"), reusing a file already there with the same
  content; copies are written under a hidden name and renamed when whole, and a cancel or
  failure removes every copy that job made. Offline files are not collected. Both end in
  one undo step ("Relink media", "Collect media", `Op::SetSource`); undo points the
  document back, the copies stay on disk. Both are refused while the project is read-only.
  The chooser is AppKit's open panel, modeless; with `Options::finder` off (the tests) it
  is never opened.

## 10. Actions and undo

```rust
struct ActionDef {
    id: &'static str,          // "item.split_at_cursor"
    title: &'static str,       // palette entry and undo step name
    contexts: &'static [Context],
    params: &'static [Param],  // typed, with defaults → palette "run with options", scripts, MCP
    enabled: fn(&Session) -> bool,
    run: Run,                  // Edit(fn(&mut Txn, &Args)) | Direct(fn(&mut Session, &Args))
}
```

- The document changes only through primitive edits (`Op` in `moody-model`: insert, remove
  or replace a track, item or source). Applying one returns its inverse.
- An action runs inside a transaction; the transaction records the inverses. One action,
  macro, script run or accepted proposal is one undo step, and a transaction that fails
  is rolled back whole.
- View state (zoom, scroll, cursor, selection) is separate from the document, so undo
  never throws you across the project. Undo does bring back the selection the step
  started from.
- A **proposal** is a transaction applied to a fork of the document. The UI renders the
  diff as a ghost; accept merges it, discard drops it. As built: an action and its arguments
  kept in a comment line; `Session::proposed` runs it on `Session::fork` for the ghost, and
  *Apply* runs it on the session as any action is run.

## 11. API, CLI, scripting, MCP

- **JSON-RPC** over a local socket: `action.list`, `action.run`, `project.query`,
  `analysis.*`, `render.*`, plus change notifications. The GUI can run with the server on
  or off.
- **CLI**: `moody render <project> --preset <name>`, `moody run <project> <script>`,
  `moody actions`, `moody mcp`. Headless, no window, no audio device needed. `moody render`
  is built (`crates/moody/src/render.rs`, flags in DESIGN §13): the same `RenderTask` the
  window runs, so the same preset writes the same bytes (N-8, tested).
- **Lua** scripts live in the user's config folder and register as actions, so they appear
  in the palette and can be bound to keys.
- **MCP** maps tools onto the same API: describe the project, list and run actions, analyse
  transients or loudness, create / inspect / apply a proposal, render. As built (`moody mcp`,
  `crates/moody/src/mcp.rs`, `moody_assistant::mcp` and `relay`): the assistant's tools, an
  answer with a proposal written as a comment line, and `apply`. The window that has the
  project open serves the calls on 127.0.0.1 (the port and a token in `.moody/window.json`):
  the first piece of the local server above, for MCP's calls only. With no window `moody mcp`
  reads the files, and `apply` takes the lock and saves. No other action is run and nothing
  rendered through it (DESIGN §16).

## 12. Configuration

All plain text under the user config directory (`~/Library/Application Support/Moody/`):
`settings.toml`, `keymap.toml`, `macros.toml`, `themes/*.toml`, `device-maps/*.toml`,
`drum-maps/*.toml`, `render-presets/*.toml`, `scripts/*.lua`. Files are watched and applied
live.

## 13. Risks

| Risk | Mitigation |
|---|---|
| UI toolkit cannot deliver the timeline feel (gestures, text, 120 Hz) | M0 spike builds the real timeline with real gestures before anything else depends on it |
| VST3 hosting edge cases eat months | CLAP first; VST3 behind the same trait; test against a fixed list of the plugins actually used |
| Plugin editor windows inside a GPU-drawn UI | Plugin editors open as their own native windows from the start |
| Time-stretch and pitch quality | Stretcher and shifter are Moody's own and swappable (`Stretcher`, `Shifter`); pitch editing is deliberately late, its tools built first (D-15) |
| Held-key shortcuts get stuck when a modifier changes what a key types (found in the feel spike: `[` vs `{`) | Keymap matches physical keys; held state is tracked per physical key and cleared when its modifier is released or focus is lost |
| First audio callbacks after a stream starts are slow (cold memory; found in the sound spike) | Process one block before starting the stream; join the OS audio workgroup |
| Scope | The roadmap's first usable release is "record and comp a song", nothing more |
| Solo maintainer | Headless core with tests; text formats; no feature without an action |
