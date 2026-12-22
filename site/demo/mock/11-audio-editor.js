'use strict';
const AU = { len: 3.2, hz: 5.5, vib: .35, ms: 90 };
const AU_SRC = [{ t0: 0, t1: .7, pc: 55, lvl: .7, step: [.45, 57], dip: .45 }, { t0: .85, t1: 1.55, pc: 57.45, lvl: .85 }, { t0: 1.7, t1: 2.6, pc: 59.77, lvl: 1 }];
const auSrcAt = u => { let k = 0; AU_SRC.forEach((q, i) => { if (u >= q.t0) k = i; }); return AU_SRC[k]; };
const auBody = u => { const q = auSrcAt(u); return q.step && u >= q.step[0] ? q.step[1] : q.pc; };
function auHump(u) { const q = auSrcAt(u); if (u < q.t0 || u >= q.t1) return 0; let e = q.lvl * Math.pow(Math.sin(Math.PI * (u - q.t0) / (q.t1 - q.t0)), .6) * .85 + .05; if (q.dip) e *= 1 - .75 * Math.exp(-Math.pow((u - q.dip) / .018, 2)); return e; }
const auU = (n, t) => t - n.t0 + n.c0;
function auMedian(n) { const v = []; for (let t = n.t0 + .0025; t < n.t1; t += .005) v.push(auBody(auU(n, t))); v.sort((p, q) => p - q); return v[v.length >> 1]; }
const auFresh = view => ({ view, q: 100, vq: 50, eq: 50, hot: -1, wave: S.ed.auWave !== false,
  notes: AU_SRC.map((q, i) => { const n = { t0: q.t0, t1: q.t1, c0: q.t0, v0: q.t0, pc: 0, scoop: [0, 0, 1.5][i], fall: [0, 1.2, 0][i], lvl: q.lvl, shift: 0, centre: 0, vib: 1, ein: 1, eout: 1, lin: AU.ms, lout: AU.ms, fmt: 0, sel: false }; n.pc = auMedian(n); return n; }),
  gain: [{ t: .8, db: 0 }, { t: .87, db: -2 }, { t: 1.53, db: -2 }, { t: 1.6, db: 0 }, { t: 1.75, db: 0 }, { t: 1.85, db: 1.5 }, { t: 2.2, db: 2.5 }, { t: 2.5, db: 1 }, { t: 2.6, db: 0 }].map(q => ({ ...q, sel: false })), span: null });
const auOn = () => !!S.ed.au;
const auSlow = (n, t, sung) => { const a = sung ? 1 : n.ein, b = sung ? 1 : n.eout, ti = Math.max(.004, (sung ? AU.ms : n.lin) / 1000), to = Math.max(.004, (sung ? AU.ms : n.lout) / 1000);
  return auBody(auU(n, t)) - (n.scoop ? n.scoop * a * Math.exp(-(t - n.t0) / ti) : 0) - (n.fall ? n.fall * b * Math.exp(-(n.t1 - t) / to) : 0); };
const auVibW = (n, t) => { const u = Math.max(0, auU(n, t) - n.v0); return AU.vib * Math.min(1, u / .25) * Math.sin(2 * Math.PI * AU.hz * u); };
const auPull = n => n.centre * (Math.round(n.pc) - n.pc);
const auCentre = n => n.pc + n.shift + auPull(n);
const auSung = (n, t) => auSlow(n, t, true) + auVibW(n, t);
const auHeard = (n, t) => auSlow(n, t) + n.shift + auPull(n) + n.vib * auVibW(n, t);
const auChanged = n => n.shift !== 0 || n.centre !== 0 || n.vib !== 1 || n.ein !== 1 || n.eout !== 1 || n.lin !== AU.ms || n.lout !== AU.ms;
const auSigned = (v, d = 1) => (v < -1e-9 ? '−' : v > 1e-9 ? '+' : '') + Math.abs(v).toFixed(d);
function auTarget(c) { const r = Math.round(c), lo = Math.floor(c), hi = lo + 1; if (Math.abs(c - r) <= .3 + 1e-9) return { t: r, key: false };
  const a = inKey(lo), b = inKey(hi); return a !== b ? { t: a ? lo : hi, key: true } : { t: r, key: false }; }
const auGaps = A => A.notes.map((n, i) => [n.t1, i + 1 < A.notes.length ? A.notes[i + 1].t0 : Math.min(AU.len, n.t1 + .2)]);
function auGain(A, t) { const P = A.gain; if (!P.length) return 0; if (t <= P[0].t) return P[0].db; for (let i = 1; i < P.length; i++) if (t <= P[i].t) return P[i - 1].db + (P[i].db - P[i - 1].db) * (t - P[i - 1].t) / (P[i].t - P[i - 1].t || 1); return P[P.length - 1].db; }
function auEnv(A, t) { let e = .03; A.notes.forEach(n => { if (t >= n.t0 && t < n.t1) e = Math.max(e, auHump(auU(n, t))); }); if (auGaps(A).some(([a, b]) => t >= a && t < b)) e = Math.max(e, .07); return e; }
function auGeo() {
  const cv = win.querySelector('#edcv'), it = edItem(); if (!cv || !it) return null;
  const box = cv.parentElement, W = box.clientWidth, H = box.clientHeight, KW = ED.KEYS, rh = 10, gy = ED.RULER, gh = H - gy, from = -.15, pps = (W - KW) / (AU.len + .3), top = 58 + Math.floor(gh / rh / 2), mid = gy + gh / 2, half = gh / 2 - 6, yz = mid - half * .58;
  return { cv, it, au: true, W, H, KW, rh, gy, gh, from, pps, top, mid, half, yz, spb: 60 / S.bpm, xt: t => KW + (t - from) * pps, tx: px => from + (px - KW) / pps, py: p => gy + (top - p) * rh + rh / 2, dbY: db => yz - db * 10, yDb: y => clamp(Math.round(yz - y) / 10, -12, 6) };
}
const auEnds = (G, n) => [['in', n.t0 + .012], ['out', n.t1 - .012]].map(([k, t]) => [G.xt(t), G.py(auHeard(n, t)), k]);
const auEndHit = (G, mx, my) => { for (const n of S.ed.au.notes) if (n.sel) for (const [hx, hy, k] of auEnds(G, n)) if (Math.hypot(hx - mx, hy - my) <= 6) return { n, k }; return null; };
const auFmt = (G, n) => [G.xt((n.t0 + n.t1) / 2), G.py(Math.round(auCentre(n))) + (3 + 5 * n.lvl) / 2 + 8];
const auFmtHit = (G, mx, my) => { for (const n of S.ed.au.notes) if (n.sel) { const [hx, hy] = auFmt(G, n); if (Math.hypot(hx - mx, hy - my) <= 6) return n; } return null; };
const auFmtText = f => `Formant ${auSigned(f, 2)} st${f > 0 ? ' · smaller' : f < 0 ? ' · bigger' : ''}`;
const auCutHit = (G, mx, my) => { const N = S.ed.au.notes; return N.findIndex((n, i) => N[i + 1] && Math.abs(n.t1 - N[i + 1].t0) < 1e-4 && Math.abs(mx - G.xt(n.t1)) <= 4 && my > G.gy); };
function auSplit(G, ni, mx) { const A = S.ed.au, n = A.notes[ni]; if (n.t1 - n.t0 < .25) return setMsg('That note is too short to cut'); let t = G.tx(mx), best = t, lo = Infinity;
  for (let q = t - .02; q <= t + .02 + 1e-9; q += .002) { const e = auEnv(A, q); if (e < lo - 1e-9) { lo = e; best = q; } }
  if (lo > auEnv(A, t) * .8) best = t;
  best = clamp(best, n.t0 + .1, n.t1 - .1);
  const R = { ...n, t0: best, c0: auU(n, best), scoop: 0 }; n.t1 = best; n.fall = 0; A.notes.splice(ni + 1, 0, R); n.pc = auMedian(n); R.pc = auMedian(R);
  setMsg(`Cut at ${best.toFixed(2)} s: the pieces land on ${pname(clamp(Math.round(auCentre(n)), 0, 127))} and ${pname(clamp(Math.round(auCentre(R)), 0, 127))}${Math.abs(best - t) > 1e-6 ? ' (the cut found the dip in the sound)' : ''}`); }
function auGlue(A, i, how) { const L = A.notes[i], R = A.notes[i + 1]; if (!R) return setMsg('Glue: no note after this one'); L.t1 = R.t1; L.fall = R.fall; L.eout = R.eout; L.lout = R.lout; L.sel = L.sel || R.sel; A.notes.splice(i + 1, 1); L.pc = auMedian(L);
  setMsg(`${how === 'cut' ? 'Removed the cut' : 'Glued the note to the next one'}: one note on ${pname(clamp(Math.round(auCentre(L)), 0, 127))}`); }
const auNoteAt = (G, mx, my) => S.ed.au.notes.findIndex(n => { const yc = G.py(Math.round(auCentre(n))), th = Math.max(G.rh, 3 + 5 * n.lvl + 4); return mx >= G.xt(n.t0) && mx <= G.xt(n.t1) && Math.abs(my - yc) <= th / 2; });
function auGainHit(G, mx, my) { const A = S.ed.au, P = A.gain, t = G.tx(mx), pi = P.findIndex(p => Math.hypot(G.xt(p.t) - mx, G.dbY(p.db) - my) < 7);
  if (pi >= 0) return { pts: [pi] };
  if (mx < G.xt(0) || mx > G.xt(AU.len) || Math.abs(G.dbY(auGain(A, t)) - my) > 6) return null;
  if (!P.length) return { none: true }; if (t <= P[0].t) return { pts: [0] }; if (t >= P[P.length - 1].t) return { pts: [P.length - 1] };
  const i = P.findIndex(p => p.t > t); return { pts: [i - 1, i] }; }
function auLabel(n) { const c = auCentre(n), off = (c - Math.round(c)) * 100, lo = Math.floor(c), between = Math.abs(off) > 30; return [`${pname(clamp(Math.round(c), 0, 127))} ${auSigned(off, 0)} ct${between ? ` · between ${pname(lo)} and ${pname(lo + 1)}` : ''}`, (n.vib === 0 ? 'no vibrato' : `±${Math.round(AU.vib * 100 * n.vib)} ct · ${AU.hz} Hz`) + (n.fmt ? ` · formant ${auSigned(n.fmt, 1)} st` : '')]; }
function renderAuEd() {
  const A = S.ed.au, it = edItem(), p = A.view === 'pitch', seg = (list, cur, act) => `<div class="grp seg">${list.map(q => sbt(q + '%', cur === q, act, q, tip('An amount from 0 to ' + Math.max(...list) + '%'))).join('')}</div>`;
  const head = `<span class="sub">${esc(it.label || byId(S.ed.tid).name)} · ${p ? 'pitch' : 'waveform'}</span><span style="flex:1"></span>
      <div class="grp seg">${sbt('Waveform', !p, 'auview', 'wave', tip('The item’s sound, with its gain line', '', 'editor.audio_view'))}${sbt('Pitch', p, 'auview', 'pitch', tip('The notes found in the item: shift, centre and vibrato per note', '', 'editor.audio_view'))}</div>
      ${p ? `${sbt('Wave', A.wave, 'auwave', '', tip('Show the item’s sound behind the notes', '', 'editor.audio_wave'))}${sbt('Correct', false, 'aucorrect', '', tip('Centre the selected notes (all when none) and send each to the nearest semitone; the key decides only a note between two', 'Q', 'audio.correct'))}${seg([100, 75, 50], A.q, 'aucs')}${sbt('Vibrato', false, 'auvib', '', tip('Set the vibrato of the selected notes (all when none) to this amount', 'V', 'audio.set_vibrato'))}${seg([100, 50, 0], A.vq, 'auvs')}${sbt('Ends', false, 'auends', '', tip('Smooth or exaggerate the start and end of the selected notes (all when none)', 'E', 'audio.set_ends'))}${seg([0, 50, 100, 150], A.eq, 'aues')}${sbt('As sung', false, 'ausung', '', tip('Put the selected notes (all when none) back as they were sung', '⌫', 'audio.as_sung'))}`
      : sbt('Gain line ▾', false, 'augainmenu', '', tip('Clear the gain line · Even out words', '', 'item.gain_line'))}`;
  return `<div class="lower" data-zone="editor"><div class="lhead"><h5>Editor</h5>${head}</div><div class="lbody"><canvas id="edcv" data-act="edcv"></canvas></div></div>`;
}
function auDraw(G) {
  const A = S.ed.au, { cv, it, W, H, KW, rh, gy, gh, xt, py, spb } = G, dpr = window.devicePixelRatio || 1, pitch = A.view === 'pitch';
  cv.width = W * dpr; cv.height = H * dpr; cv.style.width = W + 'px'; cv.style.height = H + 'px'; const x = cv.getContext('2d'); x.scale(dpr, dpr);
  const c = n => col('--' + n), bg = c('bg'), lane = c('lane'), text = c('text'), dim = c('dim'), faint = c('faint'), acc = c('accent'), cap = c('cap'), dark = c('bg') < '#8', wave = c('t' + (byId(S.ed.tid).c % 6)), x0 = xt(0), x1 = xt(AU.len);
  x.fillStyle = bg; x.fillRect(0, 0, W, H);
  x.save(); x.beginPath(); x.rect(KW, gy, W - KW, gh); x.clip();
  if (pitch) for (let r = 0; r * rh < gh; r++) { const p = G.top - r, y = gy + r * rh, black = [1, 3, 6, 8, 10].includes(p % 12), k = S.ed.key;
    x.fillStyle = k ? bg : (black ? bg : lane); x.fillRect(KW, y, W, rh);
    if (k && inKey(p)) { x.fillStyle = lane; x.fillRect(KW, y, W, rh); x.fillStyle = text; x.globalAlpha = .07; x.fillRect(KW, y, W, rh); x.globalAlpha = 1; }
    if (k && p % 12 === k.root) { x.fillStyle = acc; x.globalAlpha = .13; x.fillRect(KW, y, W, rh); x.globalAlpha = 1; }
    if (p % 12 === 0) { x.fillStyle = c('barline'); x.fillRect(KW, y + rh - 1, W, 1); } }
  else { x.fillStyle = lane; x.fillRect(KW, gy, W, gh); }
  for (let k = Math.ceil(G.from / spb); xt(k * spb) < W; k++) { x.fillStyle = k % 4 === 0 ? c('barline') : c('beatline'); x.fillRect(Math.round(xt(k * spb)), gy, 1, gh); }
  if (pitch && A.wave) {
    x.fillStyle = text; x.globalAlpha = .11;
    for (let px = Math.ceil(Math.max(KW, x0)); px < Math.min(W, x1); px++) { const t = G.tx(px), jit = ((Math.sin(px * 12.9898) * 43758.5453) % 1 + 1) % 1, h = Math.min(1, auEnv(A, t) * (.8 + .2 * jit) * Math.pow(10, auGain(A, t) / 20)) * G.half * .9; x.fillRect(px, G.mid - h, 1, h * 2); }
    x.globalAlpha = 1; }
  if (!pitch) {
    x.fillStyle = c('line'); x.fillRect(KW, Math.round(G.mid), W, 1);
    [.5, .25, .0625].forEach(a => { x.fillStyle = c('barline'); [-1, 1].forEach(s => x.fillRect(KW, Math.round(G.mid + s * a * G.half), W, 1)); });
    x.fillStyle = wave;
    for (let px = Math.ceil(KW); px < W; px++) { const t = G.tx(px), inside = t >= 0 && t <= AU.len, jit = ((Math.sin(px * 12.9898) * 43758.5453) % 1 + 1) % 1, h = Math.min(1, auEnv(A, t) * (.8 + .2 * jit) * Math.pow(10, (inside ? auGain(A, t) : 0) / 20)) * G.half;
      x.globalAlpha = inside ? .85 : .3; x.fillRect(px, G.mid - h, 1, h * 2); }
    x.globalAlpha = 1;
    A.notes.forEach(n => { const tx = Math.round(xt(n.t0)); x.fillStyle = text; x.globalAlpha = .4; x.fillRect(tx, gy, 1, gh); x.beginPath(); x.moveTo(tx - 3, gy); x.lineTo(tx + 4, gy); x.lineTo(tx + .5, gy + 5); x.fill(); x.globalAlpha = 1; });
    [1.1, 2.15].forEach(t => { const tx = Math.round(xt(t)); x.fillStyle = acc; x.fillRect(tx, gy, 1.5, gh); x.fillRect(tx - 3, gy + gh - 7, 8, 7); });
    x.strokeStyle = text; x.fillStyle = text; x.globalAlpha = .6; x.lineWidth = 1; const fi = xt(.12), fo = xt(AU.len - .25);
    x.beginPath(); x.moveTo(x0, gy + gh - 1); x.quadraticCurveTo(x0 + (fi - x0) * .3, gy + 3, fi, gy + 3); x.moveTo(fo, gy + 3); x.quadraticCurveTo(fo + (x1 - fo) * .7, gy + 3, x1, gy + gh - 1); x.stroke();
    x.globalAlpha = .9; x.fillRect(fi - 3, gy, 6, 6); x.fillRect(fo - 3, gy, 6, 6); x.fillRect((x0 + x1) / 2 - 3, gy, 6, 6); x.font = '500 9.5px "JetBrains Mono", monospace'; x.fillStyle = dim; x.fillText('+1.5 dB', (x0 + x1) / 2 + 8, gy + 8); x.globalAlpha = 1;
  }
  x.fillStyle = bg; x.globalAlpha = .6; x.fillRect(KW, gy, x0 - KW, gh); x.fillRect(x1, gy, W, gh); x.globalAlpha = 1;
  x.fillStyle = dim; x.fillRect(Math.round(x0), gy, 1, gh); x.fillRect(Math.round(x1), gy, 1, gh);
  if (pitch) {
    auGaps(A).forEach(([a, b], i) => { if (b - a < .01) return; const n = A.notes[Math.min(i, A.notes.length - 1)], y = py(auHeard(n, a)); x.strokeStyle = faint; x.globalAlpha = .7; x.lineWidth = 3; x.lineCap = 'round'; x.beginPath(); x.moveTo(xt(a) + 1.5, y); x.lineTo(xt(b) - 1.5, y); x.stroke(); x.lineCap = 'butt'; x.globalAlpha = 1; });
    const line = (n, f, color, w) => { x.strokeStyle = color; x.lineWidth = w; x.beginPath(); for (let px = xt(n.t0); px <= xt(n.t1); px += 2) { const y = py(f(n, G.tx(px))); px === xt(n.t0) ? x.moveTo(px, y) : x.lineTo(px, y); } x.stroke(); };
    A.notes.forEach(n => { if (auChanged(n)) line(n, auSung, faint, 1); });
    A.notes.forEach(n => { const yc = py(Math.round(auCentre(n))), th = 3 + 5 * n.lvl; x.fillStyle = acc; x.globalAlpha = .85; x.beginPath(); x.roundRect(xt(n.t0), yc - th / 2, xt(n.t1) - xt(n.t0), th, th / 2); x.fill(); x.globalAlpha = 1; if (n.sel) { x.strokeStyle = text; x.lineWidth = 1.5; x.stroke(); } });
    A.notes.forEach(n => line(n, auHeard, text, 1.5));
    A.notes.forEach((n, i) => { const m = A.notes[i + 1]; if (!m || Math.abs(n.t1 - m.t0) > 1e-4) return; const ya = py(Math.max(auCentre(n), auCentre(m), auHeard(n, n.t1 - .01), auHeard(m, m.t0 + .01))) - 16, yb = py(Math.min(auCentre(n), auCentre(m), auHeard(n, n.t1 - .01), auHeard(m, m.t0 + .01))) + 16;
      x.fillStyle = text; x.globalAlpha = .3; x.fillRect(Math.round(xt(n.t1)), ya, 1, yb - ya); x.globalAlpha = 1; });
    A.notes.forEach(n => { if (n.sel) auEnds(G, n).forEach(([hx, hy]) => { x.beginPath(); x.arc(hx, hy, 3, 0, 7); x.fillStyle = text; x.fill(); x.strokeStyle = bg; x.lineWidth = 1; x.stroke(); }); });
    A.notes.forEach(n => { const f = n.fmt || 0; if (!n.sel && !f) return; const [hx, hy] = auFmt(G, n); x.globalAlpha = n.sel ? 1 : .35; x.beginPath(); x.moveTo(hx, hy - 4); x.lineTo(hx + 4, hy); x.lineTo(hx, hy + 4); x.lineTo(hx - 4, hy); x.closePath(); x.fillStyle = f ? acc : text; x.fill(); x.strokeStyle = bg; x.lineWidth = 1; x.stroke(); x.globalAlpha = 1; });
    A.notes.forEach((n, i) => { if (!(i === A.hot || (n.sel && A.notes.filter(q => q.sel).length <= 3))) return; const [l1, l2] = auLabel(n), yc = py(Math.round(auCentre(n))); x.font = '500 10px "JetBrains Mono", monospace'; const tw = Math.max(x.measureText(l1).width, x.measureText(l2).width) + 10, lx = clamp(xt(n.t0), KW + 2, W - tw - 4); let ly = yc - 38; if (ly < gy + 2) ly = yc + 14;
      x.fillStyle = c('panel'); x.fillRect(lx, ly, tw, 28); x.strokeStyle = c('line'); x.lineWidth = 1; x.strokeRect(lx + .5, ly + .5, tw - 1, 27); x.fillStyle = text; x.fillText(l1, lx + 5, ly + 11); x.fillStyle = dim; x.fillText(l2, lx + 5, ly + 23); });
  } else {
    const P = A.gain, pts = [[0, auGain(A, 0)], ...P.map(p => [p.t, p.db]), [AU.len, auGain(A, AU.len)]];
    if (A.span) { const [a, b] = A.span; x.fillStyle = acc; x.globalAlpha = .13; x.fillRect(xt(a), gy, xt(b) - xt(a), gh); x.globalAlpha = .7; x.fillRect(Math.round(xt(a)), gy, 1, gh); x.fillRect(Math.round(xt(b)), gy, 1, gh); x.globalAlpha = 1; }
    x.strokeStyle = cap; x.lineWidth = 1.5; x.beginPath(); pts.forEach(([t, db], i) => i ? x.lineTo(xt(t), G.dbY(db)) : x.moveTo(xt(t), G.dbY(db))); x.stroke();
    P.forEach(p => { x.beginPath(); x.arc(xt(p.t), G.dbY(p.db), p.sel ? 4.5 : 3.5, 0, 7); x.fillStyle = p.sel ? text : cap; x.fill(); x.strokeStyle = p.sel ? cap : bg; x.lineWidth = p.sel ? 2 : 1; x.stroke(); });
    x.font = '500 9.5px "JetBrains Mono", monospace'; x.fillStyle = cap; x.fillText('gain line', x0 + 6, G.dbY(0) - 5);
  }
  if (drag && drag.au && drag.label) { x.font = '500 10px "JetBrains Mono", monospace'; const tw = x.measureText(drag.label).width + 10, lx = clamp(drag.lx + 12, KW, W - tw - 4), ly = clamp(drag.ly - 22, gy, gy + gh - 16); x.fillStyle = c('panel'); x.fillRect(lx, ly, tw, 16); x.strokeStyle = acc; x.lineWidth = 1; x.strokeRect(lx + .5, ly + .5, tw - 1, 15); x.fillStyle = text; x.fillText(drag.label, lx + 5, ly + 11.5); }
  if (drag && drag.kind === 'auband') { const bx = Math.min(drag.x0, drag.x1), by = Math.min(drag.y0, drag.y1), bw = Math.abs(drag.x1 - drag.x0), bh = Math.abs(drag.y1 - drag.y0); x.fillStyle = acc; x.globalAlpha = .12; x.fillRect(bx, by, bw, bh); x.globalAlpha = 1; x.strokeStyle = acc; x.lineWidth = 1; x.strokeRect(bx + .5, by + .5, bw, bh); }
  const pt = (S.pos - it.a) * 4 * spb, ph = xt(pt); if (ph > KW && ph < W) { x.fillStyle = acc; x.fillRect(ph, gy, 1, gh); }
  x.restore();
  x.fillStyle = c('panel'); x.fillRect(0, 0, W, gy); x.font = '500 9.5px "JetBrains Mono", monospace';
  for (let k = Math.ceil(G.from / spb); xt(k * spb) < W; k++) { const px = xt(k * spb); if (px < KW) continue; x.fillStyle = c('barline'); x.fillRect(Math.round(px), k % 4 ? 11 : 3, 1, k % 4 ? 5 : 13); if (k % 4 === 0) { x.fillStyle = dim; x.fillText(String(it.a + k / 4 + 1), px + 3, 10); } }
  [[x0, 1], [x1, -1]].forEach(([px, d]) => { x.fillStyle = dim; x.fillRect(Math.round(px), 0, 1, gy); x.beginPath(); x.moveTo(px, 10); x.lineTo(px + 6 * d, 10); x.lineTo(px, 16); x.fill(); });
  x.fillStyle = c('panel'); x.fillRect(0, gy, KW - 1, gh);
  if (pitch) for (let r = 0; r * rh < gh; r++) { const p = G.top - r, y = gy + r * rh, black = [1, 3, 6, 8, 10].includes(p % 12);
    x.fillStyle = dark ? '#cdcdcd' : '#fafafa'; x.fillRect(0, y, KW - 1, Math.min(rh, gy + gh - y)); if (black) { x.fillStyle = dark ? '#262626' : '#3c3c3c'; x.fillRect(0, y, KW - 15, rh); }
    if (p % 12 === 4 || p % 12 === 11) { x.fillStyle = '#0005'; x.fillRect(0, y, KW - 1, 1); }
    const root = S.ed.key && p % 12 === S.ed.key.root;
    if (p % 12 === 0 || root) { x.fillStyle = '#1b1d25'; x.font = '500 9px Inter, sans-serif'; x.fillText(pname(p), KW - 22, y + 8.5); }
    else if (S.ed.key && inKey(p)) { x.fillStyle = acc; x.beginPath(); x.arc(KW - 6, y + rh / 2, 2, 0, 7); x.fill(); } }
  else { x.font = '500 9px "JetBrains Mono", monospace'; x.textAlign = 'right'; x.fillStyle = dim;
    [['0', 1], ['−6', .5], ['−12', .25], ['−24', .0625]].forEach(([l, a]) => [-1, 1].forEach(s => x.fillText(l, KW - 6, G.mid + s * a * G.half + 3))); x.fillText('−∞', KW - 6, G.mid + 3); x.textAlign = 'left'; }
  x.fillStyle = c('line'); x.fillRect(KW - 1, 0, 1, H);
}
function auPress(mx, my, e) {
  S.focus = 'editor'; const G = auGeo(), A = S.ed.au; if (!G) return; const tool = S.tool, pitch = A.view === 'pitch', clear = () => A.notes.forEach(n => n.sel = false);
  if (my < G.gy) { setPos(Math.max(0, G.it.a + G.tx(Math.max(mx, G.KW)) / (G.spb * 4))); return drawEditor(); }
  if (mx < G.KW) { if (pitch && my < G.gy + G.gh) { const p = G.top - Math.floor((my - G.gy) / G.rh); if (!e.shiftKey && !e.metaKey) clear(); A.notes.forEach(n => { if (Math.round(auCentre(n)) === p) n.sel = true; }); setMsg(`Selected every ${pname(p)} and sounded it`); } return drawEditor(); }
  const told = pitch
    ? { stretch: 'Stretch moves a note’s start or end and stretches the sound to it, with warp markers: not acted out', mute: 'Mute silences the note, the gain line dips under it: not acted out', erase: 'Erase puts the note back as sung: not acted out', draw: 'The notes are found, not drawn' }
    : { split: 'Split cuts the item at the pointer, as in the timeline: not acted out', stretch: 'Stretch makes warp markers, as in the timeline: not acted out', mute: 'Mute dips the gain line to −∞ over the stretch dragged, with 5 ms ramps: not acted out', erase: 'Erase removes the gain point pressed: not acted out' };
  if (pitch && tool === 'split') { const ci = auCutHit(G, mx, my);
    if (ci >= 0) { if (e.detail >= 2) auGlue(A, ci, 'cut'); else drag = { kind: 'aucut', G, au: true, i: ci, t0: A.notes[ci].t1, lx: mx, ly: my }; return drawEditor(); }
    const ni = auNoteAt(G, mx, my); if (ni < 0) setMsg('Split cuts a note: press on one'); else auSplit(G, ni, mx); return drawEditor(); }
  if (pitch && tool === 'glue') { const ni = auNoteAt(G, mx, my); if (ni < 0) setMsg('Glue joins a note with the next one: press on one'); else auGlue(A, ni, 'glue'); return drawEditor(); }
  if (tool !== 'select' && !(tool === 'draw' && !pitch)) return setMsg(told[tool] || `${tool[0].toUpperCase() + tool.slice(1)} has no line in this view`), drawEditor();
  if (!pitch) {
    if (tool === 'draw') { drag = { kind: 'augain', draw: true, G, au: true, last: null, lx: mx, ly: my }; return auDrag(drag, e); }
    const h = auGainHit(G, mx, my), P = A.gain;
    if (h && h.pts) { const one = h.pts.length === 1 ? P[h.pts[0]] : null, was = one && one.sel, many = P.filter(p => p.sel).length > 1;
      if (one) { if (e.shiftKey) { one.sel = !one.sel; setMsg(`${P.filter(p => p.sel).length} gain points selected`); return drawEditor(); }
        if (!one.sel) { if (!e.metaKey) P.forEach(p => p.sel = false); one.sel = true; } }
      const all = one ? one.sel : h.pts.every(i => P[i].sel), moving = all ? P.filter(p => p.sel) : h.pts.map(i => P[i]);
      drag = { kind: 'augain', G, au: true, y: e.clientY, fine: e.shiftKey, o: moving.map(p => [p, p.db]), lead: one || P[h.pts[0]], lx: mx, ly: my, pt: one, out: e.metaKey && was, alone: !e.metaKey && was && many, moved: false };
      setMsg(moving.length > 1 ? `${moving.length} gain points: a drag moves them all` : `Gain point ${auSigned(moving[0].db)} dB`); return drawEditor(); }
    if (h && h.none) { setMsg('The gain line is flat at 0 dB: Draw adds a point, a drag on it makes one'); return drawEditor(); }
    drag = { kind: 'austretch', G, au: true, x0: mx, lx: mx, ly: my, add: e.shiftKey || e.metaKey, was: P.map(p => p.sel), moved: false }; return drawEditor(); }
  const fh = auFmtHit(G, mx, my);
  if (fh) { const sel = A.notes.filter(q => q.sel);
    if (e.detail >= 2) { sel.forEach(q => q.fmt = 0); setMsg(`Formants back as sung on ${sel.length} note${sel.length > 1 ? 's' : ''}`); return drawEditor(); }
    drag = { kind: 'aufmt', G, au: true, n: fh, y: e.clientY, fine: e.shiftKey, o: sel.map(q => [q, q.fmt || 0]), lx: mx, ly: my }; return drawEditor(); }
  const eh = auEndHit(G, mx, my);
  if (eh) { const inn = eh.k === 'in', key = inn ? 'ein' : 'eout', len = inn ? 'lin' : 'lout', nm = inn ? 'In' : 'Out', sel = A.notes.filter(q => q.sel);
    if (e.detail >= 2) { sel.forEach(q => { q[key] = 1; q[len] = AU.ms; }); setMsg(`${nm} back as sung (100%, ${AU.ms} ms) on ${sel.length} note${sel.length > 1 ? 's' : ''}`); return drawEditor(); }
    drag = { kind: 'auend', G, au: true, key, len, inn, nm, n: eh.n, x: e.clientX, y: e.clientY, o: sel.map(q => [q, q[key], q[len]]), lx: mx, ly: my }; return drawEditor(); }
  const ni = auNoteAt(G, mx, my);
  if (ni >= 0) { const n = A.notes[ni]; if (e.metaKey && !e.shiftKey) n.sel = !n.sel; else if (e.shiftKey) n.sel = true; else if (!n.sel) { clear(); n.sel = true; }
    drag = { kind: 'aunote', G, au: true, n, x: e.clientX, y: e.clientY, o: A.notes.filter(q => q.sel).map(q => [q, q.shift]), t: A.notes.map(q => [q.t0, q.t1]), lx: mx, ly: my, moved: false };
    setMsg(auLabel(n).join(' · ')); return drawEditor(); }
  if (!e.shiftKey && !e.metaKey) clear();
  drag = { kind: 'auband', G, au: true, x0: mx, y0: my, x1: mx, y1: my, was: A.notes.map(q => q.sel), lx: mx, ly: my }; drawEditor();
}
function auFiner(d, e, per, fine) {
  if (!!e.shiftKey !== d.fine) { d.kept = (d.kept || 0) + (d.y - e.clientY) * (d.fine ? fine : per); d.y = e.clientY; d.fine = !!e.shiftKey; }
  return (d.kept || 0) + (d.y - e.clientY) * (d.fine ? fine : per);
}
function auDrag(d, e) {
  const G = d.G, A = S.ed.au, r = G.cv.getBoundingClientRect(), mx = e.clientX - r.left, my = e.clientY - r.top; d.lx = mx; d.ly = my;
  if (d.kind === 'augain') {
    if (d.draw) { const st = clamp(Math.round(G.tx(mx) / .05) * .05, 0, AU.len), db = G.yDb(my), a = d.last == null ? st : Math.min(d.last, st), b = d.last == null ? st : Math.max(d.last, st);
      for (let s = a; s <= b + 1e-6; s += .05) { const i = A.gain.findIndex(p => Math.abs(p.t - s) < .025); if (i >= 0) A.gain[i].db = db; else A.gain.push({ t: +s.toFixed(3), db }); }
      A.gain.sort((p, q) => p.t - q.t); d.last = st; d.label = `${auSigned(db)} dB`; }
    else { const dd = auFiner(d, e, .1, .02); if (Math.abs(dd) > 1e-9) d.moved = true; d.o.forEach(([p, db]) => p.db = clamp(Math.round((db + dd) * 100) / 100, -12, 6)); d.label = `${auSigned(d.lead.db, d.fine ? 2 : 1)} dB${d.o.length > 1 ? ` · ${d.o.length} points` : ''}`; } }
  if (d.kind === 'austretch') { if (!d.moved && Math.abs(mx - d.x0) < 3) return drawEditor(); d.moved = true;
    const r2 = v => Math.round(v * 100) / 100, a = r2(clamp(G.tx(Math.min(d.x0, mx)), 0, AU.len)), b = r2(clamp(G.tx(Math.max(d.x0, mx)), 0, AU.len)); A.span = [a, b];
    A.gain.forEach((p, i) => p.sel = (d.add && d.was[i]) || (p.t >= a && p.t <= b)); const n = A.gain.filter(p => p.t >= a && p.t <= b).length;
    d.label = `${(b - a).toFixed(2)} s · ${n ? n + ' point' + (n > 1 ? 's' : '') : 'no points'}`; }
  if (d.kind === 'aufmt') { const dd = auFiner(d, e, .05, .01);
    d.o.forEach(([q, f]) => q.fmt = clamp(Math.round((f + dd) * 100) / 100, -12, 12)); d.label = auFmtText(d.n.fmt); }
  if (d.kind === 'auend') { let dy = d.y - e.clientY, dx = (e.clientX - d.x) * (d.inn ? -1 : 1);
    if (e.shiftKey) { if (Math.abs(dy) >= Math.abs(dx)) dx = 0; else dy = 0; }
    d.o.forEach(([q, v, l]) => { q[d.key] = clamp(Math.round(v * 100 + dy), 0, 200) / 100; q[d.len] = clamp(Math.round(l + dx * 2), 0, 300); });
    const n = d.n, strays = d.inn ? n.scoop : n.fall; d.label = `${d.nm} ${Math.round(n[d.key] * 100)}% · ${n[d.len]} ms${strays ? '' : ' · ' + (d.inn ? 'starts' : 'ends') + ' on pitch'}`; }
  if (d.kind === 'aucut') { const L = A.notes[d.i], R = A.notes[d.i + 1]; if (L && R) { const t = clamp(G.tx(mx), L.t0 + .1, R.t1 - .1); R.c0 += t - R.t0; L.t1 = t; R.t0 = t; L.pc = auMedian(L); R.pc = auMedian(R);
    d.label = `cut ${auSigned(t - d.t0, 2)} s: ${pname(clamp(Math.round(auCentre(L)), 0, 127))} | ${pname(clamp(Math.round(auCentre(R)), 0, 127))}`; } }
  if (d.kind === 'aunote') { const dpx = d.y - e.clientY, dxp = e.clientX - d.x;
    if (!d.moved && Math.abs(dpx) < 4 && Math.abs(dxp) < 4) return drawEditor();
    d.moved = true; const lead = d.n; let ry = dpx / G.rh, rx = dxp / G.pps;
    if (e.shiftKey) { if (Math.abs(dpx) >= Math.abs(dxp)) rx = 0; else ry = 0; }
    const ds = e.metaKey ? ry : Math.round(ry); d.o.forEach(([q, s]) => q.shift = clamp(s + ds, -24, 24));
    const N = A.notes, o = d.t, sel = N.map(q => q.sel), li = N.indexOf(lead), step = G.spb / 4; let dt = e.metaKey ? rx : Math.round((o[li][0] + rx) / step) * step - o[li][0], lo = -9, hi = 9;
    N.forEach((q, i) => { if (!sel[i]) return; lo = Math.max(lo, -o[i][0]); hi = Math.min(hi, AU.len - o[i][1]);
      if (i > 0 && !sel[i - 1]) lo = Math.max(lo, .15 - (o[i - 1][1] - o[i - 1][0])); if (i + 1 < N.length && !sel[i + 1]) hi = Math.min(hi, o[i + 1][1] - o[i + 1][0] - .15); });
    dt = clamp(dt, Math.min(lo, hi), hi);
    N.forEach((q, i) => { q.t0 = o[i][0]; q.t1 = o[i][1]; if (sel[i]) { q.t0 += dt; q.t1 += dt; } else { if (i > 0 && sel[i - 1]) q.t0 += dt; if (i + 1 < N.length && sel[i + 1]) q.t1 += dt; } });
    d.label = `${pname(clamp(Math.round(auCentre(lead)), 0, 127))} · ${auSigned(lead.shift, e.metaKey ? 2 : 0)} · ${auSigned(dt, 2)} s`; }
  if (d.kind === 'auband') { d.x1 = mx; d.y1 = my; const xa = Math.min(d.x0, d.x1), xb = Math.max(d.x0, d.x1), ya = Math.min(d.y0, d.y1), yb = Math.max(d.y0, d.y1);
    A.notes.forEach((n, i) => { const yc = G.py(Math.round(auCentre(n))); n.sel = d.was[i] || (G.xt(n.t1) >= xa && G.xt(n.t0) <= xb && yc + 5 >= ya && yc - 5 <= yb); }); }
  drawEditor();
}
function auHover(e, cv) {
  const G = auGeo(); if (!G) return; const A = S.ed.au, r = cv.getBoundingClientRect(), mx = e.clientX - r.left, my = e.clientY - r.top; let cur = 'default', hot = -1;
  if (mx > G.KW && my > G.gy) { if (A.view === 'pitch') { hot = auNoteAt(G, mx, my); cur = S.tool === 'split' ? (auCutHit(G, mx, my) >= 0 ? 'ew-resize' : 'crosshair') : auEndHit(G, mx, my) || auFmtHit(G, mx, my) ? 'ns-resize' : hot >= 0 ? 'grab' : 'default'; } else { const h = auGainHit(G, mx, my); cur = S.tool === 'draw' ? 'crosshair' : h && h.pts ? 'ns-resize' : 'default'; } }
  cv.style.cursor = cur; if (hot !== A.hot) { A.hot = hot; drawEditor(); }
}
window.addEventListener('pointerup', () => { const d = drag; if (!d || !d.au || !S.ed.au) return; const A = S.ed.au, P = A.gain;
  if (d.kind === 'augain' && !d.draw && d.pt && !d.moved) { if (d.out) d.pt.sel = false; else if (d.alone) P.forEach(p => p.sel = p === d.pt); }
  if (d.kind === 'augain' && !d.draw && d.moved) setTimeout(() => setMsg(`Moved ${d.o.length > 1 ? d.o.length + ' gain points' : 'the gain point'} to ${auSigned(d.lead.db, 1)} dB: one undo step`));
  if (d.kind === 'austretch') { if (!d.moved) { A.span = null; P.forEach(p => p.sel = false); setPos(Math.max(0, d.G.it.a + d.G.tx(d.x0) / (d.G.spb * 4))); setMsg('Let go of the stretch and its points; the playhead is here'); }
    else { const n = P.filter(p => p.sel).length; setTimeout(() => setMsg(`Stretch of ${(A.span[1] - A.span[0]).toFixed(2)} s, ${n} gain point${n === 1 ? '' : 's'} selected: drag one to move them all, ⌥↑ ⌥↓ raise or lower, ⌫ back to 0 dB`)); } }
  setTimeout(drawEditor); }, true);
function auGainKey(e) {
  const A = S.ed.au, sp = A.span, up = e.key === 'ArrowUp', del = e.key === 'Backspace' || e.key === 'Delete';
  if (!sp && !A.gain.some(p => p.sel)) return false;
  const inside = p => p.t >= sp[0] - 1e-6 && p.t <= sp[1] + 1e-6, tidy = () => A.gain.sort((p, q) => p.t - q.t);
  const edges = () => { [[sp[0], -.01], [sp[1], .01]].forEach(([t, o]) => { if (A.gain.some(p => Math.abs(p.t - t) < .015)) return; const db = auGain(A, t); A.gain.push({ t: t + o, db, sel: false }, { t, db, sel: true }); }); tidy(); };
  if ((up || e.key === 'ArrowDown') && e.altKey) { const dd = (up ? 1 : -1) * (e.shiftKey ? .1 : 1);
    if (sp) edges(); const L = sp ? A.gain.filter(inside) : A.gain.filter(p => p.sel); L.forEach(p => p.db = clamp(Math.round((p.db + dd) * 10) / 10, -12, 6));
    setMsg(`${up ? 'Raised' : 'Lowered'} ${sp ? 'the gain line over the stretch' : L.length + ' gain point' + (L.length > 1 ? 's' : '')} by ${Math.abs(dd)} dB`); drawEditor(); return true; }
  if (del) { if (sp) { const before = auGain(A, sp[0] - .01), after = auGain(A, sp[1] + .01); A.gain = A.gain.filter(p => !(p.t >= sp[0] - .011 && p.t <= sp[1] + .011));
      if (before || after) A.gain.push({ t: sp[0] - .01, db: before, sel: false }, { t: sp[0], db: 0, sel: false }, { t: sp[1], db: 0, sel: false }, { t: sp[1] + .01, db: after, sel: false }); tidy(); setMsg('The gain line over the stretch is back to 0 dB'); }
    else { const n = A.gain.filter(p => p.sel).length; A.gain = A.gain.filter(p => !p.sel); setMsg(`Removed ${n} gain point${n > 1 ? 's' : ''}`); }
    drawEditor(); return true; }
  return false;
}
const edKeyBuilt = edKey;
edKey = (e, k) => (auOn() && S.ed.au.view !== 'pitch' && auGainKey(e)) || edKeyBuilt(e, k);
const auSel = () => { const A = S.ed.au, s = A.notes.filter(n => n.sel); return s; };
const AU_MSG = {
  wave: 'Waveform: drag the gain line; drag a stretch on the waveform and its gain points are selected with it (a proposal): drag one to move them all, ⇧ or ⌘ to add, ⌥↑ ⌥↓ and ⌫. Draw adds a point. Split, Stretch, Mute and zooming to samples are told here, not acted out',
  pitch: 'Pitch: select notes, drag them up or down in pitch and sideways in time (⇧ keeps one direction), drag the round handles for In and Out (up and down the amount, sideways the length) and the diamond under a note for its formants, Correct, Vibrato, Ends, As sung; with the Split tool a click cuts a note and a drag or double click on a cut moves or removes it, with Glue a click joins it to the next. Stretch, Mute and the wait while the pitch is found are told here, not acted out' };
Object.assign(ACT2, {
  auview: v => { S.ed.au.view = v; (S.auViews = S.auViews || {})[S.ed.tid] = v; S.msg = AU_MSG[v]; render(); },
  aucs: v => { S.ed.au.q = +v; render(); },
  auvs: v => { S.ed.au.vq = +v; render(); },
  aucorrect: () => { const A = S.ed.au, s = auSel(), L = s.length ? s : A.notes; let byKey = 0;
    L.forEach(n => { const g = auTarget(n.pc + n.shift); n.centre = A.q / 100; n.shift = g.t - Math.round(n.pc); if (g.key) byKey++; });
    setMsg(`Corrected ${L.length} note${L.length > 1 ? 's' : ''} at ${A.q}%: ${L.map(n => pname(Math.round(auCentre(n)))).join(' ')}${byKey ? ` · ${byKey} by the key` : ''}`); drawEditor(); },
  auvib: () => { const A = S.ed.au, s = auSel(), L = s.length ? s : A.notes; L.forEach(n => n.vib = A.vq / 100); setMsg(`Vibrato ${A.vq}% on ${L.length} note${L.length > 1 ? 's' : ''}`); drawEditor(); },
  auends: () => { const A = S.ed.au, s = auSel(), L = s.length ? s : A.notes; L.forEach(n => { n.ein = A.eq / 100; n.eout = A.eq / 100; }); setMsg(`Ends ${A.eq}% (the amounts) on ${L.length} note${L.length > 1 ? 's' : ''}: ${L.filter(n => n.scoop || n.fall).length ? 'the scoop and the fall follow' : 'nothing strays at their ends, so nothing changes'}`); drawEditor(); },
  aues: v => { S.ed.au.eq = +v; render(); },
  auwave: () => { const A = S.ed.au; A.wave = !A.wave; S.ed.auWave = A.wave; setMsg(A.wave ? 'Wave shows the sound behind the notes' : 'Wave is off: the notes alone'); render(); },
  ausung: () => { const s = auSel(), L = s.length ? s : S.ed.au.notes; L.forEach(n => { n.shift = 0; n.centre = 0; n.vib = 1; n.ein = 1; n.eout = 1; n.lin = AU.ms; n.lout = AU.ms; n.fmt = 0; }); setMsg(`${L.length} note${L.length > 1 ? 's' : ''} back as sung`); drawEditor(); },
  augainmenu: () => setMsg('Gain line ▾: Clear the gain line · Even out words (a proposal): the menu is not acted out'),
});
const auOpen = view => { S.ed.tid = 'vox'; S.ed.i = 0; S.ed.au = auFresh(view); S.ed.auItem = null; S.edWhy = null; S.panel = 'editor'; S.focus = 'editor'; desel(); ITEMS.vox[0].sel = true; S.sel = new Set(['vox']); S.tool = 'select'; S.msg = AU_MSG[view]; };
function auOpenItem(t, it, nm, pre = '') { const view = (S.auViews && S.auViews[t.id]) || (t.id === 'vox' ? 'pitch' : 'wave'), A = it._au || (it._au = auFresh(view));
  A.view = view; A.hot = -1; S.ed.au = A; S.ed.auItem = it; S.ed.tid = t.id; S.ed.i = 0; S.edWhy = null; S.edClick = false; showPanel('editor'); S.focus = 'editor'; S.msg = `${pre}Editor on ${nm}`; render(); }
Object.assign(DEMOS, { audw: () => { calm(); auOpen('wave'); }, audp: () => { calm(); auOpen('pitch'); } });
