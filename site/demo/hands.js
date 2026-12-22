// What the app does that the design's mock leaves out: ⌥ to cut and copy, ⌃ to stretch and slip, ⌘⌥ to warp, the
// range over the tracks, pre-roll and loop recording, a few keys, and undo. As the app's table of gestures has it
// (crates/moody-ui/src/gestures).
'use strict';

const MAC = /Mac|iP(hone|ad|od)/.test(navigator.platform || '');
let PUNCH = null; // { at, to }: a recording on its way to its first bar
let RATE = 1; // how fast the song plays; a tour runs through the waiting

// ---------- undo: the song before every press or key that changed it ----------
const UNDO = { past: [], next: [], last: '' };
const grab = () => structuredClone({ ITEMS, LANES, COMP, AUTO, SECTIONS, T, range: S.range, sel: S.sel });
const markOf = g => JSON.stringify(g, (k, v) => k === 'sel' || k === 'sels' ? undefined : v);
function undoNote(g) { const m = markOf(g); if (m === UNDO.last) return; if (UNDO.last) { UNDO.past.push(UNDO.held); UNDO.next = []; if (UNDO.past.length > 60) UNDO.past.shift(); } UNDO.last = m; UNDO.held = g; }
function undoStep(from, to, word) {
  undoNote(grab()); const g = from.pop(); if (!g) return setMsg(`Nothing to ${word}`);
  to.push(UNDO.held); UNDO.held = g; UNDO.last = markOf(g); const c = structuredClone(g);
  put(ITEMS, c.ITEMS); put(LANES, c.LANES); put(COMP, c.COMP); put(AUTO, c.AUTO); fill(SECTIONS, c.SECTIONS); T.forEach((t, i) => put(t, c.T[i])); S.range = c.range; S.sel = c.sel; S.hot = null;
  S.msg = word === 'undo' ? 'Took the last change back' : 'Did it again'; render();
}
function undoClear() { UNDO.past = []; UNDO.next = []; UNDO.held = grab(); UNDO.last = markOf(UNDO.held); }

// ---------- time: cut everything at a place, take a stretch out, repeat it ----------
const lists = () => [...Object.values(ITEMS), ...Object.values(LANES).flatMap(L => L.map(l => l.items))];
function cutList(list, at) {
  list.filter(i => at > i.a + 1e-6 && at < i.b - 1e-6).forEach(i => {
    const d = at - i.a, r = { ...i, a: at, off: (i.off || 0) + srcAt(i, d), fi: 0, warp: [] };
    if (i.notes) { r.notes = i.notes.filter(n => n.s >= d * 4 - 1e-6).map(n => ({ ...n, s: n.s - d * 4 })); i.notes = i.notes.filter(n => n.s < d * 4 - 1e-6); }
    i.b = at; i.fo = 0; list.splice(list.indexOf(i) + 1, 0, r);
  });
}
function cutAll(at) {
  lists().forEach(l => cutList(l, at)); cutList(SECTIONS, at);
  for (const P of Object.values(COMP)) P.filter(p => at > p[0] && at < p[1]).forEach(p => { P.splice(P.indexOf(p) + 1, 0, [at, p[1], p[2]]); p[1] = at; });
  for (const P of Object.values(COMP)) P.forEach(p => { p.length = Math.min(p.length, 4); });
}
function timeOut(a, b) {
  cutAll(a); cutAll(b); const d = b - a;
  for (const l of [...lists(), SECTIONS]) { fill(l, l.filter(i => i.b <= a + 1e-6 || i.a >= b - 1e-6)); l.forEach(i => { if (i.a >= b - 1e-6) { i.a -= d; i.b -= d; } }); }
  for (const P of Object.values(COMP)) { fill(P, P.filter(p => p[1] <= a + 1e-6 || p[0] >= b - 1e-6)); P.forEach(p => { if (p[0] >= b - 1e-6) { p[0] -= d; p[1] -= d; } }); }
  for (const au of Object.values(AUTO).flat()) if (au.pts) au.pts = au.pts.filter(p => p[0] < a || p[0] >= b).map(p => p[0] >= b ? [p[0] - d, p[1]] : p);
  S.range = null; S.pos = a; S.msg = `Deleted ${d} bars: everything after them moved up`; render();
}
function timeAgain(a, b) {
  cutAll(a); cutAll(b); const d = b - a, twin = i => ({ ...i, a: i.a + d, b: i.b + d, sel: false, ...(i.notes ? { notes: i.notes.map(n => ({ ...n })) } : {}) });
  for (const l of [...lists(), SECTIONS]) { const mid = l.filter(i => i.a >= a - 1e-6 && i.b <= b + 1e-6).map(twin); l.forEach(i => { if (i.a >= b - 1e-6) { i.a += d; i.b += d; } }); l.push(...mid); l.sort((p, q) => p.a - q.a); }
  for (const P of Object.values(COMP)) { const mid = P.filter(p => p[0] >= a - 1e-6 && p[1] <= b + 1e-6).map(p => [p[0] + d, p[1] + d, p[2]]); P.forEach(p => { if (p[0] >= b - 1e-6) { p[0] += d; p[1] += d; } }); P.push(...mid); P.sort((p, q) => p[0] - q[0]); }
  for (const au of Object.values(AUTO).flat()) if (au.pts) { const mid = au.pts.filter(p => p[0] >= a && p[0] < b).map(p => [p[0] + d, p[1]]); au.pts = [...au.pts.map(p => p[0] >= b ? [p[0] + d, p[1]] : p), ...mid].sort((p, q) => p[0] - q[0]); }
  S.range = { a: b, b: b + d, on: true }; S.msg = `Repeated ${d} bars: everything after them moved along`; render();
}

// ---------- presses on the tracks ----------
const nameOf = it => it.label || 'item';
const alone = it => { if (!it.sel) { desel(); it.sel = true; } };
function warpPress(it, b, e) {
  const local = b - it.a; alone(it);
  if (!it.warp || !it.warp.length || !it.wm) { it.wm = []; it.we = [it.b - it.a, srcAt({ ...it, warp: [] }, it.b - it.a)]; }
  let m = it.wm.find(q => Math.abs(q[0] - local) * PXB < 6), old = !!m;
  if (!m) { m = [local, srcAt(it.wm.length ? it : { ...it, warp: [] }, local)]; it.wm.push(m); it.wm.sort((p, q) => p[0] - q[0]); it.warp = it.wm.map(q => q[0]); setMsg('Added a warp marker'); }
  drag = { kind: 'd-warp', it, m, old, x: e.clientX, o0: m[0], alt: e.altKey };
}
const lanesPressMock = lanesPress;
lanesPress = (mx, my, e) => {
  const h = hitLanes(mx, my), row = h.row, t = row && row.t, it = h.it, mod = e.metaKey ? '⌘' : '', auto = row && row.kind === 'auto';
  if (row && !auto) {
    const X = { x: e.clientX, y: e.clientY };
    if (e.shiftKey && e.altKey) { drag = { kind: 'range', b0: snapB(h.b, e), moved: false }; return; }
    if (it && h.audio && h.row.kind === 'track' && !h.comp && h.zone !== 'trimL' && h.zone !== 'trimR') {
      const near = it.warp && it.wm && it.warp.length && it.wm.some(q => Math.abs(q[0] - (h.b - it.a)) * PXB < 5);
      if ((mod && e.altKey) || (near && !e.altKey && my > row.y + row.h - 14)) { warpPress(it, h.b, e); return drawLanes(); }
      if (near && e.altKey) { it.wm = it.wm.filter(q => Math.abs(q[0] - (h.b - it.a)) * PXB >= 5); it.warp = it.wm.map(q => q[0]); setMsg('Removed a warp marker'); return drawLanes(); }
    }
    if (it && !it.pseudo && h.audio && e.ctrlKey && (h.zone === 'trimL' || h.zone === 'trimR')) {
      alone(it); drag = { kind: 'd-stretch', it, ...X, side: h.zone, a0: it.a, b0: it.b, r0: it.ratio || 1, wm: it.wm && it.wm.map(q => [...q]), we: it.we }; return drawLanes(); }
    if (it && !it.pseudo && h.audio && e.ctrlKey) { alone(it); drag = { kind: 'd-slip', it, ...X, off0: it.off || 0 }; return drawLanes(); }
    if (e.altKey && row.kind === 'lane' && it) { activate(t.id, row.i, it.a, it.b); desel(); it.sel = true; setMsg(`${row.ln.name} plays over its whole length`); return drawLanes(); }
    if (e.altKey && row.kind === 'track' && it) { drag = { kind: 'd-alt', h, mx, my, ...X, e: { clientX: e.clientX, clientY: e.clientY, detail: 1 } }; return; }
    if (e.altKey && row.kind === 'track' && t.kind === 'midi' && h.cut == null) {
      const a = snapB(h.b, { metaKey: false }), n = mk(Math.floor(h.b), Math.floor(h.b) + 1, 'New item', 60, { notes: [], sel: true });
      desel(); ITEMS[t.id].push(n); ITEMS[t.id].sort((p, q) => p.a - q.a); drag = { kind: 'd-draw', it: n, a, ...X }; setMsg('An empty MIDI item'); return drawLanes(); }
  }
  const was = e.altKey && auto ? null : drag; lanesPressMock(mx, my, e);
  if (drag && drag !== was && drag.kind === 'item' && drag.zone === 'body' && row.kind === 'track' && !h.comp) drag.t = t.id;
};
window.addEventListener('pointermove', e => {
  const d = drag; if (!d || !d.kind) return; const dx = (e.clientX - d.x) / PXB, sn = v => S.snapOn === !!e.metaKey ? v : Math.round(v * 4) / 4;
  if (d.kind === 'd-warp') { if (!d.moved && Math.abs(e.clientX - d.x) < 3) return; d.moved = true; const i = d.it.wm.indexOf(d.m), lo = i ? d.it.wm[i - 1][0] : 0, hi = i < d.it.wm.length - 1 ? d.it.wm[i + 1][0] : d.it.we[0]; d.m[0] = clamp(d.o0 + dx, lo + .06, hi - .06); d.it.warp = d.it.wm.map(q => q[0]); return drawLanes(); }
  if (d.kind === 'd-slip') { d.moved = true; d.it.off = d.off0 - dx; return drawLanes(); }
  if (d.kind === 'd-stretch') { d.moved = true; const it = d.it, len = d.b0 - d.a0; if (d.side === 'trimR') it.b = Math.max(it.a + .25, sn(d.b0 + dx)); else it.a = Math.min(it.b - .25, Math.max(0, sn(d.a0 + dx)));
    const f = (it.b - it.a) / len; it.ratio = Math.round(d.r0 * f * 100) / 100; if (d.wm) { it.wm = d.wm.map(q => [q[0] * f, q[1]]); it.we = [d.we[0] * f, d.we[1]]; it.warp = it.wm.map(q => q[0]); } return drawLanes(); }
  if (d.kind === 'd-draw') { const b = Math.max(d.it.a + .25, Math.round((d.it.a + (e.clientX - d.x) / PXB) * 4) / 4); if (Math.abs(e.clientX - d.x) > 3) { d.it.b = Math.max(b, d.it.a + .25); drawLanes(); } return; }
  if (d.kind === 'd-alt' && Math.abs(e.clientX - d.x) + Math.abs(e.clientY - d.y) > 3) { // a copy, which goes on as a move
    const tid = d.h.row.t.id, it = d.h.comp ? null : d.h.it; if (!it) return; alone(it);
    const twins = []; for (const l of lists()) l.filter(i => i.sel).forEach(i => { const c = { ...i, ...(i.notes ? { notes: i.notes.map(n => ({ ...n })) } : {}) }; if (i === it) d.twin = c; l.push(c); i.sel = false; twins.push(c); });
    drag = { kind: 'item', zone: 'body', it: d.twin, x: d.x, y: d.y, a0: it.a, b0: it.b, off0: it.off || 0, fi0: it.fi, fo0: it.fo, g0: it.gain, o: twins.map(i => [i, i.a, i.b]), t: tid, moved: true, copy: true }; return;
  }
  if (d.kind === 'item' && d.t && d.zone === 'body' && ITEMS[d.t]) { // up and down it goes over to another track
    const cv = win.querySelector('#lanes'), y = e.clientY - cv.getBoundingClientRect().top, r = (S._rows || []).find(q => y >= q.y && y < q.y + q.h);
    if (r && r.kind === 'track' && r.t.id !== d.t && r.t.kind === byId(d.t).kind && ITEMS[r.t.id] && d.o.every(([i]) => ITEMS[d.t].includes(i))) { d.o.forEach(([i]) => { ITEMS[d.t].splice(ITEMS[d.t].indexOf(i), 1); ITEMS[r.t.id].push(i); }); d.t = r.t.id; drawLanes(); }
  }
});
window.addEventListener('pointerup', () => {
  const d = drag; if (!d || !d.kind) return;
  if (d.kind === 'd-warp') { drag = null; if (!d.moved && d.old && d.alt) { d.it.wm.splice(d.it.wm.indexOf(d.m), 1); d.it.warp = d.it.wm.map(q => q[0]); setMsg('Removed a warp marker'); } else if (d.moved) setMsg('Moved a warp marker and the sound under it'); drawLanes(); }
  if (d.kind === 'd-slip') { drag = null; setMsg(`Slipped the audio inside “${nameOf(d.it)}”`); drawLanes(); }
  if (d.kind === 'd-stretch') { drag = null; setMsg(`Stretched “${nameOf(d.it)}”: ×${(d.it.ratio || 1).toFixed(2)}`); drawLanes(); }
  if (d.kind === 'd-draw') { drag = null; drawLanes(); }
  if (d.kind === 'd-alt') { drag = null; S.tool = 'split'; const w = d.h.it; lanesPressMock(d.mx, d.my, d.e); S.tool = 'select'; if (w && !w.pseudo) { desel(); const l = lists().find(q => q.includes(w)), n = l && l[l.indexOf(w) + 1]; if (n) { n.sel = true; if (w.k) n.off = (w.off || 0) + srcAt(w, n.a - w.a); } } drawLanes(); }
}, true);
window.addEventListener('pointerup', () => { Object.values(ITEMS).forEach(l => l.sort((p, q) => p.a - q.a)); });

// ⌥ on a note takes it away
const edPressMock = edPress;
edPress = (mx, my, e) => {
  if (e.altKey && !e.shiftKey && !e.metaKey && !auOn()) { const G = edGeo(); if (G && mx >= G.KW && my > G.gy && my < G.gy + G.gh) {
    const p = G.pOf(Math.floor((my - G.gy) / G.rh)), rel = G.xb(mx) - G.s0, n = G.N.find(q => q.p === p && (G.drum ? Math.abs(rel - q.s) * G.ppb < 7 : rel >= q.s && rel < q.s + q.d));
    if (n) { G.N.splice(G.N.indexOf(n), 1); setMsg(G.drum ? 'Took a hit away' : `Deleted ${pname(p)}`); drawEditor(); return drawLanes(); } } }
  edPressMock(mx, my, e); drawLanes();
};

// ---------- recording: a selected track is armed, two bars of pre-roll, a range is a punch, a loop is takes ----------
function armSel() { T.forEach(t => { t.arm = S.sel.has(t.id) && !!t.input && t.kind === 'audio'; }); }
const selectTrackMock = selectTrack;
selectTrack = (tid, add, mix) => { selectTrackMock(tid, add, mix); armSel(); render(); };
function takeIn(a, b) {
  if (b - a < (S.loop ? .5 : .2)) return; // a loop stopped just after it came round
  T.filter(t => t.arm && t.kind === 'audio').forEach(t => {
    const n = 60 + Math.floor(a * 7) + (LANES[t.id] ? LANES[t.id].length * 13 : (ITEMS[t.id] || []).length * 5), it = aud(a, b, t.name, n, t.id === 'vox' ? 'voice' : 'strum'), over = LANES[t.id] || (ITEMS[t.id] || []).some(i => i.a < b - .01 && i.b > a + .01);
    if (!over) { (ITEMS[t.id] = ITEMS[t.id] || []).push(it); ITEMS[t.id].sort((p, q) => p.a - q.a); return; }
    if (!LANES[t.id]) { const its = ITEMS[t.id]; LANES[t.id] = [{ name: 'Take 1', c: 0, items: its }]; COMP[t.id] = its.map(i => [i.a, i.b, 0]); delete ITEMS[t.id]; }
    const L = LANES[t.id]; it.label = ''; L.push({ name: 'Take ' + (L.length + 1), c: [0, 2, 3, 5, 4][L.length % 5], items: [it] }); activate(t.id, L.length - 1, a, b); S.lanesOpen.add(t.id);
  });
}
finishRecording = () => { const a = S.recFrom, b = S.recTo; S.recFrom = null; if (a == null) return; takeIn(a, b); S.msg = 'Recorded a take: it plays'; render(); };
function record() {
  if (S.recording || PUNCH) { S.recording = false; PUNCH = null; S.playing = false; S.pos = S.playFrom; return render(); }
  if (!T.some(t => t.arm)) return setMsg('Select a track first: that arms it');
  const R = S.range && S.range.on ? S.range : null, at = R ? R.a : S.pos;
  PUNCH = { at, to: R ? R.b : null }; S.playFrom = at; S.pos = S.playing ? S.pos : Math.max(0, at - (S.preroll ? 2 : 0)); S.playing = true; last = performance.now(); S.msg = 'Pre-roll'; render();
}
ACT2.record = record;
ACT2.stop = () => { PUNCH = null; if (!S.playing) S.pos = 0; S.playing = S.recording = false; render(); };
const extraTickMock = extraTick;
extraTick = dt => {
  if (S.playing) S.pos = Math.max(0, S.pos + dt * S.bpm / 240 * (RATE - 1));
  if (!S.playing) PUNCH = null;
  if (PUNCH && !S.recording && S.pos >= PUNCH.at) { S.recording = true; S.msg = ''; extraTickMock(0); S.recFrom = PUNCH.at; render(); }
  if (S.recording && PUNCH && PUNCH.to && S.pos >= PUNCH.to) {
    takeIn(S.recFrom, PUNCH.to);
    if (S.loop) { S.pos = PUNCH.at; S.recFrom = PUNCH.at; } else { S.recording = false; S.recFrom = null; PUNCH = null; S.msg = 'Punched out: it plays on'; }
    render();
  }
  extraTickMock(dt); heard();
  if (S.playing && !S.recording && !S.range && S.pos > BARS + 1) play();
};
const renderStatusMock = renderStatus;
renderStatus = () => renderStatusMock().replace(/Recording 2 tracks: [^<]*/, `Recording ${T.filter(t => t.arm).map(t => t.name).join(', ')}`);

const picked = f => { let n = 0; lists().forEach(l => l.forEach(i => { if (i.sel) { f(i); n++; } })); return n; };
const reverse = () => { setMsg(picked(i => { i.rev = !i.rev; }) ? 'Reversed' : 'Select an item first'); drawLanes(); };
function silence(a, b) {
  cutAll(a); const d = b - a;
  for (const l of [...lists(), SECTIONS]) l.forEach(i => { if (i.a >= a - 1e-6) { i.a += d; i.b += d; } });
  for (const P of Object.values(COMP)) P.forEach(p => { if (p[0] >= a - 1e-6) { p[0] += d; p[1] += d; } });
  for (const au of Object.values(AUTO).flat()) if (au.pts) au.pts = au.pts.map(p => p[0] >= a ? [p[0] + d, p[1]] : p);
  S.msg = `Inserted ${d} bars of silence`; render();
}

// ---------- menus and the palette: a line does what its key does; what these windows do not act out is left out ----------
const byKey = (key, o = {}, focus = 'timeline') => () => { S.focus = focus; win.dispatchEvent(new KeyboardEvent('keydown', { key, code: 'Key' + key.toUpperCase(), bubbles: true, cancelable: true, metaKey: !!o.meta, altKey: !!o.alt, shiftKey: !!o.shift })); };
const DOES = {
  'Split items at cursor': byKey('s'), 'Glue items': byKey('g'), 'Duplicate items': byKey('d', { meta: true }), 'Reverse items': reverse,
  'Clear warp': () => { picked(i => { i.warp = []; delete i.wm; delete i.we; i.ratio = 1; }); setMsg('Cleared the warp'); drawLanes(); },
  'Select all items': () => { lists().forEach(l => l.forEach(i => { i.sel = true; })); setMsg('Selected every item'); drawLanes(); },
  'Set range to selected items': () => { const q = lists().flat().filter(i => i.sel); if (!q.length) return setMsg('Select an item first'); S.range = { a: Math.min(...q.map(i => i.a)), b: Math.max(...q.map(i => i.b)), on: true }; render(); },
  'Delete time': byKey('Backspace', { shift: true }), 'Duplicate time': byKey('d', { meta: true, alt: true }), 'Insert silence': byKey('e', { meta: true, shift: true }),
  'Move cursor to range start': () => { if (S.range) S.pos = S.playFrom = S.range.a; render(); },
  'Quantize notes': byKey('q', {}, 'editor'), 'Mute or unmute notes': byKey('m', {}, 'editor'), 'Duplicate notes': byKey('d', { meta: true }, 'editor'), 'Delete notes': byKey('Backspace', {}, 'editor'),
};
ACT2.does = n => { closeFloats(); DOES[n](); };
const menuHTML = items => items.map(i => i === '-' ? '<hr>' : i.h ? `<div class="mh">${i.h}</div>` : `<div class="mi" data-act="${i.act}" data-v="${i.v || ''}" data-t="${i.t || ''}">${i.n}${i.k ? `<span class="k">${i.k}</span>` : ''}</div>`).join('');
const placeSubs = () => {};
const menuMock = menu;
menu = (x, y, items) => {
  const l = items.filter(i => i.act !== 'arradd2' && (i.act !== 'toast' || DOES[i.n])).map(i => i.act === 'toast' ? { ...i, act: 'does', v: i.n } : i), q = l.filter((i, n) => i !== '-' || n && l[n - 1] !== '-' && !l[n - 1].h && l.slice(n).some(j => j !== '-'));
  if (q.some(i => i.act)) menuMock(x, y, q); else closeFloats();
};
const ctxExtraMock = ctxExtra;
ctxExtra = (e, x, y) => {
  if (ctxExtraMock(e, x, y)) return true;
  if (e.target.id !== 'edcv' || auOn() || !edGeo()) return false;
  const G = edGeo(), r = G.cv.getBoundingClientRect(), rel = G.xb(e.clientX - r.left) - G.s0, p = G.pOf(Math.floor((e.clientY - r.top - G.gy) / G.rh)), n = G.N.find(q => q.p === p && (G.drum ? Math.abs(rel - q.s) * G.ppb < 7 : rel >= q.s && rel < q.s + q.d));
  if (n && !n.sel) { G.N.forEach(q => { q.sel = q === n; }); drawEditor(); }
  return ctxMenu(x, y, 'note', 'Notes');
};
{
  const add = CMDS.find(c => c.id === 'fx.add'), keep = CMDS.filter(c => (c.f || DOES[c.n] || c === add || c.id === 'view.row_height') && !/^(arrangement[.:]|comment\.(next|prev))/.test(c.id) && c.id !== 'set.recall');
  keep.forEach(c => { if (!c.f && DOES[c.n]) c.f = DOES[c.n]; });
  add.pick = n => { const t = T.find(q => S.sel.has(q.id)) || T.find(q => q.fx && !S.hidden.has(q.id) && q.kind !== 'click'); t.fx.push({ n, on: true }); setMsg(`Added ${n} to ${t.name}`); render(); };
  CMDS.length = 0; CMDS.push(...keep);
}

// ---------- keys, before the mock reads them ----------
win.addEventListener('keydown', e => {
  if (e.target.tagName === 'INPUT') return;
  const k = e.key.toLowerCase(), c = e.code, R = S.range && S.range.on ? S.range : null, ed = S.focus === 'editor' && vis('editor'), take = f => { e.preventDefault(); e.stopImmediatePropagation(); f(); };
  if (e.metaKey && k === '4') return take(() => {}); // the docs' song has no arrangements
  if (k === 'tab') return e.stopImmediatePropagation(); // Tab goes on through the page
  if (e.metaKey && k === 'z') return take(() => e.shiftKey ? undoStep(UNDO.next, UNDO.past, 'redo') : undoStep(UNDO.past, UNDO.next, 'undo'));
  if (e.metaKey && e.altKey && c === 'KeyD') return take(() => R ? timeAgain(R.a, R.b) : setMsg('Draw a time range first'));
  if (e.shiftKey && (k === 'backspace' || k === 'delete')) return take(() => R ? timeOut(R.a, R.b) : setMsg('Draw a time range first'));
  if (e.metaKey && e.shiftKey && k === 'e') return take(() => R ? silence(R.a, R.b) : setMsg('Draw a time range first'));
  if (e.metaKey && k === 'd' && ed) return take(() => { const N = notesOf(S.ed.tid, edItem()), q = N.filter(n => n.sel); if (!q.length) return; const d = Math.max(...q.map(n => n.s + n.d)) - Math.min(...q.map(n => n.s)); q.forEach(n => { n.sel = false; N.push({ ...n, s: n.s + d, sel: true }); }); setMsg('Duplicated the notes'); drawEditor(); drawLanes(); });
  if (e.metaKey && k === 'd') return take(() => { lists().forEach(l => l.filter(i => i.sel).forEach(i => { i.sel = false; l.push({ ...i, a: i.b, b: 2 * i.b - i.a, sel: true, ...(i.notes ? { notes: i.notes.map(n => ({ ...n })) } : {}) }); l.sort((p, q) => p.a - q.a); })); setMsg('Duplicated after itself'); drawLanes(); });
  if (e.altKey && !e.metaKey && !ed && c === 'KeyR') return take(reverse);
  if (e.metaKey || e.altKey || e.ctrlKey) return;
  if (k === 'r') return take(record);
  if (k === 'l' && !e.shiftKey) return take(() => { S.loop = !S.loop; S.msg = S.loop ? 'Loop on' : 'Loop off'; render(); });
  if (k === 'n') return take(() => { S.snapOn = !S.snapOn; S.msg = S.snapOn ? 'Snap on' : 'Snap off'; render(); });
  if (ed) return;
  if (k === 's') return take(() => { const at = e.shiftKey && R ? [R.a, R.b] : [S.pos]; at.forEach(p => lists().forEach(l => { const s = l.filter(i => i.sel); if (s.length) { const q = l.filter(i => !i.sel); fill(l, s); cutList(l, p); l.push(...q); l.sort((x, y) => x.a - y.a); } })); setMsg('Cut the selected items'); drawLanes(); });
  if (k === 'g') return take(() => { let n = 0; lists().forEach(l => { for (let i = 0; i < l.length - 1;) { const p = l[i], q = l[i + 1]; if (p.sel && q.sel && Math.abs(q.a - p.b) < .02) { if (p.notes) p.notes = [...notesOf('', p), ...q.notes.map(m => ({ ...m, s: m.s + (p.b - p.a) * 4 }))]; p.b = q.b; p.fo = q.fo; l.splice(i + 1, 1); n++; } else i++; } }); setMsg(n ? 'Joined the pieces' : 'Select two pieces that touch'); drawLanes(); });
}, true);
