'use strict';
function resetExtras() { S.panel = 'mixer'; S.out = { mixer: null, editor: null }; S.wopen = {}; S.task = { render: null, media: null, arrangement: null, comments: null, props: null }; S.thread = null; S.draft = null; S.find = null; S.mfile = null; fiReset(); S.cfilter = 'open'; S.cshow = false; S.glanes.comments = false; S.pick = null; S.edClick = false; S.lanesOpen.clear(); S.autoShown = false; S.transients = false; S.ghost = null; S.settings = null; S.about = null; S.pal = null; S.arr = null; S.arrAt = null; S.edWhy = null; S.tool = 'select'; S.range = { a: 18, b: 26, on: true }; S.loop = true; LANES.gr.forEach(l => l.aud = false); desel(); }
const calm = () => { resetExtras(); S.ed.au = null; S.ed.grid = null; S.mixerMode = 'shown'; S.msg = ''; S.sheet = null; S.plugwins = []; S.detail = null; S.left = null; S.lower = true; S.hidden.clear(); S.set = null; S.hpreset = 'record'; S.header = buckets(HPRESET.record); T.forEach(t => { if (t.kind === 'folder') t.open = true; }); };
Object.assign(DEMOS, {
  takes: () => { calm(); S.panel = 'mixer'; S.lower = false; S.lanesOpen.add('gr'); S.tool = 'draw'; S.sel = new Set(['gr']); S.msg = 'Draw tool: swipe along a take to make it play; drag a cut in the row above'; },
  automation: () => { calm(); S.lower = false; S.autoShown = true; S.sel = new Set(['vox']); S.msg = 'A shows and hides the automation lanes'; },
  items: () => { calm(); S.lower = false; S.transients = true; desel(); ITEMS.vox[0].sel = true; S.tool = 'select'; S.msg = 'Move over an item: its corners are fades, its edges trim, the top middle is gain'; },
  editor: () => { calm(); S.ed.tid = 'bass'; S.ed.i = 0; byId('bass').drum = false; S.edWhy = null; S.panel = 'editor'; S.focus = 'editor'; S.sel = new Set(['bass']); },
  drums: () => { calm(); S.ed.tid = 'drums'; S.ed.i = 3; byId('drums').drum = true; S.edWhy = null; S.panel = 'editor'; S.focus = 'editor'; S.sel = new Set(['drums']); },
  quint: () => { DEMOS.drums(); S.ed.grid = { v: .25, n: 5, m: 4 }; const it = ITEMS.drums[3], N = [];
    for (let b = 0; b < 7; b++) { N.push({ s: b, d: .2, p: 42, v: 92 }, { s: b + .6, d: .2, p: 42, v: 64 }); if (b % 2 === 0) N.push({ s: b, d: .2, p: 36, v: 112 }); else N.push({ s: b, d: .2, p: 38, v: 104 }); }
    [[50, 100], [50, 88], [47, 98], [47, 90], [45, 110]].forEach(([p, v], i) => N.push({ s: 7 + i * .2, d: .2, p, v })); it.notes = N; S.msg = 'Grid: 1/16 quintuplets: five to a beat. The hats shuffle on the first and fourth, the fill takes all five'; },
  comments: () => { calm(); S.lower = false; S.cshow = true; S.glanes.comments = true; S.task.comments = TASK0('comments'); S.loop = false; S.pos = 8; S.viewStart = 0; desel(); S.thread = { id: 'c1' }; S.msg = 'A click on a pin opens its conversation; ⌥C adds a comment on what is selected'; },
  commentsread: () => { DEMOS.comments(); S.pos = 4; S.task.comments = { x: 880, y: 96 }; S.thread = { id: 'c8', win: true }; S.msg = 'A click on a row opens its conversation here, whole; ‹ or Esc goes back to the list'; },
  arrangement: () => { calm(); S.task.arrangement = TASK0('arrangement'); S.arr = 'live'; S.loop = false; S.playing = false; S.pos = 0; S.viewStart = 0; },
  render: () => { calm(); S.task.render = { x: 80, y: 150 }; },
  clickp: () => { calm(); S.panel = 'editor'; S.edClick = true; S.sel = new Set(['click']); },
  media: () => { calm(); S.task.media = { x: 260, y: 150 }; S.mfile = MEDIA.findIndex(m => m[3] === 'off'); if (S.mfile < 0) S.mfile = 0; },
  info: () => { calm(); S.lower = false; S.isec = {}; desel(); ITEMS.vox[0].sel = true; S.sel = new Set(['vox']); S.task.props = TASK0('props'); S.msg = 'Properties… in an item’s menu, or ⌘I: the window follows the selection'; },
  windows: () => { calm(); S.out.mixer = { x: 176, y: 128, w: 790, h: 352 }; S.wopen.mixer = true; S.ed.tid = 'bass'; S.ed.i = 0; byId('bass').drum = false; S.panel = 'editor'; S.focus = 'editor'; S.sel = new Set(['bass']); S.msg = 'The mixer is in a window of its own and the Editor is below'; },
  palette: () => { calm(); S.pal = { mode: 'search', q: '', hi: 0, cmd: null }; },
  settings: () => { calm(); S.settings = 'Recording'; },
  about: () => { calm(); S.about = { q: '', i: 6 }; },
  drop: () => { calm(); S.lower = false; S.ghost = { b: 4 }; S.msg = 'Two files held over the lanes: one lands on Vocal, one makes a track'; },
});
['frzLive', 'frzIng', 'frzOn', 'frzLost', 'frzRip'].forEach(id => { const el = document.getElementById(id); if (el) el.innerHTML = ic('freeze', 's12'); });
win.addEventListener('pointerdown', e => { const g = e.target.closest && e.target.closest('.lgrip'); if (!g || e.button) return; if (e.detail >= 2) { S.lowerH = 360; return render(); } drag = { kind: 'lgrip', y: e.clientY, h0: S.lowerH }; }, true);
window.addEventListener('pointermove', e => { if (!drag || drag.kind !== 'lgrip') return; S.lowerH = clamp(drag.h0 + drag.y - e.clientY, 200, 480); const el = win.querySelector('.lower'); if (el) el.style.height = S.lowerH + 'px'; drawLanes(); drawEditor(); });
(function tables() {
  const sheet = [
    ['prev', 'Prev section', '⌥['], ['next', 'Next section', '⌥]'], ['stop', 'Stop', '⏎'], ['play', 'Play', '␣'], ['record', 'Record', 'R'], ['loop', 'Loop', 'L'], ['preroll', 'Pre-roll', ''], ['click', 'Click', 'C'], ['snap', 'Snap', ''],
    ['inspector', 'Inspector', 'I'], ['tracks', 'Track list', '⌃T'], ['mixer', 'Mixer', '⌘1'], ['editor', 'Editor', '⌘2'], ['render', 'Render', '⌘3'], ['search', 'Search', '⌘K'],
    ['freeze', 'Freeze', ''], ['mono', 'Mono', ''], ['stereo', 'Stereo', ''], ['lanes', 'Takes', ''], ['automation', 'Automation', ''], ['monitor', 'Monitoring', ''], ['group', 'Edit as one', ''], ['fx', 'Fx', ''], ['instrument', 'Instrument', ''], ['open', 'Open window', 'V'], ['power', 'Bypass', ''],
    ['eye', 'Shown', '⌃H'], ['mic', 'Input', ''], ['speaker', 'Output', ''], ['capture', 'Capture', '⇧R'], ['path', 'Sends / path', ''], ['layout', 'Layout', ''], ['arr', 'Arrangement', '⌘4'], ['media', 'Media files', '']];
  document.getElementById('iconSheet').innerHTML = sheet.map(([i, n, k]) => `<div>${ic(i)}<span>${n}</span>${k ? `<small>${k}</small>` : ''}</div>`).join('');
  const st = (cls, inner, style = '') => `<span class="${cls}" style="${style}">${inner}</span>`;
  document.getElementById('specimen').innerHTML = `<div class="specrow"><span></span><span>rest</span><span>hover</span><span>press</span><span>on</span><span>not now</span></div>
    <div class="specrow"><span>Header buttons</span><span class="cell">${st('tb', 'M')}${st('tb', 'S')}${st('tb', 'R')}</span><span class="cell">${st('tb', 'M', 'background:var(--btnh);color:var(--text)')}</span><span class="cell">${st('tb', 'M', 'background:var(--btnp);color:var(--text)')}</span><span class="cell">${st('tb m on', 'M')}${st('tb s on', 'S')}${st('tb r on', 'R')}</span><span class="cell">${st('tb', 'R', 'opacity:.35')}</span></div>
    <div class="specrow"><span>Icon toggles</span><span class="cell">${st('b', ic('loop'))}</span><span class="cell">${st('b', ic('loop'), 'background:var(--btnh);color:var(--text)')}</span><span class="cell">${st('b', ic('loop'), 'background:var(--btnp);color:var(--text)')}</span><span class="cell">${st('b on', ic('loop'))}</span><span class="cell">${st('b', ic('loop'), 'opacity:.35')}</span></div>
    <div class="specrow"><span>Transport</span><span class="cell">${st('b', ic('play'))}${st('b rec', ic('record'))}</span><span class="cell">${st('b', ic('play'), 'background:var(--btnh);color:var(--text)')}</span><span class="cell">${st('b', ic('play'), 'background:var(--btnp);color:var(--text)')}</span><span class="cell">${st('b playing', ic('play'))}${st('b rec on', ic('record'))}</span><span class="cell">${st('b rec', ic('record'), 'opacity:.35')}</span></div>
    <div class="specrow"><span>Chips</span><span class="cell">${st('chip', 'in 1')}</span><span class="cell">${st('chip', 'in 1', 'background:var(--btnh);color:var(--text)')}</span><span class="cell">${st('chip', 'in 1', 'background:var(--btnp);color:var(--text)')}</span><span class="cell">${st('chip inst', '<i class="dot"></i><span>EZdrummer</span>')}</span><span class="cell">${st('chip', 'in 1', 'opacity:.35')}</span></div>
    <p style="font-size:11.5px;color:var(--dim)">Rest is quiet: a faint glyph on a barely-there ground. Hover lifts the ground one step and the glyph to full text colour. Press lifts it once more. On fills with the button's own colour: mute, solo and arm their tokens, everything else the accent. A button that is on lifts too: its colour goes one step toward the text's under the pointer, and two while pressed. A control that does not apply now is drawn at a third and does not react; a control that never applies to this track is not drawn, and its place is kept.</p>`;
})();
new ResizeObserver(() => drawLanes()).observe(win);
matchMedia('(prefers-color-scheme: dark)').addEventListener?.('change', () => drawLanes());
new MutationObserver(() => drawLanes()).observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] });
render();
requestAnimationFrame(tick);
if (document.fonts && document.fonts.ready) document.fonts.ready.then(() => { fitLines(win); drawLanes(); });
