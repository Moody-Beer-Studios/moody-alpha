// The hand in a live window: a pointer that does each step of a tour for real (it sends the mock the presses and
// keys a reader would), what it says about it, and handing over the moment the reader takes hold. The page around
// it (docs/live.js) has the words and the buttons; the two talk in messages.
'use strict';

const TOURS = {};
const PL = { tour: null, id: 0, state: 'idle', step: -1, fast: false, x: 0, y: 0, down: false, mods: {}, over: document.getElementById('over'), latch: {} };
const say = m => parent.postMessage({ moody: 'demo', ...m }, '*');
class Stop extends Error {}

PL.over.innerHTML = '<div class="ring"></div><div id="tap"></div><div id="ptr"><svg viewBox="0 0 26 26"></svg><div id="held"></div></div>';
const ptr = PL.over.querySelector('#ptr'), held = PL.over.querySelector('#held'), tapEl = PL.over.querySelector('#tap'), ring = PL.over.querySelector('.ring');
const SHAPE = {
  arrow: '<path d="M13 13v14l3.6-3.4 2.4 5.4 2.6-1.1-2.4-5.3h5z"/>',
  hand: '<path d="M10.6 21.5 7.4 17c-.8-1.2.7-2.5 1.8-1.5l1.6 1.6V8.6c0-1.6 2.4-1.6 2.4 0v4.2c0-1.4 2.2-1.4 2.2.1v.6c.1-1.2 2.1-1.1 2.1.2v.8c.1-1 1.9-.9 1.9.3v3.9c0 2.4-1 3.3-1.5 4.4h-6z"/>',
  grab: '<path d="M10 21.5 7 16.6c-.7-1.2.8-2.2 1.7-1.2l1.5 1.7V13c0-1.4 2.2-1.4 2.2 0v-.7c0-1.4 2.2-1.4 2.2 0v.6c0-1.2 2.1-1.2 2.1.2v.8c0-1 1.9-1 1.9.3v3.6c0 2.2-.8 2.6-1.3 3.7z"/>',
  ew: '<path d="M3 13l5-5v3.6h10V8l5 5-5 5v-3.6H8V18z"/>', ns: '<path d="M13 3l5 5h-3.6v10H18l-5 5-5-5h3.6V8H8z"/>',
  cross: '<path d="M12 4h2v8h8v2h-8v8h-2v-8H4v-2h8z"/>', cut: '<path d="M12 5h2v16h-2z"/>',
};
const shapeOf = c => ({ 'ew-resize': 'ew', 'ns-resize': 'ns', 'nwse-resize': 'ns', grab: 'hand', pointer: 'hand', grabbing: 'grab', crosshair: 'cross', 'vertical-text': 'cut' }[c] || 'arrow');
let shapeNow = '';
function drawPtr() {
  ptr.style.transform = `translate(${PL.x}px, ${PL.y}px)`; ptr.classList.toggle('down', PL.down);
  const el = document.elementFromPoint(PL.x, PL.y), s = PL.shape || (el && el.closest('canvas') ? shapeOf(getComputedStyle(el).cursor) : el && el.closest('[data-drag="hvol"]') ? 'ew' : el && el.closest('[data-drag="fader"], [data-drag="hpan"], [data-drag="pan"]') ? 'ns' : 'arrow'), t = PL.down && s === 'hand' ? 'grab' : s;
  if (t !== shapeNow) { shapeNow = t; ptr.querySelector('svg').innerHTML = SHAPE[t]; }
}
const GLYPH = { alt: '⌥', meta: '⌘', shift: '⇧', ctrl: '⌃' };
function drawHeld() { held.innerHTML = ['ctrl', 'alt', 'shift', 'meta'].filter(k => PL.mods[k]).map(k => `<span class="cap1">${GLYPH[k]}</span>`).join(''); }
const modsNow = () => ({ altKey: !!PL.mods.alt, metaKey: !!PL.mods.meta, shiftKey: !!PL.mods.shift, ctrlKey: !!PL.mods.ctrl });
function send(type, o = {}) {
  const x = o.x ?? PL.x, y = o.y ?? PL.y, el = (type === 'pointerdown' || type === 'pointermove' || type === 'dblclick') && document.elementFromPoint(x, y) || win;
  el.dispatchEvent(new (type === 'dblclick' ? MouseEvent : PointerEvent)(type, { bubbles: true, cancelable: true, composed: true, view: window, clientX: x, clientY: y, button: 0, buttons: type === 'pointerup' ? 0 : 1, detail: o.detail ?? 1, pointerType: 'mouse', isPrimary: true, ...modsNow() }));
}

// ---------- time, which stops while the tour is held or out of sight ----------
const ticks = [];
function frame(now) { const dt = Math.min(50, now - (frame.t || now)); frame.t = now; RATE = PL.sleep ? 0 : PL.state === 'playing' || PL.state === 'hands' || PL.state === 'done' ? PL.rate || 1 : 0; if (PL.state === 'playing') for (const f of ticks.splice(0)) f(dt); requestAnimationFrame(frame); }
requestAnimationFrame(frame);
const nextFrame = () => PL.fast ? Promise.resolve(16) : new Promise(r => ticks.push(r));

// ---------- what a step can do ----------
function handFor(id) {
  const live = () => { if (PL.id !== id) throw new Stop(); };
  const where = p => { const q = typeof p === 'function' ? p() : p; if (!q) throw new Error('nowhere to go'); return q; };
  const P = {
    async wait(ms) { let t = 0; while (t < ms) { t += await nextFrame(); live(); if (PL.fast) break; } },
    async until(f, most = 30000) { let t = 0; while (!f() && t < most) { t += PL.fast ? await new Promise(r => setTimeout(() => r(20), 4)) : await nextFrame(); live(); } },
    async to(p, ms) {
      const a = [PL.x, PL.y]; let q = where(p); ms = ms ?? clamp(Math.hypot(q[0] - a[0], q[1] - a[1]) * 1.7, 260, 850);
      ptr.classList.add('on'); let t = 0; const n = PL.fast ? 5 : 0; let i = 0;
      for (;;) { t = n ? ++i / n * ms : t + await nextFrame(); live(); if (!PL.down) q = where(p); const k = Math.min(1, t / ms), e = k < .5 ? 2 * k * k : 1 - (2 - 2 * k) ** 2 / 2;
        PL.x = a[0] + (q[0] - a[0]) * e; PL.y = a[1] + (q[1] - a[1]) * e; send('pointermove'); drawPtr(); if (!PL.fast) say({ x: PL.x }); if (k >= 1) break; }
    },
    async press(detail = 1) { PL.down = true; drawPtr(); send('pointerdown', { detail }); await P.wait(110); },
    async lift() { send('pointerup'); PL.down = false; drawPtr(); await P.settle(); await P.wait(160); },
    settle: () => new Promise(r => setTimeout(r, 0)).then(live), // the mock says what it did a moment after the release
    async click(p, ms) { await P.to(p, ms); await P.wait(140); await P.press(); await P.lift(); },
    async twice(p) { await P.to(p); await P.press(1); await P.lift(); await P.press(2); await P.lift(); },
    async drag(p, q, ms = 900) { if (p) await P.to(p); const to = where(q); await P.wait(180); await P.press(); await P.to(() => to, ms); await P.wait(160); await P.lift(); },
    async hold(...ks) { ks.forEach(k => PL.mods[k] = true); drawHeld(); ptr.classList.add('on'); send('pointermove'); await P.wait(420); },
    async free() { PL.mods = {}; drawHeld(); send('pointermove'); await P.wait(180); },
    async key(caps, key, o = {}) { // caps: what is written on the keys, shown large
      tapEl.innerHTML = caps.split(' ').map(c => `<span class="cap1">${c}</span>`).join(''); tapEl.classList.add('on'); await P.wait(220);
      (o.on || win).dispatchEvent(new KeyboardEvent('keydown', { key, code: o.code || (/^[a-z]$/i.test(key) ? 'Key' + key.toUpperCase() : key), bubbles: true, cancelable: true, altKey: !!o.alt, metaKey: !!o.meta, shiftKey: !!o.shift, ctrlKey: !!o.ctrl }));
      await P.settle(); await P.wait(560); tapEl.classList.remove('on');
    },
    async show(sel, ms = 2200) { // lights a part of the window
      const els = [...win.querySelectorAll(sel)], b = els.map(e => e.getBoundingClientRect()); if (!b.length) return; const x0 = Math.min(...b.map(r => r.left)), y0 = Math.min(...b.map(r => r.top)), x1 = Math.max(...b.map(r => r.right)), y1 = Math.max(...b.map(r => r.bottom));
      Object.assign(ring.style, { left: x0 + 1 + 'px', top: y0 + 1 + 'px', width: x1 - x0 - 2 + 'px', height: y1 - y0 - 2 + 'px' }); ring.classList.add('on'); ptr.classList.remove('on'); say({ x: (x0 + x1) / 2 }); await P.wait(ms); },
    dark() { ring.classList.remove('on'); },
    // fingers on the trackpad: which pad, how hard (0 to 1), how long it stays
    async finger(i, hard = .8, stay = 90, cv = '#tppad') {
      const r = win.querySelector(cv).getBoundingClientRect(), G = cv === '#tppad' ? tpGeo(r.width, r.height) : tnGeo(r.width, r.height), c = G.cell(i), k = (1 - hard) * .85;
      const x = r.left + c.x + c.w / 2 + c.w / 2 * k * .6, y = r.top + c.y + c.h / 2 + c.h / 2 * k * .8, d = 34 + 26 * hard, f = document.createElement('div');
      f.className = 'tipf near'; Object.assign(f.style, { left: x + 'px', top: y + 'px', width: d + 'px', height: d + 'px' }); PL.over.append(f);
      if (!PL.fast) { f.offsetWidth; } f.classList.add('down'); send('pointerdown', { x, y });
      const off = () => { f.classList.remove('down'); setTimeout(() => f.remove(), 160); };
      try { await P.wait(stay); } finally { off(); } live(); send('pointerup', { x, y });
    },
    at: { // places in the window, looked up when they are needed
      lane: (tid, bar, f = .6, kind = 'track', i = 0) => () => { const r = win.querySelector('#lanes').getBoundingClientRect(), q = (S._rows || []).find(q => q.t.id === tid && q.kind === kind && (q.i ?? 0) === i); return [r.left + (bar - S.viewStart) * PXB, r.top + q.y + q.h * f]; },
      ruler: (bar, y = 16) => () => { const r = win.querySelector('#globals').getBoundingClientRect(); return [r.left + bar * PXB, r.top + y]; },
      point: (tid, i, row = 0, k = 0) => () => { const r = win.querySelector('#lanes').getBoundingClientRect(), q = S._rows.find(q => q.t.id === tid && q.kind === 'auto' && q.i === row), pt = q.au.pts[i], n = q.au.pts[i + 1] || pt, b = pt[0] + (n[0] - pt[0]) * k, v = pt[1] + (n[1] - pt[1]) * k; return [r.left + b * PXB, r.top + aeGeo(q).vy(v)]; },
      value: (tid, bar, v, row = 0) => () => { const r = win.querySelector('#lanes').getBoundingClientRect(), q = S._rows.find(q => q.t.id === tid && q.kind === 'auto' && q.i === row); return [r.left + bar * PXB, r.top + aeGeo(q).vy(v)]; },
      box: (tid, k, row = 0) => () => { const r = win.querySelector('#lanes').getBoundingClientRect(), q = S._rows.find(q => q.t.id === tid && q.kind === 'auto' && q.i === row), h = aeBox(q).h[k]; return [r.left + h[0], r.top + h[1]]; },
      note: (beat, p, dx = 0) => () => { const G = edGeo(), r = G.cv.getBoundingClientRect(); return [r.left + G.bxb(G.s0 + beat) + dx, r.top + G.gy + (G.rowOf(p) + .5) * G.rh]; },
      vel: (beat, v) => () => { const G = edGeo(), r = G.cv.getBoundingClientRect(); return [r.left + G.bxb(G.s0 + beat) + 1, r.top + G.laneBot(0) - v / 127 * (ED.VEL - 8)]; },
      el: (sel, fx = .5, fy = .5, n = 0) => () => { const e = win.querySelectorAll(sel)[n]; if (!e) throw new Error('no ' + sel); const r = e.getBoundingClientRect(); return [r.left + r.width * fx, r.top + r.height * fy]; },
      by: (p, dx, dy) => () => { const q = where(p); return [q[0] + dx, q[1] + dy]; },
    },
  };
  return P;
}

// ---------- the tour ----------
function clean() { // lets go of everything the hand held
  if (PL.down) { PL.down = false; send('pointerup'); } if (TND.held) tnLift(); drag = null; TPD.down = null; PL.mods = {}; PL.rate = 1; PL.shape = null; drawHeld(); tapEl.classList.remove('on'); ring.classList.remove('on'); ptr.classList.remove('on', 'down'); PL.over.querySelectorAll('.tipf').forEach(f => f.remove()); ticks.length = 0;
}
function fit() { const t = PL.tour; if (!t) return; const w = innerWidth - 2 - (t.lower ? 0 : 248); PXB = Math.max(14, Math.floor(w / (t.bars || BARS + 1))); }
function begin() { clean(); song(); fit(); if (PL.tour.setup) PL.tour.setup(); render(); undoClear(); PL.x = innerWidth * .62; PL.y = innerHeight * .75; }
function state(s, more = {}) { PL.state = s; document.body.classList.toggle('hands', s === 'hands'); say({ state: s, step: PL.step, ...more }); }
async function play1(from = 0) {
  const id = ++PL.id, t = PL.tour; begin(); const P = handFor(id); PL.step = 0;
  try {
    for (let i = 0; i < t.steps.length; i++) {
      PL.fast = i < from; if (PL.fast) PL.rate = 40; else PL.rate = t.rate || 1;
      PL.step = i; if (!PL.fast) { state('playing'); await P.wait(i === from ? 700 : 350); }
      await t.steps[i][1](P); P.dark();
      if (!PL.fast) await P.wait(t.steps[i][2] ?? 1300);
    }
    clean(); state('done');
  } catch (e) { PL.fast = false; if (!(e instanceof Stop)) { console.error(e); clean(); state('hands'); } }
}
function takeOver() { if (PL.state === 'hands') return; PL.id++; PL.fast = false; clean(); if (S.recording || PUNCH) { S.playing = S.recording = false; PUNCH = null; } if (S.playing && !(PL.tour.keeps)) S.playing = false; render(); undoClear(); state('hands'); }

// ---------- the reader's own hands ----------
const own = e => e.isTrusted;
function keysDown(e) { // ⌘ is Ctrl off a Mac; the keys lit under the window count as held
  const L = PL.latch, set = (k, v) => { if (v !== e[k]) Object.defineProperty(e, k, { value: v }); };
  if (!MAC && e.ctrlKey) { set('metaKey', true); set('ctrlKey', false); }
  if (L.alt) set('altKey', true); if (L.meta) set('metaKey', true); if (L.shift) set('shiftKey', true); if (L.ctrl) set('ctrlKey', true);
}
window.addEventListener('pointerdown', e => {
  if (!own(e)) return; let again = false;
  if (PL.state !== 'hands') { if (e.pointerType !== 'mouse') { e.stopImmediatePropagation(); return; } takeOver(); again = true; }
  keysDown(e); undoNote(grab()); if (PL.tour.sound && !SOUND.ac && e.target.closest('#tppad, #tnpad')) { soundOn(true); say({ sound: true }); }
  if (again) { // taking over drew the window anew: the press goes to what is there now
    e.stopImmediatePropagation(); const el = document.elementFromPoint(e.clientX, e.clientY) || win;
    el.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, cancelable: true, composed: true, view: window, clientX: e.clientX, clientY: e.clientY, button: e.button, buttons: e.buttons, detail: e.detail, pointerId: e.pointerId, pointerType: e.pointerType, isPrimary: e.isPrimary, altKey: e.altKey, metaKey: e.metaKey, shiftKey: e.shiftKey, ctrlKey: e.ctrlKey }));
  }
}, true);
window.addEventListener('click', e => { if (own(e) && PL.state !== 'hands') { e.stopImmediatePropagation(); takeOver(); } }, true);
for (const k of ['pointermove', 'pointerup', 'pointerleave', 'mouseover']) window.addEventListener(k, e => { if (!own(e)) return; if (PL.state !== 'hands') e.stopImmediatePropagation(); else keysDown(e); }, true);
window.addEventListener('pointerup', e => { if (own(e) && PL.state === 'hands') setTimeout(() => undoNote(grab()), 30); });
window.addEventListener('pointercancel', () => { if (drag && PL.state === 'hands') { send('pointerup'); drag = null; } }, true);
window.addEventListener('keydown', e => { if (!own(e)) return; if (PL.state !== 'hands') { if (e.key === 'Tab') return; e.stopImmediatePropagation(); if (e.key === ' ' || e.key === 'Enter') { e.preventDefault(); takeOver(); } return; } keysDown(e); setTimeout(() => undoNote(grab()), 30); }, true);
window.addEventListener('wheel', e => { if (!(e.target.closest && e.target.closest('[data-drag="eqh"]'))) e.stopImmediatePropagation(); }, { capture: true, passive: true }); // the page scrolls
window.addEventListener('contextmenu', e => { if (PL.state !== 'hands') { e.preventDefault(); e.stopImmediatePropagation(); } }, true);
// the hand never takes the keyboard from the page
const focus0 = HTMLElement.prototype.focus; HTMLElement.prototype.focus = function () { if (PL.state === 'hands') focus0.call(this, { preventScroll: true }); };

// ---------- the page around the window ----------
window.addEventListener('message', e => {
  if (e.source !== parent || !e.data || e.data.moody !== 'page') return; const m = e.data;
  if (m.do === 'play') { if (PL.state === 'paused') state('playing'); else play1(0); }
  if (m.do === 'pause' && PL.state === 'playing') state('paused');
  if (m.do === 'step') play1(m.step);
  if (m.do === 'hands') takeOver();
  if (m.do === 'sound') soundOn(m.on);
  if (m.do === 'latch') PL.latch = m.keys;
  if (m.do === 'sleep') PL.sleep = m.on; // out of sight: a song that goes round stands still
});
let sized = innerWidth;
addEventListener('resize', () => { if (innerWidth === sized) return; sized = innerWidth; fit(); render(); });
function startUp() {
  const name = location.hash.slice(1), t = PL.tour = TOURS[name]; if (!t) return;
  (t.shows || 'no-top no-pinned').split(' ').filter(Boolean).forEach(c => document.body.classList.add(c)); if (t.lower) document.body.classList.add('only-lower', 'no-pinned', 'no-top');
  begin(); say({ ready: true, steps: t.steps.map(s => s[0]), yours: t.yours, sound: !!t.sound, keys: t.keys || [] });
}
