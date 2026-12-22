// The song in the docs' live windows: the names, the parts and what their waveforms look like. song() puts
// everything back, which is how a demo starts and starts again.
'use strict';

Object.assign(S.status, buckets({ left: [], right: ['output', 'load'] }));
S.top = buckets({ left: ['left_zone'], centre: ['transport', 'loop', 'position', 'tempo', 'click'], right: ['snap', 'search'] });
LAYOUTS.record.lower = null;

const BARS = 16;
const put = (o, v) => { Object.keys(o).forEach(k => delete o[k]); Object.assign(o, v); };
const fill = (a, v) => { a.length = 0; a.push(...v); };
const aud = (a, b, label, seed, k = 'strum', o = {}) => mk(a, b, label, seed, { k, ...o });

// Drums: a beat two bars long, with a fill at the end of every eighth bar.
function beatOf(bar) {
  const out = [], hit = (s, p, v) => out.push({ s, d: .25, p, v });
  for (let b = 0; b < 2; b++) {
    const o = b * 4;
    for (let e = 0; e < 8; e++) hit(o + e / 2, 42, e % 2 ? 62 : 92);
    hit(o, 36, 114); hit(o + 2.5, 36, 100); if (b) hit(o + 1.5, 36, 84);
    hit(o + 1, 38, 106); hit(o + 3, 38, 110);
  }
  if (bar % 8 === 6) { hit(7.25, 45, 96); hit(7.5, 45, 104); hit(7.75, 41, 114); }
  if (bar % 8 === 0) hit(0, 49, 112);
  return out;
}
// Keys: a chord a bar, in E minor.
const CHORDS = [[52, 55, 59, 64], [48, 55, 60, 64], [55, 59, 62, 67], [50, 57, 62, 66]];
const keysOf = bars => Array.from({ length: bars }, (_, i) => CHORDS[i % 4].map(p => ({ s: i * 4, d: 3.5, p, v: 84 + (p % 5) * 5, ch: 1 }))).flat();

function song() {
  const set = (id, o) => Object.assign(byId(id), { mute: false, solo: false, arm: false, mon: false, frozen: false, fxoff: false, auto: null, pan: 0, sends: [] }, o);
  set('click', { vol: 0 });
  set('gtr', { name: 'Guitars', vol: 0, open: true, group: false, input: null, fx: [{ n: 'Compressor', on: true }] });
  set('gl', { name: 'Guitar L', vol: -1.5, pan: -70, c: 1, fx: [{ n: 'Overdrive', on: true }, { n: 'EQ', on: true }], sends: [{ to: 'fx', lvl: -14 }] });
  set('gr', { name: 'Guitar R', vol: -1.5, pan: 70, c: 1, fx: [{ n: 'Overdrive', on: true }], sends: [{ to: 'fx', lvl: -14 }] });
  set('drums', { name: 'Drums', vol: 0, c: 0, inst: 'Drum machine', fx: [{ n: 'Compressor', on: true }], drum: true });
  set('bass', { name: 'Keys', vol: -4, c: 4, inst: 'Piano', fx: [{ n: 'EQ', on: true }], sends: [{ to: 'fx', lvl: -10 }], drum: false });
  set('vox', { name: 'Vocal', vol: -2, c: 3, input: 'in 2', fx: [{ n: 'EQ', on: true }, { n: 'Compressor', on: true }, { n: 'Delay', on: true }], sends: [{ to: 'fx', lvl: -9 }] });
  set('fx', { name: 'Reverb', vol: -9, c: 5, fx: [{ n: 'Reverb', on: true }] });
  put(ITEMS, {
    gl: [aud(4, 16, 'Guitar L', 11, 'strum', { fo: .25 })],
    drums: Array.from({ length: 8 }, (_, i) => mk(i * 2, i * 2 + 2, 'Beat', 20 + i, { notes: beatOf(i * 2) })),
    bass: [mk(0, 8, 'Chords', 40, { notes: keysOf(8) }), mk(8, 16, 'Chords', 41, { notes: keysOf(8) })],
    vox: [aud(4, 8, 'Verse', 31, 'voice'), aud(8, 12, 'Chorus', 32, 'voice'), aud(12.5, 15.5, 'Outro', 33, 'voice')],
  });
  put(LANES, { gr: [
    { name: 'Take 1', c: 0, items: [aud(4, 16, '', 12)] },
    { name: 'Take 2', c: 2, items: [aud(8, 12, '', 13)] },
    { name: 'Take 3', c: 3, items: [aud(8, 12, '', 14)] },
  ] });
  put(COMP, { gr: [[4, 16, 0]] });
  put(AUTO, { vox: [{ name: 'Gain', unit: ' dB', min: -12, max: 6, def: -2, pts: [[4, -4], [7.5, -4], [8, 0], [12, 0], [12.5, -3], [15.5, -8]] }] });
  fill(SECTIONS, [{ id: 'intro', a: 0, b: 4, n: 'Intro', c: 0 }, { id: 'verse', a: 4, b: 8, n: 'Verse', c: 1 }, { id: 'chorus', a: 8, b: 12, n: 'Chorus', c: 2 }, { id: 'outro', a: 12, b: 16, n: 'Outro', c: 3 }]);
  fill(MARKERS, []); fill(ARRS, []); fill(CM, []); fill(SIGS, [[0, '4/4']]); fill(KEYS, [[0, 'E minor']]); fill(TEMPOS, [[0, 120, 'step']]);
  fill(SETS, [{ name: 'Guitars', ids: ['gtr', 'gl', 'gr'] }]);
  STRUM.saved = undefined; AE.saved = null; TPD.saved = null; TND.saved = null; PUNCH = null; drag = null;
  calm();
  Object.assign(S, { bpm: 120, pos: 0, playFrom: 0, viewStart: 0, playing: false, recording: false, _rec: false, recFrom: null, loop: false, click: false, range: null, snapOn: true, snap: '1/4',
    lower: false, sel: new Set(), pathSel: new Set(), jobs: [], rjobs: [], rplus: true, rtick: new Set(['master:song']), focus: 'timeline', msg: 'Ready', monitor: {}, hot: null, autoShown: false, transients: false });
  S.ed = { tid: 'bass', i: 0, key: { root: 4, scale: 'Minor' }, q: 100 };
  Object.keys(TPM).forEach(k => delete TPM[k]); Object.keys(TNM).forEach(k => delete TNM[k]);
  quiet();
}
const only = (...ids) => { S.hidden = new Set(T.filter(t => !ids.includes(t.id) && !(t.kind === 'folder' && ids.some(i => byId(i).parent === t.id))).map(t => t.id)); };

// ---------- a waveform that looks played: strums and sung lines, that stay with the audio when it is cut or stretched ----------
const srcAt = (it, local) => { // where in the recording a place in the item comes from
  if (it.warp && it.warp.length && it.wm) {
    const P = [[0, 0], ...it.wm, it.we]; let i = 1; while (i < P.length - 1 && local > P[i][0]) i++;
    const [o0, s0] = P[i - 1], [o1, s1] = P[i]; return s0 + (local - o0) * (s1 - s0) / (o1 - o0 || 1);
  }
  return local / (it.ratio || 1);
};
function strumAt(seed, x) { // an attack every eighth, some harder, some left out, each ringing on
  let e = 0; const n0 = Math.floor(x * 8 + 1e-6);
  for (let n = n0; n > n0 - 6; n--) {
    const r = hsh(seed, n), on = n % 8 === 0 ? 1 : n % 4 === 0 ? .85 : r > .4 ? .3 + r * .5 : 0; if (!on) continue;
    const dt = x - n / 8; if (dt < 0) continue; e = Math.max(e, on * Math.exp(-dt * 7));
  }
  return e * .95;
}
function voiceAt(seed, x) { // words, with a breath at the end of every line
  const line = x % 2; if (line > 1.62) return .02;
  const w = Math.floor(x * 4.5), f = x * 4.5 - w, r = hsh(seed, w); return r < .16 ? .05 : (.35 + r * .5) * Math.sin(Math.PI * Math.min(1, f * 1.15)) ** .7 || .03;
}
wave = (x, C, it, a, b, top, bot, c, alpha) => {
  const mid = (top + bot) / 2, amp = (bot - top) / 2, g = 10 ** ((it.gain || 0) / 20), X0 = Math.max(0, Math.round(C.bx(a))), X1 = Math.min(C.W, C.bx(b) - 1), f = it.k === 'voice' ? voiceAt : strumAt;
  x.fillStyle = c; x.globalAlpha = alpha;
  for (let px = X0; px < X1; px++) {
    const bar = S.viewStart + px / PXB, since = bar - it.a, left = it.b - bar, s = srcAt(it, it.rev ? left : since) + (it.off || 0);
    let env = f(it.seed, s) * (.72 + .28 * hsh(it.seed, Math.floor(s * 90))) * g;
    if (it.fi && since < it.fi) env *= since / it.fi; if (it.fo && left < it.fo) env *= left / it.fo;
    const h = Math.min(amp, amp * env); x.fillRect(px, mid - h, 1, h * 2 || 1);
  }
  x.globalAlpha = 1;
};
