'use strict';
const TOOLS = [['select', 'Select', 'select'], ['range', 'Range', 'range'], ['split', 'Split', 'split'], ['glue', 'Glue', 'glue'], ['erase', 'Erase', 'erase'], ['mute', 'Mute', 'mutetool'], ['draw', 'Draw', 'draw'], ['stretch', 'Stretch', 'stretch'], ['listen', 'Listen', 'listen']];
function posText() {
  const bar = Math.floor(S.pos) + 1, fr = S.pos - Math.floor(S.pos), beat = Math.floor(fr * 4) + 1, tick = Math.floor(((fr * 4) % 1) * 960 + 1e-6);
  const secs = S.pos * 4 * 60 / S.bpm, h = Math.floor(secs / 3600), m = Math.floor(secs / 60) % 60, s = secs - Math.floor(secs / 60) * 60;
  return { bars: `${String(bar).padStart(4, ' ')}. ${beat}. ${String(tick).padStart(3, '0')}`, time: ((h ? `${h}:${String(m).padStart(2, '0')}` : `${m}`) + `:${s.toFixed(3).padStart(6, '0')}`).padStart(11, ' ') };
}
function parsePos(txt, bars) {
  const t = txt.trim(); if (!t) return null;
  if (bars) { const n = t.split(/[\s.:]+/).map(Number); if (n.some(isNaN) || n[0] < 1) return null;
    return (n[0] - 1) + ((n[1] || 1) - 1) / 4 + (n[2] || 0) / 960 / 4; }
  const n = t.split(':').map(Number); if (n.some(isNaN)) return null;
  const secs = n.reduce((a, x) => a * 60 + x, 0); return secs * S.bpm / 240;
}
function editPos(col) {
  const bars = !!col.querySelector('#lcdBars'), span = col.querySelector(bars ? '#lcdBars' : '#lcdTime');
  const inp = document.createElement('input'); inp.className = span.className; inp.value = span.textContent.trim(); span.replaceWith(inp); inp.focus(); inp.select();
  let done = false;
  const finish = ok => { if (done) return; done = true;
    const v = ok ? parsePos(inp.value, bars) : null;
    if (v != null) { S.pos = Math.max(0, v); S.msg = `Playhead to ${bars ? 'bar ' + inp.value.trim() : inp.value.trim()}`; }
    else if (ok) S.msg = `“${inp.value.trim()}” is not a ${bars ? 'bar and beat' : 'time'}`;
    render(); focusWin(); };
  inp.addEventListener('keydown', e => { e.stopPropagation(); if (e.key === 'Enter') finish(true); if (e.key === 'Escape') finish(false); });
  inp.addEventListener('blur', () => finish(true));
}
function topPiece(id) {
  switch (id) {
    case 'tools': return `<div class="grp seg" data-piece="tools">${TOOLS.map(([k, n, i], ix) => `<button class="b ${S.tool === k ? 'on' : ''}" ${k === 'listen' ? 'aria-disabled="true"' : ''} data-act="tool" data-v="${k}" ${tip(n + ' tool', String(ix + 1), 'tool.' + k)}>${ic(i)}</button>`).join('')}</div>`;
    case 'undo': return `<div class="grp"><button class="b" data-act="toast" data-v="Undo: Pan Guitar Left" ${tip('Undo', '⌘Z', 'edit.undo')}>${ic('undo')}</button><button class="b" data-act="toast" data-v="Nothing to redo" ${tip('Redo', '⇧⌘Z', 'edit.redo')}>${ic('redo')}</button></div>`;
    case 'transport': return `<div class="grp" data-piece="transport">
      <button class="b" data-act="prevsec" ${tip('Previous section', '⌥[', 'cursor.previous_section')}>${ic('prev')}</button>
      <button class="b" data-act="nextsec" ${tip('Next section', '⌥]', 'cursor.next_section')}>${ic('next')}</button>
      <button class="b" data-act="stop" ${tip('Stop — again to go to the start', 'Enter', 'transport.stop_and_return')}>${ic('stop')}</button>
      <button class="b ${S.playing ? 'playing' : ''}" data-act="play" id="playBtn" ${tip(S.playing ? 'Stop and return' : 'Play', 'Space', 'transport.toggle_play')}>${ic('play')}</button>
      <button class="b rec ${S.recording ? 'on' : ''}" data-act="record" ${tip('Record — outlined while a range is selected', 'R', 'transport.toggle_record')}>${ic('record')}</button></div>`;
    case 'loop': return `<div class="grp">
      <button class="b ${S.loop ? 'on' : ''}" data-act="loop" ${tip('Loop', 'L', 'transport.toggle_loop')}>${ic('loop')}</button>
      <button class="b ${S.preroll ? 'on' : ''}" data-act="preroll" ${tip('Pre-roll: 2 bars before a recording that starts from a standstill', '', 'transport.toggle_pre_roll')}>${ic('preroll')}</button></div>`;
    case 'position': { const p = posText(); const a = S.primaryBars ? ['big', 'small'] : ['small', 'big'];
      return `<div class="lcd" data-piece="position"><div class="col" data-act="swap" ${tip('Bar, beat and tick (960 a beat) — click to put first, double click to type', '', 'view.toggle_position_format')}><span class="lbl">bar</span><span class="${a[0]}" id="lcdBars">${p.bars}</span></div><div class="col" data-act="swap" ${tip('Time — click to put first, double click to type', '', 'view.toggle_position_format')}><span class="lbl">time</span><span class="${a[1]}" id="lcdTime">${p.time}</span></div></div>`; }
    case 'tempo': return `<div class="grp"><div class="field" data-act="tap" data-lane="tempo" ${tip('Tempo — press to tap; typed in the Tempo lane', '', 'tempo.tap')}><span class="lbl">bpm</span><span class="v" id="bpm">${S.bpm}</span></div><div class="field" data-lane="signature" ${tip('Signature at the playhead — double click to type', '', 'tempo.set_signature')}><span class="lbl">sig</span><span class="v" id="sig">${sigAt(S.pos)}</span></div></div>`;
    case 'key': return `<div class="field" ${tip('Key', '', 'key.set')}><span class="lbl">key</span><span class="v">E min</span></div>`;
    case 'click': return `<button class="b ${S.click ? 'on' : ''}" data-act="click" ${tip('Click — right click for its bars', 'C', 'click.toggle')}>${ic('click')}</button>`;
    case 'marker': return `<button class="b" data-act="toast" data-v="Marker added at bar ${Math.floor(S.pos) + 1}" ${tip('Add marker', '⌥M', 'marker.add')}>${ic('marker')}</button>`;
    case 'snap': return `<button class="b ${S.snapOn ? 'on' : ''}" data-act="snap" ${tip('Snap — the grid follows the zoom; ⌘ does the opposite while dragging', 'N', 'snap.toggle')}>${ic('snap')}<span style="font:500 11px var(--f-mono)">${S.snap}</span></button>`;
    case 'load': return `<div class="grp" ${tip('DSP load', '', '')}><span class="loadbar"><i id="loadbar" style="width:21%"></i></span></div>`;
    case 'left_zone': return `<div class="grp" data-piece="left_zone">
      <button class="b ${S.left === 'inspector' ? 'on' : ''}" data-act="left" data-v="inspector" ${tip('Inspector', 'I', 'view.toggle_inspector')}>${ic('inspector')}</button>
      <button class="b ${S.left === 'tracks' ? 'on' : ''}" data-act="left" data-v="tracks" ${tip('Track list', '⌃T', 'view.toggle_track_list')}>${ic('tracks')}</button></div>`;
    case 'arrangement': return arrChip();
    case 'comments': { const n = CM.filter(c => c.unread && !c.done).length; return `<button class="b cbtn ${S.cshow === false ? '' : 'on'}" data-act="ctoggle" ${tip((S.cshow === false ? 'Show' : 'Hide') + ' comments — every pin and the Comments lane' + (n ? `; ${n} new` : ''), '', 'view.toggle_comments')}>${ic('comment')}${n ? '<i class="cnewdot"></i>' : ''}</button>`; }
    case 'search': return `<button class="b" data-act="openpal" data-v="" ${tip('Palette — search every action', '⌘K', 'palette.open')}>${ic('search')}</button>`;
  }
  return '';
}
function renderTop() {
  const z = k => S.top[k].filter(p => p.on).map(p => topPiece(p.id)).join('');
  return `<div class="topbar" data-zone="top"><div class="zone">${z('left')}</div><div class="zone">${z('centre')}</div><div class="zone r">${z('right')}</div></div>`;
}
Object.assign(IC, {
  hfx0: '<rect x="2" y="2" width="12" height="12" rx="2.2"/><path opacity=".3" d="M5 5h6M5 8h6M5 11h6"/>',
  hfx1: '<rect x="2" y="2" width="12" height="12" rx="2.2"/><path d="M5 5h6"/><path opacity=".3" d="M5 8h6M5 11h6"/>',
  hfx2: '<rect x="2" y="2" width="12" height="12" rx="2.2"/><path d="M5 5h6M5 8h6"/><path opacity=".3" d="M5 11h6"/>',
  hfx3: '<rect x="2" y="2" width="12" height="12" rx="2.2"/><path d="M5 5h6M5 8h6M5 11h6"/>',
  io: '<path class="in" d="M2 5h11.5M11 2.6 13.5 5 11 7.4"/><path class="out" d="M14 11H2.5M5 8.6 2.5 11 5 13.4"/>',
  hauto: '<path d="M1.5 11.5h3l3-6.5 3 3.5 4-4"/><circle class="f" cx="4.5" cy="11.5" r="1.3"/><circle class="f" cx="7.5" cy="5" r="1.3"/><circle class="f" cx="10.5" cy="8.5" r="1.3"/>',
  hlanes: '<path d="M2 4h9M4.5 8h9.5M2 12h7"/>',
  hmon: '<path d="M3 10.5V8a5 5 0 0110 0v2.5"/><rect class="f" x="2" y="9.5" width="3" height="4.5" rx="1"/><rect class="f" x="11" y="9.5" width="3" height="4.5" rx="1"/>',
  hinput: '<path d="M1.5 8h7M6.2 5.6 8.6 8l-2.4 2.4"/><path d="M11.5 3.5v9"/><circle cx="11.5" cy="8" r="2.6"/>',
  hinst: '<rect x="2" y="3" width="12" height="10" rx="1.5"/><path d="M6 8.5V13M10 8.5V13"/><rect class="f" x="4.6" y="3" width="2.8" height="5.5" rx=".5"/><rect class="f" x="8.6" y="3" width="2.8" height="5.5" rx=".5"/>',
  hfreeze: '<path d="M8 1.5v13M2.4 4.75l11.2 6.5M2.4 11.25l11.2-6.5M6.2 2.7 8 4.3l1.8-1.6M6.2 13.3 8 11.7l1.8 1.6"/>',
  hgroup: '<g class="f"><rect x="2" y="3.5" width="4.5" height="3" rx=".6"/><rect x="9.5" y="3.5" width="4.5" height="3" rx=".6"/><rect x="2" y="9.5" width="4.5" height="3" rx=".6"/><rect x="9.5" y="9.5" width="4.5" height="3" rx=".6"/></g>',
  hpin: '<path d="M2.5 3h11v7.5h-6.5L4 13v-2.5H2.5z"/>',
});
const iced = t => !!(t.frozen || (t.parent && byId(t.parent).frozen));
const takesOf = t => (typeof LANES !== 'undefined' && LANES[t.id]) ? LANES[t.id].length : 0;
const autoRowsOf = t => (typeof AUTO !== 'undefined' && AUTO[t.id]) ? AUTO[t.id].length : 0;
const stereo = t => t.fmt !== 'mono';
function levelHTML(t, held) {
  const rails = (stereo(t) ? ['l', 'r'] : ['l']).map(ch => `<span class="rail"><i data-rail${ch}="${t.id}"></i><u data-peak${ch}="${t.id}"></u></span>`).join('');
  return `<span class="lvb ${held ? 'held' : ''}" data-drag="hvol" data-t="${t.id}" data-gain="${t.id}" style="--gain:${dbToPos(t.vol).toFixed(3)}" ${tip(`${dbText(t.vol)} dB · ${stereo(t) ? 'L above, R below' : 'mono'} — drag to change, ⇧ finer, double click for 0 dB`, '', 'track.set_gain')}><span class="chs">${rails}</span><s></s><b data-vol-text="${t.id}">${dbText(t.vol)}</b></span>`;
}
function hknob(t) {
  const p = t.pan, r = 6, pt = (d, rr) => { const a = d * Math.PI / 180; return [(8 + rr * Math.sin(a)).toFixed(2), (8 - rr * Math.cos(a)).toFixed(2)]; };
  const a = p / 100 * 135, [sx, sy] = pt(-135, r), [ex, ey] = pt(135, r), [vx, vy] = pt(a, r), [qx, qy] = pt(a, 2), [px, py] = pt(a, 5.5);
  return `<span class="hk" data-drag="hpan" data-t="${t.id}" ${tip(`Pan ${panText(p)} — drag left or right, double click to centre`, '', 'track.set_pan')}><svg viewBox="0 0 16 16" data-hknob="${t.id}"><path class="kt" d="M${sx} ${sy}A${r} ${r} 0 1 1 ${ex} ${ey}"/>${Math.abs(p) < 1 ? '' : `<path class="kv" d="M8 2A${r} ${r} 0 0 ${a > 0 ? 1 : 0} ${vx} ${vy}"/>`}<path class="kp" d="M${qx} ${qy}L${px} ${py}"/></svg></span>`;
}
function doors(t) {
  const n = t.fx.filter(f => f.on).length, off = t.fxoff && t.fx.length, icy = iced(t), rx = T.some(x => x.sends.some(s => s.to === t.id)), live = t.arm && t.input;
  let h = '';
  if (t.kind !== 'click') h += `<span class="tfxg ${off ? 'off' : ''} ${icy ? 'icy' : ''}"><button class="tq ${t.fx.length && !n ? 'byp' : ''}" data-act="fxpop" data-t="${t.id}" ${tip(`fx: ${t.fx.length} in the chain — click to open`, '', 'fx.open_chain')}>${ic('hfx' + (off || icy ? 0 : Math.min(3, n)))}</button>${t.fx.length ? `<button class="tpow" data-act="fxall" data-t="${t.id}" ${tip(icy ? 'Frozen: the chain plays as rendered audio' : off ? 'Switch the chain back on' : 'Bypass the whole chain', '', 'fx.toggle_chain_bypass')}></button>` : ''}</span>`;
  h += `<button class="tq io ${t.sends.length ? 'tx' : ''} ${rx ? 'rx' : ''} ${live ? 'live' : ''}" data-act="iopop" data-t="${t.id}" ${tip('io: input, sends, output, format and polarity', '', 'track.open_io')}>${ic('io')}</button>`;
  if (live) h += `<button class="tin" data-act="iopop" data-t="${t.id}" ${tip(`Input ${t.input} — click to pick another`, '', 'track.set_input')}>${ic('hinput')}<span>${esc(t.input.replace(/^in /, ''))}</span></button><button class="tq mon ${t.mon ? 'on' : ''}" data-tg="mon" data-t="${t.id}" ${tip(t.mon ? 'Turn input monitoring off' : 'Turn input monitoring on', '', 'track.toggle_monitor')}>${ic('hmon')}</button>`;
  if (t.inst) h += `<button class="tq" data-act="plug" data-t="${t.id}" data-v="inst" ${tip(`${t.inst}: open its window`, '', 'track.open_instrument')}>${ic('hinst')}</button>`;
  if (t.kind !== 'click') { const rows = autoRowsOf(t), mode = t.auto || 'read';
    h += `<span class="tab ${S.autoShown && rows ? 'on' : ''} ${mode === 'off' ? 'aoff' : ''}"><button class="tq" data-act="autoall" aria-expanded="${!!(S.autoShown && rows)}" ${tip(rows ? `${S.autoShown ? 'Hide' : 'Show'} its automation rows (${rows})` : 'Add an automation row', 'A', 'automation.toggle_rows')}>${ic('hauto')}</button>${t.auto ? `<button class="tq wide" data-act="auto" data-t="${t.id}" ${tip('Automation mode — click to step', '', 'automation.set_mode')}>${t.auto}</button>` : ''}</span>`; }
  const takes = takesOf(t); if (takes > 1) { const open = S.lanesOpen && S.lanesOpen.has(t.id); h += `<button class="tq ${open ? 'on' : ''}" data-act="lanes" data-t="${t.id}" aria-expanded="${!!open}" ${tip(`${open ? 'Hide' : 'Show'} the ${takes} take lanes`, 'T for all', 'lanes.toggle')}>${ic('hlanes')}</button>`; }
  if (t.kind === 'folder') h += `<button class="tq grp ${t.group ? 'on' : ''}" style="--gc:${tcol(t)}" data-tg="group" data-t="${t.id}" ${tip(t.group ? 'Edited as one — click to edit them apart' : 'Edit the folder’s tracks as one', '', 'track.toggle_edit_as_one')}>${ic('hgroup')}</button>`;
  return h;
}
function headerHTML(t, h, top, preview) {
  const two = h >= 46, icy = iced(t), sel = S.sel.has(t.id) && !preview, held = typeof drag !== 'undefined' && drag && drag.kind === 'vol' && drag.t === t;
  const ind = (t.parent ? 10 : 0), canArm = t.input && t.kind !== 'click';
  let l1 = (t.kind === 'folder' ? `<button class="hfold" data-act="fold" data-t="${t.id}" ${tip(t.open ? 'Fold' : 'Unfold', '', 'track.toggle_fold')}>${ic(t.open ? 'fdown' : 'right', 's12')}</button>` : '')
    + (t.frozen ? `<button class="tq frz on" data-tg="frozen" data-t="${t.id}" ${tip(`Unfreeze ${t.name}`, '', 'track.unfreeze')}>${ic('hfreeze')}</button>` : '')
    + `<span class="nm">${esc(t.name)}</span>${cmTrackPins(t)}`
    + `<button class="tl m ${t.mute ? 'on' : ''}" data-tg="mute" data-t="${t.id}" ${tip('Mute — swipe for more', '', 'track.toggle_mute')}>M</button>`
    + `<button class="tl s ${t.solo ? 'on' : ''}" data-tg="solo" data-t="${t.id}" ${tip('Solo — swipe for more, ⌘-click solos this one alone', '', 'track.toggle_solo')}>S</button>`
    + (canArm && !icy ? `<button class="tl r ${t.arm ? 'on' : ''}" data-tg="arm" data-t="${t.id}" ${tip('Arm for recording', '', 'track.toggle_arm')}>R</button>` : `<span class="tl gap" ${canArm ? tip('Frozen: unfreeze to record') : ''}></span>`)
    + hknob(t);
  return `<div class="hdr nh ${two ? '' : 'one'} ${sel ? 'sel' : ''} ${t.kind === 'folder' ? 'fold' : ''} ${t.parent ? 'child' : ''}" data-zone="header" data-t="${t.id}" style="top:${top}px;height:${h}px;padding-left:${12 + ind}px">
    <span class="bar" style="background:${tcol(t)};left:${ind}px"></span>${t.parent && byId(t.parent).group ? `<span class="gline" style="background:${tcol(byId(t.parent))}"></span>` : ''}
    <div class="hl">${l1}</div>${two ? `<div class="hl two">${doors(t)}</div>` : ''}${levelHTML(t, held)}</div>`;
}
function ioPop(tid, anchor) {
  closeFloats(); const t = byId(tid), wr = win.getBoundingClientRect(), r = anchor.getBoundingClientRect();
  const p = document.createElement('div'); p.className = 'pop';
  const out = t.out === 'master' ? 'Master' : byId(t.out).name, rx = T.filter(x => x.sends.some(s => s.to === t.id));
  p.innerHTML = `<div class="ph">${esc(t.name)} · I/O<span style="margin-left:auto;display:inline-flex;gap:3px"><button class="tb" data-tg="fmt" data-t="${t.id}" ${tip(t.fmt === 'mono' ? 'Mono — click for stereo' : 'Stereo — click for mono', '', 'track.set_format')}>${ic(t.fmt, 's12')}</button><button class="tb" data-tg="phase" data-t="${t.id}" ${tip('Invert the polarity', '', 'track.toggle_polarity')}>ø</button></span></div>`
    + `<div class="ph" style="padding-top:6px">${ic('hinput', 's12')}Input</div>` + (t.input && t.kind !== 'click' ? `<div class="irow" data-act="toast" data-v="Chooses the input of ${esc(t.name)}"><span class="name">${esc(t.input)}</span><span class="k">${t.arm ? 'armed' : ''}</span></div>` : `<div class="irow" data-act="toast" data-v="Gives ${esc(t.name)} an input"><span class="name" style="color:var(--faint)">No input</span></div>`)
    + (rx.length ? rx.map(x => `<div class="irow"><span class="name">← ${esc(x.name)}</span><span class="k">send</span></div>`).join('') : '')
    + `<div class="ph" style="padding-top:6px">${ic('path', 's12')}Sends</div>` + (t.sends.map(s => `<div class="irow" data-act="toast" data-v="Asks the send's level in the palette"><span class="name">→ ${esc(byId(s.to).name)}</span><span class="k">${dbText(s.lvl)} dB</span></div>`).join('') || '') + `<div class="irow add" data-act="toast" data-v="Chooses where to send in the palette">${ic('plus', 's12')}<span class="name">Add send</span></div>`
    + `<div class="ph" style="padding-top:6px">${ic('speaker', 's12')}Output</div><div class="irow" data-act="toast" data-v="Chooses where ${esc(t.name)} goes"><span class="name">→ ${esc(out)}</span></div>`;
  win.appendChild(p); placeFloat(p, r.left - wr.left, r.bottom - wr.top + 4);
}
function pinnedHTML() {
  const m = { id: 'master', name: 'Master', vol: S.masterVol ?? 0, fmt: 'stereo' }, mon = { id: 'monitor', name: 'Monitor', vol: S.monVol ?? 0, fmt: 'stereo' }, M = S.monitor || (S.monitor = {});
  const word = (k, n, t) => `<button class="word ${M[k] ? 'on' : ''}" data-act="monword" data-v="${k}" ${tip(t, '', 'monitor.toggle_' + k)}>${n}</button>`;
  return `<div class="pinned"><div class="phd">
    <div class="hdr nh" data-zone="pinned" data-t="master"><div class="hl"><span class="nm">Master</span></div><div class="hl two"><span class="tfxg"><button class="tq" data-act="toast" data-v="Opens the master’s fx chain" ${tip('fx of the master', '', 'fx.open_chain')}>${ic('hfx0')}</button></span></div>${levelHTML(m).replace('data-drag="hvol" ', '')}</div>
    <div class="hdr nh" data-zone="pinned" data-t="monitor"><div class="hl"><span class="nm">Monitor</span><button class="tl m ${M.mute ? 'on' : ''}" data-act="monword" data-v="mute" ${tip('Mute what you hear, not the render', '', 'monitor.toggle_mute')}>M</button><span class="tl gap"></span><span class="tl gap"></span><span class="hk"></span></div><div class="hl two">${word('dim', 'Dim', 'Dim by 20 dB')}${word('mono', 'Mono', 'Hear it in mono')}${word('swap', 'Swap', 'Swap left and right')}</div>${levelHTML(mon).replace('data-drag="hvol" ', '')}</div>
  </div></div>`;
}
function fitLines(root) {
  root.querySelectorAll('.hdr.nh .hl.two').forEach(line => {
    const end = line.getBoundingClientRect().bottom + .5, items = [...line.children];
    let at = items.findIndex(it => it.getBoundingClientRect().bottom > end); if (at < 0) return;
    const b = document.createElement('button'); b.className = 'tq more'; b.dataset.act = 'toast'; b.dataset.v = 'Makes the row taller to show every control';
    do { items.slice(at).forEach(it => it.remove()); b.textContent = '+' + (items.length - at); line.append(b); if (b.getBoundingClientRect().bottom <= end) break; } while (--at >= 0);
  });
}
function knobInner(p) {
  const r = 7, pt = (deg, rr) => { const a = deg * Math.PI / 180; return [(10 + rr * Math.sin(a)).toFixed(2), (10 - rr * Math.cos(a)).toFixed(2)]; };
  const a = p / 100 * 135, [sx, sy] = pt(-135, r), [ex, ey] = pt(135, r), [vx, vy] = pt(a, r), [px, py] = pt(a, 6.5), [qx, qy] = pt(a, 2.5);
  const lit = Math.abs(p) < 1 ? '' : `<path class="kv" d="M10 3 A${r} ${r} 0 0 ${a > 0 ? 1 : 0} ${vx} ${vy}" fill="none" stroke-width="2" stroke-linecap="round"/>`;
  return `<path class="kt" d="M${sx} ${sy} A${r} ${r} 0 1 1 ${ex} ${ey}" fill="none" stroke-width="2" stroke-linecap="round"/>${lit}<path class="kp" d="M${qx} ${qy} L${px} ${py}" stroke-width="1.6" stroke-linecap="round"/>`;
}
const knobHTML = (id, p, quiet) => `<span class="knob ${quiet && Math.abs(p) < 1 ? 'q' : ''}" data-drag="${quiet ? 'hpan' : 'pan'}" data-t="${id}" ${tip('Pan — drag up or right, ⇧ finer, double click to centre', '', 'track.set_pan')}><svg viewBox="1.5 1.5 17 17" data-knob="${id}">${knobInner(p)}</svg><b data-pan-text="${id}">${panText(p)}</b></span>`;
function rng(seed) { let s = seed >>> 0; return () => { s = (s * 1664525 + 1013904223) >>> 0; return s / 4294967296; }; }
const mk = (a, b, label, seed, o = {}) => ({ a, b, label, seed, fi: 0, fo: 0, gain: 0, ...o });
const ITEMS = {
  gl: [mk(2, 18.5, 'Guitar Left 2026-11-17 21.19.08', 1, { fi: .5 }), mk(18, 26, 'Guitar Left', 2, { fo: 1 })],
  drums: Array.from({ length: 13 }, (_, i) => mk(i * 2, i * 2 + 2, 'MIDI', 20 + i)),
  bass: [mk(2, 10, 'Bass riff', 40), mk(10, 18, 'Bass riff', 40), mk(18, 26, 'Riffage bass', 41)],
  vox: [mk(8, 18, 'Vocal take 3', 6, { fi: .25, fo: .75, gain: 1.5, warp: [3, 6.5], ratio: 1.02, gate: true }), mk(20, 26, 'Vocal', 7, { offline: true, gate: true })],
};
const col = name => getComputedStyle(win).getPropertyValue(name).trim();
function placePlayhead() {
  const ph = win.querySelector('.playhead'); if (!ph) return;
  const hw = parseInt(getComputedStyle(win).getPropertyValue('--hw'));
  const xx = hw + (S.pos - S.viewStart) * PXB; ph.style.left = xx + 'px'; ph.classList.toggle('rec', S.recording);
  const w = win.querySelector('.rows').clientWidth; ph.hidden = xx < hw || xx > w;
}
function globalsHTML() {
  const shown = GLANES.filter(([k]) => S.glanes[k]), off = GLANES.length - shown.length;
  const rows = [22, ...shown.map(l => l[2])];
  return `<div class="globals" data-zone="globals" style="height:${rows.reduce((a, b) => a + b, 0) + 1}px"><div class="gl" style="grid-template-rows:${rows.map(r => r + 'px').join(' ')}">
    <div>${off ? `<span class="ghid" data-act="glanemenu" ${tip(off + ' global lane' + (off > 1 ? 's' : '') + ' hidden — click to choose', '⌃G', 'view.toggle_lane')}>${off} hidden ▾</span>` : ''}</div>
    ${shown.map(([k, n]) => `<div><span>${n}</span><button class="geye" data-act="glane" data-v="${k}" ${tip('Hide the ' + n + ' lane', '', 'view.toggle_lane')}>${ic('eye', 's12')}</button></div>`).join('')}</div><canvas id="globals" data-act="ruler"></canvas></div>`;
}
