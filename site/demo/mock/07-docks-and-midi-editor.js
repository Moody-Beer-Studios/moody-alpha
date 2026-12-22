'use strict';
Object.assign(IC, {
  undock: '<rect x="2.5" y="6" width="7.5" height="7.5" rx="1"/><path d="M8.5 2.5h5v5"/><path d="M13.5 2.5L9 7"/>',
  dock: '<rect x="2.5" y="2.5" width="11" height="11" rx="1"/><path d="M2.5 9.5h11"/><path d="M8 4.2v3.2"/><path d="M6.6 6.2L8 7.6l1.4-1.4"/>',
});
const PANELS = [['mixer', 'Mixer', 'mixer', '⌘1', 'view.toggle_mixer'], ['editor', 'Editor', 'editor', '⌘2', 'view.toggle_editor']];
const PNAME = { mixer: 'Mixer', editor: 'Editor', arrangement: 'Arrangement' };
const TASKS = { render: ['Render', 1120, 452], media: ['Media files', 760, 400], arrangement: ['Arrangement', 340, 500], comments: ['Comments', 340, 520], props: ['Properties', 300, 540] };
const TASK0 = k => ({ x: k === 'arrangement' || k === 'comments' ? 916 : k === 'props' ? 930 : Math.round((1280 - TASKS[k][1]) / 2), y: k === 'render' ? 150 : k === 'arrangement' ? 92 : k === 'comments' ? 120 : k === 'props' ? 110 : 210 });
const OUT0 = { mixer: { x: 262, y: 92, w: 1000, h: 380 }, editor: { x: 300, y: 96, w: 940, h: 400 }, arrangement: { x: 916, y: 92, w: 340, h: 500 } };
const docked = k => S.lower && S.panel === k;
const vis = k => TASKS[k] ? !!S.task[k] : S.out[k] ? !!S.wopen[k] : docked(k);
function showPanel(k) { if (TASKS[k]) S.task[k] = S.task[k] || TASK0(k); else if (S.out[k]) S.wopen[k] = true; else { S.lower = true; S.panel = k; } }
function hidePanel(k) { if (TASKS[k]) S.task[k] = null; else if (S.out[k]) S.wopen[k] = false; else S.lower = false; }
function lowerButtons() { return `<span class="lz" data-piece="lower_zone">${PANELS.map(([k, n, i, key, id]) => `<button class="b ${vis(k) ? 'on' : ''} ${S.out[k] ? 'ow' : ''}" data-act="panel" data-v="${k}" ${tip(n + (S.out[k] ? ' — in a window of its own' : ''), key, id)}>${ic(i, 's12')}</button>`).join('')}</span>`; }
const panelHTML = k => k === 'mixer' ? renderMixer() : k === 'editor' ? renderEditor() : renderArr();
function headed(html, k, inWin) {
  const key = PANELS.find(p => p[0] === k)[3];
  const sw = '';
  const ctl = `<span class="pctl"><button class="b" data-act="${inWin ? 'attach' : 'detach'}" data-v="${k}" ${tip(inWin ? 'Back into the main window' : 'Into a window of its own — or drag this line out of the window', '', inWin ? 'view.dock_panel' : 'view.undock_panel')}>${ic(inWin ? 'dock' : 'undock', 's12')}</button>${inWin ? '' : `<button class="b" data-act="panel" data-v="${k}" ${tip('Close', key)}>${ic('close', 's12')}</button>`}</span>`;
  return html.replace(/<h5>[^<]*<\/h5>/, '').replace(/<div class="(mxbar|lhead)">/, m => m + sw).replace(/<\/div>\s*<div class="(mxbody|lbody)/, m => ctl + m);
}
function renderLower() {
  if (!S.lower || S.out[S.panel]) return '';
  return headed(panelHTML(S.panel), S.panel, false).replace('<div class="lower', `<div style="height:${S.lowerH}px" class="lower`).replace(/>/, `><div class="lgrip" data-drag="lgrip" ${tip('Drag to resize the lower zone — double click for its own height')}></div>`);
}
function renderSide() { return ''; }
function owin(id, title, f, w, h, body, cls) {
  const d = document.createElement('div'); d.className = 'owin ' + (cls || ''); d.dataset.ow = id; d.style.cssText = `left:${f.x}px;top:${f.y}px;width:${w}px;height:${h}px`;
  d.innerHTML = `<div class="ot"><span class="lights"><i data-act="owclose" data-v="${id}" ${tip('Close the window', '⌘W')}></i><i></i><i></i></span>Idea — ${title}<span class="where">a window of its own: drag it by this bar</span></div><div class="ob">${body}</div>`;
  win.appendChild(d);
}
function drawWindows() {
  PANELS.forEach(([k, n]) => { const f = S.out[k]; if (f && S.wopen[k]) owin(k, n, f, f.w, f.h, headed(panelHTML(k), k, true)); });
  Object.entries(TASKS).forEach(([k, [n, w, h]]) => { if (S.task[k]) owin(k, n, S.task[k], w, h, (k === 'render' ? renderRender() : k === 'media' ? renderMedia() : k === 'comments' ? renderComments() : k === 'props' ? renderProps() : renderArr().replace('<div class="lhead"></div>', '')).replace(/<h5>[^<]*<\/h5>/, ''), 'task'); });
}
win.addEventListener('pointerdown', e => { const t = e.target.closest && e.target.closest('.owin .ot'); if (!t || e.button || e.target.closest('[data-act]')) return; const el = t.parentElement, f = S.out[el.dataset.ow] || S.task[el.dataset.ow]; win.appendChild(el); drag = { kind: 'ow', f, el, x: e.clientX, y: e.clientY, ox: f.x, oy: f.y }; }, true);
window.addEventListener('pointermove', e => { if (!drag || drag.kind !== 'ow') return; drag.f.x = clamp(drag.ox + e.clientX - drag.x, -400, 1200); drag.f.y = clamp(drag.oy + e.clientY - drag.y, 28, 820); drag.el.style.left = drag.f.x + 'px'; drag.el.style.top = drag.f.y + 'px'; });
const sbt = (n, on, a, v = '', extra = '') => `<button class="sbt ${on ? 'on' : ''}" data-act="${a}" data-v="${esc(v)}" ${extra}>${n}</button>`;
function monitorStrip() { return `<div class="strip mon" style="--tc:var(--dim)">${['Dim', 'Mono', 'Swap', 'Mute'].map(n => `<button class="sbt" data-act="lit" ${tip(n + ' the monitors: what you hear, not what is rendered')}>${n}</button>`).join('')}<div class="slot add" ${tip('Monitor fx: room correction, a reference curve')}>+ fx</div><span style="flex:1"></span><div class="nm">Monitor</div></div>`; }
function arrChip() { const A = curArr(); if (!A) return ''; const n = arrFlat(A).length, at = S.playing && !S.loop && S.arrAt != null;
  return `<button class="b on" data-act="panelshow" data-v="arrangement" ${tip('Plays the arrangement “' + A.name + '” — click for its window', '⌘4', 'arrangement.panel')}>${ic('arr')}<span style="font-size:10.5px">${esc(A.name)}${at ? ` · ${S.arrAt + 1} of ${n}` : ''}</span></button>`; }
const ED = { RULER: 16, VEL: 48, GAP: 4, KEYS: 46, NAMES: 108 };
const NOTE = ['C', 'C♯', 'D', 'D♯', 'E', 'F', 'F♯', 'G', 'G♯', 'A', 'A♯', 'B'];
const SCALES = { Major: [0, 2, 4, 5, 7, 9, 11], Minor: [0, 2, 3, 5, 7, 8, 10], Dorian: [0, 2, 3, 5, 7, 9, 10], Phrygian: [0, 1, 3, 5, 7, 8, 10], Lydian: [0, 2, 4, 6, 7, 9, 11], Mixolydian: [0, 2, 4, 5, 7, 9, 10], Locrian: [0, 1, 3, 5, 6, 8, 10], 'Harmonic minor': [0, 2, 3, 5, 7, 8, 11], 'Melodic minor': [0, 2, 3, 5, 7, 9, 11], 'Major pentatonic': [0, 2, 4, 7, 9], 'Minor pentatonic': [0, 3, 5, 7, 10], Blues: [0, 3, 5, 6, 7, 10] };
const MAPS = { 'General MIDI': [[49, 'Crash 1'], [51, 'Ride 1'], [46, 'Open hi-hat'], [42, 'Closed hi-hat'], [50, 'High tom'], [47, 'Mid tom'], [45, 'Low tom'], [38, 'Snare'], [37, 'Side stick'], [36, 'Kick']], 'Studio kit': [[36, 'Kick'], [38, 'Snare top'], [37, 'Rim'], [42, 'Hat closed'], [46, 'Hat open'], [48, 'Rack tom'], [43, 'Floor tom'], [51, 'Ride'], [49, 'Crash']] };
let GM = MAPS['General MIDI'];
const edMap = () => S.ed.map || 'General MIDI';
function ownMap() { if (edMap() !== 'General MIDI') return; let n = 'General MIDI copy'; while (MAPS[n]) n += ' 2'; MAPS[n] = GM.map(r => [...r]); S.ed.map = n; GM = MAPS[n]; const b = win.querySelector('[data-act="edmap"]'); if (b) b.textContent = n + ' ▾'; S.msg = `General MIDI is built in: the change made “${n}”`; }
const CCN = { 1: 'Mod wheel', 2: 'Breath', 5: 'Portamento time', 7: 'Volume', 10: 'Pan', 11: 'Expression', 64: 'Sustain', 65: 'Portamento', 66: 'Sostenuto', 67: 'Soft pedal', 71: 'Resonance', 72: 'Release', 73: 'Attack', 74: 'Brightness', 91: 'Reverb send', 93: 'Chorus send' };
function laneInfo(k) { const nm = (S.ed.names || {})[k]; if (k === 'vel') return ['Velocity', '', 127]; if (k === 'bend') return [nm || 'Pitch bend', '', 16383]; if (k === 'pressure') return [nm || 'Pressure', '', 127];
  const n = +String(k).slice(2); return [nm || CCN[n] || 'CC ' + n, nm || CCN[n] ? 'CC ' + n : '', 127]; }
const EDL = new Proxy({}, { get: (_, k) => laneInfo(k) });
const edCh = () => { const it = edItem(); return (it && it.edch) || 0; };
const edOn = n => !edCh() || (n.ch || 1) === edCh();
const edLanes = () => S.ed.lanes || (S.ed.lanes = ['vel']);
function ctlOf(it, k) {
  if (!it.ctl) { const n = (it.b - it.a) * 4; it.ctl = { cc1: Array.from({ length: Math.min(12, Math.floor(n / 2)) }, (_, i) => ({ s: i * 2, v: Math.round(24 + 80 * Math.abs(Math.sin(i * .9 + it.seed))) })), bend: [{ s: 0, v: 8192 }, { s: 3, v: 11200 }, { s: 3.5, v: 8192 }] }; it.ctl.cc1.push({ s: 1, v: 110, ch: 2 }, { s: 5, v: 30, ch: 2 }); it.ctl.cc1.sort((p, q) => p.s - q.s); }
  return it.ctl[k] || (it.ctl[k] = []);
}
const laneKeys = it => { ctlOf(it, 'cc1'); const has = Object.keys(it.ctl).filter(k => it.ctl[k].length); return ['vel', ...new Set([...has, 'cc1', 'cc11', 'cc64', 'bend', 'pressure'])]; };
function fitText(x, s, w) { if (x.measureText(s).width <= w) return s; while (s.length > 1 && x.measureText(s + '…').width > w) s = s.slice(0, -1); return s + '…'; }
const edItem = () => (S.ed.au && S.ed.auItem) || (ITEMS[S.ed.tid] || [])[S.ed.i] || null;
const pname = p => NOTE[p % 12] + (Math.floor(p / 12) - 1);
const inKey = p => !S.ed.key || SCALES[S.ed.key.scale].includes((p - S.ed.key.root + 120) % 12);
const beatText = bt => `${Math.floor(bt / 4) + 1}.${Math.floor(bt % 4) + 1}.${Math.floor((bt % 1) * 4 + 1e-6) + 1}`;
const GRID_VALUES = [4, 2, 1, .5, .25, .125, .0625];
const TUPLETS = { 3: 'triplets', 5: 'quintuplets', 6: 'sextuplets', 7: 'septuplets', 9: 'nonuplets' };
const edG = () => S.ed.grid || (S.ed.grid = { v: 'auto', n: 1, m: 1 });
const tupletIn = n => { let m = 1; while (m * 2 < n) m *= 2; return m; };
function edGridBase(ppb) { const g = edG(); if (g.v !== 'auto') return g.v; let b = .0625; while (b * ppb * g.m / g.n < 12 && b < 4) b *= 2; return b; }
const edGrid = G => edGridBase(G ? G.ppb : 60) * edG().m / edG().n;
const valueText = b => b >= 4 ? '1/1' : '1/' + Math.round(4 / b);
function divText(short) { const { n, m } = edG(); if (n === 1) return ''; if (n === 2 && m === 3) return ' dotted';
  return m === tupletIn(n) && TUPLETS[n] ? ' ' + (short ? n + 's' : TUPLETS[n]) : ` · ${n}:${m}`; }
const gridText = G => { const g = edG(); return (g.v === 'auto' ? 'auto, ' : '') + valueText(edGridBase(G ? G.ppb : 60)) + divText(false); };
function renderEditor() {
  if (S.edClick) return renderClick();
  if (auOn() && !S.edWhy) return renderAuEd();
  const it = S.edWhy ? null : edItem(), t = it && byId(S.ed.tid), drum = t && t.drum, k = S.ed.key;
  const head = it ? `<span class="sub">${esc(it.label || 'MIDI')} · ${drum ? 'drum grid' : 'piano roll'}${it.mute ? ' · muted: M unmutes' : ''}</span><span style="flex:1"></span>
      <div class="grp seg">${sbt('Piano roll', !drum, 'edmode', '0', tip('Rows are pitches', '', 'track.set_drum_map'))}${sbt('Drum grid', drum, 'edmode', '1', tip('Rows are the drums of a map; hits have no length', '', 'track.set_drum_map'))}</div>
      ${drum ? sbt(esc(edMap()) + ' ▾', true, 'edmap', '', tip('The drum map of this track: choose one, make one, or change its rows in the grid', '', 'track.set_drum_map')) : sbt(k ? `Key: ${NOTE[k.root]} ${k.scale}` : 'Key: none', !!k, 'edkey', '', tip('The key in force at the playhead: its rows are lit, notes outside it are red', '', 'key.set'))}
      ${sbt((edCh() ? 'Channel ' + edCh() : 'All channels') + ' ▾', !!edCh(), 'edch', '', tip('The MIDI channel shown and edited: the others are faint and cannot be taken', '', 'editor.channel'))}
      ${sbt('Grid: ' + gridText(edGeo()) + ' ▾', edG().v !== 'auto' || edG().n !== 1, 'edgrid', '', tip('The grid notes are drawn, moved, nudged and quantized to: by hand, or following the zoom', '', 'editor.grid'))}
      ${sbt('Quantize', false, 'edq', '', tip('Quantize the selected notes, or all', 'Q', 'note.quantize'))}<div class="grp seg">${[100, 75, 50].map(q => sbt(q + '%', S.ed.q === q, 'edqs', q, tip('How far a quantize moves a note towards the grid'))).join('')}</div>`
    : `<span class="hint">${esc(S.edWhy || 'Select a MIDI item to edit its notes, or double-click one')}</span>`;
  return `<div class="lower" data-zone="editor"><div class="lhead"><h5>Editor</h5>${head}</div><div class="lbody">${it ? `<canvas id="edcv" data-act="edcv"></canvas>` : ''}</div></div>`;
}
function edGeo() {
  const cv = win.querySelector('#edcv'); if (!cv) return null; const it = edItem(); if (!it) return null;
  const t = byId(S.ed.tid), drum = !!t.drum, box = cv.parentElement, W = box.clientWidth, H = box.clientHeight, N = notesOf(S.ed.tid, it);
  const KW = drum ? ED.NAMES : ED.KEYS, rh = drum ? 18 : 10, gy = ED.RULER, LK = edLanes(), gh = H - ED.RULER - ED.GAP - ED.VEL * LK.length, vy = H - ED.VEL * LK.length, beats = (it.b - it.a) * 4, from = it.a * 4 - 1, ppb = clamp((W - KW) / (beats + 2), 16, 110);
  const top = Math.min(127, Math.max(...N.map(n => n.p), 40) + Math.max(3, Math.floor((gh / rh - (Math.max(...N.map(n => n.p), 40) - Math.min(...N.map(n => n.p), 40))) / 2)));
  return { cv, it, t, N, drum, W, H, KW, rh, gy, gh, vy, LK, laneAt: y => clamp(Math.floor((y - vy) / ED.VEL), 0, LK.length - 1), laneBot: i => vy + (i + 1) * ED.VEL, from, ppb, beats, s0: it.a * 4, bxb: bt => KW + (bt - from) * ppb, xb: px => from + (px - KW) / ppb,
    rowOf: p => drum ? GM.findIndex(g => g[0] === p) : top - p, pOf: row => drum ? (GM[row] || [])[0] : top - row, nrows: drum ? GM.length : Math.ceil(gh / rh) };
}
function drawEditor() {
  if (auOn() && !S.edWhy && !S.edClick) { const AG = auGeo(); if (AG) auDraw(AG); return; }
  const G = edGeo(); if (!G) return; const { cv, it, N, drum, W, H, KW, rh, gy, gh, vy, s0, bxb } = G, dpr = window.devicePixelRatio || 1;
  cv.width = W * dpr; cv.height = H * dpr; cv.style.width = W + 'px'; cv.style.height = H + 'px'; const x = cv.getContext('2d'); x.scale(dpr, dpr);
  const c = n => col('--' + n), bg = c('bg'), lane = c('lane'), text = c('text'), dim = c('dim'), faint = c('faint'), acc = c('accent'), armed = c('armed'), dark = c('bg') < '#8';
  x.fillStyle = bg; x.fillRect(0, 0, W, H);
  x.save(); x.beginPath(); x.rect(KW, gy, W - KW, gh); x.clip();
  for (let r = 0; r < G.nrows; r++) { const p = G.pOf(r), y = gy + r * rh; if (p == null) break;
    if (drum) { x.fillStyle = r % 2 ? lane : bg; x.fillRect(KW, y, W, rh); continue; }
    const black = [1, 3, 6, 8, 10].includes(p % 12), k = S.ed.key;
    x.fillStyle = k ? bg : (black ? bg : lane); x.fillRect(KW, y, W, rh);
    if (k && inKey(p)) { x.fillStyle = lane; x.fillRect(KW, y, W, rh); x.fillStyle = text; x.globalAlpha = .07; x.fillRect(KW, y, W, rh); x.globalAlpha = 1; }
    if (k && p % 12 === k.root) { x.fillStyle = acc; x.globalAlpha = .13; x.fillRect(KW, y, W, rh); x.globalAlpha = 1; }
    if (p % 12 === 0) { x.fillStyle = c('barline'); x.fillRect(KW, y + rh - 1, W, 1); } }
  { const g = edGrid(G);
    for (let bar = Math.floor(G.from / 4); bxb(bar * 4) < W; bar++) for (let k = 0, i = 0; k < 4 - 1e-6; k = ++i * g) { const bt = bar * 4 + k, beat = Math.abs(k - Math.round(k)) < 1e-6;
      if (!beat && g * G.ppb < 4) continue; x.fillStyle = k === 0 ? c('barline') : c('beatline'); x.globalAlpha = beat ? 1 : .7; x.fillRect(Math.round(bxb(bt)), gy, 1, gh); x.globalAlpha = 1; } }
  x.fillStyle = bg; x.globalAlpha = .6; x.fillRect(KW, gy, bxb(s0) - KW, gh); x.fillRect(bxb(s0 + G.beats), gy, W, gh); x.globalAlpha = 1;
  x.fillStyle = dim; x.fillRect(Math.round(bxb(s0)), gy, 1, gh); x.fillRect(Math.round(bxb(s0 + G.beats)), gy, 1, gh);
  const list = ITEMS[S.ed.tid], nb = [list[S.ed.i - 1], list[S.ed.i + 1]];
  nb.forEach(o => { if (!o) return; notesOf(S.ed.tid, o).forEach(n => { const r = G.rowOf(n.p); if (r < 0) return; x.fillStyle = acc; x.globalAlpha = .2; x.fillRect(bxb(o.a * 4 + n.s), gy + r * rh + 1, drum ? 6 : Math.max(3, n.d * G.ppb - 1), rh - 2); }); }); x.globalAlpha = 1;
  [...N].sort((p, q) => (edOn(p) ? 1 : 0) - (edOn(q) ? 1 : 0)).forEach(n => { const r = G.rowOf(n.p); if (r < 0) return; const on = edOn(n); if (!on && S.ed.ghosts === false) return; const nx = bxb(s0 + n.s), y = gy + r * rh, ink = !on ? dim : !drum && !inKey(n.p) ? armed : acc, a = on ? (.3 + .7 * n.v / 127) * (n.mute ? .35 : 1) : .28;
    x.fillStyle = ink; x.globalAlpha = a;
    if (drum) { const hh = 4 + (rh / 2 - 5) * n.v / 127; x.beginPath(); x.moveTo(nx, y + rh / 2 - hh); x.lineTo(nx + 5, y + rh / 2); x.lineTo(nx, y + rh / 2 + hh); x.lineTo(nx - 5, y + rh / 2); x.closePath(); x.fill(); x.globalAlpha = 1; if (n.sel) { x.strokeStyle = text; x.lineWidth = 1.5; x.stroke(); } return; }
    const w = Math.max(3, n.d * G.ppb - 1); x.beginPath(); x.roundRect(nx, y + 1, w, rh - 2, 2); x.fill(); x.globalAlpha = 1; if (!on) return; x.strokeStyle = n.sel ? text : bg; x.lineWidth = n.sel ? 1.5 : 1; x.globalAlpha = n.sel ? 1 : .6; x.stroke(); x.globalAlpha = 1; });
  if (drag && drag.G && drag.label) { x.font = '500 10px "JetBrains Mono", monospace'; const tw = x.measureText(drag.label).width + 10, lx = clamp(drag.lx + 12, KW, W - tw - 4), ly = clamp(drag.ly - 22, gy, gy + gh - 16); x.fillStyle = c('panel'); x.fillRect(lx, ly, tw, 16); x.strokeStyle = acc; x.lineWidth = 1; x.strokeRect(lx + .5, ly + .5, tw - 1, 15); x.fillStyle = text; x.fillText(drag.label, lx + 5, ly + 11.5); }
  const ph = bxb(S.pos * 4); if (ph > KW) { x.fillStyle = acc; x.fillRect(ph, gy, 1, gh); }
  x.restore();
  x.fillStyle = c('panel'); x.fillRect(0, 0, W, gy); x.font = '500 9.5px "JetBrains Mono", monospace';
  for (let bt = Math.ceil(G.from); bxb(bt) < W; bt++) { x.fillStyle = c('barline'); x.fillRect(Math.round(bxb(bt)), bt % 4 ? 11 : 3, 1, bt % 4 ? 5 : 13); if (bt % 4 === 0) { x.fillStyle = dim; x.fillText(String(bt / 4 + 1), bxb(bt) + 3, 10); } }
  [[s0, 1], [s0 + G.beats, -1]].forEach(([bt, d]) => { x.fillStyle = dim; x.fillRect(Math.round(bxb(bt)), 0, 1, gy); x.beginPath(); x.moveTo(bxb(bt), 10); x.lineTo(bxb(bt) + 6 * d, 10); x.lineTo(bxb(bt), 16); x.fill(); });
  for (let r = 0; r < G.nrows; r++) { const p = G.pOf(r), y = gy + r * rh; if (p == null || y > gy + gh) break;
    if (drum) { x.fillStyle = r % 2 ? lane : bg; x.fillRect(0, y, KW - 1, rh); x.fillStyle = N.some(n => n.p === p) ? text : dim; x.font = '500 10px Inter, sans-serif'; x.fillText(GM[r][1], 8, y + 12.5); continue; }
    const black = [1, 3, 6, 8, 10].includes(p % 12);
    x.fillStyle = dark ? '#cdcdcd' : '#fafafa'; x.fillRect(0, y, KW - 1, Math.min(rh, gy + gh - y)); if (black) { x.fillStyle = dark ? '#262626' : '#3c3c3c'; x.fillRect(0, y, KW - 15, rh); }
    if (p % 12 === 4 || p % 12 === 11) { x.fillStyle = '#0005'; x.fillRect(0, y, KW - 1, 1); }
    const root = S.ed.key && p % 12 === S.ed.key.root;
    if (p % 12 === 0 || root) { x.fillStyle = '#1b1d25'; x.font = '500 9px Inter, sans-serif'; x.fillText(pname(p), KW - 22, y + 8.5); }
    else if (S.ed.key && inKey(p)) { x.fillStyle = acc; x.beginPath(); x.arc(KW - 6, y + rh / 2, 2, 0, 7); x.fill(); } }
  x.fillStyle = c('line'); x.fillRect(KW - 1, 0, 1, H);
  G.LK.forEach((lk, li) => { const [ln, lsub, lmax] = EDL[lk], y0 = vy + li * ED.VEL, B = y0 + ED.VEL;
    x.fillStyle = c('groove'); x.fillRect(0, y0, W, ED.VEL); x.fillStyle = c('line'); x.fillRect(0, y0, W, 1);
    x.fillStyle = dim; x.font = '500 10px Inter, sans-serif'; x.fillText(fitText(x, ln, KW - 7), 5, y0 + 14); x.fillText('▾', KW - 12, y0 + 27);
    if (lsub) { x.fillStyle = faint; x.fillText(lsub, 5, y0 + 27); }
    if (lk !== 'vel') {
      const all = ctlOf(it, lk), E = all.filter(edOn), end = s0 + G.beats, yv = v => B - v / lmax * (ED.VEL - 8), base = lk === 'bend' ? yv(8192) : B;
      x.save(); x.beginPath(); x.rect(KW, y0 + 1, W - KW, ED.VEL - 1); x.clip();
      if (lk === 'bend') { x.fillStyle = faint; x.globalAlpha = .5; x.fillRect(KW, Math.round(base), W, 1); x.globalAlpha = 1; }
      if (edCh() && S.ed.ghosts !== false) { const O = all.filter(ev => !edOn(ev)); x.fillStyle = dim; x.globalAlpha = .35; O.forEach((ev, i) => { const x0 = bxb(s0 + ev.s), x1 = bxb(i + 1 < O.length ? s0 + O[i + 1].s : end); x.fillRect(x0, yv(ev.v) - .5, Math.max(1, x1 - x0), 1); }); x.globalAlpha = 1; }
      E.forEach((ev, i) => { const x0 = bxb(s0 + ev.s), x1 = bxb(i + 1 < E.length ? s0 + E[i + 1].s : end), y = yv(ev.v), w = Math.max(1, x1 - x0);
        x.fillStyle = acc; x.globalAlpha = .22; x.fillRect(x0, Math.min(y, base), w, Math.abs(base - y)); x.globalAlpha = .9; x.fillRect(x0, y - 1, w, 2); x.globalAlpha = 1;
        x.beginPath(); x.arc(x0, y, ev.sel ? 3.5 : 2.5, 0, 7); x.fillStyle = ev.sel ? text : acc; x.fill(); });
      if (!E.length) { x.fillStyle = faint; x.fillText(`No ${ln.toLowerCase()} ${edCh() ? 'on channel ' + edCh() : 'in this item'}: the Draw tool or an ⌥-drag draws it`, KW + 10, y0 + ED.VEL / 2 + 4); }
      x.restore(); return; }
    const any = N.some(n => n.sel), vh = v => v / 127 * (ED.VEL - 8);
    N.filter(edOn).sort((a, b) => (a.sel ? 1 : 0) - (b.sel ? 1 : 0)).forEach(n => { const nx = Math.round(bxb(s0 + n.s)); if (nx < KW) return;
      if (n.sel) { x.fillStyle = acc; x.fillRect(nx, B - vh(n.v), 3, vh(n.v)); x.fillStyle = text; x.fillRect(nx - 2.5, B - vh(n.v) - 1.5, 8, 3); }
      else { x.fillStyle = !drum && !inKey(n.p) ? armed : acc; x.globalAlpha = (.3 + .7 * n.v / 127) * (any ? .45 : 1); x.fillRect(nx, B - vh(n.v), 2, vh(n.v)); x.beginPath(); x.arc(nx + 1, B - vh(n.v), 2, 0, 7); x.fill(); x.globalAlpha = 1; } });
  });
}
function edEdge(G, n, mx) { if (G.drum) return null; const a = G.bxb(G.s0 + n.s), b = G.bxb(G.s0 + n.s + n.d); if (b - a < 12) return null; return b - mx <= 4 ? 'end' : mx - a <= 4 ? 'start' : null; }
function edHover(e, cv) { if (auOn()) return auHover(e, cv); const G = edGeo(); if (!G) return; const r = cv.getBoundingClientRect(), mx = e.clientX - r.left, my = e.clientY - r.top;
  let cur = 'default';
  if (my >= G.vy) cur = mx < G.KW ? 'pointer' : G.LK[G.laneAt(my)] === 'vel' ? 'ns-resize' : S.tool === 'draw' || e.altKey ? 'crosshair' : 'default'; else if (mx > G.KW && my > G.gy && !G.drum) { const p = G.pOf(Math.floor((my - G.gy) / G.rh)), rel = G.xb(mx) - G.s0, n = G.N.find(n => edOn(n) && n.p === p && rel >= n.s && rel < n.s + n.d); if (n) cur = edEdge(G, n, mx) ? 'ew-resize' : 'grab'; else if (S.tool === 'draw' || e.altKey) cur = 'crosshair'; }
  cv.style.cursor = cur; }
function edPress(mx, my, e) {
  if (auOn()) return auPress(mx, my, e);
  S.focus = 'editor'; const G = edGeo(); if (!G) return; const N = G.N, bt = G.xb(mx), grid = edGrid(G), tool = S.tool;
  const clear = () => N.forEach(n => n.sel = false);
  if (mx < G.KW && my >= G.vy) { const wr = win.getBoundingClientRect(), r = G.cv.getBoundingClientRect(), li = G.laneAt(my), cur = G.LK[li], keys = laneKeys(G.it).filter(k => k === cur || !G.LK.includes(k)), tk = '<span style="width:13px;display:inline-block"></span>';
    if (e.detail >= 2 && cur !== 'vel') { closeFloats(); return setMsg(`Type a name for ${EDL[cur][1] || EDL[cur][0]} on this track: Enter keeps it, an empty name gives the usual one back`); }
    menu(r.left - wr.left + 6, r.top - wr.top + G.vy + li * ED.VEL - 30 - 24 * (keys.length + 5), [{ h: 'This lane shows' }, ...keys.map(k => ({ n: (k === cur ? '✓ ' : tk) + EDL[k][0], k: [EDL[k][1], k !== 'vel' && ctlOf(G.it, k).length ? '•' : ''].filter(Boolean).join(' '), act: 'edlane', v: li + ':' + k })),
      { n: tk + 'Other controller…', act: 'edlaneother', v: li }, '-', { n: tk + 'Add a lane below', act: 'edlaneadd', v: li }, { n: tk + 'Rename…', act: 'edlanename', v: li }, { n: tk + 'Remove lane', act: 'edlanedel', v: li }]); return; }
  if (my >= G.vy && mx >= G.KW && G.LK[G.laneAt(my)] !== 'vel') { const li = G.laneAt(my), lk = G.LK[li], B = G.laneBot(li), E = ctlOf(G.it, lk), mxv = EDL[lk][2], val = y => clamp(Math.round((B - y) / (ED.VEL - 8) * mxv), 0, mxv), hit = E.find(ev => edOn(ev) && Math.abs(G.bxb(G.s0 + ev.s) - mx) < 6);
    if (tool === 'erase') { if (hit) { E.splice(E.indexOf(hit), 1); setMsg(`Deleted a ${EDL[lk][0].toLowerCase()} event`); } return drawEditor(); }
    if (tool === 'draw' || e.altKey) { E.forEach(ev => ev.sel = false); drag = { kind: 'ctldraw', G, E, lk, val, last: null }; edDrag(drag, e); return; }
    if (!e.shiftKey && !e.metaKey && !(hit && hit.sel)) E.forEach(ev => ev.sel = false);
    if (hit) { hit.sel = true; drag = { kind: 'ctl', G, E, lk, x: e.clientX, y: e.clientY, o: E.filter(ev => ev.sel).map(ev => [ev, ev.s, ev.v]), ev: hit, lx: mx, ly: my }; }
    return drawEditor(); }
  if (mx < G.KW) { if (my > G.gy && my < G.gy + G.gh) { const row = Math.floor((my - G.gy) / G.rh), p = G.pOf(row); if (p == null) return;
    if (G.drum) { if (e.detail >= 2) { setMsg(`Rename “${GM[row][1]}” in place: Enter keeps it, Esc leaves it`); return drawEditor(); } drag = { kind: 'drow', G, row, lx: mx, ly: my }; } if (!e.shiftKey && !e.metaKey) clear(); N.forEach(n => { if (n.p === p && edOn(n)) n.sel = true; }); setMsg(`Selected every ${G.drum ? GM[row][1] : pname(p)} and sounded it`); } return drawEditor(); }
  if (my < G.gy) { setPos(Math.round(bt / grid) * grid / 4); return drawEditor(); }
  if (my >= G.vy) { const n = N.filter(n => edOn(n) && Math.abs(G.bxb(G.s0 + n.s) - mx) < 6).sort((a, b) => (b.sel ? 1 : 0) - (a.sel ? 1 : 0))[0]; if (!n) return; if (!n.sel) { clear(); n.sel = true; } drag = { kind: 'vel', G, y: e.clientY, o: N.filter(q => q.sel).map(q => [q, q.v]), lx: mx, ly: G.gy + G.gh, alt: e.altKey }; return drawEditor(); }
  if (my >= G.gy + G.gh) return;
  const row = Math.floor((my - G.gy) / G.rh), p = G.pOf(row), rel = bt - G.s0; if (p == null) return;
  const at = q => q.p === p && (G.drum ? Math.abs(rel - q.s) * G.ppb < 7 : rel >= q.s && rel < q.s + q.d), n = N.find(q => edOn(q) && at(q)), ghost = !n && N.find(at);
  if (ghost && e.altKey) { G.it.edch = ghost.ch || 1; N.forEach(q => q.sel = false); S.msg = `Channel ${G.it.edch}: the others are faint`; return render(); }
  if (n) {
    if (tool === 'erase' || (tool === 'draw' && G.drum)) { N.splice(N.indexOf(n), 1); setMsg(G.drum ? 'Cleared a hit' : `Deleted ${pname(p)}`); return drawEditor(); }
    if (tool === 'mute') { n.mute = !n.mute; return drawEditor(); }
    if (tool === 'split') { if (G.drum) setMsg('hits have no length to split'); else { const at = Math.round(rel / grid) * grid; if (at > n.s && at < n.s + n.d) { N.push({ ...n, s: at, d: n.s + n.d - at, sel: false }); n.d = at - n.s; } } return drawEditor(); }
    if (e.metaKey && !e.shiftKey) n.sel = !n.sel; else if (e.shiftKey) n.sel = true; else if (!n.sel) { clear(); n.sel = true; }
    const edge = edEdge(G, n, mx);
    drag = { kind: edge === 'end' ? 'nresize' : edge === 'start' ? 'nstart' : 'nmove', G, n, x: e.clientX, y: e.clientY, lx: mx, ly: my, o: N.filter(q => q.sel).map(q => [q, q.s, q.p, q.d]) };
    return drawEditor();
  }
  if (tool === 'draw' || e.altKey) { const nn = { s: Math.floor(rel / grid) * grid, d: grid, p, v: 96, sel: true, ch: edCh() || 1 }; clear(); N.push(nn); setMsg(G.drum ? `Hit: ${GM[row][1]}` : `Note: ${pname(p)} · ${beatText(G.s0 + nn.s)}`); if (!G.drum) drag = { kind: 'nresize', G, n: nn, x: e.clientX, y: e.clientY, lx: mx, ly: my, o: [[nn, nn.s, nn.p, nn.d]] }; return drawEditor(); }
  clear(); drawEditor();
}
function edDrag(d, e) {
  if (d.au) return auDrag(d, e);
  const G = d.G, grid = edGrid(G), sn = v => e.metaKey ? v : Math.round(v / grid) * grid, r = G.cv.getBoundingClientRect(); d.lx = e.clientX - r.left; d.ly = e.clientY - r.top;
  if (d.kind === 'vel') { const dv = Math.round((d.y - e.clientY) * 127 / (ED.VEL - 8)); d.o.forEach(([q, v], i) => q.v = clamp(v + (d.alt ? Math.round(dv * (i / Math.max(1, d.o.length - 1) * 2 - 1)) : dv), 1, 127)); d.label = d.alt ? `Tilt ${dv >= 0 ? '+' : ''}${dv}` : `Velocity ${d.o[0][0].v}`; d.ly = G.gy + G.gh - 4; }
  if (d.kind === 'drow') { const to = clamp(Math.floor((d.ly - G.gy) / G.rh), 0, GM.length - 1); if (to !== d.row) { ownMap(); GM.splice(to, 0, GM.splice(d.row, 1)[0]); d.row = to; d.moved = true; } if (d.moved) { d.label = `${GM[d.row][1]} · row ${d.row + 1} of ${GM.length}`; d.lx = G.KW; G.cv.style.cursor = 'grabbing'; } }
  if (d.kind === 'ctl') { const mxv = EDL[d.lk][2], ds = sn((e.clientX - d.x) / G.ppb), dv = Math.round((d.y - e.clientY) / (ED.VEL - 8) * mxv * (e.shiftKey ? .2 : 1)); d.o.forEach(([ev, s, v]) => { ev.s = clamp(s + ds, 0, G.beats); ev.v = clamp(v + dv, 0, mxv); }); d.E.sort((p, q) => p.s - q.s); d.label = `${EDL[d.lk][0]} ${d.lk === 'bend' ? d.ev.v - 8192 : d.ev.v} · ${beatText(G.s0 + d.ev.s)}`; d.ly = G.gy + G.gh - 4; }
  if (d.kind === 'ctldraw') { const st = clamp(Math.round((G.xb(d.lx) - G.s0) / grid) * grid, 0, G.beats), v = d.val(d.ly), a = d.last == null ? st : Math.min(d.last, st), b = d.last == null ? st : Math.max(d.last, st);
    for (let s = a; s <= b + 1e-6; s += grid) { const i = d.E.findIndex(ev => edOn(ev) && Math.abs(ev.s - s) < 1e-6); if (i >= 0) d.E[i].v = v; else d.E.push({ s, v, ch: edCh() || 1 }); }
    d.E.sort((p, q) => p.s - q.s); d.last = st; d.label = `${EDL[d.lk][0]} ${d.lk === 'bend' ? v - 8192 : v}`; d.ly = G.gy + G.gh - 4; }
  if (d.kind === 'nmove') { const ds = sn((e.clientX - d.x) / G.ppb), dp = G.drum ? 0 : -Math.round((e.clientY - d.y) / G.rh); d.o.forEach(([q, s, p]) => { q.s = Math.max(0, s + ds); q.p = clamp(p + dp, 0, 127); }); d.label = `${G.drum ? (GM.find(g => g[0] === d.n.p) || [0, ''])[1] : pname(d.n.p)} · ${beatText(G.s0 + d.n.s)}`; G.cv.style.cursor = 'grabbing'; }
  if (d.kind === 'nstart') { const ds = sn((e.clientX - d.x) / G.ppb); d.o.forEach(([q, s, p, len]) => { q.s = Math.max(0, Math.min(s + len - grid, s + ds)); q.d = s + len - q.s; }); d.label = `${pname(d.n.p)} · ${beatText(G.s0 + d.n.s)}`; }
  if (d.kind === 'nresize') { const ds = sn((e.clientX - d.x) / G.ppb); d.o.forEach(([q, s, p, len]) => q.d = Math.max(grid, len + ds)); d.label = `${pname(d.n.p)} · ${d.n.d.toFixed(2)} beats`; }
  drawEditor();
}
function edKey(e, k) {
  const it = edItem(); if (!it || S.edWhy || auOn()) return false;
  if ((e.key === 'Backspace' || e.key === 'Delete') && edLanes().some(k => k !== 'vel' && ctlOf(it, k).some(ev => ev.sel))) { edLanes().forEach(k => { if (k !== 'vel') it.ctl[k] = ctlOf(it, k).filter(ev => !ev.sel); }); setMsg('Deleted the selected controller events'); drawEditor(); return true; }
  const N = notesOf(S.ed.tid, it), sel = N.filter(n => n.sel); if (!sel.length && k !== 'q' && !(e.metaKey && k === 'a')) return false;
  const big = e.shiftKey;
  if (e.metaKey && k === 'a') N.forEach(n => n.sel = edOn(n));
  else if (e.key === 'ArrowUp' || e.key === 'ArrowDown') { const d = e.key === 'ArrowUp' ? 1 : -1; if (e.altKey) sel.forEach(n => n.v = clamp(n.v + d * (big ? 10 : 1), 1, 127)); else sel.forEach(n => n.p = clamp(n.p + d * (big ? 12 : 1), 0, 127)); setMsg(e.altKey ? `Velocity ${sel[0].v}` : `Pitch: ${pname(sel[0].p)}`); }
  else if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') { const d = (e.key === 'ArrowRight' ? 1 : -1) * (big ? 4 : e.metaKey ? 1 / 32 : edGrid(edGeo())); sel.forEach(n => n.s = Math.max(0, n.s + d)); }
  else if (e.key === 'Backspace' || e.key === 'Delete') { sel.forEach(n => N.splice(N.indexOf(n), 1)); setMsg(`Deleted ${sel.length} note${sel.length > 1 ? 's' : ''}`); }
  else if (k === 'm') sel.forEach(n => n.mute = !n.mute);
  else if (k === 'q') { (sel.length ? sel : N).forEach(n => { const q = edGrid(edGeo()), g = Math.round(n.s / q) * q; n.s += (g - n.s) * S.ed.q / 100; }); setMsg(`Quantized ${sel.length || N.length} notes to ${gridText(edGeo())} by ${S.ed.q}%`); }
  else return false;
  drawEditor(); drawLanes(); return true;
}
