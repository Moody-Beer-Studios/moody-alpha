'use strict';
const IC = {
  select: '<path d="M4.5 2.5v10.5l2.8-2.8 2 4.3 1.6-.8-2-4.2h4z"/>',
  comment: '<path d="M2.5 3h11v7.5H7.5L4.5 13v-2.5h-2z"/>',
  range: '<path d="M4.5 3H2.5v10h2M11.5 3h2v10h-2"/><path d="M6 8h4"/>',
  split: '<circle cx="4.5" cy="11.5" r="2"/><circle cx="11.5" cy="11.5" r="2"/><path d="M5.8 9.9L11 2.5M10.2 9.9L5 2.5"/>',
  glue: '<rect x="1.5" y="5" width="5.5" height="6" rx="1"/><rect x="9" y="5" width="5.5" height="6" rx="1"/><path d="M6.5 8h3"/>',
  erase: '<path d="M9.5 2.5l4 4-6.5 6.5H4l-1.5-1.5z"/><path d="M6 6l4 4M7.5 13.5h6"/>',
  mutetool: '<rect x="2" y="5" width="12" height="6" rx="1"/><path d="M3 13.5L13 2.5"/>',
  draw: '<path d="M11 2.5l2.5 2.5L5.5 13H3v-2.5z"/><path d="M9.5 4l2.5 2.5"/>',
  stretch: '<path d="M1.5 8h13M1.5 8L4 5.5M1.5 8L4 10.5M14.5 8L12 5.5M14.5 8L12 10.5"/>',
  listen: '<path d="M3 10.5V8a5 5 0 0110 0v2.5"/><rect x="2.5" y="9.5" width="2.5" height="4" rx="1"/><rect x="11" y="9.5" width="2.5" height="4" rx="1"/>',
  prev: '<path d="M3.5 3v10"/><path class="f" d="M13 3.2L5.5 8l7.5 4.8z"/>',
  next: '<path d="M12.5 3v10"/><path class="f" d="M3 3.2L10.5 8 3 12.8z"/>',
  stop: '<rect class="f" x="4" y="4" width="8" height="8" rx="1.2"/>',
  play: '<path class="f" d="M5 3.2v9.6L12.8 8z"/>',
  record: '<circle class="f" cx="8" cy="8" r="4.6"/>',
  loop: '<path d="M2.5 9.5V7A2.5 2.5 0 015 4.5h7.5"/><path d="M10.5 2.5l2 2-2 2"/><path d="M13.5 6.5V9a2.5 2.5 0 01-2.5 2.5H3.5"/><path d="M5.5 13.5l-2-2 2-2"/>',
  preroll: '<path d="M1.5 8h8"/><path d="M7 5.5L9.5 8 7 10.5"/><path d="M12.5 3v10"/>',
  click: '<path d="M5.5 2.5h5l2.5 11h-10z"/><path d="M8 11l3.8-6.5"/><path d="M4.2 9.5h7.6" opacity=".4"/>',
  snap: '<path d="M3.5 2.5v5.5a4.5 4.5 0 009 0V2.5h-3V8a1.5 1.5 0 01-3 0V2.5z"/><path d="M3.5 5h3M9.5 5h3"/>',
  inspector: '<rect x="2" y="2.5" width="12" height="11" rx="1.5"/><path d="M6.5 2.5v11"/>',
  tracks: '<path d="M6 4h8M6 8h8M6 12h8"/><rect class="f" x="2" y="3" width="2" height="2" rx=".5"/><rect class="f" x="2" y="7" width="2" height="2" rx=".5"/><rect class="f" x="2" y="11" width="2" height="2" rx=".5"/>',
  mixer: '<path d="M4 2.5v11M8 2.5v11M12 2.5v11"/><rect class="f" x="2.5" y="8.5" width="3" height="2.2" rx=".6"/><rect class="f" x="6.5" y="4.5" width="3" height="2.2" rx=".6"/><rect class="f" x="10.5" y="9.5" width="3" height="2.2" rx=".6"/>',
  editor: '<rect x="2" y="2.5" width="12" height="11" rx="1.2"/><path d="M5.5 2.5v6.5M8 2.5v6.5M10.5 2.5v6.5"/>',
  render: '<path d="M8 2.5v7.5"/><path d="M5 7l3 3 3-3"/><path d="M2.5 10.5v3h11v-3"/>',
  search: '<circle cx="7" cy="7" r="4.2"/><path d="M10.2 10.2l3.3 3.3"/>',
  freeze: '<path d="M8 1.8v12.4M2.6 4.9l10.8 6.2M2.6 11.1l10.8-6.2"/><path d="M6.5 2.8L8 4.2l1.5-1.4M6.5 13.2L8 11.8l1.5 1.4"/>',
  mono: '<circle cx="8" cy="8" r="4"/>',
  stereo: '<circle cx="6" cy="8" r="3.6"/><circle cx="10" cy="8" r="3.6"/>',
  lanes: '<rect x="2" y="2.5" width="12" height="3.5" rx=".8"/><rect x="2" y="7.5" width="12" height="2.5" rx=".8" opacity=".6"/><rect x="2" y="11.5" width="12" height="2.5" rx=".8" opacity=".35"/>',
  automation: '<path d="M2 11.5l3.5-4.5 3 2.5L14 4"/><circle class="f" cx="5.5" cy="7" r="1.2"/><circle class="f" cx="8.5" cy="9.5" r="1.2"/>',
  monitor: '<path d="M2.5 6h2.5L8.5 3v10L5 10H2.5z"/><path d="M11 5.5a3.5 3.5 0 010 5M12.8 3.8a6 6 0 010 8.4"/>',
  group: '<rect x="2" y="3" width="12" height="4" rx=".8"/><rect x="2" y="9" width="12" height="4" rx=".8"/><path d="M8 1.5v13" stroke-dasharray="1.5 1.5"/>',
  fx: '<path d="M6 2v3M10 2v3"/><path d="M4.5 5h7v2.5a3.5 3.5 0 01-7 0z"/><path d="M8 11v3"/>',
  instrument: '<rect x="1.5" y="3.5" width="13" height="9" rx="1"/><path d="M5.5 3.5v5.5M8 3.5v5.5M10.5 3.5v5.5"/>',
  open: '<rect x="2.5" y="4.5" width="9" height="9" rx="1"/><path d="M9 2.5h4.5V7M13.5 2.5L8 8"/>',
  eye: '<path d="M1.5 8S4 3.5 8 3.5 14.5 8 14.5 8 12 12.5 8 12.5 1.5 8 1.5 8z"/><circle cx="8" cy="8" r="2"/>',
  eyeoff: '<path d="M1.5 8S4 3.5 8 3.5 14.5 8 14.5 8 12 12.5 8 12.5 1.5 8 1.5 8z" opacity=".5"/><path d="M2.5 13.5l11-11"/>',
  gear: '<circle cx="8" cy="8" r="2.2"/><path d="M8 1.8v2M8 12.2v2M1.8 8h2M12.2 8h2M3.6 3.6L5 5M11 11l1.4 1.4M3.6 12.4L5 11M11 5l1.4-1.4"/>',
  power: '<path d="M8 2.5v5"/><path d="M4.8 4.6a4.6 4.6 0 106.4 0"/>',
  folder: '<path d="M2 4h4l1.5 1.5H14V12.5H2z"/>',
  wave: '<path d="M1.5 8h1.5l1.5-4 2 8 2-6 1.5 4 1-2h3.5"/>',
  midi: '<circle cx="8" cy="8" r="5.5"/><circle class="f" cx="5" cy="8" r=".8"/><circle class="f" cx="11" cy="8" r=".8"/><circle class="f" cx="8" cy="5" r=".8"/><circle class="f" cx="5.9" cy="5.9" r=".8"/><circle class="f" cx="10.1" cy="5.9" r=".8"/>',
  undo: '<path d="M5 4L2.5 6.5 5 9"/><path d="M2.5 6.5H10a3.5 3.5 0 010 7H7"/>',
  redo: '<path d="M11 4l2.5 2.5L11 9"/><path d="M13.5 6.5H6a3.5 3.5 0 000 7h3"/>',
  mic: '<rect x="6" y="2" width="4" height="7.5" rx="2"/><path d="M3.5 7.5a4.5 4.5 0 009 0M8 12v2.5"/>',
  speaker: '<path d="M2.5 6h2.5L8.5 3v10L5 10H2.5z"/><path d="M11 5.5a3.5 3.5 0 010 5"/>',
  capture: '<circle cx="8" cy="8" r="5.5"/><path d="M8 5v3.2l2.2 1.4"/>',
  disk: '<rect x="2" y="4.5" width="12" height="7" rx="1.2"/><circle class="f" cx="11" cy="8" r=".9"/>',
  marker: '<path d="M4 2.5v11"/><path d="M4 3h7.5l-2 2.5 2 2.5H4"/>',
  key: '<path d="M6 12V3.5l7-1.5v8.5"/><circle cx="4.5" cy="12" r="1.6"/><circle cx="11.5" cy="10.5" r="1.6"/>',
  load: '<path d="M2 12.5a6 6 0 0112 0"/><path d="M8 12.5l3-4.5"/>',
  plus: '<path d="M8 3v10M3 8h10"/>',
  close: '<path d="M4 4l8 8M12 4l-8 8"/>',
  down: '<path d="M4 6l4 4 4-4"/>',
  right: '<path class="f" d="M5.5 3.5L11 8l-5.5 4.5z"/>',
  fdown: '<path class="f" d="M3.5 5.5L8 11l4.5-5.5z"/>',
  grip: '<circle class="f" cx="6" cy="4" r="1"/><circle class="f" cx="10" cy="4" r="1"/><circle class="f" cx="6" cy="8" r="1"/><circle class="f" cx="10" cy="8" r="1"/><circle class="f" cx="6" cy="12" r="1"/><circle class="f" cx="10" cy="12" r="1"/>',
  sel: '<path d="M2.5 8.5l3.5 3.5 7.5-8"/>',
  path: '<circle cx="3.5" cy="8" r="1.5"/><circle cx="12.5" cy="4" r="1.5"/><circle cx="12.5" cy="12" r="1.5"/><path d="M5 8h3l3-3.2M8 8l3 3.2"/>',
};
const ic = (n, cls = '') => `<svg class="ic ${cls}" viewBox="0 0 16 16" aria-hidden="true">${IC[n] || ''}</svg>`;
const esc = s => String(s).replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
const tip = (name, key = '', id = '') => `data-tip="${esc(name)}|${esc(key)}|${esc(id)}"`;
const T = [
  { id: 'click', name: 'Click', c: 0, kind: 'click', parent: null, vol: 0, pan: 0, fmt: 'mono', fx: [], sends: [], out: 'master' },
  { id: 'gtr', name: 'Guitars', c: 1, kind: 'folder', parent: null, open: true, group: true, vol: 0, pan: 0, fmt: 'stereo', input: 'in 1', fx: [{ n: 'Compressor', on: true }], sends: [], out: 'master' },
  { id: 'gl', name: 'Guitar Left', c: 2, kind: 'audio', parent: 'gtr', input: 'in 1', vol: 0, pan: -100, fmt: 'mono', fx: [{ n: 'Helix Native', on: true, plug: true }, { n: 'Tuner', on: true }], sends: [{ to: 'fx', lvl: -14 }], out: 'gtr', arm: true },
  { id: 'gr', name: 'Guitar Right', c: 3, kind: 'audio', parent: 'gtr', input: 'in 1', vol: 0, pan: 100, fmt: 'mono', fx: [{ n: 'Helix Native', on: true, plug: true }, { n: 'Gate', on: true }], sends: [{ to: 'fx', lvl: -14 }], out: 'gtr', arm: true, takes: 2 },
  { id: 'drums', name: 'EZdrummer 3', c: 4, kind: 'midi', parent: null, input: 'MIDI', inst: 'EZdrummer 3', vol: 0, pan: 0, fmt: 'stereo', fx: [{ n: 'EQ', on: true }], sends: [{ to: 'fx', lvl: -20 }], out: 'master' },
  { id: 'vox', name: 'Vocal', c: 0, kind: 'audio', parent: null, input: 'in 2', vol: -2.5, pan: 0, fmt: 'mono', fx: [{ n: 'EQ', on: true }, { n: 'Compressor', on: true }, { n: 'Delay', on: false }], sends: [{ to: 'fx', lvl: -9 }], out: 'master', auto: 'read' },
  { id: 'fx', name: 'FX', c: 5, kind: 'audio', parent: null, input: null, vol: -12, pan: 0, fmt: 'stereo', fx: [{ n: 'Reverb', on: true }], sends: [], out: 'master', frozen: false },
];
const GLANES = [['sections', 'Sections', 20], ['comments', 'Comments', 20], ['signature', 'Signature', 20], ['key', 'Key', 20], ['tempo', 'Tempo', 44]];
const SIGS = [[0, '4/4'], [18, '7/8'], [22, '4/4']], KEYS = [[0, 'E minor'], [18, 'G major']];
const TEMPOS = [[0, 120, 'step'], [18, 132, 'ramp'], [26, 140, 'step']];
const sigAt = b => (SIGS.filter(x => x[0] <= b).pop() || SIGS[0])[1];
const byId = id => T.find(t => t.id === id);
const children = id => T.filter(t => t.parent === id);
const tcol = (t) => `var(--t${t.c})`;
const BUILTIN_PARAMS = {
  Compressor: [['Threshold', '-18.0 dB', .55], ['Ratio', '4.0 : 1', .4], ['Attack', '10 ms', .3], ['Release', '120 ms', .45], ['Makeup', '+3.0 dB', .6]],
  Reverb: [['Size', '62 %', .62], ['Decay', '2.4 s', .5], ['Pre-delay', '18 ms', .2], ['Damping', '40 %', .4], ['Mix', '100 %', 1]],
  EQ: [['Low cut', '80 Hz', .2], ['Low', '+1.5 dB', .55], ['Mid', '-2.0 dB', .44], ['High', '+2.0 dB', .58]],
  Delay: [['Note', '1/8 D', .5], ['Time', '281 ms', .45], ['Feedback', '35 %', .35], ['Mix', '25 %', .25], ['Mode', 'Ping-pong', .5], ['Low cut', 'Off', 0], ['High cut', '6.00 kHz', .78]],
  Gate: [['Threshold', '−42.0 dB', .48], ['Hysteresis', '4.0 dB', .33], ['Range', '−80 dB', 0], ['Attack', '0.5 ms', .2], ['Hold', '30 ms', .45], ['Release', '120 ms', .4], ['Key high-pass', '120 Hz', .3], ['Key low-pass', 'Off', 1]],
  Saturator: [['Drive', '+12.0 dB', .33], ['Shape', 'Tape', 0], ['Tone', '−1.5 dB', .44], ['Auto gain', 'On', 1], ['Output', '0.0 dB', .67], ['Mix', '100 %', 1]],
  Tuner: [['Reference', '440.0 Hz', .5], ['Mute', 'Off', 0]],
};
function gatePicture(W, H) {
  const r = rng(7), lvl = [], gain = [], thr = -42, close = thr - 4, y = db => H - 14 - (db + 80) / 80 * (H - 20);
  let g = 0, held = 0, env = -80;
  for (let k = 0; k < 120; k++) { if (k % 40 === 3 || k % 40 === 23 || k % 40 === 31) env = -10 - r() * 8; env = Math.max(-68 - r() * 6, env - (k % 40 > 30 ? 8 : 3.2)); lvl.push(env + r() * 2);
    if (env > thr) { g = 1; held = 1; } else if (env < close && --held < 0) g = Math.max(0, g - .3); gain.push(g); }
  const x = k => k / 119 * W;
  const fill = `M0 ${H - 14} ` + lvl.map((d, k) => `L${x(k).toFixed(1)} ${y(d).toFixed(1)}`).join(' ') + ` L${W} ${H - 14} Z`;
  const open = gain.map((g, k) => g > 0 ? `<rect x="${x(k).toFixed(1)}" y="${H - 12}" width="${(W / 119 + .6).toFixed(1)}" height="5" fill="var(--meter)" opacity="${(.3 + .7 * g).toFixed(2)}"/>` : '').join('');
  const gl = 'M' + gain.map((g, k) => `${x(k).toFixed(1)} ${(6 + (1 - g) * (H - 26)).toFixed(1)}`).join(' L');
  return `<svg class="bipic" viewBox="0 0 ${W} ${H}"><path d="${fill}" fill="color-mix(in srgb, var(--faint) 45%, transparent)" stroke="var(--faint)"/>
    <line x1="0" x2="${W}" y1="${y(thr)}" y2="${y(thr)}" stroke="var(--accent)"/><line x1="0" x2="${W}" y1="${y(close)}" y2="${y(close)}" stroke="var(--accent)" stroke-dasharray="2 3" opacity=".7"/>
    <path d="${gl}" fill="none" stroke="var(--text)" stroke-width="1.4"/>${open}
    <text class="gt" x="${W - 4}" y="${y(thr) - 3}" text-anchor="end">−42</text><text class="gt" x="${W - 4}" y="${y(close) + 9}" text-anchor="end">−46</text><text class="gt" x="${W - 4}" y="12" text-anchor="end" style="fill:var(--meter)">Open</text></svg>`;
}
function delayPicture(W, H) {
  const mid = H / 2 - 4, ms = 281, fb = .35, span = 2000, x = t => 8 + t / span * (W - 16);
  const taps = [0, 1, 2, 3, 4, 5, 6].map(k => { const t = ms * (k + 1), a = .25 * fb ** k, h = Math.max(1.5, (mid - 8) * Math.sqrt(a / .25)), up = k % 2 === 0;
    return t > span ? '' : `<rect x="${(x(t) - 2).toFixed(1)}" y="${(up ? mid - h : mid).toFixed(1)}" width="4" height="${h.toFixed(1)}" rx="1" fill="var(--accent)" opacity="${(1 - k * .1).toFixed(2)}"/>`; }).join('');
  const ticks = [0, 500, 1000, 1500, 2000].map(t => `<line class="gl" x1="${x(t)}" x2="${x(t)}" y1="4" y2="${H - 16}" stroke-dasharray="${t ? '2 3' : ''}"/><text class="gt" x="${x(t)}" y="${H - 4}" text-anchor="middle">${t ? t / 1000 + ' s' : '0'}</text>`).join('');
  return `<svg class="bipic" viewBox="0 0 ${W} ${H}">${ticks}<line class="gl" x1="0" x2="${W}" y1="${mid}" y2="${mid}"/><rect x="${x(0) - 2}" y="${mid - (mid - 8)}" width="4" height="${(mid - 8) * 2}" rx="1" fill="var(--text)" opacity=".5"/>${taps}
    <text class="gt" x="${W - 4}" y="12" text-anchor="end">1/8 D · 281 ms</text><text class="gt" x="${W - 4}" y="${mid + 12}" text-anchor="end">L ↑ R ↓</text></svg>`;
}
function saturatorPicture(W, H) {
  const S2 = H - 16, ox = (W - S2) / 2, d = 10 ** (12 / 20), comp = .25 / Math.tanh(d * .25), f = v => Math.max(-1, Math.min(1, Math.tanh(d * v) * comp));
  const px = v => ox + (v + 1) / 2 * S2, py = v => 4 + (1 - (v + 1) / 2) * S2, peak = .45;
  const path = (a, b) => { let s = ''; for (let i = 0; i <= 60; i++) { const v = a + (b - a) * i / 60; s += (s ? 'L' : 'M') + px(v).toFixed(1) + ' ' + py(f(v)).toFixed(1); } return s; };
  return `<svg class="bipic" viewBox="0 0 ${W} ${H}"><rect x="${ox}" y="4" width="${S2}" height="${S2}" fill="none" stroke="var(--line)"/><line class="gl" x1="${ox}" y1="${4 + S2}" x2="${ox + S2}" y2="4" stroke-dasharray="2 3"/>
    <line class="gl" x1="${px(0)}" x2="${px(0)}" y1="4" y2="${4 + S2}"/><line class="gl" x1="${ox}" x2="${ox + S2}" y1="${py(0)}" y2="${py(0)}"/>
    <path d="${path(-1, 1)}" fill="none" stroke="var(--dim)" stroke-width="1.4"/><path d="${path(-peak, peak)}" fill="none" stroke="var(--text)" stroke-width="2"/>
    <circle cx="${px(peak)}" cy="${py(f(peak))}" r="3.5" fill="var(--accent)"/><text class="gt" x="${ox}" y="${H - 2}">in</text><text class="gt" x="${W - 4}" y="12" text-anchor="end">Tape</text><text class="gt" x="4" y="12">+12 dB</text></svg>`;
}
function tunerPicture(W, H) {
  const c = 4, cx = W / 2, x = ct => 10 + (ct + 50) / 100 * (W - 20), ok = Math.abs(c) <= 3, yb = 66;
  const ticks = [-50, -40, -30, -20, -10, 0, 10, 20, 30, 40, 50].map(ct => `<line x1="${x(ct)}" x2="${x(ct)}" y1="${yb - (ct % 50 ? (ct ? 4 : 8) : 8)}" y2="${yb}" stroke="var(--faint)"/>`).join('') +
    [-50, -25, 0, 25, 50].map(ct => `<text class="gt" x="${x(ct)}" y="${yb + 12}" text-anchor="middle">${ct > 0 ? '+' + ct : ct < 0 ? '−' + -ct : '0'}</text>`).join('');
  return `<svg class="bipic" viewBox="0 0 ${W} ${H}"><rect x="${x(-3)}" y="${yb - 10}" width="${x(3) - x(-3)}" height="10" fill="var(--meter)" opacity=".25"/>${ticks}
    <line x1="10" x2="${W - 10}" y1="${yb}" y2="${yb}" stroke="var(--line)"/><path d="M${x(c)} ${yb - 14} L${x(c) - 4} ${yb - 22} L${x(c) + 4} ${yb - 22} Z" fill="${ok ? 'var(--meter)' : 'var(--accent)'}"/><line x1="${x(c)}" x2="${x(c)}" y1="${yb - 14}" y2="${yb}" stroke="${ok ? 'var(--meter)' : 'var(--accent)'}" stroke-width="2"/>
    <text x="${cx}" y="36" text-anchor="middle" style="font:600 28px var(--f-ui);fill:var(--text)">E<tspan style="font-size:13px" dy="2">2</tspan></text>
    <text class="gt" x="10" y="14">+4 ct</text><text class="gt" x="${W - 10}" y="14" text-anchor="end">82.6 Hz</text><text class="gt" x="${cx}" y="${H - 6}" text-anchor="middle">E2 is 82.41 Hz at A = 440</text></svg>`;
}
const BAND_TYPES = { cut: 'Low cut', bell: 'Bell', shelf: 'High shelf' };
const eqBands = f => f.bands || (f.bands = [{ t: 'cut', f: 80, g: 0, q: .7 }, { t: 'bell', f: 220, g: 1.5, q: 1 }, { t: 'bell', f: 1800, g: -2, q: 1.4 }, { t: 'shelf', f: 7000, g: 2, q: .7 }]);
function eqGain(bands, hz) {
  return bands.reduce((s, b) => s + (b.t === 'cut' ? -10 * Math.log10(1 + (b.f / hz) ** 4) : b.t === 'shelf' ? b.g / (1 + (b.f / hz) ** 2) : b.g * Math.exp(-((Math.log2(hz / b.f)) ** 2) * 2 * b.q * b.q)), 0);
}
const hzX = (hz, W) => Math.log2(hz / 20) / Math.log2(1000) * W, xHz = (x, W) => 20 * 2 ** (x / W * Math.log2(1000));
const dbY = (db, H) => H / 2 - db / 24 * (H / 2 - 4), yDb = (y, H) => (H / 2 - y) / (H / 2 - 4) * 24;
function eqPath(bands, W, H) { let d = ''; for (let x = 0; x <= W; x += W / 90) d += (d ? 'L' : 'M') + x.toFixed(1) + ' ' + Math.max(1, Math.min(H - 1, dbY(eqGain(bands, xHz(x, W)), H))).toFixed(1); return d; }
const hzText = hz => hz >= 1000 ? (hz / 1000).toFixed(hz >= 10000 ? 0 : 1) + 'k' : Math.round(hz) + '';
function eqPicture(t, i) {
  const f = t.fx[i], bands = eqBands(f), W = 344, H = 130, col = k => `var(--t${k + 1})`;
  const grid = [100, 1000, 10000].map(hz => `<line class="gl" x1="${hzX(hz, W)}" x2="${hzX(hz, W)}" y1="0" y2="${H}"/><text class="gt" x="${hzX(hz, W) + 3}" y="${H - 4}">${hzText(hz)}</text>`).join('') +
    [12, 0, -12].map(db => `<line class="gl" x1="0" x2="${W}" y1="${dbY(db, H)}" y2="${dbY(db, H)}" ${db ? 'stroke-dasharray="2 3"' : ''}/>`).join('');
  const handles = bands.map((b, k) => `<g class="h" data-drag="eqh" data-t="${t.id}" data-v="${i}" data-b="${k}" ${tip(`Band ${k + 1} — drag; ⌥ or the wheel for Q`, '', 'fx.set_params')}><circle cx="${hzX(b.f, W)}" cy="${dbY(b.t === 'cut' ? 0 : b.g, H)}" r="7" fill="${col(k)}"/><text x="${hzX(b.f, W)}" y="${dbY(b.t === 'cut' ? 0 : b.g, H) + 3}" text-anchor="middle">${k + 1}</text></g>`).join('');
  return `<svg class="bipic" viewBox="0 0 ${W} ${H}" data-eqsvg>${grid}<path d="${eqPath(bands, W, H)}" fill="none" stroke="var(--accent)" stroke-width="1.6"/>${handles}</svg>`;
}
function builtinInner(t, i) {
  const f = t.fx[i];
  if (f.n === 'EQ') return eqPicture(t, i) + eqBands(f).map((b, k) => `<div class="brow"><b style="background:var(--t${k + 1})">${k + 1}</b><span>${BAND_TYPES[b.t]}</span><span class="v">${hzText(b.f)} Hz</span><span class="v">${b.t === 'cut' ? '12 dB/oct' : (b.g > 0 ? '+' : b.g < 0 ? '−' : '') + Math.abs(b.g).toFixed(1) + ' dB'}</span><span class="v">Q ${b.q.toFixed(2)}</span></div>`).join('') + `<div class="bihint">Every value is a row too; a click on one lets it be typed.</div>`;
  const W = 224, H = 110;
  let pic = '';
  if (f.n === 'Compressor') {
    const thr = -18, ratio = 4, sx = db => (db + 60) / 60 * W, sy = db => H - (db + 60) / 60 * H;
    pic = `<svg class="bipic" viewBox="0 0 ${W} ${H}"><line class="gl" x1="0" y1="${H}" x2="${W}" y2="0" stroke-dasharray="2 3"/><path d="M0 ${H} L${sx(thr)} ${sy(thr)} L${W} ${sy(thr + -thr / ratio)}" fill="none" stroke="var(--accent)" stroke-width="1.6"/><circle cx="${sx(-12)}" cy="${sy(thr + 6 / ratio)}" r="3.5" fill="var(--text)"/><text class="gt" x="4" y="12">GR −4.5 dB</text></svg>`;
  } else if (typeof REVERB_PICS !== 'undefined' && REVERB_PICS[f.n]) pic = REVERB_PICS[f.n](W, H, f);
  else if (f.n === 'Reverb') {
    pic = `<svg class="bipic" viewBox="0 0 ${W} ${H}"><path d="M14 ${H} L14 18 C70 30 140 70 ${W} ${H - 6}" fill="color-mix(in srgb, var(--accent) 22%, transparent)" stroke="var(--accent)"/><path d="M14 30 C50 50 90 90 150 ${H - 4}" fill="none" stroke="var(--dim)" stroke-dasharray="3 3"/><text class="gt" x="${W - 60}" y="12">lows · highs</text></svg>`;
  } else if (f.n === 'Delay') pic = delayPicture(W, H);
  else if (f.n === 'Gate') pic = gatePicture(W, H);
  else if (f.n === 'Saturator') pic = saturatorPicture(W, H);
  else if (f.n === 'Tuner') pic = tunerPicture(W, H);
  const rows = typeof REVERB_ROWS !== 'undefined' && REVERB_ROWS[f.n] ? reverbRows(f) : (BUILTIN_PARAMS[f.n] || []).map(([n, v, p]) => `<div class="param"><span>${n}</span><span class="v">${v}</span><div class="g" data-drag="param"><i style="width:${p * 100}%"></i></div></div>`).join('');
  return pic + rows;
}
const builtinWidth = f => f.n === 'EQ' ? 360 : f.n === 'Gate' || f.n === 'Tuner' ? 236 : ['Delay', 'Saturator'].includes(f.n) || (typeof REVERBS !== 'undefined' && REVERBS.includes(f.n)) ? 220 : 196;
function refreshBuiltin(tid, i) { win.querySelectorAll(`[data-bi="${tid}:${i}"]`).forEach(el => { el.innerHTML = builtinInner(byId(tid), i); }); }
const HP = {
  number: { name: 'Track number', icon: 'tracks' }, kind: { name: 'Content icon', icon: 'wave' },
  as_one: { name: 'Edit as one (folders)', icon: 'group' }, mute: { name: 'Mute', letter: 'M' }, solo: { name: 'Solo', letter: 'S' },
  arm: { name: 'Arm', letter: 'R' }, monitor: { name: 'Input monitoring', icon: 'monitor' },
  input: { name: 'Input', icon: 'mic' }, instrument: { name: 'Instrument', icon: 'instrument' }, fx: { name: 'Fx chain', icon: 'fx' },
  volume: { name: 'Volume', icon: 'mixer' }, pan: { name: 'Pan', icon: 'stereo' }, freeze: { name: 'Freeze', icon: 'freeze' },
  format: { name: 'Channel format', icon: 'mono' }, automation: { name: 'Automation mode', icon: 'automation' },
  output: { name: 'Output', icon: 'speaker' }, sends: { name: 'Sends', icon: 'path' },
};
const HPRESET = {
  record: { first: ['as_one', 'mute', 'solo', 'arm', '-number', '-kind', '-monitor'], second: ['input', 'freeze', 'instrument', 'fx', 'pan', 'format', 'automation', '-volume', '-output', '-sends'] },
  mix: { first: ['as_one', 'mute', 'solo', 'arm', '-number', '-kind', '-monitor'], second: ['instrument', 'fx', 'volume', 'pan', 'sends', 'automation', 'output', '-input', '-freeze', '-format'] },
  compact: { first: ['mute', 'solo', 'arm', '-as_one', '-number', '-kind', '-monitor'], second: ['-input', '-freeze', '-instrument', '-fx', '-volume', '-pan', '-format', '-automation', '-output', '-sends'] },
};
const TP = {
  tools: { name: 'Tools', icon: 'select' }, undo: { name: 'Undo and redo', icon: 'undo' },
  transport: { name: 'Transport', icon: 'play' }, loop: { name: 'Loop and pre-roll', icon: 'loop' }, position: { name: 'Position', icon: 'capture' },
  tempo: { name: 'Tempo and signature', icon: 'click' }, key: { name: 'Key', icon: 'key' }, click: { name: 'Click', icon: 'click' }, marker: { name: 'Add marker', icon: 'marker' },
  snap: { name: 'Snap', icon: 'snap' }, load: { name: 'DSP load', icon: 'load' }, left_zone: { name: 'Inspector and track list', icon: 'inspector' }, search: { name: 'Palette', icon: 'search' }, comments: { name: 'Show or hide comments', icon: 'comment' },
};
const TPRESET = { left: ['left_zone', '-undo'], centre: ['transport', 'loop', 'position', 'tempo', '-key', 'click', '-marker'], right: ['snap', 'comments', '-load', 'search'] };
const SP = {
  lower_zone: { name: 'The panels’ buttons', icon: 'mixer', shows: 'Mixer and editor: lit while shown, a dot while in a window of its own', click: 'Shows or hides the panel where it lives (⌘1, ⌘2)' },
  capture: { name: 'Capture', icon: 'capture', shows: 'How much the capture holds', click: 'Keeps it as a take (⇧R)' },
  input: { name: 'Input', icon: 'mic', shows: 'Input device and its level', click: 'Settings › Audio' },
  output: { name: 'Output', icon: 'speaker', shows: 'Output device and rate', click: 'Settings › Audio' },
  load: { name: 'DSP load', icon: 'load', shows: 'A bar and the percentage', click: 'What each track costs' },
  dropouts: { name: 'Dropouts', icon: 'close', shows: 'Count, only when there are any', click: 'Resets the count' },
  plugins: { name: 'Plug-ins loading', icon: 'fx', shows: '“2 of 5”, only while loading', click: 'Lists them' },
  disk: { name: 'Recording time left', icon: 'disk', shows: 'Hours left on the project disk', click: 'Reveals the folder' },
  selection: { name: 'Selection', icon: 'range', shows: 'Length of the selection or range', click: 'Types a length' },
  undo: { name: 'Last undo step', icon: 'undo', shows: 'Its name', click: 'Undo history' },
  midi: { name: 'MIDI in', icon: 'midi', shows: 'A dot that lights with notes', click: 'Settings › Audio' },
};
const SPRESET = { left: ['lower_zone'], right: ['dropouts', 'plugins', 'capture', 'undo', 'input', 'output', 'load', '-disk', '-selection', '-midi'] };
const MSEC = { eq: 'EQ thumbnail', fx: 'Fx', sends: 'Sends', output: 'Output', pan: 'Pan', buttons: 'Buttons' };
const MPRESET = {
  mix: { eq: true, fx: true, sends: true, output: true, pan: true, buttons: true },
  record: { eq: false, fx: true, sends: false, output: true, pan: true, buttons: true },
  compact: { eq: false, fx: false, sends: false, output: true, pan: true, buttons: true },
};
const parseList = l => l.map(x => x[0] === '-' ? { id: x.slice(1), on: false } : { id: x, on: true });
const buckets = p => Object.fromEntries(Object.entries(p).map(([k, v]) => [k, parseList(v)]));
const S = {
  tool: 'select', playing: false, recording: false, loop: true, preroll: true, click: true, snapOn: true, taps: [],
  pos: 18, playFrom: 18, bpm: 127, primaryBars: true, snap: '1/2',
  left: null, leftTab: 'inspector', lower: true, layout: 'record', mixerMode: 'shown', mixerWide: false,
  sel: new Set(['gl']), pathSel: new Set(['gl']), hidden: new Set(), mixHidden: new Set(), set: null,
  hpreset: 'record', header: buckets(HPRESET.record), top: buckets(TPRESET), status: buckets(SPRESET),
  mpreset: 'mix', msec: { ...MPRESET.mix }, morder: Object.keys(MSEC),
  plugwins: [], openParams: null, detail: null, glanes: { sections: true, signature: true, key: false, tempo: true }, glanesAll: null, viewStart: 0, filter: '', isec: {},
};
const SETS = [{ name: 'Show rig', ids: ['click', 'drums', 'fx'] }, { name: 'Guitars', ids: ['gtr', 'gl', 'gr'] }];
const levels = {}; T.forEach(t => levels[t.id] = { l: 0, r: 0, tl: 0 }); levels.master = { l: 0, r: 0 };
const win = document.getElementById('win');
let PXB = 30;
const LAW = [[-150, 0], [-60, .04], [-48, .1], [-36, .2], [-24, .34], [-12, .54], [-6, .66], [0, .78], [6, .9], [12, 1]];
function dbToPos(db) { for (let i = 1; i < LAW.length; i++) if (db <= LAW[i][0]) { const [a, pa] = LAW[i - 1], [b, pb] = LAW[i]; return pa + (pb - pa) * (db - a) / (b - a); } return 1; }
function posToDb(p) { p = Math.max(0, Math.min(1, p)); for (let i = 1; i < LAW.length; i++) if (p <= LAW[i][1]) { const [a, pa] = LAW[i - 1], [b, pb] = LAW[i]; return a + (b - a) * (p - pa) / (pb - pa); } return 12; }
const dbText = db => db <= -100 ? '-∞' : (db > 0 ? '+' : '') + db.toFixed(1);
const panText = p => Math.abs(p) < 1 ? 'C' : (p < 0 ? 'L' : 'R') + Math.round(Math.abs(p));
const isShown = t => !S.hidden.has(t.id) && (!t.parent || !S.hidden.has(t.parent));
function rowsShown() { const out = []; for (const t of T) { if (!isShown(t)) continue; if (t.parent) { const p = byId(t.parent); if (!p.open) continue; } out.push(t); } return out; }
const firstSel = () => T.find(t => S.sel.has(t.id)) || null;
const anySolo = () => T.some(t => t.solo);
const audible = t => !t.mute && (!anySolo() || t.solo || children(t.id).some(c => c.solo) || (t.parent && byId(t.parent).solo) || t.id === 'fx');
const rowH = () => S.hpreset === 'compact' ? 24 : 48;
const on = (bucket, id) => bucket.some(p => p.id === id && p.on);
function toast(msg) { const d = document.createElement('div'); d.className = 'toast'; d.textContent = msg; win.appendChild(d); setTimeout(() => d.remove(), 1800); }
function focusWin() { try { win.focus({ preventScroll: true }); } catch (e) { win.focus(); } }
