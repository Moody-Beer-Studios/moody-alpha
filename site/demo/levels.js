// The level meters: they follow the song's own parts, with the app's ballistics (up at once, down slowly, a line
// that holds the loudest of the last seconds). The mock's own meters jump about at random.
'use strict';

const FLOOR = -60, FALL = 14, RISE = 90, HOLD = 1.5; // dB, dB a second, dB a second, seconds
const HEAD = -9; // a part at full scale, so that the sum stays under 0 dB
const LV = {};
const quiet = () => Object.keys(LV).forEach(k => delete LV[k]);
const pow = db => 10 ** (db / 10), dbOf = p => Math.max(FLOOR, 10 * Math.log10(p || 1e-9));

// How loud an item is at a bar, 0 to 1.
function loudIn(tid, it, bar) {
  if (it.a > bar || it.b <= bar || it.mute || it.muted) return 0;
  let e = 0;
  if (it.notes) {
    for (const n of notesOf(tid, it)) {
      const since = (bar - it.a) * 4 - n.s; if (since < 0 || n.mute) continue;
      const drum = byId(tid).drum, hat = drum && (n.p === 42 || n.p === 49) ? .4 : 1;
      e = Math.max(e, n.v / 127 * hat * (drum ? Math.exp(-since * 2) : Math.exp(-since * .3 - Math.max(0, since - n.d) * 6)));
    }
  } else {
    const since = bar - it.a, left = it.b - bar;
    e = (it.k === 'voice' ? voiceAt : strumAt)(it.seed, srcAt(it, it.rev ? left : since) + (it.off || 0));
    if (it.fi && since < it.fi) e *= since / it.fi; if (it.fo && left < it.fo) e *= left / it.fo;
  }
  return e * 10 ** ((it.gain || 0) / 20);
}
function gainOf(t, bar) {
  const g = (AUTO[t.id] || []).find(a => a.name === 'Gain'), p = g && g.pts; if (!p || !p.length) return t.vol;
  if (bar <= p[0][0]) return p[0][1];
  for (let i = 1; i < p.length; i++) if (bar < p[i][0]) return p[i - 1][1] + (p[i][1] - p[i - 1][1]) * (bar - p[i - 1][0]) / (p[i][0] - p[i - 1][0]);
  return p[p.length - 1][1];
}
// The power of each channel of every track and the master, now.
function powers(clock) {
  const P = {}, bar = S.pos, room = [0, 0];
  const put = (t, l, r) => { const g = pow(gainOf(t, bar)), a = (t.pan + 100) / 200 * Math.PI / 2; P[t.id] = [l * g * Math.min(1, 2 * Math.cos(a) ** 2), r * g * Math.min(1, 2 * Math.sin(a) ** 2)]; };
  const own = T.filter(t => t.kind !== 'folder' && t.id !== 'fx');
  for (const t of own) {
    let e = 0;
    if (t.arm) e = S.recording ? voiceAt(31, clock / 2) : .02;
    else if (S.playing && audible(t)) {
      if (t.kind === 'click') e = .5 * Math.exp(-(bar * 4 % 1) * 5);
      else if (LANES[t.id]) { const c = (COMP[t.id] || []).find(c => c[0] <= bar && c[1] > bar); if (c && LANES[t.id][c[2]]) LANES[t.id][c[2]].items.forEach(it => { e = Math.max(e, loudIn(t.id, it, bar)); }); }
      else (ITEMS[t.id] || []).forEach(it => { e = Math.max(e, loudIn(t.id, it, bar)); });
    }
    const p = e * e * pow(HEAD); put(t, p, p);
    (t.sends || []).forEach(s => { if (s.to === 'fx') P[t.id].forEach((v, n) => { room[n] += v * pow(s.lvl + 6); }); });
  }
  const fx = byId('fx'); if (fx && audible(fx)) put(fx, ...room);
  for (const f of T.filter(t => t.kind === 'folder')) { const s = [0, 0]; children(f.id).forEach(c => (P[c.id] || s).forEach((v, n) => { s[n] += P[c.id] ? v : 0; })); audible(f) ? put(f, ...s) : P[f.id] = [0, 0]; }
  const m = P.master = [0, 0]; T.forEach(t => { if (!t.parent && !t.arm && P[t.id]) P[t.id].forEach((v, n) => { m[n] += v; }); });
  const M = S.monitor || {}, k = M.mute ? 0 : M.dim ? pow(-20) : 1, mid = (m[0] + m[1]) / 2;
  P.monitor = m.map(v => (M.mono ? mid : v) * k);
  return P;
}
function follow(L, p, dt, clock) {
  for (const n of [0, 1]) {
    const db = Math.min(0, dbOf(p[n]));
    L.db[n] = db > L.db[n] ? Math.min(db, Math.max(L.db[n], -36) + RISE * dt) : Math.max(db, L.db[n] - FALL * dt);
    if (L.db[n] >= L.hold[n]) { L.hold[n] = L.db[n]; L.at[n] = clock; }
    else if (clock - L.at[n] > HOLD) L.hold[n] = Math.max(L.db[n], L.hold[n] - FALL * dt);
  }
}
const along = db => db <= FLOOR ? 0 : dbToPos(db) * 100;
function drawLevels() {
  for (const id in LV) ['l', 'r'].forEach((ch, n) => {
    const v = along(LV[id].db[n]), h = along(LV[id].hold[n]);
    win.querySelectorAll(`[data-m${ch}="${id}"]`).forEach(b => {
      b.style.height = v + '%'; b.style.background = '';
      const u = b.nextElementSibling || b.after(document.createElement('u')) || b.nextElementSibling; u.style.bottom = `min(${h}%, 100% - 1px)`; u.hidden = !h; u.classList.toggle('hot', LV[id].hold[n] >= -6);
    });
    win.querySelectorAll(`[data-rail${ch}="${id}"]`).forEach(b => { b.style.width = v + '%'; });
    win.querySelectorAll(`[data-peak${ch}="${id}"]`).forEach(b => { b.style.left = `min(${h}%, 100% - 1px)`; b.style.opacity = h ? 1 : 0; });
  });
}

// After the mock's own frame, in the same frame, so that its random levels never show.
let clockWas = 0, load = 3;
const mockTick = tick;
tick = now => {
  const dt = Math.max(0, Math.min(.1, (now - clockWas) / 1000)), clock = now / 1000; clockWas = now;
  mockTick(now);
  const P = powers(clock);
  for (const id in P) follow(LV[id] = LV[id] || { db: [FLOOR, FLOOR], hold: [FLOOR, FLOOR], at: [0, 0] }, P[id], dt, clock);
  drawLevels();
  load += ((S.playing ? 21 + 2 * Math.sin(clock * .7) : 3) - load) * Math.min(1, dt * 3);
  ['#loadbar', '#loadbar2'].forEach(s => { const el = win.querySelector(s); if (el) el.style.width = load + '%'; });
  const lt = win.querySelector('#loadtxt'); if (lt) lt.textContent = Math.round(load) + '%';
};
