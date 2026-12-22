'use strict';
function stripHTML(t, opts = {}) {
  const m = S.msec, wide = S.mixerWide || opts.wide, sel = !opts.master && S.sel.has(t.id);
  const name = opts.master ? 'Master' : t.name, c = opts.master ? 'var(--text)' : tcol(t), id = opts.master ? 'master' : t.id;
  const vol = opts.master ? 0 : t.vol, pan = opts.master ? 0 : t.pan;
  const fxRows = opts.master ? `<div class="slot add">+</div>` :
    (t.inst ? `<div class="slot inst" data-act="plug" data-t="${t.id}" data-v="inst" ${tip('Open ' + t.inst, '', 'track.open_instrument')}><i class="dot"></i><span>${esc(t.inst)}</span></div>` : '') +
    t.fx.slice(0, 3).map((f, i) => `<div class="slot ${S.detail && S.detail.t === t.id && S.detail.i === i ? 'on' : ''}" data-act="${f.plug ? 'plug' : 'params'}" data-t="${t.id}" data-v="${i}" ${tip(f.plug ? 'Open its window' : 'Click for its panel beside the strips, double click for its window', '', 'fx.open_editor')}><i class="dot ${f.on ? '' : 'off'}" data-act="bypass" data-t="${t.id}" data-v="${i}"></i><span>${esc(f.n)}</span></div>`).join('') +
    `<div class="slot add" data-act="toast" data-v="Chooses an fx in the palette" ${tip('Add fx', '', 'fx.add')}>+</div>`;
  const sends = opts.master ? '' : (t.sends.map(s => `<div class="send" ${tip('Send level — drag sideways', '', 'send.set_level')}><span>→ ${esc(byId(s.to).name)}</span><span class="mono">${s.lvl}</span><i style="width:${dbToPos(s.lvl) * 100}%"></i></div>`).join('') || `<div class="slot add">+ send</div>`);
  const out = opts.master ? '→ 1–2' : '→ ' + (t.out === 'master' ? 'Master' : byId(t.out).name);
  const SECS = {
    eq: (m.eq && opts.master ? `<svg class="eq" viewBox="0 0 60 22" preserveAspectRatio="none"><path d="M0 16 C10 16 12 9 20 11 S34 14 40 9 S52 6 60 7" fill="none" stroke="${c}" stroke-width="1.3" opacity=".8"/></svg>` : '') + (m.eq && !opts.master ? (() => { const e = t.fx.find(f => f.n === 'EQ'); return `<svg class="eq" viewBox="0 0 60 22" preserveAspectRatio="none" data-act="eqthumb" data-t="${opts.master ? '' : t.id}" ${tip(e ? 'Open the EQ' : 'Add an EQ and open it', '', 'fx.open_editor')}>${e ? `<path d="${eqPath(eqBands(e), 60, 22)}" fill="none" stroke="${c}" stroke-width="1.3" opacity=".8"/>` : `<text x="30" y="14" text-anchor="middle" font-size="8" fill="var(--faint)">+ EQ</text>`}</svg>`; })() : ''),
    fx: (m.fx ? fxRows : ''),
    sends: (m.sends ? sends : ''),
    output: (m.output ? `<div class="out" ${tip('Output', '', 'track.set_output')}>${out}</div>` : ''),
    pan: (m.pan ? `<div class="pan">${knobHTML(id, pan, false)}</div>` : ''),
    buttons: (m.buttons ? (opts.master ? `<div class="btns"><span class="tb">ø</span><span class="tb m">M</span><span class="tb empty"></span><span class="tb empty"></span></div>` : `<div class="btns"><button class="tb" data-tg="phase" data-t="${t.id}" ${tip('Polarity', '', 'track.toggle_phase')}>ø</button><button class="tb m ${t.mute ? 'on' : ''}" data-tg="mute" data-t="${t.id}" ${tip('Mute', '', 'track.toggle_mute')}>M</button><button class="tb s ${t.solo ? 'on' : ''}" data-tg="solo" data-t="${t.id}" ${tip('Solo', '', 'track.toggle_solo')}>S</button>${t.kind === 'click' ? '<span class="tb empty"></span>' : `<button class="tb r ${t.arm ? 'on' : ''}" data-tg="arm" data-t="${t.id}" ${tip('Arm', '', 'track.toggle_arm')}>R</button>`}</div>`) : ''),
  };
  const ticks = [12, 6, 0, -6, -12, -24, -48].map(d => `<span style="top:${(1 - dbToPos(d)) * 100}%">${d > 0 ? d : d === 0 ? 0 : -d}</span>`).join('');
  return `<div class="strip ${wide ? 'wide' : ''} ${sel ? 'sel' : ''} ${opts.dim ? 'dimmed' : ''} ${opts.why ? 'pathed' : ''}" ${opts.why ? `data-why="${opts.why}"` : ''} data-zone="mixer" data-t="${opts.master ? '' : t.id}" style="--tc:${c}">
    ${S.morder.map(k => SECS[k]).join('')}
    <div class="fz"><div class="scale">${ticks}</div><div class="fader" data-drag="fader" data-t="${id}" ${tip('Volume, over the level — drag, ⇧ finer, double click for 0 dB', '', 'track.set_gain')}><div class="smeter"><i><b data-ml="${id}"></b></i><i><b data-mr="${id}"></b></i></div><div class="cap" data-cap="${id}" style="top:${(1 - dbToPos(vol)) * 100}%"></div></div></div>
    <div class="lvl" data-vol-text="${id}">${dbText(vol)} dB</div>
    <div class="nm">${esc(name)}</div></div>`;
}
function mixerList() {
  if (S.mixerMode !== 'path') return T.filter(t => isShown(t)).map(t => ({ t }));
  const why = new Map(), queue = [];
  const add = (id, w) => { if (!why.has(id)) { why.set(id, w); queue.push(id); } };
  for (const id of S.pathSel) add(id, '');
  while (queue.length) { const t = byId(queue.shift()); if (t.parent) add(t.parent, 'folder'); t.sends.forEach(s => add(s.to, 'send')); }
  return T.filter(t => why.has(t.id)).map(t => ({ t, why: why.get(t.id) }));
}
function renderMixer() {
  const list = mixerList();
  let html = '';
  if (S.mixerMode === 'path' && !S.pathSel.size) html = `<div class="mxempty">Path shows the strips a selected track goes through. Select a track.</div>`;
  else {
    for (let i = 0; i < list.length; i++) {
      const { t } = list[i];
      if (t.kind === 'folder') { const kids = []; let j = i + 1; while (j < list.length && list[j].t.parent === t.id) kids.push(list[j++]); html += `<div class="mgroup" style="--gc:${tcol(t)}">${[list[i], ...kids].map(e => stripHTML(e.t, { dim: e.dim, why: e.why })).join('')}</div>`; i = j - 1; }
      else if (t.parent && list.some(e => e.t.id === t.parent)) continue;
      else html += stripHTML(t, { dim: list[i].dim, why: list[i].why });
    }
  }
  const mode = (k, n, d) => `<button class="sbt ${S.mixerMode === k ? 'on' : ''}" data-act="mmode" data-v="${k}" ${tip(d, '', 'view.mixer_shows')}>${n}</button>`;
  const hint = S.mixerMode === 'path' ? (S.pathSel.size ? `${[...S.pathSel].map(id => byId(id).name).join(', ')}, and what it goes through` : '') : (T.some(t => !isShown(t)) ? `${T.filter(t => !isShown(t)).length} hidden, as in the timeline` : '');
  return `<div class="lower" data-zone="mixer"><div class="mxbar"><div class="grp seg">${mode('shown', 'Shown', 'The strips of the tracks the timeline shows')}${mode('path', 'Path', 'The selected tracks and everything they go through')}</div><span class="hint">${hint}</span><span style="flex:1"></span><button class="b" data-act="wide" ${tip(S.mixerWide ? 'Narrow strips' : 'Wide strips')}>${ic('stretch')}</button></div>
    <div class="mxbody"><div class="strips">${html}</div>${detailHTML()}<div class="masters">${stripHTML(null, { master: true })}${monitorStrip()}</div></div></div>`;
}
function detailHTML() {
  const d = S.detail, t = d && byId(d.t), f = t && t.fx[d.i];
  if (!f || f.plug) return '';
  return `<div class="detail" style="width:${builtinWidth(f)}px"><div class="dh">${esc(f.n)}<small>${esc(t.name)}</small><button class="b" data-act="plug" data-t="${t.id}" data-v="${d.i}" ${tip('Open in a window', '', 'fx.open_editor')}>${ic('open', 's12')}</button><button class="b" data-act="closedetail" ${tip('Close', 'Esc')}>${ic('close', 's12')}</button></div><div class="db" data-bi="${t.id}:${d.i}">${builtinInner(t, d.i)}</div></div>`;
}
function isec(key, title, body) { const closed = S.isec[key]; return `<div class="isec ${closed ? 'closed' : ''}"><div class="ih" data-act="isec" data-v="${key}">${ic('down', 's12')}${title}</div><div class="ib">${body}</div></div>`; }
function renderInspector() {
  const t = firstSel();
  if (!t) return `<div class="mxempty">Select a track to see its routing, instrument, fx and sends here.</div>`;
  const outT = t.out === 'master' ? null : byId(t.out);
  const fx = t.fx.map((f, i) => {
    return `<div class="irow" data-act="plug" data-t="${t.id}" data-v="${i}" ${tip('Open its window', '', 'fx.open_editor')}><i class="dot ${f.on ? '' : 'off'}" data-act="bypass" data-t="${t.id}" data-v="${i}" ${tip('Bypass', '', 'fx.toggle_bypass')}></i><span class="name">${esc(f.n)}</span>${f.plug ? '' : `<span class="k">built-in</span>`}<button class="rm" data-act="rmfx" data-t="${t.id}" data-v="${i}" ${tip('Remove', '', 'fx.remove')}>${ic('close', 's12')}</button></div>`;
  }).join('') + `<div class="irow add" data-act="toast" data-v="Chooses an fx in the palette">${ic('plus', 's12')}<span class="name">Add fx</span><span class="k">palette</span><span class="rm"></span></div>`;
  const sends = t.sends.map(s => `<div class="irow" data-act="toast" data-v="Asks the send's level in the palette"><span class="name">→ ${esc(byId(s.to).name)}</span><span class="k mono">${s.lvl} dB</span><button class="rm" data-act="toast" data-v="Removes the send" ${tip('Remove', '', 'send.remove')}>${ic('close', 's12')}</button></div>`).join('') + `<div class="irow add" data-act="toast" data-v="Asks in the palette where it sends to">${ic('plus', 's12')}<span class="name">Add send</span><span class="k">palette</span><span class="rm"></span></div>`;
  return `<div class="ititle"><i style="background:${tcol(t)}"></i>${esc(t.name)}<small>${t.kind === 'folder' ? 'folder' : t.kind === 'midi' ? 'MIDI' : t.kind === 'click' ? 'click' : 'audio'}</small></div>
    ${isec('routing', 'Routing', `<div class="irow"><span class="k">In</span><span class="name">${esc(t.input || '—')}</span>${ic('down', 's12')}</div><div class="irow"><span class="k">Out</span><span class="name">${outT ? esc(outT.name) : 'Master'}</span>${ic('down', 's12')}</div>`)}
    ${t.inst ? isec('inst', 'Instrument', `<div class="irow" data-act="plug" data-t="${t.id}" data-v="inst"><i class="dot"></i><span class="name">${esc(t.inst)}</span><button class="rm" data-act="rmfx" data-t="${t.id}" data-v="inst" ${tip('Remove', '', 'fx.remove')}>${ic('close', 's12')}</button></div>`) : ''}
    ${isec('fx', 'Fx', fx)}
    ${isec('sends', 'Sends', sends)}`;
}
function renderTrackList() {
  const f = S.filter.toLowerCase();
  const rows = T.filter(t => !f || t.name.toLowerCase().includes(f)).map(t => {
    const hid = !isShown(t);
    return `<div class="trow ${hid ? 'hid' : ''}" style="padding-left:${t.parent ? 24 : 10}px" data-zone="header" data-t="${t.id}"><i class="c" style="background:${tcol(t)}"></i><span class="name">${esc(t.name)}</span>
      <button class="eye ${hid ? 'off' : ''}" data-act="eye" data-t="${t.id}" ${tip(hid ? 'Show in the timeline' : 'Hide in the timeline', '⌃H', 'track.hide')}>${ic(hid ? 'eyeoff' : 'eye', 's14')}</button></div>`;
  }).join('');
  const changed = S.set && JSON.stringify([...S.hidden].sort()) !== JSON.stringify(T.filter(t => !SETS.find(s => s.name === S.set).ids.includes(t.id)).map(t => t.id).sort());
  const nh = T.filter(t => !isShown(t)).length;
  return `<div class="ititle">Tracks<small>${T.length} tracks${nh ? ' · ' + nh + ' hidden' : ''}</small></div><div class="sets"><button class="chip ${!S.set && !S.hidden.size ? 'on' : ''}" data-act="setall" ${tip('Show all tracks', '⌃0', 'track.show_all')}>All</button>${SETS.map((s, i) => `<button class="chip ${S.set === s.name ? 'on' : ''}" data-act="set" data-v="${i}" ${tip('Show set “' + s.name + '”', '⌃' + (i + 1), 'set.recall')}>${esc(s.name)}${S.set === s.name && changed ? ' · changed' : ''}</button>`).join('')}<button class="chip" data-act="toast" data-v="Saves a set of the selected tracks (⌥⌘V)" ${tip('Save a set of the selected tracks', '⌥⌘V', 'set.save')}>${ic('plus', 's12')}</button></div>
    <input class="tfilter" id="tfilter" placeholder="Filter tracks" value="${esc(S.filter)}" aria-label="Filter tracks">
    <div class="tlist"><div class="cols"><span>Global lanes</span></div>${GLANES.map(([k, n]) => `<div class="trow ${S.glanes[k] ? '' : 'hid'}" data-zone="globals"><i class="c" style="background:var(--line)"></i><span class="name">${n}</span><button class="eye ${S.glanes[k] ? '' : 'off'}" data-act="glane" data-v="${k}" ${tip((S.glanes[k] ? 'Hide' : 'Show') + ' the ' + n + ' lane', '⌃G for all', 'view.toggle_lane')}>${ic(S.glanes[k] ? 'eye' : 'eyeoff', 's14')}</button></div>`).join('')}
      <div class="cols"><span>Track</span><span ${tip('Shown')}>${ic('eye', 's12')}</span></div>${rows}</div>`;
}
function renderLeft() {
  if (!S.left) return '';
  return `<aside class="leftzone" data-zone="left"><div class="lzbody">${S.left === 'inspector' ? renderInspector() : renderTrackList()}</div></aside>`;
}
function statusPiece(id) {
  const P = (inner, name, key, click) => `<button class="pc" data-act="toast" data-v="${esc(click)}" ${tip(name, key)}>${inner}</button>`;
  switch (id) {
    case 'capture': return P(`${ic('capture', 's12')}<span class="mono num" style="width:5ch">1:26</span>`, 'Capture — keep as a take', '⇧R', 'Keeps the last 1:26 as a take on the armed tracks');
    case 'input': return P(`${ic('mic', 's12')}MacBook Pro Mic<span class="lvl"><i id="inlvl"></i></span>`, 'Input', '', 'Opens Settings › Audio');
    case 'output': return P(`${ic('speaker', 's12')}MacBook Pro Speakers · <span class="mono">48 kHz</span>`, 'Output', '', 'Opens Settings › Audio');
    case 'load': return P(`<span class="loadbar"><i id="loadbar2" style="width:21%"></i></span><span class="mono num" id="loadtxt" style="width:4ch">21%</span>`, 'DSP load', '', 'Shows what each track costs');
    case 'dropouts': return S.recording ? P(`<span style="color:var(--armed)">1 dropout</span>`, 'Dropouts', '', 'Resets the count') : '';
    case 'plugins': return '';
    case 'disk': return P(`${ic('disk', 's12')}<span class="mono">41 h</span>`, 'Recording time left', '', 'Reveals the project folder');
    case 'selection': return P(`${ic('range', 's12')}<span class="mono">8 bars · 0:15.118</span>`, 'Selection length', '', 'Types a length');
    case 'undo': return P(`${ic('undo', 's12')}<span class="nm">Pan Guitar Left</span>`, 'Last undo step', '⌘Z', 'Shows the undo history');
    case 'lower_zone': return lowerButtons() + layoutChip();
    case 'midi': return P(`${ic('midi', 's12')}<i class="dot" id="mididot" style="background:var(--faint)"></i>`, 'MIDI in', '', 'Opens Settings › MIDI');
  }
  return '';
}
function renderStatus() {
  const silent = T.find(t => t.kind === 'midi' && !t.inst);
  const msg = S.recording ? `<span class="msg notice">Recording 2 tracks: Guitar Left, Guitar Right</span>` : `<span class="msg" id="msg">${esc(S.msg || 'Pan Guitar Left: L100')}</span>`;
  const z = k => S.status[k].filter(p => p.on).map(p => statusPiece(p.id)).join('');
  return `<div class="status" data-zone="status">${z('left')}${msg}${cmStatus()}${z('right')}</div>`;
}
function render() {
  const sc = win.querySelector('.rows')?.scrollTop || 0;
  const toasts = [...win.querySelectorAll('.toast')];
  const rows = rowsShown(), h = rowH();
  const hidden = T.filter(t => !isShown(t)).length;
  win.innerHTML = `<div class="titlebar"><span class="lights"><i></i><i></i><i></i></span>Idea 2026-11-17 21.06.10 — Moody</div>
    ${renderTop()}
    <div class="body">${renderLeft()}
      <div class="arrange" data-zone="arrange">
        ${globalsHTML()}
        <div class="rows" data-zone="arrange">${rowsHTML()}</div>
        ${pinnedHTML()}
        ${hidden ? `<div class="foot" data-act="setall">${hidden} hidden${T.some(t => !isShown(t) && t.arm) ? ' · <span style="color:var(--armed)">armed</span>' : ''}${S.set ? ` · ${esc(S.set)}` : ''}<span class="r">Show all</span></div>` : ''}
        <div class="playhead"></div>
      </div>${renderSide()}</div>
    ${renderLower()}
    ${renderStatus()}`;
  S.plugwins.forEach(drawPlugWin);
  drawOverlays();
  toasts.forEach(t => win.appendChild(t));
  const r = win.querySelector('.rows'); if (r) r.scrollTop = sc;
  fitLines(win);
  drawLanes();
  drawEditor();
  drawThread();
}
function drawPlugWin(p) {
  const t = byId(p.t), name = p.v === 'inst' ? t.inst : t.fx[p.v].n, f = p.v === 'inst' ? { on: true } : t.fx[p.v];
  const bi = p.v !== 'inst' && !f.plug;
  const d = document.createElement('div'); d.className = 'plugwin' + (bi ? ' bi' : ''); d.style.left = p.x + 'px'; d.style.top = p.y + 'px'; d.dataset.pw = p.key;
  if (bi) d.style.width = builtinWidth(f) + 'px';
  d.innerHTML = `<div class="pt" data-drag="pw" data-k="${p.key}"><button class="b byp ${f.on ? 'on' : ''}" data-act="bypass" data-t="${t.id}" data-v="${p.v}" ${tip(f.on ? 'Bypass' : 'Turn on', '', 'fx.toggle_bypass')}>${ic('power')}</button><span class="t">${esc(name)}</span><span class="chip" ${tip('The track it is on')}><i class="dot" style="background:${tcol(t)}"></i>${esc(t.name)}</span><button class="b" data-act="closepw" data-v="${p.key}" ${tip('Close', '⌘W')}>${ic('close')}</button></div>
    ${bi ? `<div class="pbody" data-bi="${t.id}:${p.v}">${builtinInner(t, p.v)}</div>` : `<div class="pbody"><div><div class="knobs"><span class="knob" style="--a:40%"></span><span class="knob" style="--a:62%"></span><span class="knob" style="--a:25%"></span></div>The plug-in’s own interface<br>Moody draws only the bar above it</div></div>`}`;
  win.appendChild(d);
}
function openPlug(tid, v) {
  const key = tid + ':' + v; if (S.plugwins.some(p => p.key === key)) { toast('Already open'); return; }
  const n = S.plugwins.length; S.plugwins.push({ key, t: tid, v, x: 520 + n * 28, y: 150 + n * 28 });
}
const cap = w => w[0].toUpperCase() + w.slice(1);
const LAYOUTS = {
  record: { name: 'Record', head: 'record', left: null, lower: 'mixer', lowerH: 360, out: [], mmode: 'shown' },
  edit: { name: 'Edit', head: 'record', left: 'inspector', lower: 'editor', lowerH: 360, out: [], mmode: 'shown' },
  mix: { name: 'Mix', head: 'mix', left: null, lower: 'mixer', lowerH: 470, out: [], mmode: 'shown' },
  screens: { name: 'Two screens', head: 'record', left: null, lower: 'editor', lowerH: 360, out: ['mixer'], mmode: 'shown' },
};
const laySnap = () => ({ head: S.hpreset, left: S.left, lower: S.lower && !S.out[S.panel] ? S.panel : null, lowerH: S.lowerH, out: Object.keys(S.out).filter(k => S.out[k] && S.wopen[k]), mmode: S.mixerMode });
const layChanged = () => { const L = LAYOUTS[S.layout], n = laySnap(); return !L || Object.keys(n).some(k => k !== 'lowerH' || n.lower ? JSON.stringify(n[k]) !== JSON.stringify(L[k]) : false); };
function applyLayout(k) {
  const L = LAYOUTS[k]; resetExtras(); S.layout = k; S.sheet = null; S.detail = null;
  S.hpreset = L.head; S.header = buckets(HPRESET[L.head]); S.left = L.left; S.lowerH = L.lowerH; S.mixerMode = L.mmode;
  S.lower = !!L.lower; if (L.lower) S.panel = L.lower;
  if (L.lower === 'editor') { S.ed.tid = 'bass'; S.ed.i = 0; byId('bass').drum = false; S.sel = new Set(['bass']); S.pathSel = new Set(['bass']); }
  for (const p of L.out) { S.out[p] = p === 'mixer' ? { x: 176, y: 128, w: 790, h: 352 } : { ...OUT0[p] }; S.wopen[p] = true; }
  S.msg = `Layout: ${L.name}`;
}
function layoutChip() { const L = LAYOUTS[S.layout]; return `<button class="pc lay" data-act="laymenu" ${tip('Layout — what is open, where, and which headers', '', 'view.layout')}>${ic('layout', 's12')}${L.name}${layChanged() ? '<small> · changed</small>' : ''}</button>`; }
const headMenu = () => [{ h: 'Rows' }, ...[['record', 'Two lines (48)'], ['compact', 'One line (24)']].map(([p, n]) => ({ n: ((S.hpreset === p || (p === 'record' && S.hpreset === 'mix')) ? '✓ ' : '') + n, act: 'hpreset', v: p }))];
