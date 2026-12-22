'use strict';
const MENUS = {
  item: ['Split items at cursor|S', 'Glue items|G', 'Duplicate items|⌘D', '-', 'Mute or unmute items|M', 'Reverse items|⌥R', 'Render items in place', 'Flatten items|⇧F', 'Set item gain', 'Even out item levels', 'Set fade in', 'Set fade out', '-', 'Split items at transients', 'Quantize transients', 'Align timing to track', 'Set transient sensitivity', 'Show or hide transients|⌥T', '-', 'Set stretch ratio', 'Varispeed', 'Clear warp', '-', 'Rename items', 'Properties…|⌘I', 'Add comment|⌥C', '-', 'Delete items|⌫'],
  midi: ['Split items at cursor|S', 'Glue items|G', 'Duplicate items|⌘D', '-', 'Mute or unmute items|M', 'Open in the Editor|⌘2', '-', 'Rename items', 'Properties…|⌘I', 'Add comment|⌥C', '-', 'Delete items|⌫'],
  take: ['Split items at cursor|S', 'Mute or unmute items|M', 'Reverse items|⌥R', 'Render items in place', 'Flatten items|⇧F', 'Set fade in', 'Set fade out', '-', 'Rename items', 'Properties…|⌘I', 'Add comment|⌥C', '-', 'Delete items|⌫'],
  lane: ['Hear lane alone', 'Rename lane', 'Move lane', '-', 'Clean up lanes', '-', 'Show or hide lanes', 'Show or hide all lanes|T'],
  xfade: ['Set crossfade length', 'Set crossfade shape', '-', 'Split items at cursor|S', 'Mute or unmute items|M', '-', 'Delete items|⌫'],
  auto: ['Clear automation in range', 'Move automation in range', '-', 'Set automation mode', 'Add automation lane', 'Show or hide automation lanes|A', '-', 'Rename automation lane', 'Remove automation lane'],
  empty: ['Select all items|⌘A', 'Set range to selected items', 'Clear time range', '-', 'Cut time|⌘X', 'Copy time|⌘C', 'Paste time|⌘V', 'Delete time|⇧⌫', 'Insert silence|⇧⌘E', 'Duplicate time|⌥⌘D', '-', 'Add marker|⌥M', 'Add section', 'Add comment here', '-', 'Add track|⌘T', 'Add track from preset', 'Show or hide all lanes|T', 'Show all tracks|⌃0', '-', 'Zoom in|⌘=', 'Zoom out|⌘−'],
  ruler: ['Turn the time range on or off', 'Clear time range', 'Set range to selected items', '-', 'Cut time|⌘X', 'Copy time|⌘C', 'Paste time|⌘V', 'Delete time|⇧⌫', 'Insert silence|⇧⌘E', 'Duplicate time|⌥⌘D', '-', 'Loop the range|L', 'Move cursor to range start', '-', 'Add marker|⌥M', 'Add section', 'Add comment here', '-', 'Set tempo', 'Set time signature'],
  comments: ['Add comment here', 'Comments|⌘5', '-', 'Show or hide comments'],
  section: ['Rename section', 'Set section colour', 'Comment on section', '-', 'Set range to section', 'Add section to arrangement', '-', 'Move section before the one before it', 'Move section after the one after it', 'Duplicate section with its time', '-', 'Add section', 'Add marker|⌥M', '-', 'Remove section|⌫', 'Delete section with its time'],
  marker: ['Rename section', 'Set section colour', '-', 'Add marker|⌥M', '-', 'Remove section|⌫'],
  sections: ['Add section', 'Add marker|⌥M', '-', 'Move cursor to previous section|⌥[', 'Move cursor to next section|⌥]', '-', 'Set range to selected items'],
  tempo: ['Set tempo', '-', 'Click on or off|C', 'Add click region'],
  signature: ['Set time signature'], key: ['Set the key'],
  note: ['Quantize notes|Q', 'Split notes|S', 'Glue notes|G', 'Mute or unmute notes|M', '-', 'Duplicate notes|⌘D', '-', 'Delete notes|⌫'],
};
const MACT = { 'Properties…': 'info', 'Add comment': 'cadd', 'Add comment here': 'caddhere', 'Comment on section': 'caddsec', 'Comments': 'cwin', 'Show or hide comments': 'ctoggle', 'Show or hide lanes': 'lanes', 'Show or hide all lanes': 'lanesall', 'Show or hide automation lanes': 'autoall', 'Show or hide transients': 'transients', 'Mute or unmute items': 'itemmute', 'Delete items': 'itemdel', 'Hear lane alone': 'audition', 'Clear time range': 'rangeclear', 'Turn the time range on or off': 'rangetoggle', 'Loop the range': 'loop', 'Add marker': 'addmarker', 'Set range to section': 'secrange', 'Add section to arrangement': 'arradd2', 'Show all tracks': 'setall', 'Open in the Editor': 'editoropen', 'Set automation mode': 'auto', 'Click on or off': 'click' };
function ctxMenu(x, y, kind, title, t = '', v = '') { menu(x, y, [...(title ? [{ h: title }] : []), ...MENUS[kind].map(s => { if (s === '-') return '-'; const [n, k] = s.split('|'); return { n, k, act: MACT[n] || 'toast', v: MACT[n] ? v : n, t }; })]); return true; }
function ctxExtra(e, x, y) {
  const el = e.target;
  if (el.id === 'edcv' && auOn()) { setMsg('A right click on a note: its menu is not acted out'); return true; }
  if (el.id === 'edcv') { const G = edGeo(), r = el.getBoundingClientRect(), mx = e.clientX - r.left, my = e.clientY - r.top, row = G && Math.floor((my - G.gy) / G.rh);
    if (!G || !G.drum || mx >= G.KW || my < G.gy || my >= G.gy + G.gh || !GM[row]) return false;
    S.ctxRow = row; menu(x, y, [{ h: `${GM[row][1]} · ${pname(GM[row][0])}` }, { n: 'Rename row', act: 'edrow', v: 'rename' }, { n: 'Change pitch…', act: 'edrow', v: 'pitch' }, '-', { n: 'Add row below', act: 'edrow', v: 'add' }, { n: 'Remove row', act: 'edrow', v: 'remove' }]); return true; }
  if (el.id === 'lanes') { const r = el.getBoundingClientRect(), h = hitLanes(e.clientX - r.left, e.clientY - r.top), row = h.row; S.ctxB = h.b;
    if (!row) return ctxMenu(x, y, 'empty');
    if (row.kind === 'auto') return ctxMenu(x, y, 'auto', row.au.name, row.t.id);
    if (h.cut != null && COMP[row.t.id][h.cut][3]) return ctxMenu(x, y, 'xfade', 'Crossfade');
    if (h.comp && h.it.pseudo) h.it = realise(row.t.id, h.piece);
    if (h.it) { if (!h.it.sel) { desel(); h.it.sel = true; drawLanes(); } S.ctxItem = [row.t.id, h.list.indexOf(h.it)]; return ctxMenu(x, y, row.kind === 'lane' ? 'take' : row.t.kind === 'midi' ? 'midi' : 'item', h.it.label || (row.kind === 'lane' ? row.ln.name : 'Item'), row.t.id, row.i ?? ''); }
    if (row.kind === 'lane') return ctxMenu(x, y, 'lane', row.ln.name, row.t.id, row.i);
    return ctxMenu(x, y, 'empty'); }
  if (el.id === 'globals') { const r = el.getBoundingClientRect(), mx = e.clientX - r.left, my = e.clientY - r.top, b = S.viewStart + mx / PXB; S.ctxB = b;
    if (my < 22) return ctxMenu(x, y, 'ruler');
    let oy = 22; for (const [k, n, lh] of GLANES.filter(([k]) => S.glanes[k])) { if (my < oy + lh) { if (k === 'sections') { const m = MARKERS.findIndex(mm => Math.abs((mm.b - S.viewStart) * PXB + 20 - mx) < 24), s = SECTIONS.find(q => q.a <= b && b < q.b); if (m >= 0) { S.pick = { m }; drawLanes(); return ctxMenu(x, y, 'marker', MARKERS[m].n); } if (s) { S.pick = { s: s.id }; drawLanes(); return ctxMenu(x, y, 'section', s.n, '', s.id); } }
        menu(x, y, [{ h: n + ' lane' }, ...MENUS[k].map(s => s === '-' ? '-' : (([nn, kk]) => ({ n: nn, k: kk, act: MACT[nn] || 'toast', v: nn }))(s.split('|'))), '-', { n: `Hide the ${n} lane`, act: 'glane', v: k }, { n: 'Hide all global lanes', k: '⌃G', act: 'glanesall' }]); return true; } oy += lh; }
    return false; }
  if (el.id === 'edcv') return ctxMenu(x, y, 'note', 'Notes');
  const sub = el.closest('.hdr.sub'); if (sub) { const t = sub.dataset.t, i = sub.dataset.i; return sub.dataset.zone === 'autohead' ? ctxMenu(x, y, 'auto', AUTO[t][+i].name, t) : ctxMenu(x, y, 'lane', i !== '' ? LANES[t][+i].name : 'Take lanes', t, i); }
  const hd = el.closest('.lhead, .mxbar'), pz = hd && hd.closest('[data-zone]'), pk = pz && { mixer: 'mixer', editor: 'editor', clickpanel: 'editor' }[pz.dataset.zone];
  if (pk && !el.closest('button')) { const tk = '<span style="width:13px;display:inline-block"></span>'; menu(x, y, [{ h: 'Panels' }, ...PANELS.map(([k, n, , key]) => ({ n: (vis(k) ? '✓ ' : tk) + n, k: key, act: 'panel', v: k })), '-', { n: tk + (S.out[pk] ? `${PNAME[pk]} back into the main window` : `${PNAME[pk]} in a window of its own`), act: S.out[pk] ? 'attach' : 'detach', v: pk }]); return true; }
  return false;
}
const ACT2 = {
  fxall: (v, tid) => { const t = byId(tid); if (iced(t)) return toast('Frozen: the chain plays as rendered audio. Unfreeze to switch it'); t.fxoff = !t.fxoff; S.msg = `${t.fxoff ? 'Bypassed' : 'Switched on'} the fx chain of ${t.name}`; closeFloats(); render(); },
  iopop: (v, tid, el) => ioPop(tid, el),
  hfreeze: (v, tid) => { const t = byId(tid); t.frozen = !t.frozen; if (t.frozen) t.arm = false; S.msg = t.frozen ? `Freeze “${t.name}”` : `Unfreeze “${t.name}”`; closeFloats(); render(); },
  monword: v => { const M = S.monitor || (S.monitor = {}); M[v] = !M[v]; S.msg = `Monitor: ${v} ${M[v] ? 'on' : 'off'}`; render(); },
  panel: v => { if (TASKS[v]) S.task[v] = S.task[v] ? null : TASK0(v);
    else if (v === 'click') { S.edClick = true; S.edWhy = null; showPanel('editor'); }
    else if (vis(v)) hidePanel(v); else { showPanel(v); if (v === 'editor') S.edWhy = null; }
    closeFloats(); render(); },
  panelshow: v => { showPanel(v); closeFloats(); render(); },
  detach: v => { S.out[v] = { ...OUT0[v] }; S.wopen[v] = true; if (S.panel === v) { const o = v === 'mixer' ? 'editor' : 'mixer'; if (S.out[o]) S.lower = false; else S.panel = o; }
    S.msg = `The ${PNAME[v].toLowerCase()} is in a window of its own: ${PANELS.find(p => p[0] === v)[3]} shows and hides it there`; closeFloats(); render(); },
  attach: v => { S.out[v] = null; S.wopen[v] = false; showPanel(v); S.msg = `The ${PNAME[v].toLowerCase()} is back in the main window`; closeFloats(); render(); },
  owclose: v => { if (TASKS[v]) S.task[v] = null; else S.wopen[v] = false; render(); },
  lanes: (v, tid) => { S.lanesOpen.has(tid) ? S.lanesOpen.delete(tid) : S.lanesOpen.add(tid); S.msg = `${S.lanesOpen.has(tid) ? 'Showed' : 'Hid'} the lanes of ${byId(tid).name}`; closeFloats(); render(); },
  lanesall: () => { const all = Object.keys(LANES); if (all.every(id => S.lanesOpen.has(id))) S.lanesOpen.clear(); else all.forEach(id => S.lanesOpen.add(id)); S.msg = S.lanesOpen.size ? 'Showed every track’s lanes' : 'Hid every track’s lanes'; closeFloats(); render(); },
  autoall: () => { S.autoShown = !S.autoShown; S.msg = S.autoShown ? 'Showed the automation lanes' : 'Hid the automation lanes'; closeFloats(); render(); },
  transients: () => { S.transients = !S.transients; closeFloats(); setMsg(S.transients ? 'Transients shown: edges snap to them, Tab steps through them' : 'Transients hidden'); drawLanes(); },
  audition: (v, tid) => { if (v === '') return; const L = LANES[tid], on = !L[+v].aud; L.forEach(l => l.aud = false); L[+v].aud = on; S.msg = on ? `Hearing ${L[+v].name} alone` : 'The comp plays again'; closeFloats(); render(); },
  itemmute: () => { const s = allItems().filter(i => i.sel); s.forEach(i => i.mute = !i.mute); closeFloats(); setMsg(s.length ? `${s[0].mute ? 'Muted' : 'Unmuted'} ${s.length} item${s.length > 1 ? 's' : ''}` : 'Mute: select an item first'); drawLanes(); },
  itemdel: () => { let n = 0; [...Object.values(ITEMS), ...Object.values(LANES).flat().map(l => l.items)].forEach(list => { for (let i = list.length - 1; i >= 0; i--) if (list[i].sel) { list.splice(i, 1); n++; } }); closeFloats(); setMsg(`Deleted ${n} item${n === 1 ? '' : 's'}`); drawLanes(); },
  rangeclear: () => { S.range = null; closeFloats(); setMsg('Cleared the time range'); drawLanes(); },
  rangetoggle: () => { if (S.range) S.range.on = !S.range.on; closeFloats(); drawLanes(); },
  addmarker: () => { MARKERS.push({ b: S.pos, n: 'Marker ' + (MARKERS.length + 1) }); closeFloats(); setMsg(`Marker added at bar ${Math.floor(S.pos) + 1}`); drawLanes(); },
  secrange: v => { const s = secById(v); S.range = { a: s.a, b: s.b, on: true }; closeFloats(); setMsg(`Range set to “${s.n}”`); drawLanes(); },
  arradd2: v => { const A = curArr() || ARRS[0]; S.arr = A.id; A.entries.push({ s: v, n: 1 }); S.msg = `Added “${secById(v).n}” to ${A.name}`; closeFloats(); render(); },
  editoropen: () => { closeFloats(); if (S.ctxItem) openEditor(S.ctxItem[0], S.ctxItem[1]); },
  lit: (v, t, el) => el.classList.toggle('on'),
  lit1: (v, t, el) => { [...el.parentElement.children].forEach(c => c.classList.toggle('on', c === el && el.parentElement.children.length > 1)); },
  edmap: (v, t, el) => { closeFloats(); const wr = win.getBoundingClientRect(), r = el.getBoundingClientRect(), own = edMap() !== 'General MIDI', tk = '<span style="width:13px;display:inline-block"></span>';
    menu(r.left - wr.left, r.top - wr.top - 34 - 24 * (Object.keys(MAPS).length + 5), [{ h: 'Drum map' }, ...Object.keys(MAPS).map(n => ({ n: (n === edMap() ? '✓ ' : tk) + n, k: n === 'General MIDI' ? 'built in' : '', act: 'edmapset', v: n })), '-',
      { n: tk + 'New map from this one…', act: 'edmapnew' }, { n: tk + 'New map from the notes in this item', act: 'toast', v: 'A map with a row for every pitch this item plays, named from the map in use' }, '-',
      { n: tk + 'Rename map…', act: 'toast', v: own ? 'The palette asks for the name' : 'General MIDI is built in: make a map from it first' }, { n: tk + 'Delete map', act: 'edmapdel' }, { n: tk + 'Show the file', act: 'toast', v: 'Shows drum-maps/' + edMap().toLowerCase().replace(/ /g, '-') + '.toml in the Finder' }]); },
  edmapset: v => { S.ed.map = v; GM = MAPS[v]; S.msg = `Drum map: ${v}`; closeFloats(); render(); },
  edmapnew: () => { let n = edMap() + ' copy'; while (MAPS[n]) n += ' 2'; MAPS[n] = GM.map(r => [...r]); S.ed.map = n; GM = MAPS[n]; S.msg = `New drum map “${n}”: the palette asks for its name`; closeFloats(); render(); },
  edmapdel: () => { const n = edMap(); closeFloats(); if (n === 'General MIDI') return toast('General MIDI is built in and stays'); delete MAPS[n]; S.ed.map = 'General MIDI'; GM = MAPS['General MIDI']; S.msg = `Deleted the drum map “${n}”: its tracks show General MIDI`; render(); },
  edrow: v => { const row = S.ctxRow; closeFloats(); if (GM[row] == null) return;
    if (v === 'rename') S.msg = `Rename “${GM[row][1]}” in place: Enter keeps it, Esc leaves it`;
    else if (v === 'pitch') S.msg = `The palette asks for the pitch of “${GM[row][1]}”: type it, or play the pad`;
    else if (v === 'add') { ownMap(); let p = 35; while (GM.some(g => g[0] === p)) p++; GM.splice(row + 1, 0, [p, 'New row']); S.msg = `Added a row for ${pname(p)}: play the pad or type to set its pitch`; }
    else if (v === 'remove') { ownMap(); const [g] = GM.splice(row, 1); S.msg = `Removed the row “${g[1]}”: its notes stay in the item`; }
    render(); },
  edch: (v, t, el) => { closeFloats(); const it = edItem(); if (!it) return; const wr = win.getBoundingClientRect(), r = el.getBoundingClientRect(), tk = '<span style="width:13px;display:inline-block"></span>', cnt = {};
    notesOf(S.ed.tid, it).forEach(n => { const c = n.ch || 1; (cnt[c] = cnt[c] || [0, 0])[0]++; }); ctlOf(it, 'cc1'); Object.values(it.ctl).flat().forEach(ev => { const c = ev.ch || 1; (cnt[c] = cnt[c] || [0, 0])[1]++; });
    const used = Object.keys(cnt).map(Number).sort((p, q) => p - q), cur = edCh(), nsel = notesOf(S.ed.tid, it).filter(n => n.sel).length;
    menu(r.left - wr.left, r.top - wr.top - 34 - 24 * (used.length + 5), [{ h: 'Channel shown and edited' }, { n: (cur ? tk : '✓ ') + 'All channels', act: 'edchset', v: '0' },
      ...used.map(c => ({ n: (cur === c ? '✓ ' : tk) + 'Channel ' + c, k: [cnt[c][0] ? cnt[c][0] + ' notes' : '', cnt[c][1] ? cnt[c][1] + ' events' : ''].filter(Boolean).join(' · '), act: 'edchset', v: c })),
      { n: tk + 'Other channel…', act: 'edchother', v: 'show' }, '-', { n: (S.ed.ghosts === false ? tk : '✓ ') + 'Show the other channels faintly', act: 'edghost' }, '-',
      { n: tk + `Set channel of the selection…`, k: nsel ? nsel + ' notes' : 'nothing selected', act: 'edchother', v: 'set' }]); },
  edchset: v => { const it = edItem(); it.edch = +v; notesOf(S.ed.tid, it).forEach(n => { if (!edOn(n)) n.sel = false; }); S.msg = +v ? `Channel ${v}: new notes and events go there, the others are faint` : 'All channels are shown and edited'; closeFloats(); render(); },
  edghost: () => { S.ed.ghosts = S.ed.ghosts === false; S.msg = S.ed.ghosts ? 'The other channels are shown faintly' : 'The other channels are hidden'; closeFloats(); render(); },
  edchother: v => { const it = edItem(), sel = notesOf(S.ed.tid, it).filter(n => n.sel), evs = Object.values(it.ctl || {}).flat().filter(ev => ev.sel); closeFloats(); if (v === 'set' && !sel.length && !evs.length) return setMsg('Set channel: select notes or events first');
    S.pal = { mode: 'choose', q: '', hi: 0, cmd: { n: v === 'set' ? 'Channel for the selection' : 'Channel to show and edit', choose: () => [...Array(16).keys()].map(c => ['Channel ' + (c + 1), '']), pick: c => { const ch = +c.slice(8);
      if (v === 'set') { [...sel, ...evs].forEach(q => { q.ch = ch; q.sel = edCh() ? ch === edCh() : q.sel; }); S.msg = `Moved ${sel.length + evs.length} to channel ${ch}`; } else { it.edch = ch; notesOf(S.ed.tid, it).forEach(n => { if (!edOn(n)) n.sel = false; }); S.msg = `Channel ${ch}: new notes and events go there`; } render(); } } }; hideTip(); drawPal(); },
  edlane: v => { const [li, k] = v.split(':'); edLanes()[+li] = k; S.msg = k === 'vel' ? 'The lane shows velocity' : `The lane shows the item’s ${EDL[k][0].toLowerCase()}`; closeFloats(); render(); },
  edlaneadd: v => { closeFloats(); const G = edGeo(), L = edLanes(); if (G && G.gh - ED.VEL < 6 * G.rh) return setMsg('No room for another lane: the grid keeps six rows. Make the Editor taller'); const it = edItem(), k = laneKeys(it).find(q => !L.includes(q)) || 'cc' + [...Array(128).keys()].find(n => !L.includes('cc' + n)); L.splice(+v + 1, 0, k); S.msg = `Added a lane for ${EDL[k][0].toLowerCase()}`; render(); },
  edlanedel: v => { closeFloats(); const L = edLanes(); if (L.length < 2) return setMsg('The last lane stays: choose what it shows'); const [k] = L.splice(+v, 1); S.msg = `Removed the lane for ${EDL[k][0].toLowerCase()}: what it showed stays in the item`; render(); },
  edlanename: v => { closeFloats(); const k = edLanes()[+v]; setMsg(k === 'vel' ? 'Velocity has no other name' : `Type a name for ${EDL[k][1] || EDL[k][0]} on this track: Enter keeps it, an empty name gives the usual one back`); },
  edlaneother: v => { const it = edItem(), has = k => ctlOf(it, k).length ? 'in this item' : '', all = [...Array(128).keys()].map(n => 'cc' + n).sort((p, q) => (has(q) ? 1 : 0) - (has(p) ? 1 : 0)), label = k => (EDL[k][1] ? EDL[k][1] + ' · ' : '') + EDL[k][0];
    S.pal = { mode: 'choose', q: '', hi: 0, cmd: { n: 'Controller for this lane', choose: () => all.map(k => [label(k), has(k)]), pick: c => { const k = all.find(q => label(q) === c); edLanes()[+v] = k; S.msg = `The lane shows the item’s ${EDL[k][0].toLowerCase()}`; render(); } } }; closeFloats(); hideTip(); drawPal(); },
  edmode: v => { if (v === '0' && !byId(S.ed.tid).drum) return; byId(S.ed.tid).drum = v === '1'; S.msg = v === '1' ? 'Drum grid: General MIDI' : 'Piano roll'; render(); },
  edgrid: (v, t, el) => { closeFloats(); const wr = win.getBoundingClientRect(), r = el.getBoundingClientRect(), g = edG(), G = edGeo(), tk = '<span style="width:13px;display:inline-block"></span>', ck = on => on ? '✓ ' : tk;
    const div = (n, m, name, k) => ({ n: ck(g.n === n && g.m === m) + name, k, act: 'edgriddiv', v: n + ':' + m });
    menu(r.left - wr.left, r.top - wr.top - 34 - 24 * 17, [{ h: 'The Editor’s grid' }, { n: ck(g.v === 'auto') + 'Follows the zoom', k: 'now ' + valueText(edGridBase(G ? G.ppb : 60)), act: 'edgridset', v: 'auto' },
      ...GRID_VALUES.map(b => ({ n: ck(g.v === b) + valueText(b), act: 'edgridset', v: b })), '-', { h: 'Each step' },
      div(1, 1, 'Straight'), div(2, 3, 'Dotted', '2 in the time of 3'), div(3, 2, 'Triplets', '3 in the time of 2'), div(5, 4, 'Quintuplets', '5 in the time of 4'), div(7, 4, 'Septuplets', '7 in the time of 4'),
      { n: ck(![1, 2, 3, 5, 7].includes(g.n) || (g.n === 2 && g.m !== 3)) + 'Other tuplet…', k: ![1, 2, 3, 5, 7].includes(g.n) ? g.n + ':' + g.m : '', act: 'edgridother' }]); },
  edgridset: v => { edG().v = v === 'auto' ? 'auto' : +v; S.msg = `Grid: ${gridText(edGeo())}${v === 'auto' ? ': the finest the zoom leaves room for' : ''}`; closeFloats(); render(); },
  edgriddiv: v => { const [n, m] = v.split(':').map(Number); Object.assign(edG(), { n, m }); S.msg = `Grid: ${gridText(edGeo())}`; closeFloats(); render(); },
  edgridother: () => { closeFloats(); const list = []; for (let n = 2; n <= 16; n++) if (n & (n - 1)) list.push([`${n} in the time of ${tupletIn(n)}`, TUPLETS[n] || '']); list.push(['4 in the time of 3', 'duplets of a dotted beat'], ['6 in the time of 4', ''], ['7 in the time of 8', '']);
    S.pal = { mode: 'choose', q: '', hi: 0, cmd: { n: 'Tuplet: n in the time of m (type 5, 7:8, 11)', choose: () => list, pick: c => { const [n, , , , m] = c.split(' ').map(Number); Object.assign(edG(), { n, m }); S.msg = `Grid: ${gridText(edGeo())}`; render(); } } }; hideTip(); drawPal(); },
  edqs: v => { S.ed.q = +v; render(); },
  edq: () => edKey({ key: 'q' }, 'q'),
  edkey: (v, t, el) => { closeFloats(); const wr = win.getBoundingClientRect(), r = el.getBoundingClientRect(), k = S.ed.key, p = document.createElement('div'); p.className = 'pop';
    p.innerHTML = `<div class="ph">The key at the playhead</div>${sbt('No key', !k, 'edkeyset', 'none')}<div class="kpop roots" style="margin:6px 0">${NOTE.map((n, i) => sbt(n, k && k.root === i, 'edkeyset', 'r:' + i)).join('')}</div><div class="kpop">${Object.keys(SCALES).map(s => sbt(s, k && k.scale === s, 'edkeyset', 's:' + s)).join('')}</div>`;
    placeFloat(p, r.left - wr.left - 120, r.bottom - wr.top + 4); },
  edkeyset: v => { const k = S.ed.key || { root: 4, scale: 'Minor' }; if (v === 'none') S.ed.key = null; else { if (v[0] === 'r') k.root = +v.slice(2); else k.scale = v.slice(2); S.ed.key = k; } S.msg = S.ed.key ? `Key: ${NOTE[k.root]} ${k.scale}` : 'No key'; closeFloats(); render(); },
  arrchoose: v => { S.arr = v || null; S.arrAt = null; if (S.arr) S.loop = false; S.msg = S.arr ? `Plays the arrangement “${curArr().name}” (the loop is off: with it on, the timeline plays as it lies)` : 'The timeline plays as it lies'; closeFloats(); render(); },
  arrnew: () => { const id = 'a' + Date.now(); ARRS.push({ id, name: 'Arrangement ' + (ARRS.length + 1), entries: [...SECTIONS].sort((p, q) => p.a - q.a).map(s => ({ s: s.id, n: 1 })) }); S.arr = id; S.msg = 'New arrangement: the palette asks for its name'; render(); },
  arrduplicate: () => { const A = curArr(), id = 'a' + Date.now(); ARRS.push({ id, name: A.name + ' 2', entries: A.entries.map(en => ({ ...en })) }); S.arr = id; render(); },
  arrrename: () => { setMsg('Rename: the palette asks for the name'); toast('The palette asks for the name'); },
  arrdelete: () => { const A = curArr(); ARRS.splice(ARRS.indexOf(A), 1); S.arr = null; S.msg = `Deleted the arrangement “${A.name}”`; render(); },
  arrapply: () => { setMsg('Apply: the timeline is rewritten to lie as the arrangement plays (one undo step)'); toast('The timeline now lies as “' + curArr().name + '” plays'); },
  arrgo: v => { const A = curArr(); if (!S.playing && A) setPos(secById(A.entries[+v].s).a); },
  arradd: (v, t, el, e) => { const A = curArr(); if (!e || e.detail < 2) return; if (!A) return setMsg('Choose an arrangement above to play and change it'); A.entries.push({ s: v, n: 1 }); S.msg = `Added “${secById(v).n}” to ${A.name}`; render(); },
  arrrep: v => { const [i, d] = v.split(':').map(Number), en = curArr().entries[i]; en.n = clamp(en.n + d, 1, 99); render(); },
  arrdel: v => { curArr().entries.splice(+v, 1); render(); },
  rtick: v => { S.rtick.has(v) ? S.rtick.delete(v) : S.rtick.add(v); render(); },
  rset: v => { const [n, i] = v.split(':'); S.rset[n] = +i; render(); },
  rgo: () => { const files = renderNames().filter(n => !n.why).map(n => [n.name, `−${(13 + Math.random() * 4).toFixed(1)} LUFS · −1.0 dBTP`]); S.jobs.push({ id: S.jobs.length + 1, p: 0, files }); S.msg = `Rendering ${files.length} file${files.length === 1 ? '' : 's'}`; render(); },
  rcancel: v => { S.jobs = S.jobs.filter(j => j.id !== +v); S.msg = 'Render cancelled'; render(); },
  clv: v => { const [i, k] = v.split(':').map(Number), b = CLICKS[i], o = [1, .6, .35, 0]; b.lv[k] = o[(o.indexOf(b.lv[k]) + 1) % 4]; b.own = true; render(); },
  csplit: v => { const [i, n] = v.split(':').map(Number), b = CLICKS[i]; b.split = n; b.own = true; b.lv = Array.from({ length: 4 * n }, (_, k) => k === 0 ? 1 : k % n ? .35 : .6); render(); },
  csound: v => { S.clickSound = +v; render(); },
  palpick: v => { const P = S.pal; P.hi = +v; const r = palRows()[P.hi]; if (P.mode === 'choose') { const c = P.cmd; if (c.pick) { closePal(); return c.pick(r.n); } return runCmd(c, `${c.n}: ${r.n}`); } if (r.c.args) { P.mode = 'options'; P.cmd = r.c; return drawPal(); } if (r.c.choose) { P.mode = 'choose'; P.cmd = r.c; P.q = ''; P.hi = 0; return drawPal(); } runCmd(r.c); },
  closepal: () => closePal(),
  openpal: () => openPal(),
  place: v => { S.settings = v; render(); },
  closesettings: () => { S.settings = null; render(); },
  closeabout: () => { S.about = null; render(); },
  aboutpick: v => { S.about.i = +v; fillAbout(); },
};
Object.assign(ACT2, CMACT, FIACT); { const open = ACT2.panel, show = ACT2.panelshow; ACT2.panel = v => { if (v === 'comments' && !S.task.comments) S.cshow = true; open(v); }; ACT2.panelshow = v => { if (v === 'comments') S.cshow = true; show(v); }; }
function keys2(e, k) {
  if (e.key === 'Escape') { if (S.settings) { S.settings = null; render(); return true; }
    if (S.thread && !drag && !S.pal) { cmClose(); drawLanes(); return true; }
    if (!drag && !S.pal && (S.task.render || S.task.media)) { S.task[S.task.media ? 'media' : 'render'] = null; render(); return true; }
    if (S.sheet || S.detail || S.plugwins.length || win.querySelector('.menu, .pop') || drag) return false;
    if (allItems().some(i => i.sel)) { desel(); drawLanes(); return true; } if (S.range) { S.range = null; setMsg('Cleared the time range'); drawLanes(); return true; } return false; }
  if (e.metaKey && k === 'k') { openPal(); return true; }
  if (e.metaKey && k === 'i') { if (S.task.props) { S.task.props = null; render(); } else ACT2.info(); return true; }
  if (e.metaKey && k === ',') { S.settings = 'Appearance'; render(); return true; }
  if (e.metaKey && /^[1-5]$/.test(k)) { ACT2.panel(['mixer', 'editor', 'render', 'arrangement', 'comments'][+k - 1]); return true; }
  if (S.focus === 'editor' && vis('editor') && !S.edClick && !e.ctrlKey && edKey(e, k)) return true;
  if (e.altKey && e.code === 'KeyT') { ACT2.transients(); return true; }
  if (e.altKey && e.code === 'KeyM') { ACT2.addmarker(); return true; }
  if (e.altKey && e.code === 'KeyC') { ACT2.cadd(''); return true; }
  if (e.metaKey || e.ctrlKey || e.altKey) return false;
  if (k === 't') { ACT2.lanesall(); return true; }
  if (k === 'a') { ACT2.autoall(); return true; }
  if (k === 'm') { ACT2.itemmute(); return true; }
  if (k === 'l' && !(S.range && S.range.on)) { setMsg('no range to loop'); return true; }
  if (e.key === 'Backspace' || e.key === 'Delete') { if (S.pick && S.pick.s) { const s = secById(S.pick.s); SECTIONS.splice(SECTIONS.indexOf(s), 1); ARRS.forEach(A => A.entries = A.entries.filter(en => en.s !== s.id)); S.pick = null; S.msg = `Removed the section “${s.n}”`; render(); } else if (S.pick && S.pick.m != null) { MARKERS.splice(S.pick.m, 1); S.pick = null; drawLanes(); } else ACT2.itemdel(); return true; }
  if (k === 's') { const at = S.pos; let n = 0; Object.values(ITEMS).forEach(list => list.filter(i => i.sel && at > i.a && at < i.b).forEach(it => { list.splice(list.indexOf(it) + 1, 0, { ...it, a: at, off: (it.off || 0) + at - it.a, fi: 0, warp: [], notes: undefined }); it.b = at; it.fo = 0; n++; })); setMsg(n ? `Split ${n} item${n > 1 ? 's' : ''} at the cursor` : 'Split: no selected item lies under the cursor'); drawLanes(); return true; }
  return false;
}
function finishRecording() {
  const a = S.recFrom, b = S.recTo; if (a == null || b - a < .5) return;
  const names = [];
  T.filter(t => t.arm && t.kind === 'audio' && isShown(t)).forEach(t => {
    if (!LANES[t.id]) { const its = ITEMS[t.id] || []; LANES[t.id] = [{ name: 'Take 1', c: (t.c + 2) % 6, items: its }]; let end = 0; COMP[t.id] = its.map(i => { const p = [Math.max(i.a, end), i.b, 0]; end = i.b; return p; }); delete ITEMS[t.id]; }
    const L = LANES[t.id]; L.push({ name: 'Take ' + (L.length + 1), c: [4, 5, 0, 1, 2, 3].filter(c => c !== t.c)[L.length % 5], items: [mk(a, b, '', 50 + L.length * 7 + t.c)] });
    activate(t.id, L.length - 1, a, b); S.lanesOpen.add(t.id); names.push(t.name);
  });
  if (names.length) S.msg = `Recorded a take on ${names.join(' and ')}: it plays, and the lanes are open`;
  S.recFrom = null; render();
}
function extraTick(dt) {
  if (S.recording && !S._rec) { S.recFrom = S.pos; } if (S.recording) { S.recTo = S.pos; drawLanes(); }
  if (!S.recording && S._rec) setTimeout(finishRecording); S._rec = S.recording;
  const A = curArr(), route = S.playing && A && A.entries.length && !S.loop && !S.recording;
  if (route) { const flat = arrFlat(A);
    if (S.arrAt == null) { const i = flat.findIndex(f => f.s.a <= S.pos && S.pos < f.s.b); S.arrAt = i < 0 ? 0 : i; if (i < 0) S.pos = flat[0].s.a; render(); }
    else if (S.pos >= flat[S.arrAt].s.b) { if (S.arrAt + 1 < flat.length) { S.arrAt++; S.pos = flat[S.arrAt].s.a; if (S.pos < S.viewStart) { S.viewStart = Math.max(0, S.pos - 1); } render(); } else { S.playing = false; S.arrAt = null; S.pos = S.playFrom; S.msg = `“${A.name}” played to its end`; render(); } } }
  else if (S.arrAt != null && !S.playing) { S.arrAt = null; render(); }
  if (S.playing) { win.querySelectorAll('[data-auval]').forEach(el => { const [id, i] = el.dataset.auval.split(':'); el.textContent = autoText(AUTO[id][+i], S.pos); }); if (vis('editor')) drawEditor(); }
  S.jobs.forEach(j => { if (j.p >= 1) return; j.p = Math.min(1, j.p + dt / (1.5 * j.files.length)); const bar = win.querySelector(`[data-jobbar="${j.id}"]`), tx = win.querySelector(`[data-job="${j.id}"]`); if (bar) bar.style.width = j.p * 100 + '%'; if (tx) tx.textContent = `${Math.min(j.files.length, Math.floor(j.p * j.files.length) + 1)} of ${j.files.length}`; if (j.p >= 1) { S.msg = `Rendered ${j.files.length} file${j.files.length === 1 ? '' : 's'}`; render(); } });
}
DEMOS.headers = () => { calm(); S.lower = false; S.sel = new Set(['gl']); S.pathSel = new Set(['gl']); S.msg = 'Track headers: two lines, Master and Monitor pinned under them'; };
