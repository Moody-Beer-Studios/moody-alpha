'use strict';
const TN_LAYS = [
  ['strip', 'Strip', n => [n + 1, 1]],
  ['2oct', '2 octaves', n => [n, 2]],
  ['fourths', 'Fourths', () => [6, 4]],
  ['chords', 'Chords', n => [n, 3]],
];
const TNM = {};
const tnSet = () => TNM[S.ed.tid] || (TNM[S.ed.tid] = { lay: 'strip', oct: S.ed.tid === 'bass' ? 2 : 4, hold: 'sustain', move: 'cc1' });
const tnKey = () => S.ed.key || { root: 4, scale: 'Minor', song: true };
const tnSc = () => SCALES[tnKey().scale];
const tnLay = () => TN_LAYS.find(l => l[0] === tnSet().lay);
const tnGrid = () => tnLay()[2](tnSc().length);
const tnPitch = d => { const sc = tnSc(), n = sc.length, o = Math.floor(d / n); return 12 * (tnSet().oct + 1) + tnKey().root + 12 * o + sc[((d % n) + n) % n]; };
const tnName = p => NOTE[p % 12] + (Math.floor(p / 12) - 1);
function tnPad(i) {
  const [cols] = tnGrid(), c = i % cols, r = Math.floor(i / cols), lay = tnSet().lay;
  if (lay === 'strip') return { ps: [tnPitch(c)], root: c % tnSc().length === 0 };
  if (lay === '2oct') return { ps: [tnPitch(c + r * tnSc().length)], root: c === 0 };
  if (lay === 'fourths') { const d = c + r * 3; return { ps: [tnPitch(d)], root: d % tnSc().length === 0 }; }
  const ps = r === 0 ? [tnPitch(c) - 12] : [0, 2, 4, 6].slice(0, r === 1 ? 3 : 4).map(k => tnPitch(c + k));
  return { ps, root: c === 0, chord: r > 0 ? tnChord(ps) : null };
}
function tnChord(ps) {
  const t = ps[1] - ps[0], f = ps[2] - ps[0], s = ps[3] != null ? ps[3] - ps[0] : null, n = NOTE[ps[0] % 12];
  const q = t === 4 && f === 7 ? '' : t === 3 && f === 7 ? 'm' : t === 3 && f === 6 ? 'dim' : t === 4 && f === 8 ? '+' : 'sus';
  if (s == null) return n + q;
  return n + ({ '': s === 11 ? 'maj7' : '7', m: s === 11 ? 'm(maj7)' : 'm7', dim: s === 9 ? 'dim7' : 'ø7', '+': 'maj7♯5', sus: '7sus' }[q]);
}
const tnOn = () => { const t = byId(S.ed.tid); return !!(S.ed.tn && t && !t.drum && t.kind === 'midi' && edItem() && !S.edClick && !S.edWhy && !auOn()); };
const TND = { held: null, step: 0, last: '', ac: null, voices: [] };
function tnSound(ps, v) {
  try { TND.ac = TND.ac || new (window.AudioContext || window.webkitAudioContext)(); } catch (e) { return; }
  const ac = TND.ac, out = ac.createGain(), lp = ac.createBiquadFilter(); lp.type = 'lowpass'; lp.frequency.value = 900; lp.Q.value = 4;
  out.gain.setValueAtTime(0, ac.currentTime); out.gain.linearRampToValueAtTime(.05 + .12 * v / 127, ac.currentTime + .01); lp.connect(out); out.connect(ac.destination);
  const os = ps.map(p => { const o = ac.createOscillator(); o.type = 'sawtooth'; o.frequency.value = 440 * 2 ** ((p - 69) / 12); o.connect(lp); o.start(); return o; });
  TND.voices.push({ out, lp, os }); return TND.voices[TND.voices.length - 1];
}
function tnQuiet(vc) { if (!vc || !TND.ac) return; const t = TND.ac.currentTime; vc.out.gain.cancelScheduledValues(t); vc.out.gain.setTargetAtTime(0, t, .06); vc.os.forEach(o => o.stop(t + .4)); }
function tnExpress(vc, amt) {
  if (!vc || !TND.ac) return; const m = tnSet().move, t = TND.ac.currentTime;
  if (m === 'cc1' || m === 'cc74') vc.lp.frequency.setTargetAtTime(900 + amt * (m === 'cc74' ? 5000 : 2400), t, .02);
  if (m === 'cc1') vc.os.forEach(o => o.detune.setTargetAtTime(amt * 25 * Math.sin(t * 34), t, .02));
  if (m === 'bend') vc.os.forEach(o => o.detune.setTargetAtTime(amt * 200, t, .02));
}
function tnSide() {
  const m = tnSet(), k = tnKey(), chords = m.lay === 'chords';
  const lays = TN_LAYS.map(([key, n]) => sbt(n, m.lay === key, 'tnlay', key, tip(`Cut the trackpad into ${n}`, '', 'trackpad.layout'))).join('');
  const holds = [['sustain', 'Sustains'], ['repeat', 'Repeats'], ['arp', 'Arpeggiates']].map(([v, n]) => sbt(n, m.hold === v, 'tnhold', v)).join('');
  const moves = [['none', 'Off'], ['cc1', 'Mod wheel'], ['cc74', 'Bright'], ['bend', 'Bend']].map(([v, n]) => sbt(n, m.move === v, 'tnmove', v)).join('');
  return `<div class="tpside">
      <div class="fllbl">Pads</div><div class="grp seg tplays">${lays}</div>
      <div class="fllbl">In key · from</div><div class="tnrow"><b title="The key at the playhead, as the Key lane has it">${NOTE[k.root]} ${esc(k.scale.toLowerCase())}</b><span>from</span>${sbt('−', false, 'tnoct', '-1')}<b>${tnName(tnPad(0).ps[0])}</b>${sbt('+', false, 'tnoct', '1')}</div>
      <div class="fllbl">A held finger</div><div class="grp seg tplays">${holds}</div>
      <div class="fllbl">Moved up while held</div><div class="grp seg tplays">${moves}</div>
      <div class="fllbl">Step input</div><div class="grp seg">${sbt('Off', !S.ed.tpstep, 'tpstep', '0')}${sbt('On', !!S.ed.tpstep, 'tpstep', '1')}</div>
      <div class="fldesc">${TND.last ? esc(TND.last) : chords ? 'Near row: the bass note. Then the triad, then the seventh.' : 'Every pad is in key: no wrong notes. The root pads are tinted.'}</div>
    </div>`;
}
const renderEditorTn = renderEditor, drawEditorTn = drawEditor;
renderEditor = () => {
  const h = renderEditorTn(), t = byId(S.ed.tid);
  if (!t || t.drum || t.kind !== 'midi' || !edItem() || S.edClick || S.edWhy || auOn()) return h;
  const btn = sbt('Trackpad', !!S.ed.tn, 'tnview', '', tip('Play this track on the trackpad: pads in the song’s key', '', 'trackpad.view'));
  const head = S.ed.tn ? `<div class="grp seg">${sbt('Fingers play', S.ed.tn === 'play', 'tnmode', 'play', tip('The trackpad is the pads: the pointer stays still', 'Esc gives it back', 'trackpad.play'))}${sbt('Pointer', S.ed.tn === 'ptr', 'tnmode', 'ptr', tip('The trackpad is the pointer; a click on a pad still sounds it'))}</div>` : '';
  let out = h.replace('<span style="flex:1"></span>', `<span style="flex:1"></span>${btn}${head}`);
  if (S.ed.tn) out = out.replace('<div class="lbody"><canvas id="edcv" data-act="edcv"></canvas></div>',
    `<div class="lbody tpbody"><canvas id="tnpad"></canvas>${tnSide()}<div class="tpgrid"><canvas id="edcv" data-act="edcv"></canvas></div></div>`);
  return out;
};
drawEditor = () => { drawEditorTn(); if (tnOn()) { tnDrawPad(); if (S.ed.tpstep) tnDrawCursor(); } };
function tnGeo(W, H) { const [cols, rows] = tnGrid(), h = Math.min(H - 26, (W - 24) / 1.6), w = h * 1.6, x0 = (W - w) / 2, y0 = Math.max(8, (H - h - 18) / 2);
  return { x0, y0, w, h, cols, rows, cell: i => { const c = i % cols, r = Math.floor(i / cols); return { x: x0 + c * w / cols, y: y0 + h - (r + 1) * h / rows, w: w / cols, h: h / rows }; },
    at: (X, Y) => (X < x0 || X >= x0 + w || Y < y0 || Y >= y0 + h) ? -1 : Math.floor((y0 + h - Y) / (h / rows)) * cols + Math.floor((X - x0) / (w / cols)) }; }
function tnDrawPad() {
  const C = flCanvas('tnpad'); if (!C) return; const { x, W, H } = C, G = tnGeo(W, H), text = col('--text'), faint = col('--faint'), dim = col('--dim'), line = col('--line'), lane = col('--lane'), acc = col(`--t${byId(S.ed.tid).c}`);
  x.fillStyle = col('--groove'); x.beginPath(); x.roundRect(G.x0 - 4, G.y0 - 4, G.w + 8, G.h + 8, 12); x.fill();
  for (let i = 0; i < G.cols * G.rows; i++) {
    const c = G.cell(i), P = tnPad(i), held = TND.held && TND.held.i === i;
    x.fillStyle = lane; x.beginPath(); x.roundRect(c.x + 3, c.y + 3, c.w - 6, c.h - 6, 7); x.fill();
    if (P.root) { x.fillStyle = acc; x.globalAlpha = .16; x.fill(); x.globalAlpha = 1; }
    if (held) { x.fillStyle = acc; x.globalAlpha = .35 + .55 * TND.held.v / 127; x.fill(); x.globalAlpha = 1; }
    x.strokeStyle = line; x.lineWidth = 1; x.stroke();
    const big = G.rows > 3 || G.cols > 7 || P.chord ? 10 : 11; x.textAlign = 'center'; x.textBaseline = 'middle';
    const lbl = P.chord || NOTE[P.ps[0] % 12], sub = P.chord ? '' : (tnSet().lay === 'chords' ? 'bass' : String(Math.floor(P.ps[0] / 12) - 1));
    x.fillStyle = text; x.font = `600 ${big}px Inter, sans-serif`; x.fillText(fitText(x, lbl, c.w - 6), c.x + c.w / 2, c.y + c.h / 2 - (c.h > 34 && sub ? 6 : 0));
    if (c.h > 34 && sub) { x.fillStyle = dim; x.font = '500 9px Inter, sans-serif'; x.fillText(fitText(x, sub, c.w - 8), c.x + c.w / 2, c.y + c.h / 2 + 8); }
    if (held && TND.held.amt > .02) { x.fillStyle = text; x.globalAlpha = .7; x.fillRect(c.x + c.w - 9, c.y + c.h - 6 - (c.h - 12) * TND.held.amt, 3, (c.h - 12) * TND.held.amt); x.globalAlpha = 1; }
  }
  x.fillStyle = faint; x.font = '500 9.5px Inter, sans-serif'; x.textAlign = 'center'; x.textBaseline = 'top';
  x.fillText(S.ed.tn === 'ptr' ? 'Pointer: a click on a pad sounds it' : 'The edge nearest you · Esc gives the trackpad back', G.x0 + G.w / 2, G.y0 + G.h + 7); x.textAlign = 'left';
}
function tnDrawCursor() {
  const G = edGeo(); if (!G) return; const x = G.cv.getContext('2d'), g = edGrid(G), X = G.bxb(G.s0 + TND.step), w = Math.max(3, g * G.ppb);
  x.fillStyle = col('--text'); x.globalAlpha = .08; x.fillRect(X, G.gy, w, G.gh); x.globalAlpha = 1; x.strokeStyle = col('--text'); x.lineWidth = 1.5; x.strokeRect(X + .5, G.gy + .5, w - 1, G.gh - 1);
}
function tnLand(i, v, mx, my) {
  const P = tnPad(i), it = edItem(), g = edGrid(edGeo()), m = tnSet();
  TND.held = { i, v, ps: P.ps, y: my, amt: 0, vc: tnSound(P.ps, v), t0: performance.now(), s: null };
  const what = (P.chord || P.ps.map(tnName).join(' ')) + `, velocity ${v}`;
  if (S.ed.tpstep) { TND.held.s = TND.step; TND.last = `${what} at ${beatText(it.a * 4 + TND.step)}`; setMsg(`${what}: written at the step cursor; letting go moves it on`); }
  else if (S.playing) { TND.held.s = Math.round((S.pos * 4 - it.a * 4) / g) * g; TND.last = `${what}, recording`; setMsg(`${what}: held as long as the finger stays, recorded as a keyboard's notes`); }
  else { TND.last = what; setMsg(`${what}: it sounds; nothing is written while stopped without Step input`); }
  if (m.hold !== 'sustain' && TND.held.vc) {
    let k = 0; const beat = 60000 / S.bpm, every = Math.max(60, edGrid(edGeo()) * beat);
    TND.held.tick = setInterval(() => { tnQuiet(TND.held.vc); const ps = m.hold === 'arp' ? [P.ps[++k % P.ps.length]] : P.ps; TND.held.vc = tnSound(ps, v); }, every);
    if (m.hold === 'arp') { tnQuiet(TND.held.vc); TND.held.vc = tnSound([P.ps[0]], v); }
  }
  drawEditor(); flSideTn();
}
function tnLift() {
  const H = TND.held; if (!H) return; TND.held = null; clearInterval(H.tick); tnQuiet(H.vc);
  const it = edItem(), g = edGrid(edGeo()), m = tnSet();
  if (H.s != null && it) {
    const N = notesOf(S.ed.tid, it), L = (it.b - it.a) * 4, beats = (performance.now() - H.t0) / 60000 * S.bpm;
    const len = S.ed.tpstep ? g : Math.max(g, Math.round(beats / g) * g);
    if (m.hold === 'sustain') H.ps.forEach(p => N.push({ s: H.s, d: len - .02, p, v: H.v }));
    else for (let s = 0, k = 0; s < len - 1e-6; s += g, k++) (m.hold === 'arp' ? [H.ps[k % H.ps.length]] : H.ps).forEach(p => N.push({ s: H.s + s, d: g * .9, p, v: H.v }));
    for (let j = N.length - 1; j >= 0; j--) if (N[j].s >= L) N.splice(j, 1);
    N.sort((a, b) => a.s - b.s);
    if (S.ed.tpstep) TND.step = TND.step + g >= L - 1e-6 ? 0 : TND.step + g;
  }
  drawEditor(); drawLanes();
}
win.addEventListener('pointerdown', e => {
  const cv = e.target.closest && e.target.closest('#tnpad'); if (!cv || !tnOn()) return; e.preventDefault(); e.stopImmediatePropagation();
  const r = cv.getBoundingClientRect(), G = tnGeo(r.width, r.height), mx = e.clientX - r.left, my = e.clientY - r.top, i = G.at(mx, my); if (i < 0) return;
  const c = G.cell(i), d = Math.hypot((mx - c.x - c.w / 2) / (c.w / 2), (my - c.y - c.h / 2) / (c.h / 2)), v = Math.round(clamp(127 - 70 * d, 30, 127));
  tnLand(i, v, mx, my);
}, true);
window.addEventListener('pointermove', e => {
  const H = TND.held; if (!H) return; const cv = win.querySelector('#tnpad'); if (!cv) return;
  const r = cv.getBoundingClientRect(), G = tnGeo(r.width, r.height), mx = e.clientX - r.left, my = e.clientY - r.top, i = G.at(mx, my), lay = tnSet().lay;
  if (i >= 0 && i !== H.i && lay !== 'chords' && Math.floor(i / G.cols) === Math.floor(H.i / G.cols) && !S.ed.tpstep) { tnLift(); tnLand(i, H.v, mx, my); return; }
  H.amt = clamp((H.y - my) / (G.h / G.rows), 0, 1); tnExpress(H.vc, H.amt); tnDrawPad();
});
window.addEventListener('pointerup', () => tnLift());
function flSideTn() { const el = win.querySelector('.tpside'); if (!el) return; const tmp = document.createElement('div'); tmp.innerHTML = tnSide(); el.replaceWith(tmp.firstElementChild); }
win.addEventListener('keydown', e => { if (e.key === 'Escape' && tnOn() && S.ed.tn === 'play') { e.preventDefault(); e.stopImmediatePropagation(); S.ed.tn = 'ptr'; S.msg = 'The trackpad is the pointer again: Fingers play takes it back'; render(); } }, true);
Object.assign(ACT2, {
  tnview: () => { S.ed.tn = S.ed.tn ? null : 'play'; S.msg = S.ed.tn ? 'The trackpad plays the notes of the key: the pointer stays still until Esc' : 'The trackpad is the pointer again'; render(); },
  tnmode: v => { S.ed.tn = v; S.msg = v === 'ptr' ? 'The trackpad is the pointer; a click on a pad still sounds it' : 'Fingers play the pads'; render(); },
  tnlay: v => { tnSet().lay = v; S.msg = `Pads: ${tnLay()[1]}, kept with the track`; render(); },
  tnoct: v => { const m = tnSet(); m.oct = clamp(m.oct + +v, 0, 7); S.msg = `The lowest pad plays ${tnName(tnPad(0).ps[0])}`; render(); },
  tnhold: v => { tnSet().hold = v; S.msg = { sustain: 'A held finger holds its note, as a key does', repeat: 'A held finger repeats its note on the Editor’s grid, in time', arp: 'A held finger plays its chord’s notes one by one on the grid' }[v]; render(); },
  tnmove: v => { tnSet().move = v; S.msg = v === 'none' ? 'Moving a held finger does nothing' : `Moving a held finger up sends ${{ cc1: 'the mod wheel', cc74: 'brightness (CC 74)', bend: 'pitch bend, up to 2 semitones' }[v]}`; render(); },
});
const resetExtrasTn = resetExtras;
resetExtras = () => { resetExtrasTn(); S.ed.tn = null; TND.step = 0; TND.last = ''; if (TND.saved) { TND.saved[0].notes = TND.saved[1]; TND.saved = null; } };
CMDS.push({ n: 'Play notes on the trackpad', id: 'trackpad.view', k: '', alias: 'trackpad, pads, play in key, scale, chords, figure',
  f: () => { if (byId(S.ed.tid).drum) DEMOS.editor(); S.ed.tn = 'play'; S.msg = 'The trackpad plays the notes of the key'; render(); } });
Object.assign(DEMOS, {
  notes1: () => { DEMOS.editor(); S.ed.tpstep = false; S.ed.tn = 'play'; tnSet().lay = 'strip'; tnSet().oct = 2; tnSet().hold = 'sustain'; tnSet().move = 'cc1'; S.msg = 'Trackpad notes: a Strip in E minor. Hold a pad, move up for the mod wheel, slide sideways for the next note'; },
  notes2: () => { DEMOS.editor(); S.ed.tpstep = false; S.ed.tn = 'play'; tnSet().lay = 'chords'; tnSet().oct = 3; tnSet().hold = 'arp'; S.msg = 'Chords in E minor: the bass on the near row, triads, sevenths; held, they arpeggiate on the grid'; },
  notes3: () => { DEMOS.editor(); S.ed.tn = 'play'; tnSet().lay = 'fourths'; tnSet().oct = 2; tnSet().hold = 'sustain'; S.ed.tpstep = true; const it = edItem(); TND.saved = [it, notesOf('bass', it)]; it.notes = []; TND.step = 0; S.msg = 'Step input on Fourths: each pad goes in at the cursor, letting go moves on'; },
});
