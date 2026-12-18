# Projects made by REAPER itself

Each `<name>.rpp` was written by REAPER (version in `reaper-version.txt`) running `<name>.lua`
through its API, so the meaning of every field is known from the call that set it:

    REAPER -nosplash -newinst -new <name>.lua

The script saves the project once before building it, so media is given and stored relative to
the project (`Audio/…`), and quits once it has returned. `items`, `mix` and `tempo` were then
rendered by REAPER to `<name>.render.wav` (the master, 48 kHz, 32-bit float, the whole project),
which are not kept here (19 MB): the null tests render them afresh on a machine with REAPER:

    REAPER -nosplash -newinst -renderproject <name>.rpp

Media: `Audio/sine440-stereo.wav` and `Audio/sine660-mono.wav`, 1 s at half scale, 48 kHz, 24 bit.

What the files showed:

- `ColorToNative(r, g, b)` on macOS is `r << 16 | g << 8 | b`, and the 0x1000000 flag marks a
  colour as set. The file does not store colours alike: an item's RGB(10, 200, 30) is
  `COLOR 17483806 B` (0x10AC81E, the native order) and markers are native too, but the track's
  red, `I_CUSTOMCOLOR` 0x1FF0000 through the API, is `PEAKCOL 16777471` (0x10000FF:
  `b << 16 | g << 8 | r`, Windows' order). Read back, both give the RGB that was set.
- An item's `VOLPAN` is `item volume, take pan, take volume, -1`: item 0.5, take pan -0.3 and
  take 0.25 give `VOLPAN 0.5 -0.3 0.25 -1`. A second take has its own `TAKEVOLPAN pan vol -1`.
- `FADEIN shape len 0 shape 0 curve curve …`: shape 2, 0.1 s, curvature 0.4 is
  `FADEIN 2 0.1 0 2 0 0.4 0.4 1 0 0 1 0 0`. Items get a default 10 ms fade unless one is set.
- A reversed take (action 41051) becomes a `<SOURCE SECTION … MODE 3>` around the file, and its
  `SOFFS` is counted from the end of the source (0.25 for a 0.75 s item of a 1 s file).
- `PLAYRATE rate preserve-pitch semitones …`: `PLAYRATE 1.5 0 0 …`, `PLAYRATE 1 1 3 …`.
- Sends are written on the receiving track: `AUXRECV source-index mode volume pan …`, mode 0
  post-fader, 1 pre-fx, 3 pre-fader post-fx.
- The folder that closes two levels is `ISBUS 2 -2`; a folder is `ISBUS 1 1`.
- A solo silences a track that only receives from a soloed one: the buses in `mix` defeat solo
  (`MUTESOLO 0 0 1`) to be heard in the render. The muted and the no-master tracks are silent.
- Tempo points are `PT time bpm shape [num/denom packed as denom << 16 | num …]`; shape 0 is the
  gradual change into the next point, 1 a step.
- A volume envelope's points are stored as amplitude whether `VOLTYPE 1` (fader scaling) is set
  or not; only the API's values (`ScaleToEnvelopeMode`) and the interpolation differ. This
  REAPER's preference gives new volume envelopes fader scaling, so `env.lua` sets each one's.
- Fixed lanes: `FREEMODE 2`, `ITEMLANES 4`, an item's lane in `YPOS top height`, which lanes
  play in `LANESOLO` (a mask), and the comp areas as `LINKEDLANE start end source-lane …`; the
  comp lane is lane 0, named `C1`, and holds copies of the parts it plays.
- Stretch markers are `SM take-seconds source-seconds + …` on the take: the first number is in
  the take's time (the item's seconds times `PLAYRATE`), the second the file's second. Before
  the first marker and after the last the take plays at its rate, so the item's start need not
  play `SOFFS` (`song`: a marker at 0.3 s playing 0.4 s starts the item at 0.1 s of the file).
  The rate's last field, 0.0025, is the 2.5 ms crossfade at each marker.
- A frozen folder (action 41223) holds `<FREEZE` with a `FREEZE_CHILD_MAINSEND_ON_GUID` for
  each track in it, whose `MAINSEND` it turns off, and plays its render as an item of its own.
  REAPER writes the render to its default media folder; `song.lua` moves it to `Audio/`.
- A frozen track (not a folder) keeps its items and fx in `<FREEZE 0` (an `<FXCHAIN` and its
  `<ITEM`s) and plays its render as its one item, marked `FREEZE start length 0`; the render
  starts with the first item, not the song, and runs on for the fx's tail. Rendered before the
  fader, as Moody freezes, so the import freezes it in Moody on that render.
- A take's effects are a `<TAKEFX` chunk in the item, after the take's source.
- Plug-in state (`fx`, `stock`): a `<VST` chunk is base64, each line decodable alone: the id, a
  magic, the pins, the data's size, the data, the program's name. A VST3's data is the
  component's state (`u32` size, `u32` 1, bytes) and the controller's after it: Surge XT's
  component holds exactly what its CLAP twin saved. A CLAP's is its `<STATE>`, raw.
- Reaper's own effects are VST2, each with a layout of its own (`moody-reaper/src/fx.rs`).
  `stock.lua` sets parameters of ReaComp, ReaGate, ReaLimit, ReaEQ, ReaDelay and ReaVerbate
  and writes `stock.txt`, what REAPER showed for each, which the import is checked against.
  Rendered by hand-written chunks: ReaDelay's musical length is in eighth notes; ReaEQ's
  band types are 0 low shelf, 1 high shelf, 2, 8 and 9 bells, 3 low-pass and 4 high-pass at
  12 dB an octave, 5 all-pass, 6 notch, 7 and 10 band-pass; ReaVerb's echo generator decays
  from its fourth value to its fifth over its length (its second, in ms, after the first).
  A ReaVerb loading an impulse file holds a `FILELDR` element: a `u32` (60) and the file's
  path, NUL-ended; it becomes a Convolution of that file.

`song` against REAPER's render (2026-11-30): the frozen folder, the take with a flat ReaEQ and
the 0.8x take cancel (the folder to -57 dB: REAPER's render of a freeze is not its live mix to
the bit); the markers at rate 1 cancel except within the 2.5 ms crossfades (-35 dB over the
quarter second); with markers at rate 1.25 REAPER plays half a millisecond later after the
first marker, which Moody does not, so that take does not cancel.
- In a MIDI source, an event that is not a channel message is a chunk `<X delta 0 …>` holding
  the event's bytes as base64, in line with the `E` events, its delta counted as theirs: a meta
  event as `FF type length data` (a track name, `0 0 0 0 3 Name` on the opening line; what a
  MIDI file made into a take brings: its name and key), system exclusive as `F0 … F7` (the
  API's bytes are given without them; `meta`).
- Click sources (`click`, 2026-12-01). `Insert click source` (40013) makes an item whose source
  is `<SOURCE CLICK` with `AUTO 1 0` (it follows the project's tempo and signatures), `VOL
  accent beat` (the peaks REAPER renders), `FREQ`, `SAMPLES`, `PATTERNSTR` and `MULT`, the
  metronome's settings when it was made. A time signature marker carries a pattern of its own
  at its end, `PT … sig 0 flags 0 "" 0 bits 0 ABBB`; the API has no call for it, so
  `click.lua` writes it into the tempo envelope's chunk. Rendered by REAPER and measured with
  `tools/reaper_click.py` (`click.onsets.txt`): each beat sounds as the pattern of the marker in
  force says, whether its flags have 8 or not: `A` the accent (1760 Hz, the first volume), `B`
  880 Hz, `C` 660 Hz, `D` 440 Hz (the others at the second volume), `.` a rest. REAPER writes
  any other letter back as `.`, and the string, not `bits`, is what plays. With `AUTO 1` the
  source's own `PATTERNSTR` and `MULT 4` are not heard, nor its offset: an item moved after it
  was made still clicks on the song's beats, in 7/8 and 6/8 on the eighths. `AUTO 0` with `BPM
  150` and `BPI 3 4` clicks at its own tempo from the item's start, the pattern cut to 3 beats.
  Moody's click regions land on REAPER's sample (within the one the detector can tell) through
  the gradual change and the odd metres; so did Beer's "The Great Nothing" (720 clicks, 70 to 80
  bpm, 4/4 and 8/8).
