# The docs' live windows

The windows in the docs that move, and that a reader can take over. Each is `index.html#<tour>` in a frame.

- `mock/`: the design page's drawing of the window (`docs/design/window-layout`), only the parts that are used and
  without their comments. Written by `tools/site-demo.py`; never edit it here. Run the tool again when the design
  has changed, then look at the demos.
- `song.js`: the docs' own song, and waveforms that look played. `song()` puts everything back.
- `levels.js`: the meters. They follow the song and fall as the app's do, with a line that holds the loudest of the last seconds.
- `hands.js`: what the app does and the mock does not: ⌥ cuts and copies, ⌃ stretches, time ranges, recording, undo.
  It follows the app's table of gestures (`crates/moody-ui/src/gestures`).
- `sound.js`: a small kit and a plucked string, silent until the reader presses Sound.
- `player.js`: the hand that does the steps, and handing over to the reader.
- `tours.js`: the demos. Each has its starting state, its steps (what is said, what the hand does) and what to try after.

`site/docs/live.js` has the bar under a window and decides when one loads and plays. In a page:

```html
<figure class="live" data-demo="takes" data-h="300"><img src="../img/takes.png" alt="…"><figcaption>…</figcaption></figure>
…
<script src="live.js" defer></script>
```

`data-h` is the window's height, `data-w` the width it needs at least (760 when left out; a narrower page shrinks it,
then pans). The picture is what a reader without scripts sees; a figure with none is written with `hidden`.

To look: `python3 -m http.server -d site 8000`, then <http://localhost:8000/docs/>.
