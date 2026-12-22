# What's changed

Each release of Moody, newest first. Moody shows the part since your last version after an
update.

## 0.1.0-alpha.3

Stretching sounds better, rendering can do more, and REAPER projects open from inside Moody.

One thing to know before you update: anything you stretched or transposed in the first alpha
may sound a little different, because the stretching itself changed. (There is no alpha.2: a fix
came in just before it went out.)

### New

- An item can be stretched as a voice or as held chords. Right-click it and look under Stretch.
- Rendering stems without their effects, and normalizing to a peak or a loudness. Each file draws
  its waveform while it renders and marks where it clipped.
- Open… takes a REAPER project (.rpp) and makes a Moody project beside it. Dropping one on the
  window works too.
- The click can have its own pitch on every beat, set in the click's bars.
- The master's and the monitor's rows can be resized and hidden, each on its own.
- A command in the palette that types one value for all selected automation points.

### Better

- Stretching keeps the attack of each hit, and low notes stay steady.
- A new idea starts with one armed track, so you can record right away.
- The timeline scrolls along when you drag a track near its top or bottom.
- The ruler marks its bars and beats, and the numbers no longer sit on the range.
- The tooltip of a track's lanes button shows its key, T.

### Fixed

- On a Mac, recordings land where you played them, also when you never measured the round-trip
  latency. With a MacBook's own microphone they used to land almost 30 ms late. Recorded MIDI
  shifts by a few milliseconds too. What you already recorded stays where it is.
- An audio file outside the project's folder that another program changes while Moody plays it
  can no longer crash Moody.
- A file louder than +20 LUFS no longer measures as silent.

## 0.1.0-alpha.1

The first version anyone besides me gets to try. It is an alpha: expect some rough edges. I
would appreciate it if you let me know of any you encounter!

What is in it:

- Recording audio and MIDI, with pre-roll, punch in and out, and takes in lanes to comp from.
- Editing items: fades, splits, stretching, transients, and quantising audio to the grid.
- A MIDI editor with a piano roll and a drum grid, and playing notes and drums on the trackpad.
- Folder tracks, sends, freezing, automation, and a track header that does the mixer's work.
- Built-in effects (EQ, compressor, reverbs, delays, guitar pedals, an amp with .nam captures,
  cabinets, a pedal board) and instruments (a modelled piano, a sampler, a drum machine).
- VST3 and CLAP plug-ins, each in a process of its own so one that crashes does not take Moody
  with it.
- Opening REAPER projects, and bringing your REAPER keys along.
- Rendering to WAV and MP3, whole songs or stems.
- A palette for every action, typing to filter any menu, and project templates.
- Logs, and crash reports you can look at and send, or not. Nothing leaves your computer
  unless you press Send.
