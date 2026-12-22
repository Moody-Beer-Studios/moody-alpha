'use strict';
document.head.insertAdjacentHTML('beforeend', `<style>
.rdone { display: grid; gap: 2px; padding: 3px 0 5px; border-bottom: 1px solid var(--line); }
.rwave { display: block; width: 100%; height: 26px; color: color-mix(in srgb, var(--accent) 70%, var(--dim)); background: var(--groove); border-radius: 3px; }
.rdone .rfile.mono { gap: 10px; font: 10px var(--f-mono); }
.rrow.rnote > div { color: var(--faint); font-size: 10.5px; }
</style>`);
const RSET_PLUS = [['Stem fx', ['On', 'Off']], ['Normalize', ['Off', 'Peak', 'Loudness']]];
const R_TARGET = { 1: ['−1.0 dBTP', 'the highest true peak'], 2: ['−14 LUFS', 'integrated loudness'] };
function rCols(name, tp) {
  let h = 0; for (const c of name) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  const rnd = () => (h = (h * 1103515245 + 12345) >>> 0) / 4294967296;
  const n = 120, kind = /drum|kick|snare/i.test(name) ? 'hits' : /Vocal/.test(name) ? 'phrases' : 'steady';
  const cols = [];
  for (let i = 0; i < n; i++) {
    const x = i / n, env = x < .04 ? x / .04 : x > .9 ? Math.max(0, (1 - x) / .1) : 1;
    const p = kind === 'hits' ? (i % 6 === 0 ? .95 : .35 + rnd() * .25) : kind === 'phrases' ? ((Math.floor(x * 9) % 3 === 2) ? .06 : .45 + rnd() * .35) : .5 + rnd() * .25;
    cols.push(p * env);
  }
  const top = Math.max(...cols), peak = Math.pow(10, tp / 20);
  return cols.map((p, i) => peak > 1 && i % 23 === 7 && p > .1 ? 1.05 : p / top * Math.min(peak, .97));
}
const rClips = (name, tp, upto = 1) => rCols(name, tp).map((p, i) => [p, i / 120]).filter(([p, x]) => p >= 1 && x < upto).map(([, x]) => x);
function rWave(name, tp, upto = 1) {
  const cols = rCols(name, tp), n = cols.length;
  const H = 26, mid = H / 2, w = 300 / n;
  const bars = cols.map((p, i) => { if (i / n >= upto) return ''; const a = Math.min(1, p) * mid; const clip = p >= 1;
    return `<rect x="${(i * w).toFixed(1)}" y="${(mid - a).toFixed(1)}" width="${(w * .8).toFixed(1)}" height="${Math.max(.6, 2 * a).toFixed(1)}" fill="${clip ? 'var(--clip)' : 'currentColor'}"/>` +
      (clip ? `<rect x="${(i * w - 1).toFixed(1)}" y="0" width="${(w * .8 + 2).toFixed(1)}" height="3" fill="var(--clip)"/>` : ''); }).join('');
  return `<svg class="rwave" viewBox="0 0 300 ${H}" preserveAspectRatio="none" aria-label="The file's waveform">${bars}<line x1="0" x2="300" y1="${mid}" y2="${mid}" stroke="currentColor" stroke-opacity=".25" stroke-width=".5"/>${upto < 1 ? `<line x1="${300 * upto}" x2="${300 * upto}" y1="0" y2="${H}" stroke="var(--text)" stroke-width="1"/>` : ''}</svg>`;
}
function rClipText(name, tp, upto, len = 214) {
  const c = rClips(name, tp, upto); if (!c.length) return '';
  const at = c.slice(0, 3).map(x => mss(x * len)).join(', ') + (c.length > 3 ? '…' : '');
  return `<span class="bad" title="Clipped where the waveform is red">${c.length} clip${c.length === 1 ? '' : 's'}: ${at}</span>`;
}
function renderRenderPlus() {
  const colsR = [['song', 'Song'], ['sel', 'Selection'], ...SECTIONS.map(s => ['sec:' + s.id, s.n, s.c]), ...ARRS.map(a => ['arr:' + a.id, a.name])];
  const rowsR = [['master', 'Master', null], ...T.filter(t => t.kind !== 'click').map(t => [t.id, t.name, t])];
  const cell = (r, c) => { const on = S.rtick.has(r + ':' + c); return `<td><button class="rtick ${on ? 'on' : ''}" data-act="rtick" data-v="${r}:${c}" ${tip(on ? 'One file' : 'Tick for a file')}>${on ? ic('sel', 's12') : ''}</button></td>`; };
  const names = renderNames(), ok = names.filter(n => !n.why).length;
  const stems = [...S.rtick].some(k => !k.startsWith('master:'));
  const matrix = `<table><thead><tr><th>Source</th>${colsR.map(([, n, c]) => `<th ${c != null ? `style="--sc:var(--t${c})"` : ''}>${esc(n)}<i></i></th>`).join('')}</tr></thead><tbody>${rowsR.map(([id, n, t]) => `<tr><td style="padding-left:${t && t.parent ? 18 : 6}px;${t && t.kind === 'folder' ? `background:color-mix(in srgb, var(--t${t.c}) 12%, transparent)` : ''}">${esc(n)}${t && t.kind === 'midi' ? '<small>MIDI</small>' : ''}</td>${colsR.map(([c]) => cell(id, c)).join('')}</tr>`).join('')}</tbody></table>`;
  const row = (n, opts) => `<div class="rrow"><span>${n}</span><div>${opts.map((o, i) => sbt(o, Math.min(S.rset[n] ?? 0, opts.length - 1) === i, 'rset', n + ':' + i)).join('')}</div></div>`;
  const nz = S.rset.Normalize ?? 0, fxOff = (S.rset['Stem fx'] ?? 0) === 1;
  const plus = row('Stem fx', RSET_PLUS[0][1]) +
    (fxOff ? `<div class="rrow rnote"><span></span><div>Each stem without its track’s fx; instruments, fader, pan and sends stay</div></div>` : '') +
    row('Normalize', RSET_PLUS[1][1]) +
    (nz ? `<div class="rrow"><span></span><div><span class="rfield" style="flex:none;width:74px">${R_TARGET[nz][0]}</span><span style="color:var(--faint)">${R_TARGET[nz][1]}</span></div></div>` +
      (stems ? `<div class="rrow"><span></span><div>${sbt('Each file', (S.rset.NormSet ?? 1) === 0, 'rset', 'NormSet:0', tip('Every file to the target by itself: the stems no longer add up to the mix'))}${sbt('Stems as a set', (S.rset.NormSet ?? 1) === 1, 'rset', 'NormSet:1', tip('One gain for every file of a range: the loudest meets the target, the stems still add up'))}</div></div>` : '') : '');
  const sets = rsetRows().map(([n, opts]) => row(n, opts)).join('') + plus +
    `<div class="rrow"><span>Tail</span><div>${sbt('Auto', true, 'lit')}<span class="rfield" style="flex:none;width:44px">2.0 s</span><span style="color:var(--faint)">from the fx</span></div></div>
     <div class="rrow"><span>Name</span><div><span class="rfield" ${tip('Tokens: {project} {source} {range} {date} {rate} {bits} {format} {n}')}>{project} - {source} - {range}</span></div></div>
     <div class="rrow"><span>Preset</span><div>${sbt('Load…', false, 'toast', 'Loads a render preset')}${sbt('Save as…', false, 'toast', 'Saves these settings as a preset')}</div></div>
     <button class="rgo" data-act="rgo" ${ok ? '' : 'aria-disabled="true"'}>Render ${ok} file${ok === 1 ? '' : 's'}</button>`;
  const job = j => {
    const clips = j.files.reduce((k, f) => k + rClips(f.n, f.tp, j.p >= 1 ? 1 : j.p).length, 0);
    const head = (j.p >= 1 ? `done in ${j.secs.toFixed(1)} s · ${j.speed}× real time` : `${Math.round(j.p * 100)} % · ${j.speed}× real time`) + (clips ? ` · <span class="bad">${clips} clip${clips === 1 ? '' : 's'}</span>` : '');
    const pass = j.p >= 1 ? 1 : j.p;
    const files = j.files.map(f => `<div class="rdone"><div class="rfile"><i class="dot"></i><span class="nm">${esc(f.n)}</span>${pass >= 1 ? '<a data-act="toast" data-v="Reveals the file in the Finder">Reveal</a>' : ''}</div>${rWave(f.n, f.tp, pass)}<div class="rfile mono">${pass >= 1 ? `<span>${f.lufs}</span><span class="${f.tp > 0 ? 'bad' : ''}">${f.tp > 0 ? '+' : '−'}${Math.abs(f.tp).toFixed(1)} dBTP</span>${f.norm ? `<span style="color:var(--faint)">${f.norm}</span>` : ''}${rClipText(f.n, f.tp, 1)}` : `<span style="color:var(--faint)">${mss(pass * 214)} of ${mss(214)}</span>${rClipText(f.n, f.tp, pass)}`}</div></div>`).join('');
    return `<div style="margin-top:6px;display:grid;gap:3px"><div class="rfile"><span class="nm" style="color:var(--dim)">Job ${j.id}</span><span>${head}</span>${j.p < 1 ? `<a data-act="rcancel" data-v="${j.id}">Cancel</a>` : ''}</div>${files}</div>`;
  };
  const out = `<div>Into <span style="color:var(--text)">~/Music/Moody/Idea/Renders</span></div>${names.map(n => `<div class="rfile"><span class="nm" style="color:${n.why ? 'var(--armed)' : ''}">${esc(n.name)}</span>${n.why ? `<span style="color:var(--armed)">${n.why}</span>` : ''}</div>`).join('')}
    ${S.rjobs.slice().reverse().map(job).join('')}`;
  return `<div class="lower" data-zone="renderpanel"><div class="lhead"><h5>Render</h5><span class="sub">A tick is a file: a source down the side, a stretch of the song along the top</span></div><div class="lbody"><div class="rmatrix">${matrix}</div><div class="rset">${sets}</div><div class="rout">${out}</div></div></div>`;
}
const renderRenderBuilt = renderRender;
renderRender = () => S.rplus ? renderRenderPlus() : renderRenderBuilt();
{
  const go = ACT2.rgo;
  ACT2.rgo = () => {
    if (!S.rplus) return go();
    const nz = S.rset.Normalize ?? 0, set = (S.rset.NormSet ?? 1) === 1;
    const files = renderNames().filter(n => !n.why).map((n, i) => rFile(n.name, nz, set, i));
    const job = { id: S.rjobs.length + 1, p: 0, files, speed: 0, secs: 0 };
    S.rjobs.push(job); S.msg = `Rendering ${files.length} file${files.length === 1 ? '' : 's'}`; render();
    const t0 = performance.now(), len = 4000;
    const step = () => { if (!S.rjobs.includes(job)) return; const t = performance.now() - t0; job.p = Math.min(1, t / len); job.speed = 26 + Math.round(4 * Math.sin(t / 300)); job.secs = 7.9 * job.p;
      if (job.p >= 1) { job.speed = 27; S.msg = `Rendered ${files.length} file${files.length === 1 ? '' : 's'} in ${job.secs.toFixed(1)} s, 27× real time`; } render(); if (job.p < 1) setTimeout(step, 120); };
    setTimeout(step, 120);
  };
  const cancel = ACT2.rcancel;
  ACT2.rcancel = v => { if (!S.rplus) return cancel(v); S.rjobs = S.rjobs.filter(j => j.id !== +v); S.msg = 'Render cancelled'; render(); };
}
function rFile(name, nz, set, i) {
  const raw = [[-16.8, -2.4], [-19.5, -5.1], [-22.1, -3.3], [-13.2, 0.6]][i % 4];
  let norm = '';
  if (nz === 1) { const g = set ? -1 - 0.6 : -1 - raw[1]; norm = `${g >= 0 ? '+' : '−'}${Math.abs(g).toFixed(1)} dB`; raw[0] += g; raw[1] = set ? raw[1] + g : -1; }
  if (nz === 2) { let g = set ? -14 - (-13.2) : -14 - raw[0]; const held = raw[1] + g > -1; if (held) g = -1 - raw[1];
    norm = `${g >= 0 ? '+' : '−'}${Math.abs(g).toFixed(1)} dB${held ? ', held by the peak' : ''}`; raw[1] += g; raw[0] += g; }
  return { n: name, lufs: `${raw[0] < 0 ? '−' : ''}${Math.abs(raw[0]).toFixed(1)} LUFS`, tp: raw[1], norm };
}
const resetExtrasRp = resetExtras;
resetExtras = () => { resetExtrasRp(); S.rplus = false; S.rjobs = []; TASKS.render[2] = 452; };
S.rjobs = [];
const rPlusDemo = () => { DEMOS.render(); S.rplus = true; TASKS.render[2] = 540; S.task.render.y = 90; S.rjobs = []; S.rtick = new Set(['master:song', 'drums:song', 'bass:song', 'vox:song']); S.rset.Normalize = 0; S.rset['Stem fx'] = 0; };
Object.assign(DEMOS, {
  rdry: () => { rPlusDemo(); S.rset['Stem fx'] = 1; S.rset.Normalize = 1; S.rset.NormSet = 1; S.msg = 'Stem fx Off: each stem as its items and instrument play, without its track’s fx'; },
  rrun: () => { rPlusDemo(); const files = renderNames().filter(n => !n.why).map((n, i) => rFile(n.name, 0, true, i)); S.rjobs = [{ id: 1, p: .45, files, speed: 26, secs: 3.1 }]; S.msg = 'A job says how fast it renders: seconds of sound a second, over all its files'; },
  rdone: () => { rPlusDemo(); const files = renderNames().filter(n => !n.why).map((n, i) => rFile(n.name, 0, true, i)); S.rjobs = [{ id: 1, p: 1, files, speed: 27, secs: 7.4 }]; S.msg = 'Each file written shows its waveform, red where it clips, and how loud it is'; },
  rnorm: () => { rPlusDemo(); S.rset.Normalize = 2; S.rset.NormSet = 0; const files = renderNames().filter(n => !n.why).map((n, i) => rFile(n.name, 2, false, i)); S.rjobs = [{ id: 1, p: 1, files, speed: 27, secs: 7.4 }]; S.msg = 'Normalized to −14 LUFS, each file by itself: the gain each was given is beside it'; },
});
