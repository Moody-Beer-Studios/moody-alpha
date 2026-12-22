'use strict';
const FL_SRC = [['bass', 'Bass'], ['gl', 'Guitar Left'], ['', 'nothing: its own groove']];
const FL_PIECES = [['kick', 'Kick'], ['snare', 'Snare'], ['hats', 'Hats'], ['toms', 'Toms'], ['cym', 'Cymbals']];
const FL_FILLS = [['ends', 'Ends of sections'], ['four', 'Every 4 bars'], ['none', 'None']];
const FL_ROWS = [['cym', 'Cymbals', [49, 51]], ['hats', 'Hats', [42, 46]], ['toms', 'Toms', [50, 47, 45]], ['snare', 'Snare', [38, 37]], ['kick', 'Kick', [36]]];
const flPiece = p => FL_ROWS.find(r => r[2].includes(p))[0];
const flSrcName = v => FL_SRC.find(s => s[0] === v)[1];
function flSource(src, b) {
  const out = new Array(16).fill(0);
  if (src === 'bass') ITEMS.bass.forEach(it => { if (b < it.a || b >= it.b) return;
    notesOf('bass', it).forEach(n => { const st = Math.round((it.a * 4 + n.s) * 4) - b * 16; if (st >= 0 && st < 16) out[st] = Math.max(out[st], n.v / 127); }); });
  if (src === 'gl') {
    const base = b >= 18 ? [1, 0, .5, 0, .8, 0, .5, 0, .9, 0, .5, 0, .8, 0, .6, 0] : [1, 0, 0, .7, 0, 0, .8, 0, .6, 0, .7, 0, 0, 0, .5, 0];
    const R = rng(b * 13 + 5); base.forEach((v, s) => { out[s] = v ? clamp(v + (R() - .5) * .2, .2, 1) : 0; });
  }
  return out;
}
const flSpans = it => { const out = SECTIONS.filter(s => s.b > it.a && s.a < it.b).map(s => ({ s, a: Math.max(s.a, it.a), b: Math.min(s.b, it.b) })); return out.length ? out : [{ s: { id: 'all', n: 'All of it', c: 4 }, a: it.a, b: it.b }]; };
const flPt = (F, id) => F.pts[id] || (F.pts[id] = { x: .5, y: .5 });
function flGen(it) {
  const F = it.follow, out = [], has = k => F.pieces.includes(k);
  flSpans(it).forEach(({ s: sec, a, b }, si) => {
    const p = flPt(F, sec.id), x = p.x, y = p.y, t = F.src ? F.tight : 0;
    for (let bar = a; bar < b; bar++) {
      const src = F.src ? flSource(F.src, bar) : new Array(16).fill(0), k = bar - a, last = bar === b - 1;
      const R = rng(F.seed * 997 + si * 101 + (k % 2) * 7 + 1);
      const fill = F.fills === 'none' ? 0 : (last || (F.fills === 'four' && k % 4 === 3)) ? (x < .3 ? 4 : x < .65 ? 8 : 12) : 0, f0 = 16 - fill;
      const add = (s, p, v) => { const sw = F.swing && s % 2 ? .04 : 0; out.push({ s: (bar - it.a) * 4 + s / 4 + sw, d: .25, p, v: Math.round(clamp(v, 1, 127)) }); };
      for (let s = 0; s < 16; s++) {
        const on4 = s % 4 === 0, on2 = s % 2 === 0, r1 = R(), r2 = R(), r3 = R(), inFill = s >= f0;
        let ks = s === 0 ? 1 : s === 8 ? (1 - t) * .9 + t * Math.max(src[8], .5) : t * src[s] * (on4 ? 1 : on2 ? .45 + .6 * x : .15 + .75 * x) + (1 - t) * (r1 < x * (on2 ? .3 : .1) ? .8 : 0);
        if ((s === 4 || s === 12) && x < .7) ks = 0;
        if (inFill && s !== f0) ks = 0;
        if (ks > .45) add(s, 36, 72 + 40 * y + 10 * src[s]);
        if (!inFill && (s === 4 || s === 12)) add(s, y < .3 ? 37 : 38, 78 + 42 * y);
        else if (!inFill && !on4 && x > .35 && r2 < (x - .35) * .55 && (s % 4 === 3 || (x > .7 && s % 4 === 1))) add(s, 38, 26 + 14 * y);
        const div = x < .22 ? 4 : x < .62 ? 2 : 1;
        if (!inFill && s % div === 0) { const open = s === 14 && x > .45 && y > .4 && y <= .72 && (src[14] > 0 || r3 < .4);
          add(s, y > .72 ? 51 : open ? 46 : 42, (on4 ? 92 : on2 ? 70 : 52) * (.6 + .4 * y) + 14 * src[s] * t); }
        if (s === 0 && k === 0) add(0, 49, 90 + 30 * y);
        if (inFill && (x >= .5 || on2)) { const n = Math.floor((s - f0) / (x >= .5 ? 1 : 2)), m = Math.max(1, Math.floor(fill / (x >= .5 ? 1 : 2)));
          const pitch = has('toms') ? [38, 50, 47, 45][Math.min(3, Math.floor(n * 4 / m))] : 38; add(s, pitch, 80 + 35 * y + (n % 2 ? -8 : 0)); }
      }
    }
  });
  return out.filter(n => has(flPiece(n.p)));
}
function flRemake(it) { it.notes = flGen(it); }
const flItem = () => { const it = edItem(); return it && it.follow ? it : null; };
const flOn = () => !!flItem() && S.ed.fview !== 'grid';
const flSel = it => { const sp = flSpans(it); return sp.find(z => z.s.id === S.ed.fsec) || sp[0]; };
function renderFollow() {
  const it = flItem(), F = it.follow, z = flSel(it), p = flPt(F, z.s.id);
  const head = `<span class="sub">${esc(it.label)} · follow</span><span style="flex:1"></span>
    <div class="grp seg">${sbt('Follow', true, 'flview', 'follow', tip('What the hits are made from: a point per section, and what they follow', '', 'follow.view'))}${sbt('Drum grid', false, 'flview', 'grid', tip('The hits made, as any drum item’s: a change to one makes the part plain notes', '', 'editor.view'))}</div>
    ${sbt('Follows: ' + esc(flSrcName(F.src)) + ' ▾', !!F.src, 'flsrc', '', tip('The track whose hits the drums follow: any audio or MIDI track, or nothing', '', 'follow.set_source'))}
    ${sbt('Another take', false, 'fltake', '', tip('Re-roll the choices the source leaves open: same point, other hits', '⌥R', 'follow.another_take'))}
    ${sbt('Keep as notes', false, 'flkeep', '', tip('Stop following: the hits become the item’s own notes, edited in the Drum grid', '', 'follow.keep_notes'))}`;
  const chips = FL_PIECES.map(([k, n]) => sbt(n, F.pieces.includes(k), 'flpiece', k, tip(`${n}: played or left out`))).join('');
  const fills = FL_FILLS.map(([k, n]) => sbt(n, F.fills === k, 'flfill', k)).join('');
  const side = `<div class="flside">
      <div class="flsec"><span class="sw" style="background:var(--t${z.s.c})"></span><b>${esc(z.s.n)}</b><span class="v">bars ${z.a + 1}–${z.b}</span></div>
      <div class="fldesc">${esc(flWords(p))}</div>
      <div class="fllbl">Follow ${F.src ? 'the ' + esc(flSrcName(F.src).toLowerCase()) : ''}</div>
      <div class="param fltight ${F.src ? '' : 'off'}"><span>${F.src ? 'how closely' : 'nothing to follow'}</span><span class="v">${F.src ? Math.round(F.tight * 100) + ' %' : '—'}</span><div class="g" id="fltight" ${tip('How closely the kick and the accents keep to the source’s hits — drag; double click for 70 %', '', 'follow.set_tightness')}><i style="width:${F.tight * 100}%"></i></div></div>
      <div class="fllbl">Plays</div><div class="flchips">${chips}</div>
      <div class="fllbl">Fills</div><div class="grp seg flfills">${fills}</div>
      <div class="fllbl">Feel</div><div class="grp seg">${sbt('Straight', !F.swing, 'flfeel', '0')}${sbt('Swung', F.swing, 'flfeel', '1', tip('Off-steps late, as a swung source plays them: found from the source when there is one'))}</div>
    </div>`;
  return `<div class="lower" data-zone="editor"><div class="lhead"><h5>Editor</h5>${head}</div><div class="lbody flbody"><canvas id="flpad"></canvas>${side}<canvas id="flview"></canvas></div></div>`;
}
function flWords(p) {
  const few = p.x < .22 ? 'quarter hats, the backbeat alone' : p.x < .62 ? 'eighth hats, a kick that answers' : 'sixteenths, ghost notes, a busy kick';
  const hard = p.y < .3 ? 'side stick, soft' : p.y <= .72 ? 'full snare' : 'on the ride, hit hard';
  return `${few}; ${hard}`;
}
function flCanvas(id) {
  const cv = win.querySelector('#' + id); if (!cv) return null; const dpr = window.devicePixelRatio || 1, W = cv.clientWidth, H = cv.clientHeight;
  cv.width = W * dpr; cv.height = H * dpr; const x = cv.getContext('2d'); x.scale(dpr, dpr); return { cv, x, W, H };
}
function flPadGeo(W, H) { const n = Math.min(W - 40, H - 40), x0 = 28, y0 = Math.max(10, (H - n) / 2 - 6); return { n, x0, y0, px: v => x0 + v * n, py: v => y0 + (1 - v) * n, vx: X => clamp((X - x0) / n, 0, 1), vy: Y => clamp(1 - (Y - y0) / n, 0, 1) }; }
function drawPad() {
  const C = flCanvas('flpad'); if (!C) return; const { x, W, H } = C, it = flItem(), F = it.follow, G = flPadGeo(W, H), z = flSel(it);
  const text = col('--text'), dim = col('--dim'), faint = col('--faint'), line = col('--line'), lane = col('--lane');
  x.fillStyle = lane; x.beginPath(); x.roundRect(G.x0, G.y0, G.n, G.n, 6); x.fill();
  x.strokeStyle = line; x.lineWidth = 1; for (let i = 1; i < 4; i++) { const a = Math.round(G.x0 + G.n * i / 4) + .5, b = Math.round(G.y0 + G.n * i / 4) + .5; x.beginPath(); x.moveTo(a, G.y0); x.lineTo(a, G.y0 + G.n); x.moveTo(G.x0, b); x.lineTo(G.x0 + G.n, b); x.stroke(); }
  x.font = '500 9.5px Inter, sans-serif'; x.fillStyle = faint; x.textBaseline = 'top';
  x.textAlign = 'left'; x.fillText('Few hits', G.x0, G.y0 + G.n + 5); x.textAlign = 'right'; x.fillText('Many', G.x0 + G.n, G.y0 + G.n + 5);
  x.save(); x.translate(G.x0 - 7, G.y0 + G.n); x.rotate(-Math.PI / 2); x.textAlign = 'left'; x.textBaseline = 'bottom'; x.fillText('Light', 0, 0); x.textAlign = 'right'; x.fillText('Hard', G.n, 0); x.restore();
  const sp = flSpans(it);
  if (sp.length > 1) { x.strokeStyle = dim; x.globalAlpha = .5; x.setLineDash([2, 3]); x.beginPath(); sp.forEach((q, i) => { const p = flPt(F, q.s.id); x[i ? 'lineTo' : 'moveTo'](G.px(p.x), G.py(p.y)); }); x.stroke(); x.setLineDash([]); x.globalAlpha = 1; }
  sp.forEach(q => { const p = flPt(F, q.s.id), on = q === z || q.s.id === z.s.id, c = col(`--t${q.s.c}`), cx = G.px(p.x), cy = G.py(p.y);
    x.fillStyle = c; x.globalAlpha = on ? 1 : .7; x.beginPath(); x.arc(cx, cy, on ? 7.5 : 5, 0, 7); x.fill(); x.globalAlpha = 1;
    if (on) { x.strokeStyle = text; x.lineWidth = 1.5; x.beginPath(); x.arc(cx, cy, 10, 0, 7); x.stroke(); }
    x.fillStyle = on ? text : dim; x.font = `${on ? 600 : 500} 10px Inter, sans-serif`; x.textBaseline = 'middle'; x.textAlign = cx > G.x0 + G.n - 60 ? 'right' : 'left'; x.fillText(q.s.n, cx + (x.textAlign === 'right' ? -13 : 13), cy); });
}
function flBars(z) { const L = z.b - z.a; return L <= 4 ? Array.from({ length: L }, (_, i) => z.a + i) : [z.a, z.a + 1, null, z.b - 2, z.b - 1]; }
function drawFlView() {
  const C = flCanvas('flview'); if (!C) return; const { x, W, H } = C, it = flItem(), F = it.follow, z = flSel(it), bars = flBars(z);
  const text = col('--text'), dim = col('--dim'), faint = col('--faint'), line = col('--line'), lane = col('--lane'), acc = col(`--t${byId('drums').c}`), sc = F.src ? col(`--t${byId(F.src).c}`) : faint;
  const NW = 64, RU = 16, SRC = 30, rows = FL_ROWS.length, rh = Math.min(22, (H - RU - SRC - 8) / rows), gap = 14;
  const nb = bars.filter(b => b != null).length, bw = (W - NW - 8 - (bars.includes(null) ? gap : 0)) / nb;
  const bx = []; let cx = NW; bars.forEach(b => { if (b == null) { cx += gap; return; } bx.push([b, cx]); cx += bw; });
  x.font = '500 10px Inter, sans-serif'; x.textBaseline = 'middle';
  x.fillStyle = dim; x.fillText(F.src ? flSrcName(F.src) : 'No source', 8, RU + SRC / 2);
  FL_ROWS.forEach(([k, n], r) => { const y = RU + SRC + 4 + r * rh; x.fillStyle = r % 2 ? lane : 'transparent'; if (r % 2) x.fillRect(NW, y, W - NW, rh); x.fillStyle = F.pieces.includes(k) ? text : faint; x.fillText(n, 8, y + rh / 2); });
  bx.forEach(([b, X]) => {
    for (let s = 0; s <= 16; s++) { x.fillStyle = line; x.globalAlpha = s % 16 === 0 ? 1 : s % 4 === 0 ? .6 : .25; x.fillRect(Math.round(X + s * bw / 16), RU, 1, H - RU); } x.globalAlpha = 1;
    x.fillStyle = dim; x.font = '500 9.5px Inter, sans-serif'; x.fillText(String(b + 1), X + 4, RU / 2);
    flSource(F.src, b).forEach((v, s) => { if (!v) return; const hx = X + s * bw / 16, hh = (SRC - 8) * v; x.fillStyle = sc; x.globalAlpha = .45 + .55 * v * (F.src ? 1 : 0); x.fillRect(hx, RU + SRC - 4 - hh, Math.max(2, bw / 16 - 2), hh); }); x.globalAlpha = 1;
    (it.notes || []).forEach(n => { const g = it.a * 4 + n.s, nbar = Math.floor(g / 4 + 1e-6); if (nbar !== b) return; const r = FL_ROWS.findIndex(q => q[2].includes(n.p));
      const hx = X + (g - b * 4) * 4 * bw / 16 + 3, y = RU + SRC + 4 + r * rh + rh / 2, hh = 3 + (rh / 2 - 4) * n.v / 127, alt = FL_ROWS[r][2].indexOf(n.p) > 0 && r !== 2;
      x.fillStyle = acc; x.globalAlpha = .35 + .65 * n.v / 127; x.beginPath(); x.moveTo(hx, y - hh); x.lineTo(hx + 4.5, y); x.lineTo(hx, y + hh); x.lineTo(hx - 4.5, y); x.closePath(); alt ? (x.strokeStyle = acc, x.lineWidth = 1.4, x.stroke()) : x.fill(); });
    x.globalAlpha = 1;
  });
  if (bars.includes(null)) { const gx = bx[1][1] + bw + gap / 2; x.fillStyle = faint; x.textAlign = 'center'; x.fillText('⋯', gx, RU + SRC + 4 + rows * rh / 2); x.textAlign = 'left'; }
  const pb = Math.floor(S.pos), at = bx.find(q => q[0] === pb); if (at) { const px = at[1] + (S.pos - pb) * bw; x.fillStyle = col('--play'); x.fillRect(Math.round(px), 0, 1.5, H); }
  x.fillStyle = faint; x.font = '500 9.5px Inter, sans-serif'; x.textAlign = 'right'; x.fillText('outlined: open hat, side stick, ride', W - 8, RU / 2); x.textAlign = 'left';
}
function drawFollow() { drawPad(); drawFlView(); }
function flSide() { const el = win.querySelector('.flside'); if (!el) return; const tmp = document.createElement('div'); tmp.innerHTML = renderFollow(); el.replaceWith(tmp.querySelector('.flside')); }
function flChanged(msg) { const it = flItem(); flRemake(it); if (msg) setMsg(msg); flSide(); drawFollow(); drawLanes(); }
const renderEditorFl = renderEditor, drawEditorFl = drawEditor;
renderEditor = () => {
  if (!S.edClick && !S.edWhy && flOn()) return renderFollow();
  const h = renderEditorFl();
  return flItem() && !S.edClick && !S.edWhy ? h.replace('<div class="grp seg">', `<div class="grp seg">${sbt('Follow', false, 'flview', 'follow', tip('What the hits are made from', '', 'follow.view'))}`) : h;
};
drawEditor = () => { if (!S.edClick && !S.edWhy && flOn()) return drawFollow(); return drawEditorFl(); };
let flDrag = null;
win.addEventListener('pointerdown', e => {
  const pad = e.target.closest && e.target.closest('#flpad'), g = e.target.closest && e.target.closest('#fltight');
  if (!pad && !g) return; e.preventDefault(); e.stopImmediatePropagation();
  const it = flItem(), F = it.follow;
  if (g) { if (!F.src) return; if (e.detail >= 2) { F.tight = .7; return flChanged('Follow: back to 70 %'); } flDrag = { kind: 'tight', x: e.clientX, w: g.clientWidth, v: F.tight }; return; }
  const r = pad.getBoundingClientRect(), G = flPadGeo(r.width, r.height), mx = e.clientX - r.left, my = e.clientY - r.top, sp = flSpans(it);
  const near = sp.map(q => { const p = flPt(F, q.s.id); return [q, Math.hypot(G.px(p.x) - mx, G.py(p.y) - my)]; }).sort((a, b) => a[1] - b[1])[0];
  if (near && near[1] < 12) S.ed.fsec = near[0].s.id;
  const z = flSel(it), p = flPt(F, z.s.id);
  if (e.detail >= 2) { p.x = .5; p.y = .5; return flChanged(`${z.s.n}: back to the middle`); }
  const all = e.shiftKey ? sp.map(q => [flPt(F, q.s.id), { ...flPt(F, q.s.id) }]) : null;
  if (!near || near[1] >= 12) { if (!all) { p.x = G.vx(mx); p.y = G.vy(my); } }
  flDrag = { kind: 'pad', G, r, z, p, all, mx, my, p0: { ...p } }; flChanged(); setMsg(`${z.s.n}: ${flWords(p)}`);
}, true);
window.addEventListener('pointermove', e => {
  if (!flDrag) return; const it = flItem(); if (!it) { flDrag = null; return; } const F = it.follow;
  if (flDrag.kind === 'tight') { F.tight = clamp(flDrag.v + (e.clientX - flDrag.x) / flDrag.w * (e.shiftKey ? .2 : 1), 0, 1); return flChanged(); }
  const d = flDrag, dx = (e.clientX - d.r.left - d.mx) / d.G.n, dy = -(e.clientY - d.r.top - d.my) / d.G.n;
  if (d.all) d.all.forEach(([p, p0]) => { p.x = clamp(p0.x + dx, 0, 1); p.y = clamp(p0.y + dy, 0, 1); });
  else { d.p.x = d.G.vx(e.clientX - d.r.left); d.p.y = d.G.vy(e.clientY - d.r.top); }
  flChanged(); setMsg(d.all ? 'Every section moved together' : `${d.z.s.n}: ${flWords(d.p)}`);
});
window.addEventListener('pointerup', () => {
  if (!flDrag) return; const d = flDrag; flDrag = null; if (!flItem()) return;
  setMsg(d.kind === 'tight' ? 'Undo step: Follow more or less closely' : d.all ? 'Undo step: move every section of the part' : `Undo step: ${d.z.s.n} ${d.p.x > d.p0.x + .02 ? 'busier' : d.p.x < d.p0.x - .02 ? 'sparser' : d.p.y > d.p0.y ? 'harder' : 'lighter'}`);
});
Object.assign(ACT2, {
  flview: v => { S.ed.fview = v; render(); },
  flsrc: () => { const F = flItem().follow, i = FL_SRC.findIndex(s => s[0] === F.src), n = FL_SRC[(i + 1) % FL_SRC.length]; F.src = n[0]; flItem().label = n[0] ? 'Follows ' + n[1] : 'Drums'; flRemake(flItem()); setMsg(n[0] ? `Follows ${n[1]}: its hits are found and the part made again` : 'Follows nothing: its own groove, the point alone'); render(); },
  fltake: () => { const F = flItem().follow; F.seed++; flChanged(`Another take: take ${F.seed}`); },
  flkeep: () => { const it = flItem(); it.follow = null; it.label = 'Drums'; S.ed.fview = 'grid'; setMsg('The part is plain notes now: the Drum grid edits them. ⌘Z makes it follow again'); render(); },
  flpiece: v => { const F = flItem().follow; F.pieces = F.pieces.includes(v) ? F.pieces.filter(k => k !== v) : [...F.pieces, v]; flChanged(); },
  flfill: v => { flItem().follow.fills = v; flChanged(); },
  flfeel: v => { flItem().follow.swing = v === '1'; flChanged(); },
});
win.addEventListener('keydown', e => { if (e.altKey && e.code === 'KeyR' && flOn() && S.focus === 'editor') { e.preventDefault(); e.stopImmediatePropagation(); ACT2.fltake(); } }, true);
const FL_DRUMS0 = ITEMS.drums;
function flPart(src, pts) {
  const it = mk(2, 26, 'Follows ' + flSrcName(src), 60, { follow: { src, tight: .7, seed: 1, pieces: FL_PIECES.map(p => p[0]), fills: 'ends', swing: false, pts } });
  flRemake(it); ITEMS.drums = [mk(0, 2, 'Count-in', 21), it];
  S.ed.tid = 'drums'; S.ed.i = 1; S.ed.fview = 'follow'; S.edWhy = null; S.panel = 'editor'; S.lower = true; S.focus = 'editor'; S.sel = new Set(['drums']); desel(); it.sel = true;
  return it;
}
const resetExtrasFl = resetExtras;
resetExtras = () => { resetExtrasFl(); if (ITEMS.drums !== FL_DRUMS0) { ITEMS.drums = FL_DRUMS0; S.ed.i = 0; } S.ed.fview = null; S.ed.fsec = null; };
CMDS.push({ n: 'New drums that follow…', id: 'follow.new', k: '', alias: 'drums, drummer, groove, beat, generate, follow',
  f: () => { calm(); flPart('bass', { riff1: { x: .42, y: .45 }, riffage: { x: .72, y: .8 } }); S.msg = 'A part that follows the bass, on EZdrummer 3, from where the bass starts to where it ends'; render(); } });
Object.assign(DEMOS, {
  follow1: () => { calm(); flPart('bass', { riff1: { x: .42, y: .45 }, riffage: { x: .72, y: .8 } }); S.ed.fsec = 'riff1'; S.msg = 'Drums that follow the bass: drag the dot, or press another section’s'; },
  follow2: () => { calm(); const it = flPart('gl', { riff1: { x: .25, y: .25 }, riffage: { x: .85, y: .62 } }); it.follow.fills = 'four'; flRemake(it); S.ed.fsec = 'riffage'; S.msg = 'Following the guitar’s transients; Riffage busy, fills every 4 bars'; },
});
