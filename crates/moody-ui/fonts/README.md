# The window's own faces

Beside egui's Ubuntu Light (its proportional text) and Hack (its monospace), the window
draws in two more faces of Ubuntu, which `src/kit/font.rs` builds in:

| File | Family | Used for |
|---|---|---|
| `Ubuntu-Medium.ttf` (about 330 KB) | `kit::font::bold` | a lettered button's M S R ø F; anything set in bold |
| `Ubuntu-LightItalic.ttf` (about 400 KB) | `kit::font::italic` | anything set in italic |

Both are Ubuntu 0.83, the version of egui's Light, unchanged, from Google Fonts
(`github.com/google/fonts`, `ufl/ubuntu/`). Copyright 2010, 2011 Canonical Ltd., under the
Ubuntu Font Licence 1.0, which allows bundling them with closed-source software. The licence's
text has to go with them: the About window has it already, through egui's
`epaint_default_fonts`, and a test in `font.rs` checks that it stays there.

Medium rather than Bold: Bold was tried too. It is further from the design's semibold, and at
9 and 10 points its letters close up.
