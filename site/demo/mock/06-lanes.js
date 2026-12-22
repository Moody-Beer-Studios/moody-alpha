'use strict';
const hsh = (s, n) => { const v = Math.sin(s * 12.9898 + n * 78.233) * 43758.5453; return v - Math.floor(v); };
function wave(x, C, it, a, b, top, bot, c, alpha) {
  const mid = (top + bot) / 2, amp = (bot - top) / 2, g = 10 ** ((it.gain || 0) / 20), X0 = Math.max(0, Math.round(C.bx(a))), X1 = Math.min(C.W, C.bx(b) - 1);
  x.fillStyle = c; x.globalAlpha = alpha;
  for (let px = X0; px < X1; px++) {
    const bar = S.viewStart + px / PXB, n = Math.round((bar - it.a + (it.off || 0)) * PXB), since = bar - it.a, left = it.b - bar;
    let env = (.55 + .45 * Math.sin(n / 23 + it.seed)) * (.7 + hsh(it.seed, n) * .3) * g;
    if (it.gate && Math.sin(n / 9) <= -.3) env *= .15;
    if (it.fi && since < it.fi) env *= since / it.fi; if (it.fo && left < it.fo) env *= left / it.fo;
    const a2 = Math.min(amp, amp * env); x.fillRect(px, mid - a2, 1, a2 * 2 || 1);
  }
  x.globalAlpha = 1;
}
function xfade(x, C, a, b, y0, h, hot) {
  const X0 = C.bx(a), X1 = C.bx(b), T0 = y0 + 2, B0 = y0 + h - 3;
  x.fillStyle = C.xf; x.globalAlpha = hot ? .34 : .1; x.fillRect(X0, T0, X1 - X0, B0 - T0); x.globalAlpha = 1;
  x.strokeStyle = C.xf; x.lineWidth = hot ? 1.5 : 1; x.beginPath(); x.moveTo(X0, T0); x.quadraticCurveTo((X0 + X1) / 2, T0, X1, B0); x.moveTo(X0, B0); x.quadraticCurveTo((X0 + X1) / 2, T0, X1, T0); x.stroke();
}
function drawItem(x, C, it, a, b, y0, h, c, o = {}) {
  const X0 = C.bx(a), X1 = C.bx(b) - 1; if (X1 < 0 || X0 > C.W) return;
  const T0 = y0 + 2, B0 = y0 + h - 3, w = X1 - X0, grey = !o.lane && (it.mute || o.muted), quiet = grey ? .64 : 1, hot = S.hot && S.hot.it === it ? S.hot.zone : null, s = clamp(h / 40, .6, 1);
  if (grey) c = C.faint;
  x.fillStyle = c; x.globalAlpha = (o.fill ?? (it.sel ? C.fill + .18 : C.fill)) * quiet; x.beginPath(); x.roundRect(X0, T0, w, B0 - T0, 3); x.fill(); x.globalAlpha = 1;
  if (!o.lane) { x.strokeStyle = c; x.globalAlpha = .62 * quiet; x.lineWidth = 1; x.beginPath(); x.roundRect(X0 + .5, T0 + .5, w - 1, B0 - T0 - 1, 3); x.stroke(); x.globalAlpha = 1; }
  const marks = [it.label, it.offline && 'offline', o.frozen && 'frozen', it.rev && 'reversed', it.rendered && 'rendered', it.ratio && it.ratio !== 1 ? '×' + it.ratio.toFixed(2) : (it.warp && it.warp.length ? 'warped' : '')].filter(Boolean).join(' · ');
  const strip = !o.lane && h >= 40, label = !o.nolabel && w > 48 && strip && marks, top = T0 + (strip ? 15 : 2), bot = B0 - 1;
  x.save(); x.beginPath(); x.rect(X0, T0, w, B0 - T0); x.clip();
  if (o.midi) { const N = notesOf(o.midi, it), ps = N.map(n => n.p), lo = Math.min(...ps), span = Math.max(12, Math.max(...ps) - lo + 1), nh = clamp((bot - top) / span, 1.5, 6);
    N.forEach(n => { if (n.s >= (b - a) * 4) return; x.fillStyle = c; x.globalAlpha = (.35 + .65 * n.v / 127) * quiet * (n.mute ? .35 : 1); x.fillRect(X0 + n.s / 4 * PXB, bot - nh - (n.p - lo) / span * (bot - top - nh), Math.max(2, n.d / 4 * PXB - 1), nh); }); x.globalAlpha = 1; }
  else wave(x, C, o.src || it, a, b, top, bot, c, (o.walpha ?? 1) * quiet);
  if (it.offline) { x.strokeStyle = C.clip; x.globalAlpha = .55; x.lineWidth = 1; x.beginPath(); for (let k = X0 - h; k < X1; k += 7) { x.moveTo(k, B0); x.lineTo(k + h, T0); } x.stroke(); x.globalAlpha = 1; }
  if (S.transients && !o.midi && !o.lane) for (let n = 1; n < (b - a) * 2; n++) { const tx = C.bx(a + n / 2 + (hsh(it.seed, n) - .5) * .12); x.fillStyle = C.text; x.globalAlpha = .55; x.fillRect(tx, T0, 1, B0 - T0); x.beginPath(); x.moveTo(tx - 3, T0); x.lineTo(tx + 3.5, T0); x.lineTo(tx + .5, T0 + 4); x.fill(); x.globalAlpha = 1; }
  (it.warp || []).forEach(wb => { const wx = C.bx(it.a + wb); x.fillStyle = C.acc; x.fillRect(wx - .75, T0, 1.5, B0 - T0); x.fillRect(wx - 3, B0 - 6, 6, 6); });
  if (strip) { x.fillStyle = c; x.globalAlpha = .33 * quiet; x.fillRect(X0, T0, w, 13); x.globalAlpha = 1; }
  if (label) { x.font = '600 10px Inter, sans-serif'; x.fillStyle = C.text; x.globalAlpha = grey ? .7 : 1; x.fillText(marks, X0 + 6, T0 + 10); x.globalAlpha = 1; }
  if (hot && hot !== 'body') { x.fillStyle = C.lit; const z = { trimL: [X0, T0, 6, B0 - T0], trimR: [X1 - 6, T0, 6, B0 - T0], fadeIn: [X0, T0, Math.max(14 * s, it.fi * PXB), 12 * s], fadeOut: [X1 - Math.max(14 * s, it.fo * PXB), T0, Math.max(14 * s, it.fo * PXB), 12 * s], gain: [X0 + w * .3, T0, w * .4, 9 * s] }[hot]; if (z) x.fillRect(...z); }
  if (hot === 'fadeIn' || hot === 'fadeOut' || (S.hot && S.hot.it === it && ((S.hot.b - it.a < it.fi) || (it.b - S.hot.b < it.fo)))) {
    x.strokeStyle = C.text; x.globalAlpha = .7; x.lineWidth = 1; x.beginPath();
    if (it.fi) { x.moveTo(X0, B0); x.quadraticCurveTo(X0 + it.fi * PXB * .25, T0, X0 + it.fi * PXB, T0); }
    if (it.fo) { x.moveTo(X1, B0); x.quadraticCurveTo(X1 - it.fo * PXB * .25, T0, X1 - it.fo * PXB, T0); }
    x.stroke(); x.globalAlpha = 1; x.fillStyle = C.acc;
    if (hot === 'fadeIn') { x.beginPath(); x.arc(X0 + it.fi * PXB, T0 + 1, 4.5, 0, 7); x.fill(); } if (hot === 'fadeOut') { x.beginPath(); x.arc(X1 - it.fo * PXB, T0 + 1, 4.5, 0, 7); x.fill(); }
  }
  x.restore();
  if (it.offline) { x.strokeStyle = C.clip; x.lineWidth = 1; x.beginPath(); x.roundRect(X0 + .5, T0 + .5, w - 1, B0 - T0 - 1, 4); x.stroke(); }
  if (o.frozen) { x.save(); x.beginPath(); x.roundRect(X0, T0, w, B0 - T0, 3); x.clip(); x.strokeStyle = C.hatch; x.lineWidth = 2; x.beginPath(); for (let k = X0 - h; k < X1; k += 6) { x.moveTo(k, B0); x.lineTo(k + (B0 - T0), T0); } x.stroke(); x.restore(); }
  if (it.sel) { x.strokeStyle = C.acc; x.lineWidth = 1; x.beginPath(); x.roundRect(X0 + .5, T0 + .5, w - 1, B0 - T0 - 1, 3); x.stroke(); }
  cmItemPins(x, C, it, X0, X1, T0, B0, o.lane);
  if (drag && drag.kind === 'item' && drag.it === it && (drag.zone === 'gain' || drag.zone === 'stretch')) { const txt = drag.zone === 'gain' ? (it.gain > 0 ? '+' : it.gain < 0 ? '−' : '') + Math.abs(it.gain).toFixed(1) + ' dB' : '×' + (it.ratio || 1).toFixed(2);
    x.font = '500 11px "JetBrains Mono", monospace'; const tw = x.measureText(txt).width + 10, lx = drag.zone === 'gain' ? X0 + w / 2 - tw / 2 : X1 + 6; x.fillStyle = C.panel; x.fillRect(lx, T0 + 12, tw, 16); x.strokeStyle = C.acc; x.lineWidth = 1; x.strokeRect(lx + .5, T0 + 12.5, tw - 1, 15); x.fillStyle = C.text; x.fillText(txt, lx + 5, T0 + 24); }
}
function drawRow(x, C, r) {
  const t = r.t, y0 = r.y, h = r.h, c = col(`--t${t.c}`), bx = C.bx, W = C.W;
  if (r.kind === 'newtake') return;
  if (r.kind === 'auto') return drawAuto(x, C, r);
  if (r.kind === 'lane') {
    const lc = col(`--t${r.ln.c}`), alone = LANES[t.id].some(l => l.aud), plays = r.ln.aud ? r.ln.items.map(i => [i.a, i.b]) : alone ? [] : COMP[t.id].filter(p => p[2] === r.i);
    r.ln.items.forEach(it => { drawItem(x, C, it, it.a, it.b, y0, h, lc, { lane: true, fill: it.sel ? .22 : .1, walpha: .35, nolabel: true });
      plays.forEach(p => { const a = Math.max(p[0], it.a), b = Math.min(p[1], it.b); if (b <= a) return; x.fillStyle = lc; x.globalAlpha = .24 * (it.mute ? .5 : 1); x.fillRect(bx(a), y0 + 2, bx(b) - bx(a) - 1, h - 5); x.globalAlpha = 1; wave(x, C, it, a, b, y0 + 4, y0 + h - 4, lc, it.mute ? .35 : 1); }); });
    return;
  }
  if (t.kind === 'click') { x.fillStyle = c; for (let b = Math.floor(S.viewStart); bx(b) < W; b++) for (let q = 0; q < 4; q++) { x.globalAlpha = q ? .35 : .8; x.fillRect(Math.round(bx(b + q / 4)), y0 + h * (q ? .38 : .28), 1.5, h * (q ? .24 : .44)); } x.globalAlpha = 1; return; }
  if (t.kind === 'folder') {
    const spans = children(t.id).flatMap(ch => LANES[ch.id] ? COMP[ch.id].map(p => [p[0], p[1]]) : (ITEMS[ch.id] || []).map(i => [i.a, i.b])).sort((p, q) => p[0] - q[0]), m = [];
    for (const [a, b] of spans) { const l = m[m.length - 1]; if (l && a < l[1] - 1e-6) l[1] = Math.max(l[1], b); else m.push([a, b]); }
    const bh = Math.max(4, h * .2), by = y0 + (h - 1 - bh) / 2;
    m.forEach(([a, b]) => { const X0 = bx(a), X1 = bx(b) - 2; x.fillStyle = c; x.globalAlpha = .47; x.fillRect(X0, by, X1 - X0, bh); x.globalAlpha = 1; x.fillRect(X0, by, 2, bh); x.fillRect(X1 - 2, by, 2, bh); });
    return; }
  if (LANES[t.id]) {
    const L = LANES[t.id], open = S.lanesOpen.has(t.id), aud = L.find(l => l.aud);
    if (aud) { aud.items.forEach(it => drawItem(x, C, it, it.a, it.b, y0, h, open ? col(`--t${aud.c}`) : c, { nolabel: true, fill: C.fill })); return; }
    syncComp(t.id); const P = COMP[t.id];
    P.forEach(p => { const src = p[4] || srcOf(t.id, p); if (src) drawItem(x, C, p[4] || { seed: src.seed, mute: src.mute }, p[0], p[1], y0, h, open ? col(`--t${L[p[2]].c}`) : c, { nolabel: true, src }); });
    const edges = [...new Set(L.flatMap(l => l.items.flatMap(i => [i.a, i.b])))].sort((a, b) => a - b);
    x.strokeStyle = C.text; x.globalAlpha = .09; x.lineWidth = 1; x.beginPath();
    for (let i = 0; i < edges.length - 1; i++) { const m = (edges[i] + edges[i + 1]) / 2; if (L.filter(l => l.items.some(it => it.a <= m && m < it.b)).length < 2) continue; for (let k = Math.ceil((bx(edges[i]) - h) / 9) * 9; k < bx(edges[i + 1]); k += 9) { const k0 = Math.max(k, bx(edges[i])), k1 = Math.min(k + h, bx(edges[i + 1])); if (k1 > k0) { x.moveTo(k0, y0 + h - 3 - (k0 - k)); x.lineTo(k1, y0 + h - 3 - (k1 - k)); } } }
    x.stroke(); x.globalAlpha = 1;
    P.forEach((p, i) => { if (i && p[3] && Math.abs(P[i - 1][1] - p[0]) < 1e-6) xfade(x, C, p[0] - p[3] / 2, p[0] + p[3] / 2, y0, h, S.hot && S.hot.cut === i && S.hot.row.t === t); });
    return;
  }
  const list = ITEMS[t.id] || [];
  list.forEach(it => drawItem(x, C, it, it.a, it.b, y0, h, c, { midi: t.kind === 'midi' ? t.id : null, muted: t.mute, frozen: t.frozen }));
  list.forEach((it, i) => { const nx = list[i + 1]; if (nx && nx.a < it.b) xfade(x, C, nx.a, it.b, y0, h, S.hot && (S.hot.it === it || S.hot.it === nx) && S.hot.b >= nx.a && S.hot.b <= it.b); });
}
function drawAuto(x, C, r) {
  const au = r.au, t = r.t, tc = col(`--t${t.c}`), reading = t.auto && t.auto !== 'off', y0 = r.y + 4, y1 = r.y + r.h - 5, bx = C.bx;
  if (au.steps) { au.steps.forEach(([b, n], i) => { const e = (au.steps[i + 1] || [26.2])[0]; x.fillStyle = tc; x.globalAlpha = (.18 + .22 * i / Math.max(1, au.steps.length - 1)) * (reading ? 1 : .5); x.fillRect(bx(b), y0, bx(e) - bx(b) - 1, y1 - y0); x.globalAlpha = 1; x.fillStyle = C.text; x.font = '500 10px Inter, sans-serif'; x.fillText(n, bx(b) + 5, (y0 + y1) / 2 + 3.5); }); return; }
  const vy = v => y1 - (v - au.min) / (au.max - au.min) * (y1 - y0);
  if (!au.pts.length) { x.strokeStyle = C.faint; x.setLineDash([4, 4]); x.lineWidth = 1; x.beginPath(); x.moveTo(0, vy(au.def)); x.lineTo(C.W, vy(au.def)); x.stroke(); x.setLineDash([]); return; }
  x.strokeStyle = tc; x.globalAlpha = reading ? .9 : .35; x.lineWidth = 1.5; x.beginPath(); x.moveTo(0, vy(au.pts[0][1])); au.pts.forEach(([b, v]) => x.lineTo(bx(b), vy(v))); x.lineTo(C.W, vy(au.pts[au.pts.length - 1][1])); x.stroke();
  au.pts.forEach(([b, v], i) => { const hot = S.hot && S.hot.row === r && S.hot.pt === i; x.beginPath(); x.arc(bx(b), vy(v), hot ? 4 : 3, 0, 7); x.fillStyle = C.lane; x.globalAlpha = 1; x.fill(); x.strokeStyle = au.sel === i ? C.acc : tc; x.globalAlpha = au.sel === i ? 1 : (reading ? .9 : .5); x.stroke(); });
  x.globalAlpha = 1;
  if (drag && drag.kind === 'apt' && drag.au === au) { const [b, v] = au.pts[drag.i], txt = autoText(au, b); x.font = '500 10px "JetBrains Mono", monospace'; const tw = x.measureText(txt).width + 8; x.fillStyle = C.panel; x.fillRect(bx(b) + 8, vy(v) - 8, tw, 15); x.fillStyle = C.text; x.fillText(txt, bx(b) + 12, vy(v) + 3); }
}
function drawLanes() {
  const cv = win.querySelector('#lanes'), g = win.querySelector('#globals'); if (!cv) return;
  const L = layoutRows(); S._rows = L; S._pins = [];
  const rowsEl = win.querySelector('.rows'), W = rowsEl.clientWidth - parseInt(getComputedStyle(win).getPropertyValue('--hw')), gh0 = S.ghost ? rowH() : 0, H = Math.max(L.total + gh0, rowsEl.clientHeight), dpr = window.devicePixelRatio || 1;
  cv.width = W * dpr; cv.height = H * dpr; cv.style.width = W + 'px'; cv.style.height = H + 'px';
  const x = cv.getContext('2d'); x.scale(dpr, dpr);
  const C = { W, lane: col('--lane'), bg: col('--bg'), line: col('--line'), bar: col('--barline'), beat: col('--beatline'), acc: col('--accent'), text: col('--text'), dim: col('--dim'), faint: col('--faint'), armed: col('--armed'), clip: col('--clip'), frozen: col('--frozen'), xf: col('--xfade'), lit: col('--lit'), panel: col('--panel'), fill: parseFloat(col('--itemfill')), lanesel: col('--lanesel'), hatch: col('--hatch'), bx: b => (b - S.viewStart) * PXB };
  const bx = C.bx;
  x.fillStyle = C.bg; x.fillRect(0, 0, W, H);
  L.forEach(r => { x.fillStyle = r.kind === 'newtake' ? C.bg : C.lane; x.fillRect(0, r.y, W, r.h - 1); if (r.kind === 'track' && S.sel.has(r.t.id)) { x.fillStyle = C.lanesel; x.fillRect(0, r.y, W, r.h - 1); } x.fillStyle = C.line; x.fillRect(0, r.y + r.h - 1, W, 1); });
  for (let b = Math.floor(S.viewStart); bx(b) < W; b++) for (let q = 0; q < 4; q++) { x.fillStyle = q ? C.beat : C.bar; x.fillRect(Math.round(bx(b + q / 4)), 0, 1, L.total); }
  const R = S.range; if (R && R.on && R.b > R.a) { x.fillStyle = C.acc; x.globalAlpha = .12; x.fillRect(bx(R.a), 0, bx(R.b) - bx(R.a), L.total); x.globalAlpha = .6; x.fillRect(bx(R.a), 0, 1, L.total); x.fillRect(bx(R.b), 0, 1, L.total); x.globalAlpha = 1; }
  L.forEach(r => { x.save(); x.beginPath(); x.rect(0, r.y, W, r.h); x.clip(); drawRow(x, C, r); x.restore(); });
  if (S.hot && S.hot.cut != null) {
    const r = S.hot.row, cx = Math.round(bx(COMP[r.t.id][S.hot.cut][0])); x.fillStyle = C.acc; x.fillRect(cx - 1, r.y + 2, 2, r.h - 5);
    x.globalAlpha = .45; L.filter(q => q.t === r.t && q.kind === 'lane').forEach(q => x.fillRect(cx, q.y, 1, q.h)); x.globalAlpha = 1; }
  MARKERS.forEach(m => { x.fillStyle = C.dim; x.globalAlpha = .35; x.fillRect(Math.round(bx(m.b)), 0, 1, L.total); x.globalAlpha = 1; });
  cmLanesDraw(x, C, L.total);
  if (S.recording) L.filter(r => r.kind === 'track' && r.t.arm).forEach(r => { const a = S.recFrom ?? S.pos, b = S.pos; if (b <= a) return; x.fillStyle = C.armed; x.globalAlpha = .5; x.beginPath(); x.roundRect(bx(a), r.y + 2, bx(b) - bx(a), r.h - 5, 4); x.fill(); x.globalAlpha = 1; wave(x, C, { a, b, seed: 77 + r.t.c }, a, b, r.y + 5, r.y + r.h - 6, col(`--t${r.t.c}`), .9); });
  if (S.ghost) { const y = L.total, h = rowH(); x.fillStyle = C.acc; x.globalAlpha = .1; x.fillRect(0, y, W, h); x.globalAlpha = .25; x.fillRect(bx(S.ghost.b), y + 2, 8 * PXB, h - 5); x.globalAlpha = 1; x.strokeStyle = C.acc; x.lineWidth = 1; x.strokeRect(bx(S.ghost.b) + .5, y + 2.5, 8 * PXB - 1, h - 6); x.fillStyle = C.text; x.font = '500 11px Inter, sans-serif'; x.fillText('Riff idea.wav', bx(S.ghost.b) + 6, y + 15);
    x.fillStyle = C.acc; x.globalAlpha = .25; const vr = L.find(r => r.kind === 'track' && r.t.id === 'vox'); if (vr) { x.fillRect(bx(S.ghost.b), vr.y + 2, 4 * PXB, vr.h - 5); x.globalAlpha = 1; x.strokeRect(bx(S.ghost.b) + .5, vr.y + 2.5, 4 * PXB - 1, vr.h - 6); x.fillStyle = C.text; x.fillText('Double.wav', bx(S.ghost.b) + 6, vr.y + 15); } x.globalAlpha = 1; }
  if (drag && drag.kind === 'band') { const bw = drag.x1 - drag.x0, bh = drag.y1 - drag.y0; x.fillStyle = C.acc; x.globalAlpha = .12; x.fillRect(drag.x0, drag.y0, bw, bh); x.globalAlpha = 1; x.strokeStyle = C.acc; x.lineWidth = 1; x.strokeRect(drag.x0 + .5, drag.y0 + .5, bw, bh); }
  if (g) drawGlobals(g, C, dpr);
  win.querySelectorAll('[data-auval]').forEach(el => { const [id, i] = el.dataset.auval.split(':'); el.textContent = autoText(AUTO[id][+i], S.pos); });
  placePlayhead(); fiSync();
}
function drawGlobals(g, C, dpr) {
  const bx = C.bx, shown = GLANES.filter(([k]) => S.glanes[k]); S._gpins = [];
  const gw = g.clientWidth, gh = 22 + shown.reduce((a, l) => a + l[2], 0); g.width = gw * dpr; g.height = gh * dpr; g.style.height = gh + 'px'; const y = g.getContext('2d'); y.scale(dpr, dpr);
  y.fillStyle = C.panel; y.fillRect(0, 0, gw, gh);
  const R = S.range;
  if (R && R.b > R.a) {
    if (R.on) { y.fillStyle = C.acc; y.globalAlpha = S.loop ? .5 : .3; y.fillRect(bx(R.a), 10, bx(R.b) - bx(R.a), 11); y.globalAlpha = 1; [[R.a, 1], [R.b, -1]].forEach(([b, d]) => { y.fillRect(bx(b) - (d < 0 ? 2 : 0), 10, 2, 11); y.beginPath(); y.moveTo(bx(b), 10); y.lineTo(bx(b) + 6 * d, 10); y.lineTo(bx(b), 16); y.fill(); }); }
    else { y.strokeStyle = C.faint; y.lineWidth = 1; y.strokeRect(bx(R.a) + .5, 10.5, bx(R.b) - bx(R.a) - 1, 10); }
    if (R.on && bx(R.b) - bx(R.a) > 70) { y.fillStyle = C.text; y.font = '500 9px "JetBrains Mono", monospace'; const lb = b => `${Math.floor(b) + 1}.${Math.floor((b % 1) * 4) + 1}`; y.fillText(lb(R.a), bx(R.a) + 9, 19); const e = lb(R.b); y.fillText(e, bx(R.b) - 9 - y.measureText(e).width, 19); }
  }
  y.font = '500 10px "JetBrains Mono", monospace';
  for (let b = Math.floor(S.viewStart); bx(b) < gw; b++) { y.fillStyle = C.bar; y.fillRect(Math.round(bx(b)), b % 2 === 0 ? 2 : 6, 1, b % 2 === 0 ? 8 : 4); if (b % 2 === 0) { y.fillStyle = C.dim; y.fillText(String(b + 1), bx(b) + 3, 9); } }
  const marks = {};
  if (!S.glanes.signature) SIGS.slice(1).forEach(([b, v]) => (marks[b] = marks[b] || []).push(v));
  if (!S.glanes.tempo) TEMPOS.slice(1).forEach(([b, v, k]) => (marks[b] = marks[b] || []).push((k === 'ramp' ? '↗' : '♩') + v));
  for (const [b, txts] of Object.entries(marks)) { y.font = '500 10px "JetBrains Mono", monospace'; const after = +b % 2 === 0 ? y.measureText(String(+b + 1)).width + 7 : 4; y.font = '600 9.5px "JetBrains Mono", monospace'; y.fillStyle = C.acc; y.fillText(txts.join(' '), bx(+b) + after, 9); }
  let oy = 22; const A = curArr();
  for (const [k, , lh] of shown) {
    y.fillStyle = C.line; y.fillRect(0, oy, gw, 1);
    if (k === 'sections') {
      SECTIONS.forEach(s => { const c = col(`--t${s.c}`), places = A ? A.entries.map((en, i) => en.s === s.id ? (en.n > 1 ? `${i + 1}×${en.n}` : String(i + 1)) : null).filter(Boolean) : null, out = A && !places.length;
        y.fillStyle = c; y.globalAlpha = .35 * (out ? .4 : 1); y.fillRect(bx(s.a) + 1, oy + 3, bx(s.b) - bx(s.a) - 2, lh - 5); y.globalAlpha = out ? .4 : 1; y.fillRect(bx(s.a) + 1, oy + 3, 2, lh - 5); y.globalAlpha = 1;
        if (S.pick && S.pick.s === s.id) { y.strokeStyle = C.acc; y.lineWidth = 1; y.strokeRect(bx(s.a) + 1.5, oy + 3.5, bx(s.b) - bx(s.a) - 3, lh - 6); }
        y.fillStyle = out ? C.dim : C.text; y.font = '500 10.5px Inter, sans-serif'; y.fillText(s.n, bx(s.a) + 7, oy + lh - 6);
        if (places && places.length) { const nw = y.measureText(s.n).width; y.fillStyle = C.dim; y.font = '500 10px "JetBrains Mono", monospace'; y.fillText(places.join('·'), bx(s.a) + 13 + nw, oy + lh - 6); } });
      MARKERS.forEach((m, i) => { const c = col('--t2'), mx = Math.round(bx(m.b)), on = S.pick && S.pick.m === i; y.font = '500 10px Inter, sans-serif'; const tw = y.measureText(m.n).width + 10;
        y.fillStyle = c; y.fillRect(mx, oy + 1, 1, lh - 1); y.globalAlpha = on ? .7 : .45; y.fillRect(mx, oy + 3, tw, 12); y.globalAlpha = 1; if (on) { y.strokeStyle = C.acc; y.strokeRect(mx + .5, oy + 3.5, tw - 1, 11); } y.fillStyle = C.text; y.fillText(m.n, mx + 5, oy + 12.5); });
    }
    if (k === 'sections') cmAll().filter(c => c.tgt.k === 'section' && cmPin(c) && secById(c.tgt.s)).forEach(c => cmBubble(y, C, bx(secById(c.tgt.s).b) - 21, oy + 3, c, S._gpins));
    if (k === 'comments') cmLaneDraw(y, C, oy, lh);
    if (k === 'signature' || k === 'key') (k === 'key' ? KEYS : SIGS).forEach(([b, v]) => { y.fillStyle = C.dim; y.fillRect(bx(b) + 1, oy + 3, 1, lh - 5); y.fillStyle = C.text; y.font = (k === 'key' ? '500 10.5px Inter, sans-serif' : '600 10.5px "JetBrains Mono", monospace'); y.fillText(v, bx(b) + 5, oy + lh - 6); });
    if (k === 'tempo') {
      const ty = bpm => oy + lh - 4 - (bpm - 115) / 30 * (lh - 18);
      y.strokeStyle = C.acc; y.lineWidth = 1.5; y.beginPath(); y.moveTo(bx(0), ty(TEMPOS[0][1]));
      TEMPOS.forEach(([b, v, kind], i) => { const nx = TEMPOS[i + 1]; y.lineTo(bx(b), ty(v)); if (nx) y.lineTo(bx(nx[0]), ty(kind === 'ramp' ? nx[1] : v)); else y.lineTo(gw, ty(v)); });
      y.stroke();
      TEMPOS.forEach(([b, v]) => { y.fillStyle = C.acc; y.beginPath(); y.arc(bx(b) + 1, ty(v), 3, 0, 7); y.fill(); y.fillStyle = C.dim; y.font = '500 9.5px "JetBrains Mono", monospace'; y.fillText(String(v), bx(b) + 6, ty(v) - 4); });
    }
    oy += lh;
  }
}
function hitLanes(mx, my) {
  const L = S._rows || layoutRows(), row = L.find(r => my >= r.y && my < r.y + r.h), b = S.viewStart + mx / PXB, h = { row, b }; if (!row) return h;
  const t = row.t;
  if (row.kind === 'auto') { const au = row.au; if (au.pts) { const y0 = row.y + 4, y1 = row.y + row.h - 5; h.pt = au.pts.findIndex(([pb, v]) => Math.abs((pb - S.viewStart) * PXB - mx) < 6 && Math.abs(y1 - (v - au.min) / (au.max - au.min) * (y1 - y0) - my) < 6); if (h.pt < 0) h.pt = null; } return h; }
  if (row.kind === 'newtake') return h;
  if (row.kind === 'lane') h.list = row.ln.items;
  else if (LANES[t.id]) { const P = COMP[t.id], aud = LANES[t.id].some(l => l.aud), ci = S.tool === 'select' || S.tool === 'draw' ? P.findIndex((p, i) => i && Math.abs(p[0] - P[i - 1][1]) < 1e-6 && Math.abs((p[0] - S.viewStart) * PXB - mx) < 5) : -1;
    if (ci > 0 && !aud) { h.cut = ci; return h; }
    const pc = h.piece = P.find(p => p[0] <= b && b < p[1]); if (!pc || aud || S.tool === 'draw' || S.tool === 'range') return h;
    h.comp = true; h.list = LANES[t.id][pc[2]].items; h.it = pc[4] && h.list.includes(pc[4]) ? pc[4] : { a: pc[0], b: pc[1], fi: 0, fo: 0, pseudo: true }; }
  else h.list = ITEMS[t.id] || [];
  const it = h.it || [...h.list].reverse().find(i => i.a <= b && b < i.b); if (!it) return h;
  h.it = it; h.audio = t.kind === 'audio';
  const X0 = (it.a - S.viewStart) * PXB, X1 = (it.b - S.viewStart) * PXB - 1, w = X1 - X0, s = clamp(row.h / 40, .6, 1), ty = my - (row.y + 2);
  h.zone = 'body';
  if (w >= 24) {
    const fades = h.audio && row.h >= 24 && w >= 48;
    if (fades && ty < 12 * s && (mx - X0 < 14 * s || Math.abs(mx - (X0 + it.fi * PXB)) < 6)) h.zone = 'fadeIn';
    else if (fades && ty < 12 * s && (X1 - mx < 14 * s || Math.abs(mx - (X1 - it.fo * PXB)) < 6)) h.zone = 'fadeOut';
    else if (mx - X0 < 6) h.zone = 'trimL'; else if (X1 - mx < 6) h.zone = 'trimR';
    else if (h.audio && w > 60 && Math.abs(mx - (X0 + X1) / 2) < w * .2 && ty < 9 * s) h.zone = 'gain';
  }
  return h;
}
const hotKey = h => h ? [h.row && h.row.kind, h.row && h.row.t.id, h.row && h.row.i, h.list && h.it ? h.list.indexOf(h.it) : '', h.piece ? h.piece[0] : '', h.zone, h.cut, h.pt, h.it && (h.b - h.it.a < h.it.fi || h.it.b - h.b < h.it.fo)].join(':') : '';
function cursorFor(h) {
  const tool = S.tool;
  if (tool === 'range') return 'crosshair';
  if (h.cut != null) return 'ew-resize';
  if (h.row && h.row.kind === 'auto') return h.pt != null ? 'grab' : tool === 'draw' ? 'crosshair' : 'default';
  if (h.row && h.row.kind === 'lane' && (tool === 'draw' || (tool === 'select' && h.it && h.zone === 'body'))) return 'pointer';
  if (!h.it) return tool === 'draw' ? 'crosshair' : 'default';
  if (tool === 'split') return 'vertical-text'; if (tool === 'erase' || tool === 'mute' || tool === 'glue') return 'pointer'; if (tool === 'draw') return 'crosshair';
  if (tool === 'stretch') return h.zone === 'trimL' || h.zone === 'trimR' ? 'ew-resize' : 'crosshair';
  return { trimL: 'ew-resize', trimR: 'ew-resize', fadeIn: 'crosshair', fadeOut: 'crosshair', gain: 'ns-resize', body: 'grab' }[h.zone];
}
win.addEventListener('pointermove', e => {
  if (drag) return;
  const cv = e.target.closest && e.target.closest('#lanes');
  if (!cv) { if (S.hot) { S.hot = null; drawLanes(); } const ed = e.target.closest && e.target.closest('#edcv'); if (ed) edHover(e, ed); return; }
  const r = cv.getBoundingClientRect(), h = hitLanes(e.clientX - r.left, e.clientY - r.top);
  cv.style.cursor = cursorFor(h);
  if (hotKey(h) !== hotKey(S.hot)) { S.hot = h; drawLanes(); } else S.hot = h;
});
win.addEventListener('pointerleave', () => { if (S.hot && !drag) { S.hot = null; drawLanes(); } });
function canvasPress(k, a, e) {
  const r = a.getBoundingClientRect(), mx = e.clientX - r.left, my = e.clientY - r.top;
  if (k === 'edcv') return edPress(mx, my, e);
  S.focus = 'timeline';
  return k === 'ruler' ? globalsPress(mx, my, e) : lanesPress(mx, my, e);
}
function setPos(b) { S.pos = b >= 0 ? b : 0; placePlayhead(); updateLcd(); win.querySelectorAll('[data-auval]').forEach(el => { const [id, i] = el.dataset.auval.split(':'); el.textContent = autoText(AUTO[id][+i], S.pos); }); }
function openEditor(tid, i) { S.ed.au = null; S.ed.tid = tid; S.ed.i = i; S.edWhy = null; S.edClick = false; showPanel('editor'); S.focus = 'editor'; render(); }
function lanesPress(mx, my, e) {
  const h = hitLanes(mx, my), b = h.b, sb = snapB(b, e), tool = S.tool, dbl = e.detail >= 2, row = h.row, t = row && row.t;
  { const pn = cmPinAt(S._pins, mx, my); if (pn) return ACT2.cthread(pn.id); }
  if (tool === 'range') { drag = { kind: 'range', b0: sb, moved: false }; return; }
  if (!row) { if (dbl) setMsg('Add track (a double click below the last track)'); desel(); setPos(sb); return drawLanes(); }
  if (row.kind === 'auto') {
    const au = row.au; if (!au.pts) return setPos(sb);
    const y0 = row.y + 4, y1 = row.y + row.h - 5, val = clamp(au.min + (y1 - my) / (y1 - y0) * (au.max - au.min), au.min, au.max);
    if (h.pt != null) { if (tool === 'erase') { au.pts.splice(h.pt, 1); au.sel = null; setMsg(`Removed a point from ${au.name}`); return drawLanes(); } au.sel = h.pt; drag = { kind: 'apt', au, i: h.pt, row }; return drawLanes(); }
    if (tool === 'draw' || e.altKey) { au.pts.push([sb, Math.round(val * 10) / 10]); au.pts.sort((p, q) => p[0] - q[0]); au.sel = au.pts.findIndex(p => p[0] === sb); drag = { kind: 'apt', au, i: au.sel, row }; setMsg(`Added a point to ${au.name}`); return drawLanes(); }
    au.sel = null; setPos(sb); return drawLanes();
  }
  if (h.cut != null && (tool === 'select' || tool === 'draw')) { const p = COMP[t.id][h.cut]; if (dbl) { if (e.altKey) p[3] = 0; setMsg(e.altKey ? 'Removed the crossfade from the cut' : 'Crossfade shape: equal power'); return drawLanes(); } drag = { kind: 'cut', tid: t.id, i: h.cut, alt: e.altKey, at: p[0] }; return; }
  if (row.kind === 'lane' && tool === 'draw') { drag = { kind: 'comp', tid: t.id, li: row.i, b0: sb, c0: COMP[t.id].map(p => [...p]), it: h.it, moved: false }; return; }
  if (row.kind === 'lane' && tool === 'select' && h.it && h.zone === 'body' && !dbl && !e.altKey && !e.ctrlKey) { if (e.shiftKey || e.metaKey) h.it.sel = !h.it.sel; else if (!h.it.sel) { desel(); h.it.sel = true; }
    drag = { kind: 'comp', tid: t.id, li: row.i, b0: sb, c0: COMP[t.id].map(p => [...p]), it: h.it, moved: false, sel: true, x: e.clientX, y: e.clientY }; return drawLanes(); }
  if (h.comp && h.it.pseudo) h.it = realise(t.id, h.piece);
  const it = h.it;
  if (!it) {
    if (tool === 'draw' && row.kind === 'track' && t.kind === 'midi') { const a = Math.floor(b); (ITEMS[t.id] = ITEMS[t.id] || []).push(mk(a, a + 1, 'MIDI', 60 + a, { notes: [] })); ITEMS[t.id].sort((p, q) => p.a - q.a); setMsg(`Added an empty MIDI item at bar ${a + 1}`); return drawLanes(); }
    if (tool === 'select') { if (!e.shiftKey && !e.metaKey) desel(); setPos(sb); drag = { kind: 'band', x0: mx, y0: my, x1: mx, y1: my, add: e.shiftKey || e.metaKey }; return drawLanes(); }
    setPos(sb); return;
  }
  const list = h.list, ix = list.indexOf(it), nm = it.label || (row.kind === 'lane' ? row.ln.name : h.comp ? LANES[t.id][h.piece[2]].name : 'item');
  switch (tool) {
    case 'split': if (sb > it.a && sb < it.b) { list.splice(ix + 1, 0, { ...it, a: sb, off: (it.off || 0) + sb - it.a, fi: 0, sel: false, warp: [], notes: it.notes && it.notes.filter(n => n.s >= (sb - it.a) * 4).map(n => ({ ...n, s: n.s - (sb - it.a) * 4 })) }); if (it.notes) it.notes = it.notes.filter(n => n.s < (sb - it.a) * 4); it.b = sb; it.fo = 0; if (h.comp) COMP[t.id].push([sb, list[ix + 1].b, h.piece[2], 0, list[ix + 1]]); setMsg(`Split “${nm}” at bar ${(sb + 1).toFixed(2)}`); } break;
    case 'erase': list.splice(ix, 1); setMsg(`Deleted “${nm}”`); break;
    case 'mute': it.mute = !it.mute; setMsg(`${it.mute ? 'Muted' : 'Unmuted'} “${nm}”`); break;
    case 'glue': { const nx = list[ix + 1]; if (nx && nx.a - it.b < .26 && !it.notes && (!h.comp || COMP[t.id].some(p => p[4] === nx))) { it.b = nx.b; it.fo = nx.fo; list.splice(ix + 1, 1); setMsg(`Glued “${nm}” to the next item`); } else setMsg('Glue: nothing lies against it'); break; }
    case 'stretch': if (!h.audio) { setMsg('only audio is stretched'); break; }
      if (h.zone === 'trimR') { if (!it.sel) { desel(); it.sel = true; } drag = { kind: 'item', zone: 'stretch', it, x: e.clientX, len: it.b - it.a, r0: it.ratio || 1 }; break; }
      { const wi = (it.warp || []).findIndex(wb => Math.abs((it.a + wb - b) * PXB) < 5); if (wi >= 0 && e.altKey) { it.warp.splice(wi, 1); setMsg('Removed a warp marker'); } else if (wi < 0) { (it.warp = it.warp || []).push(sb - it.a); setMsg('Added a warp marker'); } } break;
    default:
      if (dbl) {
        if (h.zone === 'gain') { it.gain = 0; setMsg(`Gain of “${nm}”: 0.0 dB`); }
        else if (h.zone === 'fadeIn' || h.zone === 'fadeOut') { const sh = ['Logarithmic', 'Equal power', 'Linear', 'S-curve']; it.shape = ((it.shape || 0) + 1) % 4; setMsg(`Fade shape: ${sh[it.shape]}`); if (t.kind === 'audio') { auOpenItem(t, it, nm, `Fade shape: ${sh[it.shape]} · `); } else if (t.kind === 'midi') return openEditor(t.id, ix); }
        else if (row.kind === 'lane' && e.altKey) { activate(t.id, row.i, it.a, it.b); setMsg(`Play this take: ${row.ln.name}`); }
        else if (h.comp && e.altKey) setMsg(`${nm} plays here already`);
        else if (t.kind === 'midi') return openEditor(t.id, ix);
        else if (t.kind === 'audio') { auOpenItem(t, it, nm); return; }
        else { S.edWhy = 'The Editor edits MIDI items: the selected item is not one (audio items have no editor yet)'; S.edClick = false; showPanel('editor'); return render(); }
        break;
      }
      if (e.shiftKey || e.metaKey) it.sel = !it.sel; else if (!it.sel) { desel(); it.sel = true; }
      drag = { kind: 'item', zone: h.zone, it, x: e.clientX, y: e.clientY, a0: it.a, b0: it.b, off0: it.off || 0, fi0: it.fi, fo0: it.fo, g0: it.gain, meta: e.metaKey, o: allItems().filter(i => i.sel).map(i => [i, i.a, i.b]) };
  }
  drawLanes();
}
function globalsPress(mx, my, e) {
  const b = S.viewStart + mx / PXB, sb = snapB(b, e), dbl = e.detail >= 2, R = S.range;
  { const pn = cmPinAt(S._gpins, mx, my); if (pn && !dbl) return ACT2.cthread(pn.id);
    let oy = 22; for (const [k, , lh] of GLANES.filter(([k]) => S.glanes[k])) { if (k === 'comments' && my >= oy && my < oy + lh) { if (dbl) { S.ctxB = b; return ACT2.cadd('here'); } return setPos(sb); } oy += lh; } }
  if (my < 11) return setPos(sb);
  if (my < 22) {
    if (R && Math.abs((R.a - S.viewStart) * PXB - mx) < 5) drag = { kind: 'range', b0: R.b, moved: true }; else if (R && Math.abs((R.b - S.viewStart) * PXB - mx) < 5) drag = { kind: 'range', b0: R.a, moved: true };
    else drag = { kind: 'range', b0: sb, moved: false, ruler: true, inside: R && b > R.a && b < R.b };
    return; }
  let oy = 22, lane = null; for (const [k, , lh] of GLANES.filter(([k]) => S.glanes[k])) { if (my < oy + lh) { lane = k; break; } oy += lh; }
  if (lane === 'sections') {
    const m = MARKERS.findIndex(mm => mx >= (mm.b - S.viewStart) * PXB - 3 && mx < (mm.b - S.viewStart) * PXB + 44 && my < oy + 16), s = SECTIONS.find(q => q.a <= b && b < q.b);
    if (m >= 0) { S.pick = { m }; setMsg(`Marker “${MARKERS[m].n}” — Backspace removes it`); }
    else if (s) { S.pick = { s: s.id }; if (dbl && e.altKey) setMsg(`Rename “${s.n}” in place`); else if (dbl) { S.range = { a: s.a, b: s.b, on: true }; setMsg(`Range set to “${s.n}”`); } else setMsg(`Section “${s.n}” — double click sets the range to it, ⌥-double-click renames`); }
    else if (dbl) { const a = Math.floor(b); SECTIONS.push({ id: 's' + Date.now(), a, b: a + 4, n: 'Section ' + (SECTIONS.length + 1), c: SECTIONS.length % 6 }); setMsg('Added a section'); if (vis('arrangement') || S.task.render) return render(); }
    else S.pick = null;
  } else if (lane === 'tempo') { if (S.tool === 'draw' || dbl) { TEMPOS.push([Math.round(b), 126, 'step']); TEMPOS.sort((p, q) => p[0] - q[0]); setMsg(`Tempo point at bar ${Math.round(b) + 1}: a double click on it types the tempo`); } }
  else if (lane && dbl) setMsg(lane === 'key' ? 'Types a key here: “C minor”' : 'Types a signature here: “6/8”');
  drawLanes();
}
window.addEventListener('pointermove', e => {
  if (!drag) return; const d = drag, cv = win.querySelector('#lanes');
  if (d.kind === 'item') {
    const it = d.it, raw = (e.clientX - d.x) / PXB, sn = v => S.snapOn === e.metaKey ? v : Math.round(v * 4) / 4;
    if (d.zone === 'body') { const dd = sn(d.a0 + raw) - d.a0; d.o.forEach(([i, a, b]) => { i.a = Math.max(0, a + dd); i.b = i.a + (b - a); }); cv.style.cursor = 'grabbing'; }
    else if (d.zone === 'trimL') { it.a = clamp(sn(d.a0 + raw), Math.max(0, d.a0 - d.off0), it.b - .25); it.off = d.off0 + it.a - d.a0; it.fi = Math.min(it.fi, it.b - it.a); }
    else if (d.zone === 'trimR') { it.b = Math.max(it.a + .25, sn(d.b0 + raw)); it.fo = Math.min(it.fo, it.b - it.a); }
    else if (d.zone === 'fadeIn') it.fi = clamp(d.fi0 + raw, 0, it.b - it.a - it.fo);
    else if (d.zone === 'fadeOut') it.fo = clamp(d.fo0 - raw, 0, it.b - it.a - it.fi);
    else if (d.zone === 'gain') it.gain = Math.round(clamp(d.g0 + (d.y - e.clientY) * .1 * (e.shiftKey ? .2 : 1), -60, 24) * 10) / 10;
    else if (d.zone === 'stretch') { const nb = Math.max(it.a + .25, sn(it.a + d.len + raw)); it.b = nb; it.ratio = Math.round(d.r0 * (nb - it.a) / d.len * 100) / 100; }
    d.moved = true; return drawLanes();
  }
  if (!cv) return;
  const r = cv.getBoundingClientRect(), mx = e.clientX - r.left, my = e.clientY - r.top, b = snapB(S.viewStart + mx / PXB, e);
  if (d.kind === 'range') { if (Math.abs(b - d.b0) > 0) { d.moved = true; S.range = { a: Math.min(b, d.b0), b: Math.max(b, d.b0), on: true }; drawLanes(); } return; }
  if (d.kind === 'band') { d.x1 = mx; d.y1 = my; const a0 = S.viewStart + Math.min(d.x0, d.x1) / PXB, b0 = S.viewStart + Math.max(d.x0, d.x1) / PXB, yA = Math.min(d.y0, d.y1), yB = Math.max(d.y0, d.y1);
    if (!d.add) desel(); (S._rows || []).filter(q => q.y < yB && q.y + q.h > yA).forEach(q => { const list = q.kind === 'lane' ? q.ln.items : q.kind === 'track' && !LANES[q.t.id] ? ITEMS[q.t.id] || [] : []; list.forEach(i => { if (i.a < b0 && i.b > a0) i.sel = true; }); }); return drawLanes(); }
  if (d.kind === 'comp' && d.sel && !d.way) { const dx = Math.abs(e.clientX - d.x), dy = Math.abs(e.clientY - d.y); if (dx < 6 && dy < 6) return; d.way = dy > dx ? 'lift' : 'swipe'; if (d.way === 'lift') setMsg('Up or down lifts the take to another lane (as built, not acted out here)'); }
  if (d.kind === 'comp' && d.way === 'lift') return;
  if (d.kind === 'comp') { if (b !== d.b0) d.moved = true; if (d.moved) { COMP[d.tid] = d.c0.map(p => [...p]); activate(d.tid, d.li, Math.min(b, d.b0), Math.max(b, d.b0)); drawLanes(); } return; }
  if (d.kind === 'cut') { const P = COMP[d.tid], p = P[d.i], q = P[d.i - 1]; if (d.alt) p[3] = Math.min(4, Math.round(Math.abs(S.viewStart + mx / PXB - d.at) * 2 * 8) / 8); else { const s1 = srcOf(d.tid, q), s2 = LANES[d.tid][p[2]].items.find(i => i.b >= p[1] - 1e-6 && i.a <= p[1]); const at = clamp(b, Math.max(q[0] + .25, s2 && !p[4] ? s2.a : 0), Math.min(p[1] - .25, s1 && !q[4] ? s1.b : 99)); q[1] = at; p[0] = at; if (q[4]) q[4].b = at; if (p[4]) { p[4].off = (p[4].off || 0) + at - p[4].a; p[4].a = at; } } S.hot = { cut: d.i, row: (S._rows || []).find(rr => rr.kind === 'track' && rr.t.id === d.tid) }; return drawLanes(); }
  if (d.kind === 'apt') { const au = d.au, pts = au.pts, y0 = d.row.y + 4, y1 = d.row.y + d.row.h - 5; pts[d.i] = [clamp(b, d.i ? pts[d.i - 1][0] : 0, d.i < pts.length - 1 ? pts[d.i + 1][0] : 999), Math.round(clamp(au.min + (y1 - my) / (y1 - y0) * (au.max - au.min), au.min, au.max) * 10) / 10]; return drawLanes(); }
  if (d.G) edDrag(d, e);
});
window.addEventListener('pointerup', () => {
  if (!drag) return; const d = drag;
  if (d.kind === 'item') { const it = d.it, nm = it.label || 'item'; setTimeout(() => { setMsg(!d.moved ? `Selected “${nm}”` : d.zone === 'body' ? `Moved ${d.o.length > 1 ? d.o.length + ' items' : '“' + nm + '”'}` : d.zone === 'gain' ? `Gain of “${nm}”: ${it.gain > 0 ? '+' : ''}${it.gain.toFixed(1)} dB` : d.zone === 'stretch' ? `Stretched “${nm}”: ×${(it.ratio || 1).toFixed(2)}` : d.zone.startsWith('fade') ? `Fade ${d.zone === 'fadeIn' ? 'in' : 'out'} of “${nm}”: ${((d.zone === 'fadeIn' ? it.fi : it.fo) * 240 / S.bpm).toFixed(2)} s` : `Trimmed “${nm}”`); drawLanes(); }); }
  if (d.kind === 'range') setTimeout(() => { if (!d.moved) { if (d.ruler) { if (d.inside) { S.range.on = !S.range.on; setMsg(S.range.on ? 'Time range on' : 'Time range off'); } } else { S.range = null; setMsg('Cleared the time range'); } } else setMsg(`Range: ${((S.range.b - S.range.a)).toFixed(2)} bars`); drawLanes(); });
  if (d.kind === 'comp' && d.sel && !d.moved) drawLanes(); else
  if (d.kind === 'comp') setTimeout(() => { const ln = LANES[d.tid][d.li]; if (!d.moved) { if (d.it) { activate(d.tid, d.li, d.it.a, d.it.b); setMsg(`Play this take: ${ln.name}`); } else setPos(d.b0); } else setMsg(`${ln.name} plays over the swept stretch`); drawLanes(); });
  if (d.kind === 'cut') setTimeout(() => { setMsg(d.alt ? `Crossfade at the cut: ${((COMP[d.tid][d.i][3] || 0) * 240 / S.bpm).toFixed(2)} s` : 'Moved the cut: no audio moved'); drawLanes(); });
  if (d.kind === 'apt') setTimeout(() => { setMsg(`${d.au.name}: ${autoText(d.au, d.au.pts[d.i][0])}`); drawLanes(); });
  if (d.kind === 'band') setTimeout(() => { const n = allItems().filter(i => i.sel).length; if (n) setMsg(`${n} item${n > 1 ? 's' : ''} selected`); drawLanes(); });
  if (d.G) setTimeout(() => { if (d.label) setMsg(d.label); drawEditor(); drawLanes(); });
}, true);
