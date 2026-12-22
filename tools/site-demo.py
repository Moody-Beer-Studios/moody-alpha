#!/usr/bin/env python3
"""Copies the design page's mock of the window into site/demo/mock, for the live windows in the docs.

    tools/site-demo.py

The parts named below are taken from docs/design/window-layout as they are, without their comments
(they are notes to ourselves). What the docs add (their own song, the keys the mock leaves out, the
pointer that shows each step) is written by hand in site/demo. Run it when the design page changes,
and look at the docs after: site/demo/README.md says how.
"""
import pathlib
import re

ROOT = pathlib.Path(__file__).resolve().parent.parent
FROM = ROOT / "docs/design/window-layout"
TO = ROOT / "site/demo/mock"
# Only what the app has: no part that is still a proposal.
PARTS = """01-base 02-top-and-headers 03-mixer-and-status 04-pointer-and-keys 05-project 06-lanes
07-docks-and-midi-editor 08-arrangement-and-comments 09-panels 10-menus-and-actions 11-audio-editor
12-states-and-start 19-follow 20-trackpad 23-trackpad-notes 25-renders 29-menufilter 33-strum 34-replace
35-autoedit""".split()
# A slash after one of these begins a regular expression, not a division.
BEFORE_REGEX = re.compile(r"(^|[(,=:\[!&|?{};+\-*%~^<>]|\b(return|typeof|case|in|of|delete|void))\s*$")


def strip_js(s: str) -> str:
    """The script without its comments. Knows strings, templates and regular expressions."""
    out, i, n = [], 0, len(s)
    depth = []  # the braces open inside each ${ } we are in

    def template(i: int) -> int:  # the text of a template, to its end or its next ${
        while i < n:
            c = s[i]
            if c == "\\":
                out.append(s[i : i + 2])
                i += 2
            elif c == "`":
                out.append(c)
                return i + 1
            elif s.startswith("${", i):
                out.append("${")
                depth.append(0)
                return i + 2
            else:
                out.append(c)
                i += 1
        raise ValueError("a template without an end")

    while i < n:
        c = s[i]
        if s.startswith("//", i):
            i = s.find("\n", i) if "\n" in s[i:] else n
        elif s.startswith("/*", i):
            i = s.index("*/", i) + 2
        elif c in "'\"":
            m = re.compile(r"%s(?:\\.|[^%s\\])*%s" % (c, c, c), re.S).match(s, i)
            out.append(m[0])
            i = m.end()
        elif c == "`":
            out.append(c)
            i = template(i + 1)
        elif c == "/" and BEFORE_REGEX.search("".join(out[-12:])):
            m = re.compile(r"/(?:\\.|\[(?:\\.|[^\]\\])*\]|[^/\\\n])+/\w*").match(s, i)
            out.append(m[0])
            i = m.end()
        elif depth and c == "{":
            depth[-1] += 1
            out.append(c)
            i += 1
        elif depth and c == "}":
            out.append(c)
            i += 1
            if depth[-1]:
                depth[-1] -= 1
            else:
                depth.pop()
                i = template(i)
        else:
            out.append(c)
            i += 1
    return tidy("".join(out))


def tidy(s: str) -> str:
    return "\n".join(l.rstrip() for l in s.splitlines() if l.strip()) + "\n"


def main() -> None:
    TO.mkdir(parents=True, exist_ok=True)
    for old in TO.iterdir():
        old.unlink()
    for part in PARTS:
        js = strip_js((FROM / "mock" / f"{part}.js").read_text())
        if part == "01-base":  # the docs fit a song to the width there is
            assert js.count("const PXB = 30;") == 1
            js = js.replace("const PXB = 30;", "let PXB = 30;")
        (TO / f"{part}.js").write_text(js)
    css = re.sub(r"/\*.*?\*/", "", (FROM / "page.css").read_text(), flags=re.S)
    (TO / "window.css").write_text(tidy(css))


main()
