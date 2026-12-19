# Moody

Moody is a DAW I am ~~making~~ generating mostly for myself: for recording ideas, writing songs with my bands, and
recording and editing guitar, bass, vocals and MIDI.

The main idea here is to create a DAW that won't get in your way, is predictable, and it
should not feel overly complicated.

I've used Cubase, Logic, and then REAPER, which my current bands use. Each does things I
love and things that get in my way. Cubase is lovely to edit in, but slow to start and
expensive to ask bandmates to buy. REAPER does nearly everything, but I spent weeks tuning
its settings until clicking, zooming and recording felt like something familiar and workable.
Moody is now being made the way I actually want to use a DAW: quick to start, clean to look at, 
made for a trackpad, with defaults that make sense.

It is still an alpha and it will most likely surprise you now and then. Let me know when it does!

![Moody's window: a small song with drums, guitars with takes, bass, vocals and keys](site/img/window.png)

There is more about it on [moody-beer-studios.github.io](https://moody-beer-studios.github.io/),
and [the docs](https://moody-beer-studios.github.io/docs/) show how to record, edit and mix in it.

## Boring stuff

- Records audio and MIDI, with pre-roll, punch in and out, and takes in lanes to comp from.
- Edits items with fades, stretching and transients, and quantises audio to the grid.
- A piano roll and a drum grid
- Folder tracks that sum their children, sends, freezing and automation.
- Built-in effects (EQ, compressor, reverbs, delays
- Built-in instruments (sampler, drum machine)
- Hosts VST3 and CLAP plug-ins, each in its own process, so a crashing plug-in leaves Moody
  running.
- Renders to WAV and MP3, whole songs, sections and stems, with a render matrix.
- Create and import from template projects.

## Special Sauce

- Starts in about 200ms (on my MacBook M1) so no loading screens. VSTs and plugins load in the
  background. No more waiting.
- Command-palette: CMD (or Ctrl) + K opens the command palette and let's you find anything.
- Use your trackpad to quickly sketch drums and midi parts, with velocity controlled by the surface
  area of your fingers (on supported trackpads).
- Build your own (guitar) pedal board with built-in and external (VST) effects. Amp can load
  .nam ([NeuralAmpModeler](https://www.neuralampmodeler.com)) captures.
- Play a modelled piano, which is simulated in the fullest detail.
- Converts REAPER projects and can import your (customized) REAPER keyboard shortcuts along.
- UI should be fairly usable on laptop screens. Mixer should be mostly redundant by what the
  track controls offer.
- CLI and MCP support: connect your agent and go wild. Also configurable from within Moody
  where you can use comments to fix the boring stuff for you.
- Comments that can be placed on any selection of items or on tracks or a specific places in
  the song. Use 'tags' with your band mates names to have clear async communication.

## Cherry on Top

- Recording riffs with punch in/out will use transient detection to make sure the first
  note you play is fully included, even it was a bit before the punch-in. Should save a lot of
  edit time later on.

There are already too many details to list here, so the rest you'll have to discover for yourself.

[CHANGELOG.md](CHANGELOG.md) says what changed in each version.

## Getting it

Download the latest version from [Releases](../../releases). Once it runs, Moody keeps itself
up to date.

| System | Download | First start |
|---|---|---|
| macOS 11 or newer | `Moody-…-macos-universal.dmg` | Open it and drag Moody to Applications. |
| Windows 10 or newer | `Moody-…-windows-x64-setup.exe` | Windows warns about a new app: More info, then Run anyway. |
| Ubuntu, Debian | `moody_…_amd64.deb` (or `arm64`) | `sudo apt install ./moody_…_amd64.deb` |
| Other Linux | `moody-…-linux-x86_64.tar.gz` (or `aarch64`) | `tar -xzf moody-….tar.gz --strip-components=1 -C ~/.local` |

On Linux Moody needs ALSA (or PipeWire's ALSA support) and a desktop with Vulkan or OpenGL.
I use the Mac version myself, mostly. I test the Linux build from time-to-time, but I don't
have a Windows machine available so there I'm dependent on your feedback.

## Building it yourself

You need the latest stable Rust, and on Linux the ALSA headers (`libasound2-dev` on Debian
and Ubuntu).

```sh
cargo run --release
```

`docs/` has how Moody is meant to behave ([DESIGN](docs/DESIGN.md)), what it must do
([SPEC](docs/SPEC.md)), how it is built ([ARCHITECTURE](docs/ARCHITECTURE.md)) and what comes
next, possibly ([ROADMAP](docs/ROADMAP.md)).

## Telling me about problems

Please open an [issue](../../issues) when something is wrong or when you have an idea. When
Moody crashes, it offers to send a report at the next start; Help → Send feedback sends one
any time. You can also send ideas and feedback direct from Moody this way, without it crashing.

I'm not taking pull requests for now. Moody moves fast and I'd rather hear what you need than
merge code I then have to rework. That may change later.

## Privacy

Moody sends nothing unless you ask it to. A crash report or feedback goes out only when you
press Send, and the window shows you what is in it first. The update check asks GitHub
whether there is a new version, and nothing else.

## Licence

Moody is free software under the [GNU General Public License, version 3 or later](LICENSE).
The parts it is built from, and their licences, are listed in About Moody.
