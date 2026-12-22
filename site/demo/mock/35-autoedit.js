'use strict';
const AE = { on: false, ramp: 10 , saved: null };
const aeRows = () => (S._rows || []).filter(r => r.kind === 'auto' && r.au.pts);
const aeSels = au => au.sels || (au.sels = new Set());
const aeClear = () => Object.values(AUTO).flat().forEach(au => { if (au.pts) au.sels = new Set(); });
const aeGeo = r => { const y0 = r.y + 4, y1 = r.y + r.h - 5, au = r.au; return { y0, y1, vy: v => y1 - (v - au.min) / (au.max - au.min) * (y1 - y0), per: (au.max - au.min) / (y1 - y0) }; };
const aeRound = v => Math.round(v * 10) / 10;
const aeVal = (au, v) => (v > 0 ? '+' : v < 0 ? '−' : '') + Math.abs(v).toFixed(1) + au.unit;
const aeDiff = (au, v) => (v >= 0 ? '+' : '−') + Math.abs(v).toFixed(1) + au.unit;
const aeBar = b => `${Math.floor(b) + 1}.${Math.floor((b % 1) * 4 + 1e-6) + 1}`;
const aeRampBars = () => AE.ramp / 1000 * S.bpm / 240;
const aeAt = (pts, b, def) => autoValue({ pts, def }, b);
const layoutRowsBeforeAe = layoutRows;
layoutRows = () => {
  const L = layoutRowsBeforeAe(); if (!AE.on) return L;
  let dy = 0; L.forEach(r => { r.y += dy; if (r.kind === 'auto' && r.au.pts) { dy += 72 - r.h; r.h = 72; } }); L.total += dy; return L;
};
function aeBox(r) {
  const au = r.au, s = [...aeSels(au)].filter(i => au.pts[i]); if (s.length < 2) return null;
  const g = aeGeo(r), bs = s.map(i => au.pts[i][0]), vs = s.map(i => au.pts[i][1]), bx = b => (b - S.viewStart) * PXB;
  let top = g.vy(Math.max(...vs)) - 7, bot = g.vy(Math.min(...vs)) + 7; if (bot - top < 22) { const m = (top + bot) / 2; top = m - 11; bot = m + 11; }
  top = Math.max(top, r.y + 6); const x0 = bx(Math.min(...bs)) - 12, x1 = bx(Math.max(...bs)) + 12;
  return { s, x0, x1, top, bot, h: { tl: [x0, top], tm: [(x0 + x1) / 2, top], tr: [x1, top], rm: [x1, (top + bot) / 2] } };
}
const AE_HANDLE = { tl: 'Tilt the left end', tm: 'Scale toward the floor', tr: 'Tilt the right end', rm: 'Squeeze around the middle' };
function aeHandleAt(r, mx, my) { const B = aeBox(r); if (!B) return null; for (const [k, [hx, hy]] of Object.entries(B.h)) if (Math.abs(mx - hx) <= 9 && Math.abs(my - hy) <= 9) return { k, B }; return null; }
function aeSegAt(r, mx, my) {
  const P = r.au.pts, b = S.viewStart + mx / PXB, i = P.findIndex((p, k) => k < P.length - 1 && b >= p[0] && b <= P[k + 1][0]);
  return i >= 0 && Math.abs(aeGeo(r).vy(autoValue(r.au, b)) - my) <= 6 ? i : null;
}
function aeLiftSet(au, i) { const s = aeSels(au); return s.has(i) && s.has(i + 1) ? [...s].sort((p, q) => p - q) : [i, i + 1]; }
const hitLanesBeforeAe = hitLanes;
hitLanes = (mx, my) => {
  const h = hitLanesBeforeAe(mx, my); if (!h.row || h.row.kind !== 'auto' || !h.row.au.pts) return h;
  const hd = aeHandleAt(h.row, mx, my); if (hd) { h.handle = hd.k; h.pt = null; h.zone = 'h' + hd.k; }
  else if (h.pt == null) { const i = aeSegAt(h.row, mx, my); if (i != null) { h.seg = i; h.zone = 'seg' + i; } }
  return h;
};
const cursorForBeforeAe = cursorFor;
cursorFor = h => h.row && h.row.kind === 'auto' && h.row.au.pts && h.pt == null ?
  (h.handle ? (h.handle === 'tm' || h.handle === 'rm' ? 'ns-resize' : 'nwse-resize') : h.seg != null ? 'ns-resize' : 'default') : cursorForBeforeAe(h);
const lanesPressBeforeAe = lanesPress;
lanesPress = (mx, my, e) => {
  const h = hitLanes(mx, my), row = h.row;
  if (!row || row.kind !== 'auto' || !row.au.pts || S.tool !== 'select') return lanesPressBeforeAe(mx, my, e);
  const au = row.au, sels = aeSels(au), g = aeGeo(row), sb = snapB(h.b, e), keep = () => au.pts.map(p => [...p]);
  if (h.handle) {
    const B = aeBox(row), bs = B.s.map(i => au.pts[i][0]), vs = B.s.map(i => au.pts[i][1]);
    drag = { kind: 'aeshape', k: h.handle, au, row, y: e.clientY, p0: keep(), s: B.s, t0: Math.min(...bs), t1: Math.max(...bs), hi: Math.max(...vs), lo: Math.min(...vs) };
    setMsg(`${AE_HANDLE[h.handle]}: one undo step; ⇧ is a tenth as fast`); return drawLanes();
  }
  if (h.pt != null) {
    if (e.altKey && !e.shiftKey) { au.pts.splice(h.pt, 1); au.sels = new Set(); setMsg(`Removed a point from ${au.name}`); return drawLanes(); }
    if (e.shiftKey || e.metaKey) { if (sels.has(h.pt)) sels.delete(h.pt); else sels.add(h.pt); return drawLanes(); }
    if (!sels.has(h.pt)) { aeClear(); au.sels = new Set([h.pt]); }
    drag = { kind: 'aemove', au, row, x: e.clientX, y: e.clientY, i: h.pt, p0: keep(), moved: false }; return drawLanes();
  }
  if (e.altKey) {
    const v = aeRound(clamp(au.min + (g.y1 - my) * g.per, au.min, au.max)); au.pts.push([sb, v]); au.pts.sort((p, q) => p[0] - q[0]);
    const i = au.pts.findIndex(p => p[0] === sb && p[1] === v); aeClear(); au.sels = new Set([i]);
    drag = { kind: 'aemove', au, row, x: e.clientX, y: e.clientY, i, p0: keep(), moved: true }; setMsg(`Added a point to ${au.name}`); return drawLanes();
  }
  if (h.seg != null) {
    const L = aeLiftSet(au, h.seg); if (!(sels.has(h.seg) && sels.has(h.seg + 1))) { aeClear(); au.sels = new Set(L); }
    drag = { kind: 'aelift', au, row, y: e.clientY, p0: keep(), L, at: h.b, dv: 0 };
    setMsg(`Lifting ${L.length > 2 ? L.length + ' selected points' : 'the line'} of ${au.name}: a point at each edge, ${AE.ramp} ms outside it, keeps the rest`); return drawLanes();
  }
  if (!e.shiftKey && !e.metaKey) aeClear();
  drag = { kind: 'aeband', x0: mx, y0: my, x1: mx, y1: my, b: sb, add: e.shiftKey || e.metaKey, was: Object.values(AUTO).flat().filter(q => q.pts).map(q => [q, new Set(aeSels(q))]), moved: false };
  return drawLanes();
};
function aeLifted(d, dv) {
  const au = d.au, P = d.p0, r = aeRampBars(), a = P[d.L[0]][0], b = P[d.L.at(-1)][0], set = new Set(d.L);
  const out = P.map(([t, v], i) => ({ p: set.has(i) ? [t, aeRound(clamp(v + dv, au.min, au.max))] : [t, v], s: set.has(i) }));
  if (!P.some(([t], i) => !set.has(i) && t < a && t >= a - r)) out.push({ p: [a - r, aeRound(aeAt(P, a - r, au.def))], s: false });
  if (!P.some(([t], i) => !set.has(i) && t > b && t <= b + r)) out.push({ p: [b + r, aeRound(aeAt(P, b + r, au.def))], s: false });
  out.sort((p, q) => p.p[0] - q.p[0]); au.sels = new Set(out.flatMap((o, i) => o.s ? [i] : []));
  return out.map(o => o.p);
}
function aeShaped(d, dy) {
  const au = d.au, per = aeGeo(d.row).per, dv = -dy * per, out = d.p0.map(p => [...p]), span = d.t1 - d.t0 || 1;
  let f = 1, label = '';
  if (d.k === 'tl' || d.k === 'tr') label = `${AE_HANDLE[d.k]}: ${aeDiff(au, dv)} at the ${d.k === 'tl' ? 'start' : 'end'}`;
  if (d.k === 'tm') { f = Math.max(0, (d.hi + dv - au.min) / ((d.hi - au.min) || 1)); label = `Scale toward the floor: ×${f.toFixed(2)}`; }
  if (d.k === 'rm') { f = Math.max(0, 1 + dv / (((d.hi - d.lo) / 2) || 1)); label = `Squeeze around ${aeVal(au, (d.hi + d.lo) / 2)}: ×${f.toFixed(2)}`; }
  d.s.forEach(i => { const [b, v] = d.p0[i]; let nv = v;
    if (d.k === 'tr') nv = v + dv * (b - d.t0) / span; if (d.k === 'tl') nv = v + dv * (d.t1 - b) / span;
    if (d.k === 'tm') nv = au.min + (v - au.min) * f; if (d.k === 'rm') nv = (d.hi + d.lo) / 2 + (v - (d.hi + d.lo) / 2) * f;
    out[i] = [b, aeRound(clamp(nv, au.min, au.max))]; });
  d.label = label; return out;
}
window.addEventListener('pointermove', e => {
  const d = drag; if (!d || !d.kind || !d.kind.startsWith('ae')) return;
  const cv = win.querySelector('#lanes'); if (!cv) return; const r = cv.getBoundingClientRect(), mx = e.clientX - r.left, my = e.clientY - r.top;
  const fine = e.shiftKey ? .1 : 1; d.mx = mx; d.my = my;
  if (d.kind === 'aeband') {
    Object.assign(d, { x1: mx, y1: my }); if (Math.abs(d.x1 - d.x0) + Math.abs(d.y1 - d.y0) > 3) d.moved = true; if (!d.moved) return;
    const a0 = S.viewStart + Math.min(d.x0, d.x1) / PXB, b0 = S.viewStart + Math.max(d.x0, d.x1) / PXB, yA = Math.min(d.y0, d.y1), yB = Math.max(d.y0, d.y1);
    d.was.forEach(([q, s]) => q.sels = new Set(d.add ? s : []));
    aeRows().filter(q => q.y < yB && q.y + q.h > yA).forEach(q => { const g = aeGeo(q); q.au.pts.forEach(([b, v], i) => { const y = g.vy(v); if (b >= a0 && b <= b0 && y >= yA && y <= yB) aeSels(q.au).add(i); }); });
    return drawLanes();
  }
  if (d.kind === 'aemove') {
    if (!d.moved && Math.abs(e.clientX - d.x) + Math.abs(e.clientY - d.y) < 3) return; d.moved = true; cv.style.cursor = 'grabbing';
    const au = d.au, per = aeGeo(d.row).per, db = snapB(d.p0[d.i][0] + (e.clientX - d.x) / PXB, e) - d.p0[d.i][0], dv = (d.y - e.clientY) * per * fine;
    au.pts = d.p0.map(([b, v], i) => aeSels(au).has(i) ? [Math.max(0, b + db), aeRound(clamp(v + dv, au.min, au.max))] : [b, v]);
    return drawLanes();
  }
  if (d.kind === 'aelift') { d.dv = (d.y - e.clientY) * aeGeo(d.row).per * fine; d.au.pts = aeLifted(d, d.dv); return drawLanes(); }
  if (d.kind === 'aeshape') { d.au.pts = aeShaped(d, (e.clientY - d.y) * fine); return drawLanes(); }
});
window.addEventListener('pointerup', () => {
  const d = drag; if (!d || !d.kind || !d.kind.startsWith('ae')) return;
  setTimeout(() => {
    if (d.kind === 'aeband') { if (!d.moved) { aeClear(); setPos(d.b); } else { const n = aeRows().reduce((s, q) => s + aeSels(q.au).size, 0); setMsg(n ? `${n} point${n > 1 ? 's' : ''} selected${n > 1 ? ': the handles tilt, scale and squeeze them; the row’s head types their value' : ''}` : 'No points in the band'); } }
    if (d.kind === 'aemove' && d.moved) { const n = aeSels(d.au).size; setMsg(n > 1 ? `Moved ${n} points of ${d.au.name}` : `${d.au.name}: ${aeVal(d.au, d.au.pts.find((p, i) => aeSels(d.au).has(i))[1])}`); }
    if (d.kind === 'aelift') setMsg(Math.abs(d.dv) < .05 ? 'Left as it was' : `Lifted ${d.L.length} points of ${d.au.name} by ${aeDiff(d.au, d.dv)}, a point added at each edge: one undo step`);
    if (d.kind === 'aeshape' && d.label) setMsg(`${d.label}: one undo step`);
    render();
  });
}, true);
window.addEventListener('keydown', e => {
  const d = drag; if (e.key !== 'Escape' || !d || !d.kind || !d.kind.startsWith('ae') || !d.au) return;
  d.au.pts = d.p0; drag = null; setMsg('Took the change back'); drawLanes(); e.stopPropagation();
}, true);
const drawAutoBeforeAe = drawAuto;
drawAuto = (x, C, r) => {
  const au = r.au; if (!au.pts || !au.pts.length) return drawAutoBeforeAe(x, C, r);
  const t = r.t, tc = col(`--t${t.c}`), reading = t.auto && t.auto !== 'off', g = aeGeo(r), bx = C.bx, vy = g.vy, sels = aeSels(au);
  const hot = S.hot && !drag && S.hot.row && S.hot.row.au === au ? S.hot : null, lift = drag && drag.kind === 'aelift' && drag.au === au ? drag : null;
  x.strokeStyle = tc; x.globalAlpha = reading ? .9 : .35; x.lineWidth = 1.5; x.beginPath(); x.moveTo(0, vy(au.pts[0][1])); au.pts.forEach(([b, v]) => x.lineTo(bx(b), vy(v))); x.lineTo(C.W, vy(au.pts.at(-1)[1])); x.stroke();
  const LP = lift ? [...aeSels(au)].sort((p, q) => p - q) : hot && hot.seg != null ? aeLiftSet(au, hot.seg) : null;
  if (LP && LP.length) { x.strokeStyle = C.acc; x.globalAlpha = 1; x.lineWidth = 2.5; x.beginPath(); LP.forEach((i, k) => { const [pb, v] = au.pts[i]; k ? x.lineTo(bx(pb), vy(v)) : x.moveTo(bx(pb), vy(v)); }); x.stroke(); }
  au.pts.forEach(([b, v], i) => { const on = sels.has(i), big = hot && hot.pt === i; x.beginPath(); x.arc(bx(b), vy(v), big ? 4 : 3, 0, 7); x.fillStyle = on ? C.acc : C.lane; x.globalAlpha = 1; x.fill(); x.strokeStyle = on ? C.acc : tc; x.globalAlpha = on ? 1 : (reading ? .9 : .5); x.stroke(); });
  x.globalAlpha = 1;
  const B = aeBox(r);
  if (B) { x.strokeStyle = C.acc; x.lineWidth = 1; x.setLineDash([3, 3]); x.globalAlpha = .7; x.strokeRect(Math.round(B.x0) + .5, Math.round(B.top) + .5, Math.round(B.x1 - B.x0), Math.round(B.bot - B.top)); x.setLineDash([]); x.globalAlpha = 1;
    Object.entries(B.h).forEach(([k, [hx, hy]]) => { const on = (hot && hot.handle === k) || (drag && drag.kind === 'aeshape' && drag.au === au && drag.k === k);
      x.fillStyle = on ? C.acc : C.panel; x.fillRect(Math.round(hx) - 3.5, Math.round(hy) - 3.5, 7, 7); x.strokeStyle = C.acc; x.strokeRect(Math.round(hx) - 3.5, Math.round(hy) - 3.5, 7, 7); }); }
  const tag = (txt, px, py) => { x.font = '500 10px "JetBrains Mono", monospace'; const tw = x.measureText(txt).width + 8, X = Math.min(px + 10, C.W - tw - 2), Y = py - 26 >= r.y + 1 ? py - 26 : clamp(py + 10, r.y + 1, r.y + r.h - 16);
    x.fillStyle = C.panel; x.globalAlpha = .96; x.fillRect(X, Y, tw, 15); x.globalAlpha = 1; x.strokeStyle = C.line; x.lineWidth = 1; x.strokeRect(X + .5, Y + .5, tw - 1, 14); x.fillStyle = C.text; x.fillText(txt, X + 4, Y + 11); };
  if (hot && hot.pt != null && au.pts[hot.pt]) { const [b, v] = au.pts[hot.pt]; tag(`${aeBar(b)} · ${aeVal(au, v)}`, bx(b), vy(v)); }
  else if (hot && hot.handle) { const [hx, hy] = B.h[hot.handle]; tag(AE_HANDLE[hot.handle], hx, hy); }
  if (lift && lift.mx != null) tag(`${aeDiff(au, lift.dv)} · ${aeVal(au, aeAt(lift.p0, lift.at, au.def))} → ${aeVal(au, autoValue(au, lift.at))}`, lift.mx, lift.my);
  else if (hot && hot.seg != null) { const L = aeLiftSet(au, hot.seg); tag(L.length > 2 ? `Lift the ${L.length} selected points` : 'Lift this line', bx(hot.b), vy(autoValue(au, hot.b))); }
  if (drag && drag.kind === 'aeshape' && drag.au === au && drag.label && drag.mx != null) tag(drag.label, drag.mx, drag.my);
  if (drag && drag.kind === 'aemove' && drag.au === au && drag.moved && au.pts[drag.i]) { const [b, v] = au.pts[drag.i]; tag(`${aeBar(b)} · ${aeVal(au, v)}`, bx(b), vy(v)); }
};
const drawLanesBeforeAe = drawLanes;
drawLanes = () => {
  drawLanesBeforeAe(); const d = drag; if (!d || d.kind !== 'aeband' || !d.moved) return;
  const cv = win.querySelector('#lanes'); if (!cv) return; const x = cv.getContext('2d'), dpr = window.devicePixelRatio || 1, acc = col('--accent');
  x.setTransform(dpr, 0, 0, dpr, 0, 0); const w = d.x1 - d.x0, h = d.y1 - d.y0;
  x.fillStyle = acc; x.globalAlpha = .12; x.fillRect(d.x0, d.y0, w, h); x.globalAlpha = 1; x.strokeStyle = acc; x.lineWidth = 1; x.strokeRect(d.x0 + .5, d.y0 + .5, w, h);
};
const subHeaderHTMLBeforeAe = subHeaderHTML;
subHeaderHTML = r => {
  const html = subHeaderHTMLBeforeAe(r); if (r.kind !== 'auto' || !r.au.pts) return html;
  const au = r.au, s = [...aeSels(au)].filter(i => au.pts[i]).sort((p, q) => p - q); if (!s.length) return html;
  const first = au.pts[s[0]][1], same = s.every(i => au.pts[i][1] === first), n = s.length;
  const typing = AE.typing === `${r.t.id}:${r.i}`;
  const val = typing ? `<input class="aetype" data-aein="${r.t.id}:${r.i}" value="${esc(aeVal(au, first).replace(au.unit, ''))}" spellcheck="false">`
    : `<span class="val aesel" data-aetype="${r.t.id}:${r.i}" ${tip(n > 1 ? `${n} points selected: a typed value moves them all by the same difference` : 'The selected point: click to type its value', '', 'automation.set_value')}>${esc(n > 1 && !same ? aeVal(au, first) + ' …' : aeVal(au, first))}</span>`;
  return html.replace(/<span class="val[^"]*" data-auval="[^"]*">[^<]*<\/span>/, `${n > 1 ? `<span class="aen">${n} pts</span>` : ''}${val}`);
};
win.addEventListener('pointerdown', e => {
  const v = e.target.closest && e.target.closest('[data-aetype]'); if (!v) return;
  e.stopPropagation(); e.preventDefault(); AE.typing = v.dataset.aetype; render();
  const inp = win.querySelector('input.aetype'); if (inp) { inp.focus(); inp.select(); }
}, true);
win.addEventListener('keydown', e => {
  const inp = e.target.closest && e.target.closest('input.aetype'); if (!inp) return;
  if (e.key === 'Escape') { AE.typing = null; render(); e.stopPropagation(); return; }
  if (e.key !== 'Enter') return; e.preventDefault(); e.stopPropagation();
  const [id, i] = inp.dataset.aein.split(':'), au = AUTO[id][+i], s = [...aeSels(au)].sort((p, q) => p - q);
  const typed = parseFloat(inp.value.replace('−', '-').replace(/[^0-9.+-]/g, ''));
  AE.typing = null; if (!Number.isFinite(typed)) { setMsg('Not a value: left as it was'); return render(); }
  const dv = typed - au.pts[s[0]][1]; s.forEach(k => au.pts[k][1] = aeRound(clamp(au.pts[k][1] + dv, au.min, au.max)));
  S.msg = s.length > 1 ? `Moved ${s.length} points of ${au.name} by ${aeDiff(au, dv)}: the first is ${aeVal(au, au.pts[s[0]][1])}, one undo step` : `${au.name}: the point is ${aeVal(au, au.pts[s[0]][1])}, one undo step`;
  render();
}, true);
win.addEventListener('focusout', e => { if (e.target.matches && e.target.matches('input.aetype') && AE.typing) { AE.typing = null; setTimeout(render); } });
(() => { const st = document.createElement('style'); st.textContent = `
.hdr.sub .val.aesel { color: var(--accent); cursor: text; border-bottom: 1px dotted var(--accent); }
.hdr.sub .aen { font: 9.5px var(--f-mono); color: var(--dim); margin-left: auto; margin-right: 6px; white-space: nowrap; }
.hdr.sub input.aetype { width: 64px; font: 10px var(--f-mono); color: var(--text); background: var(--bg); border: 1px solid var(--accent); border-radius: 3px; padding: 1px 4px; outline: none; }`;
document.head.appendChild(st); })();
function aeSetup(range) {
  calm(); if (!AE.saved) AE.saved = AUTO.vox[0].pts.map(p => [...p]);
  AE.on = true; S.lower = false; S.autoShown = true; S.sel = new Set(['vox']); S.range = range ? { ...range, on: true } : null; aeClear();
  AUTO.vox[0].pts = [[6, -2.5], [8.5, -2.5], [9, -4], [10, -1.5], [11, -3], [12, -2], [13, -2.5], [14, 1], [17.5, 1], [18, -6], [20, -2.5]];
}
Object.assign(DEMOS, {
  aelift: () => { aeSetup(null); AUTO.vox[0].sels = new Set([2, 3, 4, 5]);
    S.msg = 'Drag a line between the selected points: they lift together, a new point at each edge keeps the rest. A line elsewhere lifts alone; a drag on a point adds no points'; },
  aeshape: () => { aeSetup(null); const au = AUTO.vox[0]; au.sels = new Set([2, 3, 4, 5, 6]);
    S.msg = 'Five points selected: the top corners tilt, the top middle scales toward the floor, the right middle squeezes around the middle'; },
  aetype: () => { aeSetup(null); const au = AUTO.vox[0]; au.sels = new Set([2, 3, 4]); AE.typing = 'vox:0';
    S.msg = 'The row’s head shows the first selected point’s value: type −6 and Return, and all three move by the same difference'; },
  aehover: () => { aeSetup(null);
    S.msg = 'Point at any point: its bar and value show beside it. A click selects it; ⇧ or ⌘ adds; a drag beside the points is a band'; },
});
const resetExtrasAe = resetExtras;
resetExtras = () => { resetExtrasAe(); AE.on = false; AE.typing = null; if (AE.saved) { AUTO.vox[0].pts = AE.saved; AE.saved = null; } aeClear(); };
