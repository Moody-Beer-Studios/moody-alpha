'use strict';
const TP_LAYS = [
  ['3c', '3 columns', 3, 1, ['kick', 'snare', 'hatc']],
  ['2x3', '2 × 3', 3, 2, ['kick', 'snare', 'hatc', 'tomlo', 'hato', 'crash']],
  ['2x4', '2 × 4', 4, 2, ['kick', 'snare', 'tomlo', 'tomhi', 'hatc', 'hato', 'ride', 'crash']],
  ['3x4', '3 × 4', 4, 3, ['kick', 'snare', 'side', 'tomlo', 'hatc', 'hato', 'tommid', 'tomhi', 'ride', 'crash', null, null]],
];
const TP_FIND = { kick: /kick|bass drum/i, snare: /^snare(?! *rim)|snare top/i, side: /side|rim/i, hatc: /closed|hat closed/i, hato: /open/i,
  ride: /ride/i, crash: /crash/i, tomlo: /low tom|floor/i, tommid: /mid tom|rack/i, tomhi: /high tom/i };
const tpLay = () => TP_LAYS.find(l => l[0] === tpMap().lay);
const TPM = {};
function tpMap() {
  const m = TPM[edMap()] || (TPM[edMap()] = { lay: '2x4', pads: {} });
  TP_LAYS.forEach(([k, , , , d]) => { if (!m.pads[k]) m.pads[k] = d.map(w => { const r = w && GM.find(r => TP_FIND[w].test(r[1])); return r ? r[0] : null; }); });
  return m;
}
const tpPads = () => tpMap().pads[tpMap().lay];
const tpName = p => { const r = GM.find(r => r[0] === p); return p == null ? 'Nothing' : r ? r[1] : 'Key ' + p; };
const tpOn = () => { const t = byId(S.ed.tid); return !!(S.ed.tp && t && t.drum && edItem() && !S.edClick && !S.edWhy && !auOn()); };
const TPD = { flash: {}, chosen: 0, step: 0, down: null, last: '' };
function tpSide() {
  const m = tpMap(), L = tpLay(), pads = tpPads(), set = S.ed.tp === 'set', ch = Math.min(TPD.chosen, pads.length - 1);
  const lays = TP_LAYS.map(([k, n]) => sbt(n, m.lay === k, 'tplay', k, tip(`Cut the trackpad into ${n}`, '', 'trackpad.layout'))).join('');
  const rows = [...GM.map(r => r[0]), null].map(p => sbt(esc(tpName(p)), pads[ch] === p, 'tpset', p == null ? '' : p)).join('');
  return `<div class="tpside">
      <div class="fllbl">Pads</div><div class="grp seg tplays">${lays}</div>
      ${set ? `<div class="fllbl">Pad ${ch + 1} plays</div><div class="flchips">${rows}</div>`
        : `<div class="fldesc">${TPD.last ? esc(TPD.last) : 'Put a finger down: the pad under it plays, as loud as the finger lands.'}</div>`}
      <div class="fllbl">Step input</div><div class="grp seg">${sbt('Off', !S.ed.tpstep, 'tpstep', '0', tip('Hits sound, and are recorded only while recording'))}${sbt('On', !!S.ed.tpstep, 'tpstep', '1', tip('A hit, or a chord, is written at the step cursor; letting go of every finger moves it a grid step on', '', 'trackpad.step'))}</div>
      <div class="tpnote">Kept with the drum map “${esc(edMap())}”: the same kit has the same pads in every project. Soft to loud: Settings › Trackpad.</div>
    </div>`;
}
function tpHead() {
  const set = S.ed.tp === 'set';
  return `<div class="grp seg">${sbt('Fingers play', !set, 'tpmode', 'play', tip('The trackpad is the pads: the pointer stays still and taps, clicks and scrolls are drums', 'Esc gives it back', 'trackpad.play'))}${sbt('Set pads', set, 'tpmode', 'set', tip('The pointer is back: click a pad to choose what it plays', '', 'trackpad.set_pads'))}</div>`;
}
const renderEditorTp = renderEditor, drawEditorTp = drawEditor;
renderEditor = () => {
  const h = renderEditorTp(), t = byId(S.ed.tid);
  if (!t || !t.drum || !edItem() || S.edClick || S.edWhy || auOn() || (typeof flOn === 'function' && flOn())) return h;
  const btn = sbt('Trackpad', !!S.ed.tp, 'tpview', '', tip('Play this track’s drums on the trackpad: fingers on pads', '', 'trackpad.view'));
  let out = h.replace('<span style="flex:1"></span>', `<span style="flex:1"></span>${btn}${S.ed.tp ? tpHead() : ''}`);
  if (S.ed.tp) out = out.replace('<div class="lbody"><canvas id="edcv" data-act="edcv"></canvas></div>',
    `<div class="lbody tpbody"><canvas id="tppad"></canvas>${tpSide()}<div class="tpgrid"><canvas id="edcv" data-act="edcv"></canvas></div></div>`);
  return out;
};
drawEditor = () => { drawEditorTp(); if (tpOn()) { tpDrawPad(); tpDrawCursor(); } };
function tpGeo(W, H) { const h = Math.min(H - 26, (W - 24) / 1.6), w = h * 1.6, x0 = (W - w) / 2, y0 = Math.max(8, (H - h - 18) / 2); const L = tpLay();
  return { x0, y0, w, h, cols: L[2], rows: L[3], cw: w / L[2], rh: h / L[3],
    cell: i => { const c = i % L[2], r = Math.floor(i / L[2]); return { x: x0 + c * w / L[2], y: y0 + h - (r + 1) * h / L[3], w: w / L[2], h: h / L[3] }; },
    at: (X, Y) => { if (X < x0 || X >= x0 + w || Y < y0 || Y >= y0 + h) return -1; return Math.floor((y0 + h - Y) / (h / L[3])) * L[2] + Math.floor((X - x0) / (w / L[2])); } };
}
function tpDrawPad() {
  const C = flCanvas('tppad'); if (!C) return; const { x, W, H } = C, G = tpGeo(W, H), pads = tpPads(), set = S.ed.tp === 'set', now = performance.now();
  const text = col('--text'), dim = col('--dim'), faint = col('--faint'), line = col('--line'), lane = col('--lane'), acc = col(`--t${byId(S.ed.tid).c}`);
  x.fillStyle = col('--groove'); x.beginPath(); x.roundRect(G.x0 - 4, G.y0 - 4, G.w + 8, G.h + 8, 12); x.fill();
  pads.forEach((p, i) => { const c = G.cell(i), f = TPD.flash[i], lit = f ? Math.max(0, 1 - (now - f.t) / 260) * (.35 + .65 * f.v / 127) : 0;
    x.fillStyle = p == null ? 'transparent' : lane; x.beginPath(); x.roundRect(c.x + 3, c.y + 3, c.w - 6, c.h - 6, 7); x.fill();
    if (lit) { x.fillStyle = acc; x.globalAlpha = lit; x.fill(); x.globalAlpha = 1; }
    x.strokeStyle = set && i === TPD.chosen ? text : line; x.lineWidth = set && i === TPD.chosen ? 1.5 : 1; x.stroke();
    x.fillStyle = p == null ? faint : text; x.font = `500 ${G.rows > 2 ? 10 : 11}px Inter, sans-serif`; x.textAlign = 'center'; x.textBaseline = 'middle';
    x.fillText(fitText(x, tpName(p), c.w - 10), c.x + c.w / 2, c.y + c.h / 2); });
  x.fillStyle = faint; x.font = '500 9.5px Inter, sans-serif'; x.textAlign = 'center'; x.textBaseline = 'top';
  x.fillText(set ? 'Set pads: click a pad, then choose its drum' : 'The edge nearest you · Esc gives the trackpad back', G.x0 + G.w / 2, G.y0 + G.h + 7); x.textAlign = 'left';
  if (Object.values(TPD.flash).some(f => now - f.t < 260)) requestAnimationFrame(() => tpOn() && tpDrawPad());
}
function tpDrawCursor() {
  if (!S.ed.tpstep) return; const G = edGeo(); if (!G) return; const x = G.cv.getContext('2d'), g = edGrid(G), X = G.bxb(G.s0 + TPD.step), w = Math.max(3, g * G.ppb);
  x.fillStyle = col('--text'); x.globalAlpha = .08; x.fillRect(X, G.gy, w, G.gh); x.globalAlpha = 1; x.strokeStyle = col('--text'); x.lineWidth = 1.5; x.strokeRect(X + .5, G.gy + .5, w - 1, G.gh - 1);
}
win.addEventListener('pointerdown', e => {
  const cv = e.target.closest && e.target.closest('#tppad'); if (!cv || !tpOn()) return; e.preventDefault(); e.stopImmediatePropagation();
  const r = cv.getBoundingClientRect(), G = tpGeo(r.width, r.height), mx = e.clientX - r.left, my = e.clientY - r.top, i = G.at(mx, my); if (i < 0) return;
  if (S.ed.tp === 'set') { TPD.chosen = i; return render(); }
  const p = tpPads()[i]; if (p == null) { setMsg(`Pad ${i + 1} plays nothing: Set pads gives it a drum`); return; }
  const c = G.cell(i), d = Math.hypot((mx - c.x - c.w / 2) / (c.w / 2), (my - c.y - c.h / 2) / (c.h / 2)), v = Math.round(clamp(127 - 80 * d, 30, 127));
  TPD.flash[i] = { t: performance.now(), v }; const it = edItem(), N = notesOf(S.ed.tid, it), name = tpName(p);
  if (S.ed.tpstep) { const s = TPD.step; N.splice(0, N.length, ...N.filter(n => !(n.p === p && Math.abs(n.s - s) < 1e-6))); N.push({ s, d: .25, p, v }); TPD.down = (TPD.down || 0) + 1;
    TPD.last = `${name} ${v} at ${beatText(it.a * 4 + s)}`; setMsg(`${name}, velocity ${v}, written at ${beatText(it.a * 4 + s)}: let go to move on`); }
  else if (S.playing) { const s = Math.round((S.pos * 4 - it.a * 4) / edGrid(edGeo())) * edGrid(edGeo()); if (s >= 0 && s < (it.b - it.a) * 4) N.push({ s, d: .25, p, v });
    TPD.last = `${name} ${v}, recorded`; setMsg(`${name}, velocity ${v}: recorded where the playhead is, as a MIDI keyboard's note would be`); }
  else { TPD.last = `${name} ${v}`; setMsg(`${name}, velocity ${v}: it sounds; nothing is written while stopped without Step input`); }
  N.sort((a, b) => a.s - b.s); drawEditor(); drawLanes(); flSideTp();
}, true);
window.addEventListener('pointerup', () => {
  if (!TPD.down) return; TPD.down = 0; const it = edItem(); if (!it || !tpOn()) return; const g = edGrid(edGeo()), L = (it.b - it.a) * 4;
  TPD.step = TPD.step + g >= L - 1e-6 ? 0 : TPD.step + g; drawEditor();
});
function flSideTp() { const el = win.querySelector('.tpside'); if (!el) return; const tmp = document.createElement('div'); tmp.innerHTML = tpSide(); el.replaceWith(tmp.firstElementChild); }
win.addEventListener('keydown', e => { if (e.key === 'Escape' && tpOn() && S.ed.tp === 'play') { e.preventDefault(); e.stopImmediatePropagation(); S.ed.tp = 'set'; S.msg = 'The trackpad is the pointer again: Fingers play takes it back'; render(); }
  if (tpOn() && S.ed.tpstep && (e.key === 'ArrowRight' || e.key === 'ArrowLeft') && S.focus === 'editor') { e.preventDefault(); e.stopImmediatePropagation(); const it = edItem(), g = edGrid(edGeo()), L = (it.b - it.a) * 4;
    TPD.step = clamp(TPD.step + (e.key === 'ArrowRight' ? g : -g), 0, L - g); drawEditor(); } }, true);
Object.assign(ACT2, {
  tpview: () => { S.ed.tp = S.ed.tp ? null : 'play'; S.msg = S.ed.tp ? 'The trackpad plays the drums: the pointer stays still until Esc' : 'The trackpad is the pointer again'; render(); },
  tpmode: v => { S.ed.tp = v; S.msg = v === 'set' ? 'Click a pad, then choose its drum' : 'Fingers play the pads'; render(); },
  tplay: v => { tpMap().lay = v; TPD.chosen = 0; TPD.flash = {}; S.msg = `Pads: ${tpLay()[1]}, kept with “${edMap()}”`; render(); },
  tpset: v => { const pads = tpPads(); pads[Math.min(TPD.chosen, pads.length - 1)] = v === '' ? null : +v; S.msg = `Pad ${TPD.chosen + 1} plays ${tpName(pads[TPD.chosen])}`; render(); },
  tpstep: v => { S.ed.tpstep = v === '1'; TPD.step = 0; S.msg = S.ed.tpstep ? 'Step input: fingers down together are one step; letting go of every one moves on; ← → move it' : 'Step input off'; render(); },
});
const resetExtrasTp = resetExtras;
resetExtras = () => { resetExtrasTp(); S.ed.tp = null; S.ed.tpstep = false; TPD.step = 0; TPD.last = ''; if (TPD.saved) { TPD.saved[0].notes = TPD.saved[1]; TPD.saved = null; } };
CMDS.push({ n: 'Play drums on the trackpad', id: 'trackpad.view', k: '', alias: 'trackpad, pads, finger drumming, drum pads, beat',
  f: () => { if (!byId(S.ed.tid).drum) DEMOS.drums(); S.ed.tp = 'play'; S.msg = 'The trackpad plays the drums: the pointer stays still until Esc'; render(); } });
Object.assign(DEMOS, {
  trackpad1: () => { DEMOS.drums(); S.ed.tp = 'play'; S.msg = 'Trackpad drums: press a pad (a finger), harder in its middle'; },
  trackpad2: () => { DEMOS.drums(); S.ed.tp = 'play'; S.ed.tpstep = true; tpMap().lay = '3c'; const it = edItem(); TPD.saved = [it, notesOf('drums', it)]; it.notes = []; TPD.step = 0; S.msg = 'Step input on 3 columns: each hit goes in at the cursor, letting go moves on'; },
  trackpad3: () => { DEMOS.drums(); S.ed.tp = 'set'; tpMap().lay = '3x4'; TPD.chosen = 10; S.msg = 'Set pads: pad 11 plays nothing yet; choose its drum'; },
});
