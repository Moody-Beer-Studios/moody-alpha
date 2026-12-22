// A small kit and a plucked string, for the demos that are played: off until the reader asks for it.
'use strict';

const SOUND = { on: false, ac: null, out: null, noise: null, last: 0 };
function soundOn(on) {
  SOUND.on = on; if (!on) return;
  if (!SOUND.ac) {
    const ac = SOUND.ac = new (window.AudioContext || window.webkitAudioContext)(); SOUND.out = ac.createDynamicsCompressor(); SOUND.out.connect(ac.destination);
    const n = SOUND.noise = ac.createBuffer(1, ac.sampleRate, ac.sampleRate), d = n.getChannelData(0); for (let i = 0; i < d.length; i++) d[i] = Math.random() * 2 - 1;
  }
  SOUND.ac.resume();
}
function tone(type, f0, f1, sweep, level, decay, freq) {
  const ac = SOUND.ac, t = ac.currentTime, o = ac.createOscillator(), g = ac.createGain();
  o.type = type; o.frequency.setValueAtTime(f0, t); o.frequency.exponentialRampToValueAtTime(f1, t + sweep);
  g.gain.setValueAtTime(level, t); g.gain.exponentialRampToValueAtTime(.0005, t + decay);
  let end = o; if (freq) { const lp = ac.createBiquadFilter(); lp.type = 'lowpass'; lp.frequency.setValueAtTime(freq, t); lp.frequency.exponentialRampToValueAtTime(freq / 5, t + decay); o.connect(lp); end = lp; }
  end.connect(g); g.connect(SOUND.out); o.start(t); o.stop(t + decay + .02);
}
function hiss(kind, freq, level, decay) {
  const ac = SOUND.ac, t = ac.currentTime, s = ac.createBufferSource(), f = ac.createBiquadFilter(), g = ac.createGain();
  s.buffer = SOUND.noise; f.type = kind; f.frequency.value = freq; g.gain.setValueAtTime(level, t); g.gain.exponentialRampToValueAtTime(.0005, t + decay);
  s.connect(f); f.connect(g); g.connect(SOUND.out); s.start(t, Math.random() * .5, decay + .02);
}
function drumSound(p, vel) {
  if (!SOUND.on) return; const v = (vel / 127) ** 1.6;
  if (p === 35 || p === 36) return tone('sine', 150, 48, .07, v * .9, .32);
  if (p === 38 || p === 40) { tone('triangle', 220, 160, .05, v * .35, .13); return hiss('highpass', 1700, v * .4, .16); }
  if (p === 37) return hiss('bandpass', 1900, v * .8, .04);
  if (p === 42 || p === 44) return hiss('highpass', 8000, v * .28, .05);
  if (p === 46) return hiss('highpass', 7500, v * .26, .3);
  if (p >= 49) return hiss('highpass', p === 51 ? 9000 : 5000, v * .3, p === 51 ? .5 : 1.1);
  tone('sine', (p - 30) * 13, (p - 30) * 8, .1, v * .6, .35);
}
const noteSound = (p, vel) => { if (!SOUND.on) return; const f = 440 * 2 ** ((p - 69) / 12); tone('triangle', f, f, .01, .05 + .13 * vel / 127, 1.1, f * 8); };
const noteOrDrum = (t, n) => t.drum ? drumSound(n.p, n.v) : noteSound(n.p, n.v);

// a pad pressed sounds; the mock's own synth stays out of it
tnSound = (ps, v) => { ps.forEach(p => noteSound(p, v)); return null; };
win.addEventListener('pointerdown', e => {
  const cv = e.target.closest && e.target.closest('#tppad'); if (!cv || S.ed.tp !== 'play') return;
  const r = cv.getBoundingClientRect(), G = tpGeo(r.width, r.height), mx = e.clientX - r.left, my = e.clientY - r.top, i = G.at(mx, my), p = tpPads()[i]; if (i < 0 || p == null) return;
  const c = G.cell(i); drumSound(p, clamp(127 - 80 * Math.hypot((mx - c.x - c.w / 2) / (c.w / 2), (my - c.y - c.h / 2) / (c.h / 2)), 30, 127));
}, true);

// what the playhead passed since the last frame, in the part the Editor shows
function heard() {
  const from = SOUND.last, to = S.pos; SOUND.last = to; if (!S.playing || !SOUND.on || to <= from || to - from > .3 || !vis('editor')) return;
  const t = byId(S.ed.tid); if (t.mute) return;
  (ITEMS[S.ed.tid] || []).forEach(it => { if (it.a < to && it.b > from) notesOf(S.ed.tid, it).forEach(n => { const at = it.a + n.s / 4; if (at >= from && at < to && !(n.fresh && n.fresh > performance.now() - 400)) noteOrDrum(t, n); }); });
}
