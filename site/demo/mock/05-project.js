'use strict';
Object.assign(IC, {
  arr: '<rect x="2" y="2.5" width="8" height="3" rx=".8"/><rect x="2" y="6.5" width="12" height="3" rx=".8"/><rect x="2" y="10.5" width="5" height="3" rx=".8"/>',
  media: '<path d="M3.5 2.5h6l3 3v8h-9z"/><path d="M9.5 2.5v3h3"/>',
  layout: '<rect x="2" y="2.5" width="12" height="11" rx="1.2"/><path d="M2 9.5h12M6 2.5v7"/>',
});
const clamp = (v, a, b) => Math.max(a, Math.min(b, v));
function setMsg(m) { S.msg = m; const el = win.querySelector('#msg'); if (el) el.textContent = m; }
T.splice(T.findIndex(t => t.id === 'vox'), 0, { id: 'bass', name: 'Bass', c: 1, kind: 'midi', parent: null, input: 'MIDI', inst: 'Surge XT', vol: -3, pan: 0, fmt: 'stereo', fx: [{ n: 'Saturator', on: true }], sends: [], out: 'master' });
levels.bass = { l: 0, r: 0, tl: 0 };
byId('gl').auto = 'read'; byId('drums').drum = true;
const LANES = { gr: [
  { name: 'Take 1', c: 1, items: [mk(2, 12.8, '', 3), mk(18, 26.2, '', 5)] },
  { name: 'Take 2', c: 4, items: [mk(2, 18, '', 4)] },
  { name: 'Take 3', c: 5, items: [mk(10, 18, '', 8), mk(18, 24, '', 9, { mute: true })] },
] };
const COMP = { gr: [[2, 9, 0], [9, 14, 1], [14, 18, 2, .5], [18, 26.2, 0]] };
const AUTO = {
  gl: [{ name: 'Helix Native · Snapshot', steps: [[2, 'Clean'], [10, 'Crunch'], [18, 'Big Lead']] }],
  vox: [{ name: 'Volume', unit: ' dB', min: -12, max: 6, def: -2.5, pts: [[8, -2.5], [13, -2.5], [14, 1], [17.5, 1], [18, -6], [20, -2.5]] }, { name: 'EQ · Band 3 gain', unit: ' dB', min: -12, max: 12, def: -2, pts: [] }],
};
const SECTIONS = [{ id: 'intro', a: 0, b: 2, n: 'Intro', c: 4 }, { id: 'riff1', a: 2, b: 18, n: 'Riff 1', c: 0 }, { id: 'riffage', a: 18, b: 26, n: 'Riffage', c: 1 }];
const MARKERS = [{ b: 14, n: 'Fill' }];
const ARRS = [{ id: 'live', name: 'Live', entries: [{ s: 'intro', n: 1 }, { s: 'riff1', n: 1 }, { s: 'riffage', n: 2 }, { s: 'riff1', n: 1 }] }, { id: 'short', name: 'Short', entries: [{ s: 'riffage', n: 4 }] }];
Object.assign(S, { panel: 'mixer', lanesOpen: new Set(), autoShown: false, transients: false, range: { a: 18, b: 26, on: true }, hot: null, focus: 'timeline',
  arr: null, arrAt: null, pal: null, recent: [], settings: null, ghost: null, pick: null, lowerH: 360, out: { mixer: null, editor: null }, wopen: {}, task: { render: null, media: null, arrangement: null }, edClick: false,
  ed: { tid: 'bass', i: 0, key: { root: 4, scale: 'Minor' }, q: 100 }, edWhy: null,
  rtick: new Set(['master:song', 'master:arr:live', 'gtr:song', 'drums:song']), rset: { Format: 0, Bits: 1, Bitrate: 3, Rate: 0, Dither: 0, Stems: 0, Channels: 0, MIDI: 0, 'Plug-ins': 0 },
  jobs: [{ id: 1, p: 1, files: [['Idea - Master - Song.wav', '−14.2 LUFS · −1.0 dBTP']] }] });
TP.arrangement = { name: 'Arrangement that plays', icon: 'arr' }; TPRESET.centre.push('arrangement'); S.top = buckets(TPRESET);
const secById = id => SECTIONS.find(s => s.id === id), curArr = () => ARRS.find(a => a.id === S.arr) || null;
const secLen = s => (s.b - s.a) * 240 / S.bpm, mss = t => `${Math.floor(t / 60)}:${String(Math.floor(t % 60)).padStart(2, '0')}`;
const arrFlat = A => A.entries.flatMap((en, e) => Array.from({ length: en.n }, () => ({ e, s: secById(en.s) })));
const allItems = () => [...Object.values(ITEMS).flat(), ...Object.values(LANES).flat().flatMap(l => l.items)];
const desel = () => allItems().forEach(i => i.sel = false);
const snapB = (b, e) => S.snapOn === !!(e && e.metaKey) ? b :
  Math.round(b * 4) / 4;
const subH = h => Math.max(14, Math.round(h * .7));
function layoutRows() {
  const h = rowH(), sh = subH(h), out = []; let y = 0;
  const push = (o, hh) => { out.push({ ...o, y, h: hh }); y += hh; };
  for (const t of rowsShown()) {
    push({ kind: 'track', t }, h);
    const L = LANES[t.id];
    if (L && S.lanesOpen.has(t.id)) { L.forEach((ln, i) => push({ kind: 'lane', t, ln, i }, sh)); push({ kind: 'newtake', t }, sh); }
    if (S.autoShown) (AUTO[t.id] || []).forEach((au, i) => push({ kind: 'auto', t, au, i }, sh));
  }
  out.total = y; return out;
}
function takesButton(t) {
  const L = LANES[t.id]; if (!L || L.length < 2) return '';
  const open = S.lanesOpen.has(t.id);
  return `<button class="tb lanes ${open ? 'on' : ''}" style="margin-left:auto" data-act="lanes" data-t="${t.id}" ${tip(open ? 'Hide the take lanes' : `Show the ${L.length} take lanes`, 'T for all', 'lanes.toggle')}>${ic(open ? 'fdown' : 'right', 's12')}${open ? '' : `<span class="cnt">${L.length}</span>`}</button>`;
}
const autoValue = (au, b) => { if (au.steps) return (au.steps.filter(s => s[0] <= b).pop() || au.steps[0])[1]; const p = au.pts; if (!p.length) return au.def;
  if (b <= p[0][0]) return p[0][1]; for (let i = 1; i < p.length; i++) if (b <= p[i][0]) return p[i - 1][1] + (p[i][1] - p[i - 1][1]) * (b - p[i - 1][0]) / (p[i][0] - p[i - 1][0] || 1); return p[p.length - 1][1]; };
const autoText = (au, b) => { const v = autoValue(au, b); return au.steps ? v : (v > 0 ? '+' : v < 0 ? '−' : '') + Math.abs(v).toFixed(1) + au.unit; };
function subHeaderHTML(r) {
  const t = r.t, base = `data-t="${t.id}" data-i="${r.i ?? ''}" style="top:${r.y}px;height:${r.h}px"`, ch = t.parent ? 'child' : '';
  if (r.kind === 'lane') return `<div class="hdr sub ${ch}" data-zone="lanehead" ${base}><i class="lc" style="background:var(--t${r.ln.c})"></i><span class="name" ${tip('A second click on the name renames it', '', 'lane.rename')}>${esc(r.ln.name)}</span><button class="tb s ${r.ln.aud ? 'on' : ''}" data-act="audition" data-t="${t.id}" data-v="${r.i}" ${tip('Hear lane alone', '', 'lane.audition')}>S</button></div>`;
  if (r.kind === 'newtake') return `<div class="hdr sub newtake ${ch}" data-zone="lanehead" ${base}><span class="name" ${tip('Drop a take here for a lane of its own')}>New take</span></div>`;
  const mode = t.auto || 'off', w = mode === 'touch' || mode === 'latch';
  return `<div class="hdr sub ${ch} ${mode === 'off' ? 'off' : ''}" data-zone="autohead" ${base}>${ic('automation', 's12')}<span class="name">${esc(r.au.name)}</span><span class="val ${w ? 'w' : ''}" data-auval="${t.id}:${r.i}">${esc(autoText(r.au, S.pos))}</span></div>`;
}
function rowsHTML() {
  const L = layoutRows(), gh = S.ghost ? rowH() : 0; S.hot = null;
  return `<div class="rowsin" style="height:${L.total + gh}px">${L.map(r => r.kind === 'track' ? headerHTML(r.t, r.h, r.y) : subHeaderHTML(r)).join('')}${S.ghost ? `<div class="hdr ghost" style="top:${L.total}px;height:${gh}px">Riff idea</div>` : ''}<canvas id="lanes" data-act="lane"></canvas></div>`;
}
function activate(tid, li, a, b) {
  let P = COMP[tid].map(p => [...p]);
  for (const it of LANES[tid][li].items) {
    const x = Math.max(a, it.a), y = Math.min(b, it.b); if (y <= x) continue;
    const out = [];
    for (const p of P) { if (p[1] <= x || p[0] >= y) out.push(p); else { if (p[0] < x) out.push([p[0], x, p[2], p[3]]); if (p[1] > y) out.push([y, p[1], p[2]]); } }
    out.push([x, y, li]); P = out;
  }
  P.sort((p, q) => p[0] - q[0]);
  const m = []; for (const p of P) { const l = m[m.length - 1]; if (l && l[2] === p[2] && Math.abs(l[1] - p[0]) < 1e-6 && !p[3]) { l[1] = p[1]; l.length = 4; } else m.push(p); }
  COMP[tid] = m;
}
function realise(tid, p) {
  const list = LANES[tid][p[2]].items; if (p[4] && list.includes(p[4])) return p[4];
  let it = srcOf(tid, p); if (!it) return null;
  const cutAt = (i, at) => { if (at <= i.a + 1e-6 || at >= i.b - 1e-6) return null; const r = { ...i, a: at, off: (i.off || 0) + at - i.a, fi: 0, sel: false, warp: [] }; i.b = at; i.fo = 0; list.splice(list.indexOf(i) + 1, 0, r); return r; };
  it = cutAt(it, p[0]) || it; cutAt(it, p[1]); p[4] = it; return it;
}
function syncComp(tid) {
  const L = LANES[tid]; COMP[tid] = COMP[tid].filter(p => !p[4] || L[p[2]].items.includes(p[4]));
  COMP[tid].forEach(p => { if (p[4]) { p[0] = p[4].a; p[1] = p[4].b; } }); if (!drag) COMP[tid].sort((p, q) => p[0] - q[0]);
}
const srcOf = (tid, p) => LANES[tid][p[2]].items.find(it => it.a <= p[0] + 1e-6 && it.b >= p[1] - 1e-6);
function notesOf(tid, it) {
  if (it.notes) return it.notes;
  const out = [], beats = (it.b - it.a) * 4;
  if (tid === 'drums') {
    for (let s = 0; s < beats; s += .5) { out.push({ s, d: .25, p: 42, v: s % 1 ? 62 : 90 }); if (s % 4 === 0 || s % 4 === 2.5) out.push({ s, d: .25, p: 36, v: 112 }); if (s % 4 === 1 || s % 4 === 3) out.push({ s, d: .25, p: 38, v: 104 }); }
    if (it.seed % 4 === 3) out.push({ s: beats - .5, d: .25, p: 45, v: 96 }, { s: beats - .25, d: .25, p: 47, v: 110 }, { s: 0, d: .25, p: 49, v: 118 });
  } else {
    const riff = [[0, 1.5, 40, 104], [1.5, .5, 40, 80], [2, 1, 43, 96], [3, .5, 45, 90], [3.5, .5, 47, 100], [4, 1.5, 40, 108], [5.5, .5, 50, 86], [6, 1, 47, 96], [7, .5, 46, 78], [7.5, .5, 45, 92]];
    for (let o = 0; o < beats; o += 8) riff.forEach(([s, d, p, v]) => out.push({ s: s + o, d, p, v, ch: p >= 47 ? 2 : 1 }));
  }
  return it.notes = out;
}
