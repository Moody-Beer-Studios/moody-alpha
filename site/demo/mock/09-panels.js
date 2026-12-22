'use strict';
const fiSec = bars => bars * 240 / S.bpm, fiT = s => `${Math.floor(s / 60)}:${(s % 60).toFixed(1).padStart(4, '0')}`;
const fiBar = b => `${Math.floor(b) + 1}.${Math.floor((b % 1) * 4) + 1}`;
function fiFile(it) {
  const tid = cmOwner(it), t = tid && byId(tid); if (!t || t.kind !== 'audio') return null;
  if (it.file) return it.file;
  if (it.offline) return MEDIA.find(m => m[3] === 'off') || MEDIA[MEDIA.length - 1];
  return MEDIA.find(m => it.label && m[0].startsWith(it.label)) || MEDIA.find(m => m[0].startsWith(t.name)) || MEDIA[0];
}
let MEDIA0 = null;
function fiReset() { try { MEDIA0 = MEDIA0 || MEDIA.map(m => [...m]); } catch (e) { return; } MEDIA.forEach((m, i) => { m.length = 0; m.push(...MEDIA0[i]); }); allItems().forEach(i => { if (i.file) { i.file = null; i.offline = true; } }); }
const fiItemsOf = m => allItems().filter(i => fiFile(i) === m);
const fiRow = (k, v, extra = '') => `<div class="frow"><span class="k">${k}</span><span class="v">${v}</span>${extra}</div>`;
function fiFileBlock(m, inWin) {
  const [n, len, st, cls] = m, off = cls === 'off', used = fiItemsOf(m), F = S.find, hit = F && F.state === 'found' && off;
  const folder = off ? '~/Desktop/vocals' : cls === 'out' ? st.replace(/^[^:]*: /, '') : 'audio/';
  return fiRow('Name', esc(n)) + fiRow('Is', off ? '<span class="bad">offline</span>: it is not where it was' : cls === 'out' ? '<span class="warn">outside the project</span>' : 'in the project') +
    fiRow(off ? 'Was in' : 'Folder', esc(folder), off ? '' : `<button class="sq" data-act="toast" data-v="Shows the file in the Finder" ${tip('Reveal in the Finder', '', 'media.reveal')}>${ic('open', 's12')}</button>`) +
    fiRow('Format', `WAV · 24 bit · 48 kHz · mono`) + fiRow('Length', `${len}${off ? ' <span class="dim">as the project remembers it</span>' : ''}`) +
    (off ? '' : fiRow('Size', `${(parseInt(len.split(':')[1]) * .144 + parseInt(len) * 8.6).toFixed(1)} MB`) + fiRow('Made', /\d{4}-\d\d-\d\d/.test(n) ? 'recorded here, 17 Nov 2026' : 'imported, 12 Nov 2026')) +
    fiRow('Used by', used.length ? `<span class="lk" data-act="fiused" data-v="${MEDIA.indexOf(m)}" ${tip('Select them in the timeline', '', 'media.select_items')}>${used.length} item${used.length > 1 ? 's' : ''} on ${[...new Set(used.map(i => byId(cmOwner(i)).name))].join(', ')}</span>` : 'nothing: it can be removed') +
    (off ? `<div class="ffind">${F && F.state === 'run' ? `<span class="dim">Looking near the project… ${F.n} files</span><button class="sbt" data-act="ficancel">Cancel</button>` : hit ? `<span><b>Found:</b> ${esc(F.where)}<br><span class="dim">${esc(F.how)}</span></span><button class="sbt on" data-act="firelink" ${tip('Use this file: one undo step', '', 'media.relink')}>Relink</button>` : `<button class="sbt on" data-act="fifind" ${tip('Look for it: near the project first, then where you say', '', 'media.find')}>Find…</button><span class="dim">${inWin ? 'or drop the file, or its folder, here' : 'or drop the file here'}</span>`}</div>` : '');
}
function fiItemBlock(it) {
  const t = byId(cmOwner(it)), m = fiFile(it), len = it.b - it.a, off = it.off || 0, flen = m ? parseInt(m[1].split(':')[0]) * 60 + parseInt(m[1].split(':')[1]) : 0, a = fiSec(off), b = Math.min(flen || 1e9, a + fiSec(len) / (it.ratio || 1));
  const lane = Object.values(LANES).flat().find(l => l.items.includes(it));
  const marks = [it.mute && 'muted', it.rev && 'reversed', it.rendered && 'rendered', it.gate && 'gated'].filter(Boolean).join(' · ');
  let h = fiRow('Name', esc(it.label || 'Item')) + fiRow('Start', `<span class="mono">${fiBar(it.a)}</span> <span class="dim mono">${fiT(fiSec(it.a))}</span>`) + fiRow('End', `<span class="mono">${fiBar(it.b)}</span> <span class="dim mono">${fiT(fiSec(it.b))}</span>`) + fiRow('Length', `<span class="mono">${len.toFixed(2).replace(/\.?0+$/, '')} bars</span> <span class="dim mono">${fiT(fiSec(len))}</span>`);
  if (t.kind === 'midi') { const N = notesOf(t.id, it), ps = N.map(n => n.p); return h + fiRow('Notes', `${N.length}${N.length ? `, ${pname(Math.min(...ps))} to ${pname(Math.max(...ps))}` : ''}`) + fiRow('Channel', '1') + (marks ? fiRow('Is', marks) : ''); }
  if (m && flen) h += fiRow('Plays', `<span class="mono">${fiT(a)} – ${fiT(b)}</span> <span class="dim">of ${m[1]}</span>`) + `<div class="fuse" ${tip('The part of the file this item plays')}><i style="left:${(a / flen * 100).toFixed(1)}%;width:${Math.max(2, (b - a) / flen * 100).toFixed(1)}%"></i></div>`;
  h += fiRow('Gain', `<span class="mono">${it.gain > 0 ? '+' : ''}${(it.gain || 0).toFixed(1)} dB</span>`) + fiRow('Fades', `<span class="mono">in ${fiT(fiSec(it.fi || 0))} · out ${fiT(fiSec(it.fo || 0))}</span>`);
  if ((it.ratio && it.ratio !== 1) || (it.warp && it.warp.length)) h += fiRow('Stretch', `<span class="mono">×${(it.ratio || 1).toFixed(2)}</span>${it.warp && it.warp.length ? ` · ${it.warp.length} warp marker${it.warp.length > 1 ? 's' : ''}` : ''}`);
  if (lane) h += fiRow('Take', esc(lane.name));
  return h + (marks ? fiRow('Is', marks) : '');
}
function fiProps() {
  const sel = allItems().filter(i => i.sel && cmOwner(i)); if (!sel.length) return `<div class="ahint" style="padding:14px 12px">Select an item: its properties and its file show here.</div>`;
  if (sel.length > 1) { const a = Math.min(...sel.map(i => i.a)), b = Math.max(...sel.map(i => i.b)), files = new Set(sel.map(fiFile).filter(Boolean));
    return `<div class="ititle"><i style="background:var(--accent)"></i>${sel.length} items<small>selected</small></div>` + isec('item', 'Items', fiRow('From', `<span class="mono">${fiBar(a)}</span>`) + fiRow('To', `<span class="mono">${fiBar(b)}</span>`) + fiRow('Together', `<span class="mono">${fiT(fiSec(sel.reduce((s, i) => s + i.b - i.a, 0)))}</span>`) + (files.size ? fiRow('Files', `${files.size}${[...files].some(m => m[3] === 'off') ? ' · <span class="bad">1 offline</span>' : ''}`) : '')); }
  const it = sel[0], t = byId(cmOwner(it)), m = fiFile(it);
  return `<div class="ititle"><i style="background:${tcol(t)}"></i>${esc(it.label || 'Item')}<small>${t.kind === 'midi' ? 'MIDI item' : 'audio item'}</small></div>` + isec('item', 'Item', fiItemBlock(it)) + (m ? isec('file', 'File', fiFileBlock(m, false)) : '');
}
const renderProps = () => `<div class="lower props" data-zone="props"><div class="lzbody">${fiProps()}</div></div>`;
const fiKey = () => !S.task.props ? '' : allItems().filter(i => i.sel).map(i => [i.label, i.a, i.b, i.gain, i.fi, i.fo, i.mute, i.offline, i.ratio, (i.warp || []).length].join()).join('|') + (S.find ? S.find.state + S.find.n : '');
function fiSync() { const k = fiKey(); if (k === S._fik) return; S._fik = k; const lz = win.querySelector('.owin[data-ow="props"] .lzbody'); if (lz) lz.innerHTML = fiProps(); }
const FIACT = {
  info: () => { S.task.props = S.task.props || TASK0('props'); S.isec.item = false; S.isec.file = false; closeFloats(); render(); },
  fiused: v => { const L = fiItemsOf(MEDIA[+v]); desel(); L.forEach(i => i.sel = true); if (L.length) { S.pos = L[0].a; if (L[0].a < S.viewStart || L[0].a > S.viewStart + 24) S.viewStart = Math.max(0, Math.floor(L[0].a) - 2); } S.msg = `Selected the ${L.length} item${L.length === 1 ? '' : 's'} that play${L.length === 1 ? 's' : ''} ${MEDIA[+v][0]}`; render(); },
  fipick: v => { S.mfile = S.mfile === +v ? null : +v; render(); },
  fifind: () => { S.find = { state: 'run', n: 0 }; S.msg = 'Looking for Vocal.wav near the project'; render();
    const step = () => { const F = S.find; if (!F || F.state !== 'run') return; F.n += 137; if (F.n < 800) { fiSync(); const el = win.querySelector('.owin .ffind .dim'); if (el) el.textContent = `Looking near the project… ${F.n} files`; return setTimeout(step, 220); }
      S.find = { state: 'found', n: F.n, where: '~/Music/Old sessions/Idea/Vocal 12 Nov.wav', how: 'renamed, same content' }; S.msg = 'Found Vocal.wav under another name: Relink uses it'; render(); }; setTimeout(step, 220); },
  ficancel: () => { S.find = null; S.msg = 'Stopped looking'; render(); },
  firelink: () => { const m = MEDIA.find(r => r[3] === 'off'); if (!m) return; fiItemsOf(m).forEach(i => { i.offline = false; i.file = m; }); m[0] = 'Vocal 12 Nov.wav'; m[2] = 'outside the project: ~/Music/Old sessions/Idea'; m[3] = 'out'; S.find = null; S.msg = 'Relinked Vocal.wav to Vocal 12 Nov.wav: Collect copies it into the project'; render(); },
};
const RSET0 = [['Format', ['WAV', 'FLAC', 'MP3']], ['Bits', ['16', '24', '32 float']], ['Rate', ['Project', '44.1k', '48k', '88.2k', '96k']], ['Dither', ['Auto', 'On', 'Off']], ['Stems', ['Before master', 'Through master']], ['Channels', ['Stereo', 'Mono']], ['MIDI', ['No .mid', 'Also .mid', 'Only .mid']], ['Plug-ins', ['Reuse playing', 'Own copies']]];
const isMp3 = () => S.rset.Format === 2;
const rsetRows = () => isMp3() ? RSET0.filter(([n]) => n !== 'Dither').map(([n, o]) => n === 'Bits' ? ['Bitrate', ['128', '192', '256', '320']] : n === 'Rate' ? [n, o.slice(0, 3)] : [n, o]) : RSET0;
const RSET = RSET0;
function renderNames() {
  const ext = RSET[0][1][S.rset.Format].toLowerCase();
  return [...S.rtick].map(k => { const [r, ...cc] = k.split(':'), c = cc.join(':'), src = r === 'master' ? 'Master' : (byId(r) || {}).name, rg = c === 'song' ? 'Song' : c === 'sel' ? 'Selection' : c.startsWith('sec:') ? (secById(c.slice(4)) || {}).n : (ARRS.find(a => a.id === c.slice(4)) || {}).name;
    return src && rg ? { name: `Idea - ${src} - ${rg}.${ext}`, why: c === 'sel' && !allItems().some(i => i.sel) ? 'nothing is selected' : '' } : null; }).filter(Boolean);
}
function renderRender() {
  const colsR = [['song', 'Song'], ['sel', 'Selection'], ...SECTIONS.map(s => ['sec:' + s.id, s.n, s.c]), ...ARRS.map(a => ['arr:' + a.id, a.name])];
  const rowsR = [['master', 'Master', null], ...T.filter(t => t.kind !== 'click').map(t => [t.id, t.name, t])];
  const cell = (r, c) => { const on = S.rtick.has(r + ':' + c); return `<td><button class="rtick ${on ? 'on' : ''}" data-act="rtick" data-v="${r}:${c}" ${tip(on ? 'One file' : 'Tick for a file')}>${on ? ic('sel', 's12') : ''}</button></td>`; };
  const names = renderNames(), ok = names.filter(n => !n.why).length;
  const matrix = `<table><thead><tr><th>Source</th>${colsR.map(([, n, c]) => `<th ${c != null ? `style="--sc:var(--t${c})"` : ''}>${esc(n)}<i></i></th>`).join('')}</tr></thead><tbody>${rowsR.map(([id, n, t]) => `<tr><td style="padding-left:${t && t.parent ? 18 : 6}px;${t && t.kind === 'folder' ? `background:color-mix(in srgb, var(--t${t.c}) 12%, transparent)` : ''}">${esc(n)}${t && t.kind === 'midi' ? '<small>MIDI</small>' : ''}</td>${colsR.map(([c]) => cell(id, c)).join('')}</tr>`).join('')}</tbody></table>`;
  const sets = rsetRows().map(([n, opts]) => `<div class="rrow"><span>${n}</span><div>${opts.map((o, i) => sbt(o, Math.min(S.rset[n] ?? 0, opts.length - 1) === i, 'rset', n + ':' + i)).join('')}</div></div>`).join('') +
    `<div class="rrow"><span>Tail</span><div>${sbt('Auto', true, 'lit')}<span class="rfield" style="flex:none;width:44px">2.0 s</span><span style="color:var(--faint)">from the fx</span></div></div>
     <div class="rrow"><span>Name</span><div><span class="rfield" ${tip('Tokens: {project} {source} {range} {date} {rate} {bits} {format} {n}')}>{project} - {source} - {range}</span></div></div>
     <div class="rrow"><span>Preset</span><div>${sbt('Load…', false, 'toast', 'Loads a render preset')}${sbt('Save as…', false, 'toast', 'Saves these settings as a preset')}</div></div>
     <button class="rgo" data-act="rgo" ${ok ? '' : 'aria-disabled="true"'}>Render ${ok} file${ok === 1 ? '' : 's'}</button>`;
  const out = `<div>Into <span style="color:var(--text)">~/Music/Moody/Idea/Renders</span></div>${names.map(n => `<div class="rfile"><span class="nm" style="color:${n.why ? 'var(--armed)' : ''}">${esc(n.name)}</span>${n.why ? `<span style="color:var(--armed)">${n.why}</span>` : ''}</div>`).join('')}
    ${S.jobs.slice().reverse().map(j => `<div style="margin-top:6px;display:grid;gap:3px"><div class="rfile"><span class="nm" style="color:var(--dim)">Job ${j.id}</span><span data-job="${j.id}">${j.p >= 1 ? 'done' : `${Math.floor(j.p * j.files.length) + 1} of ${j.files.length}`}</span>${j.p < 1 ? `<a data-act="rcancel" data-v="${j.id}">Cancel</a>` : ''}</div><div class="rbar"><i data-jobbar="${j.id}" style="width:${j.p * 100}%"></i></div>${j.p >= 1 ? j.files.map(([n, l]) => `<div class="rfile"><i class="dot"></i><span class="nm">${esc(n)}</span><span class="mono">${l}</span><a data-act="toast" data-v="Reveals the file in the Finder">Reveal</a></div>`).join('') : ''}</div>`).join('')}`;
  return `<div class="lower" data-zone="renderpanel"><div class="lhead"><h5>Render</h5><span class="sub">A tick is a file: a source down the side, a stretch of the song along the top</span></div><div class="lbody"><div class="rmatrix">${matrix}</div><div class="rset">${sets}</div><div class="rout">${out}</div></div></div>`;
}
const CLICKS = Array.from({ length: 8 }, (_, i) => ({ split: i === 3 ? 2 : 1, own: i === 3, lv: i === 3 ? [1, .35, .6, .35, .6, .35, .6, 0] : [1, .6, .6, .6] }));
function renderClick() {
  const now = Math.floor(S.pos), sound = S.clickSound || 0;
  const bars = CLICKS.map((b, i) => `<div class="cbar ${b.own ? 'own' : ''} ${now === i ? 'now' : ''}"><div class="n"><b>${i + 1}</b><span>${i === 0 ? '4/4' : ''}</span></div><div class="ccols">${b.lv.map((l, k) => `<div class="ccol ${l ? '' : 'sil'}" data-act="clv" data-v="${i}:${k}" ${tip(l === 1 ? 'Accent' : l >= .6 ? 'On the beat' : l ? 'Between beats' : 'Silent')}><i style="height:${l * 100}%;background:${l === 1 ? 'var(--accent)' : `color-mix(in srgb, var(--text) ${l >= .6 ? 75 : 50}%, transparent)`}"></i></div>`).join('')}</div><div class="spl">${[1, 2, 3, 4].map(n => `<button class="${b.split === n ? 'on' : ''}" data-act="csplit" data-v="${i}:${n}" ${tip(`${n} click${n > 1 ? 's' : ''} a beat in this bar`)}>${n}</button>`).join('')}</div></div>`).join('');
  return `<div class="lower" data-zone="clickpanel"><div class="lhead"><span class="sub">Click · bars 1–8</span><span class="sub">Sound</span><div class="grp seg">${['beep', 'block', 'rim'].map((n, i) => sbt(n, sound === i, 'csound', i)).join('')}</div><span class="hint">Drag in a bar to set its clicks (⌘ any level) · double-click its number for the region's</span></div><div class="lbody"><div class="clk">${bars}</div></div></div>`;
}
const MEDIA = [['Guitar Left 2026-11-17 21.19.08.wav', '0:30', 'in the project'], ['Guitar Left 2026-11-17 21.24.40.wav', '0:15', 'in the project'], ['Guitar Right take 1.wav', '0:36', 'in the project'], ['Guitar Right take 2.wav', '0:30', 'in the project'], ['Guitar Right take 3.wav', '0:26', 'in the project'], ['Vocal take 3.wav', '0:19', 'outside the project: ~/Desktop/vocals', 'out'], ['Vocal.wav', '0:11', 'offline: the file is not where it was', 'off']];
function renderMedia() {
  const off = MEDIA.filter(m => m[3] === 'off').length, out = MEDIA.filter(m => m[3] === 'out').length, m = S.mfile != null && MEDIA[S.mfile];
  return `<div class="lower" data-zone="mediapanel"><div class="lhead"><h5>Media</h5>${off ? `<button class="sbt on" data-act="fifind" ${tip('Look for the missing files: near the project first', '', 'media.find')}>Find missing files</button>` : ''}${sbt('Relink…', false, 'toast', 'Chooses a folder to look for the missing files in')}${sbt('Collect into project', false, 'toast', 'Copies the files that lie outside into the project folder')}<span class="sub">${MEDIA.length} files${off ? ` · ${off} offline` : ''}${out ? ` · ${out} outside the project` : ''}</span><span style="flex:1"></span><span class="hint">Click a line for the file's details · drop a file or a folder here to relink</span></div>
    <div class="lbody">${mFindLine(off)}<div class="med">${MEDIA.map(([n, l, st, cls], i) => `<div class="mrow ${cls || ''} ${S.mfile === i ? 'pick' : ''}" data-act="fipick" data-v="${i}"><span>${esc(n)}</span><span class="len">${l}</span><span class="st">${esc(st)}</span></div>${mOffers(cls)}`).join('')}</div>${m ? `<div class="mfoot">${fiFileBlock(m, true)}</div>` : ''}</div></div>`;
}
function mFindLine(off) {
  const F = S.find; if (!F) return '';
  if (F.state === 'run') return `<div class="mfind"><span class="dim">Looking near the project… ${F.n} files</span><span style="flex:1"></span><button class="sbt" data-act="ficancel">Cancel</button></div>`;
  return `<div class="mfind"><span>Found 1 of ${off} near the project</span><span style="flex:1"></span><button class="sbt on" data-act="firelink" ${tip('Relinks every missing file to what was found for it: one undo step', '', 'media.relink_found')}>Relink all</button>${sbt('A folder…', false, 'toast', 'Chooses a folder and looks through it: what it finds is offered')}${sbt('Everywhere', false, 'toast', 'Asks Spotlight for files of the missing names: what it finds is offered')}</div>`;
}
const mOffers = cls => cls === 'off' && S.find && S.find.state === 'found' ? `<div class="mrow moffer"><span>└ ${esc(S.find.where)}</span><span class="len"></span><span class="st">${esc(S.find.how)}<button class="sbt" data-act="firelink" ${tip('Use this file: one undo step', '', 'media.relink_found')}>Relink</button></span></div>` : '';
const run = (a, v = '', t = '') => act(a, { dataset: { v, t }, closest: () => null });
const CMDS = [
  { n: 'Play or stop', id: 'transport.toggle_play', k: 'Space', f: () => play() },
  { n: 'Record', id: 'transport.toggle_record', k: 'R', f: () => run('record') },
  { n: 'Loop the range', id: 'transport.toggle_loop', k: 'L', f: () => run('loop') },
  { n: 'Keep what was just played', id: 'transport.capture', k: '⇧R', alias: 'capture' },
  { n: 'Show or hide lanes', id: 'lanes.toggle_all', k: 'T', alias: 'takes', f: () => run('lanesall') },
  { n: 'Show or hide automation lanes', id: 'automation.toggle', k: 'A', f: () => run('autoall') },
  { n: 'Show or hide transients', id: 'transients.toggle', k: '⌥T', f: () => run('transients') },
  { n: 'Mixer', id: 'view.toggle_mixer', k: '⌘1', f: () => run('panel', 'mixer') },
  { n: 'Editor', id: 'view.toggle_editor', k: '⌘2', alias: 'piano roll', f: () => run('panel', 'editor') },
  { n: 'Render', id: 'render.window', k: '⌘3', alias: 'export, bounce', f: () => run('panel', 'render') },
  { n: 'Arrangements', id: 'arrangement.panel', k: '⌘4', f: () => run('panel', 'arrangement') },
  { n: 'Edit the click’s bars', id: 'click.edit', k: '', alias: 'metronome, click panel', f: () => run('panel', 'click') },
  { n: 'Media files', id: 'media.window', k: '', alias: 'relink', f: () => run('panel', 'media') },
  { n: 'Mixer in a window of its own', id: 'view.undock_panel', k: '', alias: 'detach, undock, second screen', f: () => run(S.out.mixer ? 'attach' : 'detach', 'mixer') },
  { n: 'Editor in a window of its own', id: 'view.undock_panel', k: '', alias: 'detach, undock', f: () => run(S.out.editor ? 'attach' : 'detach', 'editor') },
  { n: 'Set tempo', id: 'tempo.set', k: '', args: [['bpm', '127', 'beats a minute at the playhead'], ['kind', 'step', 'step, ramp per second or ramp per beat']] },
  { n: 'Set time signature', id: 'tempo.set_signature', k: '', args: [['signature', '4/4', 'as “6/8”, from the playhead’s bar']] },
  { n: 'Set the key', id: 'key.set', k: '', choose: () => ['No key', ...NOTE.flatMap(r => ['Major', 'Minor'].map(s => `${r} ${s}`))].map(c => [c, '']) },
  { n: 'Add fx', id: 'fx.add', k: '', choose: () => [['EQ', 'built-in'], ['Compressor', 'built-in'], ['Limiter', 'built-in'], ['Gate', 'built-in'], ['Saturator', 'built-in'], ['Reverb', 'built-in'], ['Shimmer', 'built-in'], ['Plate', 'built-in'], ['Spring', 'built-in'], ['Gated reverb', 'built-in'], ['Reverse reverb', 'built-in'], ['Convolution', 'built-in'], ['Cloud', 'built-in'], ['Delay', 'built-in'], ['Tape echo', 'built-in'], ['Pitch delay', 'built-in'], ['Reverse delay', 'built-in'], ['Multi-tap', 'built-in'], ['Granular delay', 'built-in'], ['Stutter', 'built-in'], ['Tuner', 'built-in'], ['Analyser', 'built-in'], ['Loudness', 'built-in'], ['Helix Native', 'Line 6'], ['EZdrummer 3', 'Toontrack'], ['Surge XT', 'Surge Synth Team']] },
  { n: 'Add track', id: 'track.add', k: '⌘T' },
  { n: 'Add marker', id: 'marker.add', k: '⌥M', f: () => run('addmarker') },
  { n: 'Properties', id: 'item.properties', k: '⌘I', alias: 'info, file, details', f: () => run('info') },
  { n: 'Add comment', id: 'comment.add', k: '⌥C', alias: 'remark, conversation', f: () => run('cadd') },
  { n: 'Comments', id: 'comment.window', k: '⌘5', alias: 'conversations', f: () => run('panel', 'comments') },
  { n: 'Next comment', id: 'comment.next', k: '', f: () => run('cnext') },
  { n: 'Previous comment', id: 'comment.previous', k: '', f: () => run('cprev') },
  { n: 'Show or hide comments', id: 'view.toggle_comments', k: '', alias: 'pins', f: () => run('ctoggle') },
  { n: 'Split items at cursor', id: 'item.split_at_cursor', k: 'S', sel: true },
  { n: 'Glue items', id: 'item.glue', k: 'G', sel: true },
  { n: 'Flatten items', id: 'item.flatten', k: '⇧F', alias: 'comp', sel: true },
  { n: 'Render items in place', id: 'item.render_in_place', k: '', alias: 'bounce', sel: true },
  { n: 'Reverse items', id: 'item.toggle_reverse', k: '⌥R', sel: true },
  { n: 'Mute or unmute items', id: 'item.toggle_mute', k: 'M', sel: true, f: () => run('itemmute') },
  { n: 'Settings', id: 'app.settings', k: '⌘,', alias: 'preferences', f: () => { S.about = null; S.settings = 'Appearance'; render(); } },
  { n: 'About Moody', id: 'about.open', k: '', alias: 'licences, licenses, credits, version, open source', f: () => { S.settings = null; S.about = { q: '', i: 0 }; render(); } },
  { n: 'Layout…', id: 'view.layout', k: '', choose: () => Object.values(LAYOUTS).map(l => [l.name, l === LAYOUTS[S.layout] ? 'in use' : '']), pick: c => { applyLayout(Object.keys(LAYOUTS).find(k => LAYOUTS[k].name === c)); render(); } },
  { n: 'Save layout as…', id: 'view.save_layout', k: '', act: 'toast', v: 'Asks for a name, then keeps what is open now under it' },
  { n: 'Row height…', id: 'view.row_height', k: '', choose: () => [['48', 'two lines: line two holds fx, io, automation'], ['24', 'one line: name, M S R, pan and level']], pick: c => { S.hpreset = c === '24' ? 'compact' : 'record'; S.header = buckets(HPRESET[S.hpreset]); render(); } },
  { n: 'Play arrangement “Live”', id: 'arrangement:live', k: '', note: '4 sections', f: () => run('arrchoose', 'live') },
  { n: 'Play arrangement “Short”', id: 'arrangement:short', k: '', note: '1 section', f: () => run('arrchoose', 'short') },
  { n: 'Show set “Guitars”', id: 'set.recall', k: '⌃2', f: () => run('set', '1') },
  { n: 'Setting: Track height', id: 'setting.track_height', val: '72' },
  { n: 'Setting: Pre-roll bars', id: 'setting.pre_roll_bars', val: '2' },
  { n: 'Macro: Tidy takes', id: 'macro.tidy_takes', k: '' },
];
function palScore(c, q) { if (!q) return { s: 1 }; const t = c.n.toLowerCase(); if (t.includes(q)) return { s: t.startsWith(q) ? 4 : 3 }; if (c.alias && c.alias.includes(q)) return { s: 2, via: c.alias.split(', ').find(a => a.includes(q)) }; if (c.id.includes(q)) return { s: 1.5 };
  let i = 0; for (const ch of t) if (ch === q[i]) i++; return i === q.length ? { s: .5 } : null; }
const cmdOff = c => c.sel && !allItems().some(i => i.sel);
function palRows() {
  const P = S.pal, q = P.q.trim().toLowerCase();
  if (P.mode === 'choose') return P.cmd.choose().filter(([n]) => !q || n.toLowerCase().includes(q)).map(([n, note]) => ({ n, note }));
  let rows = CMDS.map(c => ({ c, m: palScore(c, q) })).filter(r => r.m);
  if (q) rows.sort((a, b) => (cmdOff(a.c) ? 1 : 0) - (cmdOff(b.c) ? 1 : 0) || b.m.s - a.m.s); else rows = [...S.recent.map(c => rows.find(r => r.c === c)).filter(Boolean), ...rows.filter(r => !S.recent.includes(r.c))];
  return rows;
}
function fillPal() {
  const P = S.pal, list = win.querySelector('.pal .plist'), hint = win.querySelector('.pal .phint'); if (!list) return;
  const rows = palRows(); P.hi = clamp(P.hi, 0, Math.max(0, rows.length - 1)); const from = clamp(P.hi - 9, 0, Math.max(0, rows.length - 10));
  if (P.mode === 'choose') { list.innerHTML = rows.slice(from, from + 10).map((r, i) => `<div class="prow ${i + from === P.hi ? 'hi' : ''}" data-act="palpick" data-v="${i + from}"><span class="t">${esc(r.n)}</span><span class="via">${esc(r.note)}</span></div>`).join(''); hint.textContent = rows.length ? `${rows.length} to choose from · Enter chooses · Esc goes back` : 'Nothing matches'; return; }
  list.innerHTML = rows.slice(from, from + 10).map((r, i) => `<div class="prow ${i + from === P.hi ? 'hi' : ''} ${cmdOff(r.c) ? 'no' : ''}" data-act="palpick" data-v="${i + from}"><span class="t">${esc(r.c.n)}</span>${r.m.via ? `<span class="via">via ${esc(r.m.via)}</span>` : ''}${r.c.note ? `<span class="via">${r.c.note}</span>` : ''}<span class="id">${r.c.id}</span><span class="k">${r.c.val || r.c.k || ''}</span></div>`).join('');
  hint.textContent = rows.length ? 'Enter runs · Tab asks for options · ⌘B binds a key · Esc closes' : 'Nothing matches';
}
function drawPal() {
  win.querySelectorAll('.pal, .palscrim').forEach(el => el.remove()); const P = S.pal; if (!P) return;
  const sc = document.createElement('div'); sc.className = 'scrim palscrim'; sc.dataset.act = 'closepal'; win.appendChild(sc);
  const d = document.createElement('div'); d.className = 'pal'; d.dataset.zone = 'palette';
  if (P.mode === 'search') d.innerHTML = `<div class="pq">${ic('search')}<input id="palq" placeholder="Search actions" value="${esc(P.q)}" aria-label="Search actions" autocomplete="off"></div><div class="plist"></div><div class="phint"></div>`;
  if (P.mode === 'choose') d.innerHTML = `<div class="pq"><span>${esc(P.cmd.n)}</span><input id="palq" placeholder="type to narrow" value="${esc(P.q)}" aria-label="Narrow the choices" autocomplete="off"></div><div class="plist"></div><div class="phint"></div>`;
  if (P.mode === 'options') d.innerHTML = `<div class="pq"><b>${esc(P.cmd.n)}</b></div><div class="plist">${P.cmd.args.map(([n, def, doc], i) => `<div class="prow"><span class="via" style="width:74px">${n}</span><input class="pfield" id="palf${i}" value="${esc(def)}" aria-label="${n}"><span class="doc">${esc(doc)} (default)</span></div>`).join('')}</div><div class="phint">Enter runs · Tab moves on · Esc goes back</div>`;
  if (P.mode === 'bind') d.innerHTML = `<div class="pq">Press the key for <b>${esc(P.cmd.n)}</b></div><div class="phint">${P.taken ? esc(P.taken) : 'Any key with its modifiers · Esc goes back'}</div>`;
  win.appendChild(d); fillPal();
  const inp = d.querySelector('input'); if (inp) { inp.focus(); if (P.mode === 'options') inp.select(); } else focusWin();
}
function openPal() { S.about = null; S.pal = { mode: 'search', q: '', hi: 0, cmd: null }; closeFloats(); hideTip(); drawPal(); }
function closePal() { S.pal = null; drawPal(); focusWin(); }
function runCmd(c, how) { S.recent = [c, ...S.recent.filter(x => x !== c)].slice(0, 8); closePal(); if (cmdOff(c)) return setMsg(`${c.n}: select an item first`); if (c.f) c.f(); else { setMsg(how || `${c.n} (${c.id})`); toast(how || c.n); } }
win.addEventListener('keydown', e => {
  const P = S.pal; if (!P) return; e.stopImmediatePropagation();
  const rows = P.mode === 'options' || P.mode === 'bind' ? [] : palRows();
  if (e.key === 'Escape') { e.preventDefault(); if (P.mode === 'search') return closePal(); P.mode = 'search'; P.q = ''; return drawPal(); }
  if (P.mode === 'bind') { if (['Meta', 'Shift', 'Alt', 'Control'].includes(e.key)) return; e.preventDefault(); const key = (e.shiftKey ? '⇧' : '') + (e.ctrlKey ? '⌃' : '') + (e.altKey ? '⌥' : '') + (e.metaKey ? '⌘' : '') + (e.key.length === 1 ? e.key.toUpperCase() : e.key), other = CMDS.find(c => c.k === key && c !== P.cmd);
    if (other && P.last !== key) { P.last = key; P.taken = `${key} is ${other.n}. Press it again to move it here, or another key · Esc goes back`; return drawPal(); }
    if (other) other.k = ''; P.cmd.k = key; const c = P.cmd; closePal(); setMsg(`${c.n} is now on ${key}: written to keymap.toml`); return; }
  if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); P.hi = clamp(P.hi + (e.key === 'ArrowDown' ? 1 : -1), 0, rows.length - 1); return fillPal(); }
  if (P.mode === 'search') { const r = rows[P.hi]; if (!r) return;
    if (e.metaKey && e.key.toLowerCase() === 'b') { e.preventDefault(); P.mode = 'bind'; P.cmd = r.c; P.taken = ''; P.last = null; return drawPal(); }
    if (e.key === 'Tab' || (e.key === 'Enter' && (r.c.choose || r.c.args))) { e.preventDefault(); if (r.c.args) { P.mode = 'options'; P.cmd = r.c; } else if (r.c.choose) { P.mode = 'choose'; P.cmd = r.c; P.q = ''; P.hi = 0; } else return; return drawPal(); }
    if (e.key === 'Enter') { e.preventDefault(); return runCmd(r.c); } return; }
  if (P.mode === 'choose' && e.key === 'Enter') { e.preventDefault(); const r = rows[P.hi]; if (!r) return; const c = P.cmd; if (c.pick) { closePal(); return c.pick(r.n); } return runCmd(c, `${c.n}: ${r.n}`); }
  if (P.mode === 'options' && e.key === 'Enter') { e.preventDefault(); const c = P.cmd, vals = c.args.map((a, i) => win.querySelector('#palf' + i).value.trim() || a[1]); if (c.id === 'tempo.set' && +vals[0] > 20) S.bpm = Math.round(+vals[0]); runCmd(c, `${c.n}: ${vals.join(', ')}`); render(); }
}, true);
win.addEventListener('input', e => { if (e.target.id === 'palq' && S.pal) { S.pal.q = e.target.value; S.pal.hi = 0; fillPal(); } });
const PLACES = {
  Appearance: ['Yours, in every project: kept in settings.toml', [['Theme', 'Follows the system unless you choose', ['System', 'Dark', 'Light'], 0], ['Headers show', 'One of three sets; a layout remembers which', ['Record', 'Mix', 'Compact'], 0], ['Mixer strips', 'Wide strips are half as wide again', ['Narrow', 'Wide'], 0], ['Layouts', 'Yours, in layouts.toml beside the keymap', 'Record · Edit · Mix · Two screens']]],
  Timeline: ['Yours, in every project: kept in settings.toml', [['Track height', 'Points, 16 to 260; each track scales it by a factor of its own', '72'], ['Hear edits', 'Notes sound when clicked, drawn or moved', ['On', 'Off'], 0]]],
  Playback: ['Yours, in every project: kept in settings.toml', [['Start with', 'What opens when Moody does', ['A new idea', 'The last project', 'Recent projects'], 0], ['Autosave delay', 'Seconds after the last change', '2']]],
  Recording: ['Yours, in every project: kept in settings.toml', [['Pre-roll bars', 'Played before a recording that starts from a standstill; kept behind the item’s left edge. 0 turns it off', '2'], ['Post-roll', 'Seconds kept behind the right edge', '1.0'], ['Monitoring', 'When an armed track’s input is heard', ['Off', 'Tape', 'Always'], 0], ['Arm selected', 'Selecting a track arms it', ['On', 'Off'], 1], ['Capture minutes', 'How much input ⇧R can keep', '5']]],
  'Plug-ins': ['Yours, on this computer: kept in settings.toml', [['Scan', 'Looks for new plug-ins in the system’s folders', ['Scan now'], -1], ['Host each plug-in', 'A crash then takes one plug-in, not the project', ['In its own process', 'In Moody'], 0]]],
  Files: ['Yours, in every project: kept in settings.toml', [['Projects folder', 'Where a new idea is made', '~/Music/Moody']]],
  Assistant: ['Yours, on this computer: kept in assistant.toml, the keys in the system’s keychain', [['Connection', 'The one lit is the one @Moody asks', ['Ollama · this computer', 'Claude · hosted', 'New connection…'], 0], ['Format', 'What the service speaks', ['OpenAI-compatible', 'Anthropic'], 0], ['Address', 'On this computer: nothing leaves it', 'http://localhost:11434/v1'], ['Model', 'As the service lists it; Test asks for the list', 'The first Ollama lists'], ['Key', 'Kept in the system’s keychain. A local server needs none', 'None'], ['Test', '12 models · answered in 0.4 s', ['Test'], -1]]],
  Audio: ['This machine’s, in every project: kept in settings.json, apart from your settings', [['Output', '', 'MacBook Pro Speakers'], ['Input', '', 'MacBook Pro Microphone'], ['Latency', 'Play a click through the speakers and time its way back', ['Measure…'], -1], ['Render ahead', 'Tracks nothing live reaches are rendered this far ahead, so that a small buffer has room for a big song; an edit to their effects is heard this much later', ['Off', '50 ms', '100 ms', '200 ms'], 3], ['When playback stops', 'Stop at once, cutting the tails of the effects rendered ahead, or let every effect ring out, the stop heard up to the render-ahead time late', ['Stop at once', 'Let effects ring out'], 0]]],
  Keys: ['Yours, in every project: kept in keymap.toml, laid over the built-in keys', CMDS.filter(c => c.k).slice(0, 14).map(c => [c.n, c.id, c.k])],
  Project: ['This project’s: kept in the project folder', [['Sample rate', 'Recordings and renders at “Project” use it', ['44.1k', '48k', '96k'], 1], ['Tempo and signature', 'Typed in their lanes', '127 · 4/4']]],
};
function drawSettings() {
  const cur = S.settings; if (!cur) return; const [kept, rows] = PLACES[cur];
  const sc = document.createElement('div'); sc.className = 'scrim'; sc.style.zIndex = 41; sc.dataset.act = 'closesettings'; win.appendChild(sc);
  const d = document.createElement('div'); d.className = 'setw'; d.dataset.zone = 'settings';
  d.innerHTML = `<div class="shd">Settings<span style="flex:1"></span><span class="rfield">${ic('search', 's12')}&nbsp; Search settings</span><button class="b" data-act="closesettings" ${tip('Close', 'Esc')}>${ic('close')}</button></div>
    <div class="sbody"><div class="side">${Object.keys(PLACES).map(p => `<button class="place ${p === cur ? 'on' : ''}" data-act="place" data-v="${p}">${p}</button>`).join('')}</div>
    <div class="main"><div class="hd"><b>${cur}</b><small>${kept}</small></div>${rows.map(([n, doc, ctl, on, sheet]) => `<div class="srow"><div>${esc(n)}${doc ? `<small>${esc(doc)}</small>` : ''}</div><div>${Array.isArray(ctl) ? ctl.map((o, i) => sbt(o, i === on, sheet ? 'customise' : 'lit1', sheet || '')).join('') : `<span class="rfield" style="height:24px">${esc(ctl)}</span>`}</div></div>`).join('')}</div></div>
    <div class="sft">A changed value says so and has a Reset beside it · every setting is in the palette as “Setting: …”</div>`;
  win.appendChild(d);
}
const ABOUT = [
  ['ab_glyph', '0.2.32', 'Apache-2.0', ['Apache-2.0'], 'https://github.com/alexheretic/ab-glyph'],
  ['accesskit', '0.25.2', 'MIT', ['MIT'], 'https://github.com/AccessKit/accesskit'],
  ['arrayref', '0.3.9', 'BSD-2-Clause', ['BSD-2-Clause'], 'https://github.com/droundy/arrayref'],
  ['cpal', '0.18.2', 'Apache-2.0', ['Apache-2.0'], 'https://github.com/RustAudio/cpal'],
  ['egui', '0.37.0', 'MIT', ['MIT'], 'https://github.com/emilk/egui', 'MIT OR Apache-2.0'],
  ['foldhash', '0.1.5', 'Zlib', ['Zlib'], 'https://github.com/orlp/foldhash'],
  ['midir', '0.11.1', 'MIT', ['MIT'], 'https://github.com/Boddlnagg/midir', '', '2015 Patrick Reisert and the RtMidi contributors'],
  ['unicode-ident', '1.0.27', 'MIT AND Unicode-3.0', ['MIT', 'Unicode-3.0'], 'https://github.com/dtolnay/unicode-ident'],
];
const LICTEXT = {
  'MIT': h => `Copyright (c) ${h}\n\nPermission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:\n\nThe above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.\n\nTHE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.`,
  'Apache-2.0': () => `                                 Apache License\n                           Version 2.0, January 2004\n                        http://www.apache.org/licenses/\n\n   TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION\n\n   1. Definitions.\n\n      "License" shall mean the terms and conditions for use, reproduction,\n      and distribution as defined by Sections 1 through 9 of this document.\n\n      …  (the full text, as the app has it, runs on for some two hundred lines)`,
  'BSD-2-Clause': h => `Copyright (c) ${h}\n\nRedistribution and use in source and binary forms, with or without modification, are permitted provided that the following conditions are met:\n\n1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following disclaimer.\n\n2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the following disclaimer in the documentation and/or other materials provided with the distribution.\n\n…`,
  'Zlib': h => `Copyright (c) ${h}\n\nThis software is provided 'as-is', without any express or implied warranty. In no event will the authors be held liable for any damages arising from the use of this software.\n\nPermission is granted to anyone to use this software for any purpose, including commercial applications, and to alter it and redistribute it freely, subject to the following restrictions:\n\n…`,
  'Unicode-3.0': () => `UNICODE LICENSE V3\n\nCOPYRIGHT AND PERMISSION NOTICE\n\nCopyright © 1991-2025 Unicode, Inc.\n\nNOTICE TO USER: Carefully read the following legal agreement. BY DOWNLOADING, INSTALLING, COPYING OR OTHERWISE USING DATA FILES, AND/OR SOFTWARE, YOU UNEQUIVOCALLY ACCEPT, AND AGREE TO BE BOUND BY, ALL OF THE TERMS AND CONDITIONS OF THIS AGREEMENT.\n\n…`,
};
function aboutRows() { const A = S.about, ws = (A.q || '').toLowerCase().split(/\s+/).filter(Boolean); return ABOUT.map((c, i) => ({ c, i })).filter(({ c }) => ws.every(w => `${c[0]} ${c[2]}`.toLowerCase().includes(w))); }
function fillAbout() {
  const A = S.about, d = win.querySelector('.abw'); if (!A || !d) return;
  const rows = aboutRows(), cur = rows.find(r => r.i === A.i) || rows[0]; if (cur) A.i = cur.i;
  d.querySelector('.ab-count').textContent = A.q.trim() ? `${rows.length} of 386 components` : '386 components';
  d.querySelector('.ab-rows').innerHTML = rows.map(({ c, i }) => `<div class="ab-row ${i === A.i ? 'on' : ''}" data-act="aboutpick" data-v="${i}"><span class="n">${esc(c[0])}</span><span class="v">${c[1]}</span><span class="l">${esc(c[2])}</span></div>`).join('');
  const p = d.querySelector('.ab-pane');
  if (!cur) { p.innerHTML = `<div class="ab-none">Nothing is called “${esc(A.q.trim())}”</div>`; return; }
  const [n, v, lic, taken, url, pub, holder] = cur.c;
  p.innerHTML = `<div class="ab-head"><b>${esc(n)}<span>${v}</span></b><span class="u">${pub ? `Published under ${esc(pub)}, taken under ${esc(lic)}` : `Under ${esc(lic)}`}</span><span class="r">${esc(url)}</span></div>
    <div class="ab-text" tabindex="-1">${taken.map(l => `<section>${taken.length > 1 ? `<h6>${esc(l)}</h6>` : ''}${esc(LICTEXT[l](holder || `the ${n} authors`))}</section>`).join('')}</div>`;
}
function drawAbout() {
  win.querySelectorAll('.abw, .abscrim').forEach(el => el.remove()); const A = S.about; if (!A) return;
  const sc = document.createElement('div'); sc.className = 'scrim abscrim'; sc.dataset.act = 'closeabout'; win.appendChild(sc);
  const d = document.createElement('div'); d.className = 'abw'; d.dataset.zone = 'about';
  d.innerHTML = `<div class="ahd"><div class="t">About Moody<span class="mono">0.1.0</span></div><input id="abq" placeholder="Filter the components by name or licence" value="${esc(A.q)}" aria-label="Filter the components" autocomplete="off"></div>
    <div class="abody"><div class="ab-col"><div class="ab-count"></div><div class="ab-rows"></div></div><div class="ab-pane"></div></div>
    <div class="abf">Moody is built on these open-source components. Their licences ask that these notices go with it.</div>`;
  win.appendChild(d); fillAbout(); d.querySelector('#abq').focus({ preventScroll: true });
}
win.addEventListener('input', e => { if (e.target.id === 'abq' && S.about) { S.about.q = e.target.value; fillAbout(); } });
win.addEventListener('keydown', e => {
  const A = S.about; if (!A) return;
  if (e.metaKey && e.key !== 'Meta') { S.about = null; render(); return; }
  e.stopImmediatePropagation();
  const rows = aboutRows(), at = rows.findIndex(r => r.i === A.i);
  if (e.key === 'Escape') { e.preventDefault(); S.about = null; render(); focusWin(); return; }
  if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); const r = rows[clamp(at + (e.key === 'ArrowDown' ? 1 : -1), 0, rows.length - 1)]; if (r) { A.i = r.i; fillAbout(); } return; }
  if (e.key === 'PageDown' || e.key === 'PageUp') { e.preventDefault(); const t = win.querySelector('.ab-text'); if (t) t.scrollTop += (e.key === 'PageDown' ? 1 : -1) * t.clientHeight * .9; }
}, true);
function drawOverlays() { drawWindows(); drawSettings(); drawAbout(); drawPal(); }
