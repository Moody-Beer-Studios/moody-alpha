'use strict';
let tipT = null, tipEl = null, lastTip = 0;
function hideTip() { clearTimeout(tipT); if (tipEl) { tipEl.remove(); tipEl = null; lastTip = Date.now(); } }
win.addEventListener('mouseover', e => {
  let el = e.target.closest('[data-tip]');
  const cut = e.target.closest('.status .msg'); if (cut) { if (cut.scrollWidth > cut.clientWidth) { cut.dataset.tip = cut.textContent.replace(/\|/g, '/') + '||'; cut.dataset.whole = '1'; el = cut; } else { delete cut.dataset.tip; if (el === cut) el = null; } }
  if (!el || drag) return;
  hideTip();
  const delay = Date.now() - lastTip < 1000 ? 0 : 600;
  tipT = setTimeout(() => {
    const [n, k, a] = el.dataset.tip.split('|'); const wr = win.getBoundingClientRect(), r = el.getBoundingClientRect();
    tipEl = document.createElement('div'); tipEl.className = 'tip'; tipEl.innerHTML = `<span>${n}</span>${k ? `<span class="k">${k}</span>` : ''}${a ? `<span class="a">${a}</span>` : ''}`;
    if (el.dataset.whole) tipEl.classList.add('whole');
    win.appendChild(tipEl);
    let x = r.left - wr.left + r.width / 2 - tipEl.offsetWidth / 2; x = Math.max(6, Math.min(wr.width - tipEl.offsetWidth - 6, x));
    let y = r.bottom - wr.top + 6; if (y + 30 > wr.height) y = r.top - wr.top - Math.max(30, tipEl.offsetHeight + 6);
    tipEl.style.left = x + 'px'; tipEl.style.top = y + 'px';
  }, delay);
});
win.addEventListener('mouseout', e => { if (e.target.closest('[data-tip]')) hideTip(); });
function closeFloats() { win.querySelectorAll('.menu, .pop').forEach(m => m.remove()); }
function placeFloat(el, x, y) { win.appendChild(el); const wr = win.getBoundingClientRect(); x = Math.min(x, wr.width - el.offsetWidth - 6); y = Math.min(y, wr.height - el.offsetHeight - 6); el.style.left = Math.max(6, x) + 'px'; el.style.top = Math.max(6, y) + 'px'; }
function menu(x, y, items) {
  closeFloats(); const m = document.createElement('div'); m.className = 'menu';
  m.innerHTML = items.map(i => i === '-' ? '<hr>' : i.h ? `<div class="mh">${i.h}</div>` : `<div class="mi" data-act="${i.act}" data-v="${i.v || ''}" data-t="${i.t || ''}">${i.n}${i.k ? `<span class="k">${i.k}</span>` : ''}</div>`).join('');
  placeFloat(m, x, y);
}
win.addEventListener('contextmenu', e => {
  e.preventDefault(); hideTip();
  const wr = win.getBoundingClientRect(), x = e.clientX - wr.left, y = e.clientY - wr.top;
  if (ctxExtra(e, x, y)) return;
  const ln = e.target.closest('[data-lane]'); if (ln) return glaneMenu(x, y, ln.dataset.lane);
  const z = e.target.closest('[data-zone]'); if (!z) return;
  const zone = z.dataset.zone, tid = z.dataset.t;
  if (zone === 'globals') return glaneMenu(x, y);
  if (zone === 'header' && tid) { if (!S.sel.has(tid)) { S.sel = new Set([tid]); S.pathSel = new Set([tid]); render(); }
    const t = byId(tid);
    return menu(x, y, [{ h: t.name }, { n: 'Rename', k: '⏎', act: 'toast', v: 'Edits the name in place' }, { n: 'Colour…', act: 'toast', v: 'Chooses a colour' }, '-',
      { n: 'Hide track', k: '⌃H', act: 'eye', t: tid }, { n: 'Show only this track', act: 'only', t: tid }, { n: 'Show its path in the mixer', act: 'pathof', t: tid }, '-',
      ...(t.kind === 'click' ? [] : [{ n: t.frozen ? 'Unfreeze' : 'Freeze', act: 'hfreeze', t: tid }]), { n: 'Add comment', act: 'cadd', v: 'track', t: tid }, { n: 'Open in the inspector', k: 'I', act: 'left', v: 'inspector' }, ...(t.inst || t.fx.length ? [{ n: 'Show fx windows', k: 'V', act: 'vkey' }] : []), '-',
      ...headMenu()]); }
  if (zone === 'status') return menu(x, y, [{ n: 'Message history', act: 'toast', v: 'Shows the last twenty messages' }]);
  if (zone === 'mixer') { if (tid && !S.sel.has(tid)) { S.sel = new Set([tid]); render(); }
    return menu(x, y, [...(tid ? [{ h: byId(tid).name }, { n: 'Hide track', k: '⌃H', act: 'eye', t: tid }, { n: 'Show its path', act: 'pathof', t: tid }, '-'] : []), { n: (S.mixerMode === 'shown' ? '✓ ' : '') + 'What the timeline shows', act: 'mmode', v: 'shown' }, { n: (S.mixerMode === 'path' ? '✓ ' : '') + 'The path of the selection', act: 'mmode', v: 'path' }, '-', { n: (S.mixerWide ? '✓ ' : '') + 'Wide strips', act: 'wide' }]); }
  if (zone === 'arrange' || zone === 'left') return menu(x, y, [{ n: 'Add track', k: '⌘T', act: 'toast', v: 'Adds a track' }, { n: 'Show all tracks', k: '⌃0', act: 'setall' }, '-', ...headMenu()]);
});
function fxPop(tid, anchor) {
  closeFloats(); const t = byId(tid); const wr = win.getBoundingClientRect(), r = anchor.getBoundingClientRect();
  const p = document.createElement('div'); p.className = 'pop';
  p.innerHTML = `<div class="ph">${ic('fx', 's12')}${esc(t.name)} · fx chain</div>` + (t.inst ? `<div class="irow" data-act="plug" data-t="${t.id}" data-v="inst"><i class="dot"></i><span class="name">${esc(t.inst)}</span><button class="rm" data-act="rmfx" data-t="${t.id}" data-v="inst" ${tip('Remove', '', 'fx.remove')}>${ic('close', 's12')}</button></div>` : '') +
    t.fx.map((f, i) => `<div class="irow" data-act="plug" data-t="${t.id}" data-v="${i}"><i class="dot ${f.on ? '' : 'off'}" data-act="bypass" data-t="${t.id}" data-v="${i}" ${tip('Bypass', '', 'fx.toggle_bypass')}></i><span class="name">${esc(f.n)}</span>${f.plug ? '' : `<span class="k">built-in</span>`}<button class="rm" data-act="rmfx" data-t="${t.id}" data-v="${i}" ${tip('Remove', '', 'fx.remove')}>${ic('close', 's12')}</button></div>`).join('') +
    `<div class="irow add" data-act="toast" data-v="Chooses an fx in the palette">${ic('plus', 's12')}<span class="name">Add fx</span><span class="k">palette</span><span class="rm"></span></div>` +
    (t.sends.length ? `<div class="ph" style="padding-top:8px">${ic('path', 's12')}Sends</div>` + t.sends.map(s => `<div class="irow" data-act="toast" data-v="Asks the send's level in the palette"><span class="name">→ ${esc(byId(s.to).name)}</span><span class="k mono">${s.lvl} dB</span><button class="rm" data-act="toast" data-v="Removes the send" ${tip('Remove', '', 'send.remove')}>${ic('close', 's12')}</button></div>`).join('') : '');
  placeFloat(p, r.left - wr.left, r.bottom - wr.top + 4);
}
function setTool(k) { S.tool = k; render(); }
function play(toggle = true) {
  if (S.playing && toggle) { S.playing = false; S.recording = false; S.pos = S.playFrom; render(); return; }
  if (!S.playing) { S.playFrom = S.pos; S.playing = true; last = performance.now(); render(); }
}
function act(a, el, e) {
  const v = el.dataset.v, tid = el.dataset.t;
  if (ACT2[a]) return ACT2[a](v, tid, el, e);
  switch (a) {
    case 'tool': return setTool(v);
    case 'play': return play();
    case 'stop': if (!S.playing) { S.pos = 0; S.viewStart = 0; } S.playing = false; S.recording = false; return render();
    case 'record': S.recording = !S.recording; if (S.recording && !S.playing) { S.playFrom = S.pos; S.playing = true; last = performance.now(); } return render();
    case 'prevsec': S.pos = S.pos > 18.01 ? 18 : S.pos > 2.01 ? 2 : 0; return render();
    case 'nextsec': S.pos = S.pos < 2 ? 2 : S.pos < 18 ? 18 : 26; return render();
    case 'loop': S.loop = !S.loop; return render();
    case 'preroll': S.preroll = !S.preroll; return render();
    case 'click': S.click = !S.click; byId('click').mute = !S.click; return render();
    case 'swap': if (e && e.target.tagName === 'INPUT') return;
    {
      const ix = [...el.parentElement.children].indexOf(el), now = performance.now(), dbl = S.lcdPress && S.lcdPress.ix === ix && now - S.lcdPress.t < 400;
      S.lcdPress = dbl ? null : { ix, t: now };
      S.primaryBars = !S.primaryBars; render();
      if (dbl) setTimeout(() => editPos(win.querySelectorAll('.lcd .col')[ix]));
      return; }
    case 'snap': S.snapOn = !S.snapOn; return render();
    case 'tap': {
      const now = performance.now(); S.taps = S.taps.filter(x => now - x < 2000 * 8).concat(now);
      if (S.taps.length > 1 && now - S.taps[S.taps.length - 2] > 2000) S.taps = [now];
      S.taps = S.taps.slice(-9);
      if (S.taps.length > 1) { S.bpm = Math.max(30, Math.min(300, Math.round(60000 * (S.taps.length - 1) / (now - S.taps[0])))); const b = win.querySelector('#bpm'); if (b) b.textContent = S.bpm; }
      return; }
    case 'left': S.left = S.left === v && !el.closest('.menu') ? null : v; closeFloats(); return render();
    case 'mixer': return ACT2.panel('mixer');
    case 'mmode': S.mixerMode = v; showPanel('mixer'); closeFloats(); return render();
    case 'wide': case 'setwide': S.mixerWide = a === 'wide' ? !S.mixerWide : v === '1'; return render();
    case 'fold': byId(tid).open = !byId(tid).open; return render();
    case 'fxpop': return fxPop(tid, el);
    case 'plug': closeFloats(); openPlug(tid, v === 'inst' ? 'inst' : +v); return render();
    case 'params':
      closeFloats();
      if (e && e.detail >= 2) { openPlug(tid, +v); return render(); }
      S.detail = S.detail && S.detail.t === tid && S.detail.i === +v ? null : { t: tid, i: +v }; return render();
    case 'eqthumb': { if (!tid) return; const t = byId(tid); let i = t.fx.findIndex(f => f.n === 'EQ');
      if (i < 0) { t.fx.unshift({ n: 'EQ', on: true }); i = 0; S.detail = null; S.plugwins = S.plugwins.filter(p => p.t !== tid || p.v === 'inst'); S.msg = `Added an EQ at the head of ${t.name}'s chain`; }
      closeFloats();
      if (el.closest('.lower')) S.detail = { t: tid, i }; else if (!S.plugwins.some(p => p.key === tid + ':' + i)) openPlug(tid, i);
      return render(); }
    case 'closedetail': S.detail = null; return render();
    case 'glane': { S.glanes[v] = !S.glanes[v]; S.glanesAll = null; const n = GLANES.find(l => l[0] === v)[1]; S.msg = `${S.glanes[v] ? 'Showed' : 'Hid'} the ${n} lane`; closeFloats(); return render(); }
    case 'glanesall': toggleGlobalLanes(); return;
    case 'glanemenu': { const wr = win.getBoundingClientRect(), r = el.getBoundingClientRect(); return glaneMenu(r.left - wr.left, r.bottom - wr.top + 2); }
    case 'bypass': { const t = byId(tid); const f = v === 'inst' ? null : t.fx[+v]; if (f) { f.on = !f.on; S.msg = `${f.on ? 'Turned on' : 'Bypassed'} ${f.n} on ${t.name}`; } const pop = el.closest('.pop'); render(); if (pop) fxPop(tid, win.querySelector(`.hdr[data-t="${tid}"] [data-act="fxpop"]`) || win); return; }
    case 'rmfx': {
      const t = byId(tid), n = v === 'inst' ? t.inst : t.fx[+v].n; if (v === 'inst') t.inst = null; else t.fx.splice(+v, 1);
      S.plugwins = S.plugwins.filter(p => p.key !== tid + ':' + v); S.detail = null; S.msg = `Removed ${n} from ${t.name}`;
      const pop = el.closest('.pop'); render(); if (pop) fxPop(tid, win.querySelector(`.hdr[data-t="${tid}"] [data-act="fxpop"]`) || win); return; }
    case 'closepw': S.plugwins = S.plugwins.filter(p => p.key !== v); return render();
    case 'auto': { const t = byId(tid); const o = ['read', 'touch', 'latch', 'off']; t.auto = o[(o.indexOf(t.auto) + 1) % o.length]; return render(); }
    case 'isec': S.isec[v] = !S.isec[v]; return render();
    case 'eye': { const t = byId(tid);
      if (e && e.altKey) { S.hidden = new Set(T.filter(x => x.id !== tid && x.id !== t.parent && x.parent !== tid).map(x => x.id)); S.set = null; }
      else if (!isShown(t) && t.parent && S.hidden.has(t.parent)) { S.hidden.delete(t.parent); S.hidden.delete(tid); children(t.parent).forEach(c => { if (c.id !== tid) S.hidden.add(c.id); }); }
      else if (S.hidden.has(tid)) S.hidden.delete(tid);
      else { S.hidden.add(tid); S.sel.delete(tid); children(tid).forEach(c => S.sel.delete(c.id)); }
      closeFloats(); return render(); }
    case 'only': { const t = byId(tid); S.hidden = new Set(T.filter(x => x.id !== tid && x.id !== t.parent && x.parent !== tid).map(x => x.id)); S.set = null; closeFloats(); return render(); }
    case 'pathof': S.sel = new Set([tid]); S.pathSel = new Set([tid]); S.mixerMode = 'path'; showPanel('mixer'); closeFloats(); return render();
    case 'setall': S.hidden.clear(); S.set = null; closeFloats(); return render();
    case 'set': { const s = SETS[+v]; S.hidden = new Set(T.filter(t => !s.ids.includes(t.id)).map(t => t.id)); S.set = s.name; [...S.sel].forEach(id => S.hidden.has(id) && S.sel.delete(id)); return render(); }
    case 'vkey': return vKey();
    case 'hpreset': S.hpreset = v; S.header = buckets(HPRESET[v]); S.msg = v === 'compact' ? 'Rows of one line' : 'Rows of two lines'; closeFloats(); return render();
    case 'layout': applyLayout(v); closeFloats(); return render();
    case 'laymenu': { const wr = win.getBoundingClientRect(), r = el.getBoundingClientRect(), L = LAYOUTS[S.layout];
      menu(r.left - wr.left, r.top - wr.top - 150, [{ h: 'Layouts' }, ...Object.entries(LAYOUTS).map(([k, l]) => ({ n: (k === S.layout ? '✓ ' : '') + l.name, act: 'layout', v: k })), '-',
        { n: `Update “${L.name}”`, act: 'layupdate' }, { n: 'Save layout as…', act: 'toast', v: 'Asks for a name in the palette, then keeps what is open now under it' }, { n: `Delete “${L.name}”`, act: 'toast', v: 'Deletes the layout; the window stays as it is' }]); return; }
    case 'layupdate': Object.assign(LAYOUTS[S.layout], laySnap()); S.msg = `Updated the layout “${LAYOUTS[S.layout].name}”`; closeFloats(); return render();
    case 'toast': closeFloats(); return toast(v);
  }
}
function toggleGlobalLanes() {
  if (GLANES.some(([k]) => S.glanes[k])) { S.glanesAll = { ...S.glanes }; GLANES.forEach(([k]) => S.glanes[k] = false); S.msg = 'Hid the global lanes (⌃G brings them back)'; }
  else { S.glanes = S.glanesAll || { sections: true, comments: false, signature: true, key: false, tempo: true }; S.glanesAll = null; S.msg = 'Showed the global lanes'; }
  closeFloats(); render();
}
function glaneMenu(x, y, only) {
  const lanes = only ? GLANES.filter(l => l[0] === only) : GLANES;
  menu(x, y, [{ h: only ? 'Lane' : 'Global lanes' }, ...lanes.map(([k, n]) => ({ n: `${S.glanes[k] ? '✓' : '<span style="width:9px;display:inline-block"></span>'} ${n}`, act: 'glane', v: k })), '-',
    { n: GLANES.some(([k]) => S.glanes[k]) ? 'Hide all global lanes' : 'Show the global lanes', k: '⌃G', act: 'glanesall' }]);
}
function vKey() {
  const ts = T.filter(t => S.sel.has(t.id)); if (!ts.length) return toast('Select a track first');
  const keys = ts.flatMap(t => [...(t.inst ? ['inst'] : []), ...t.fx.map((f, i) => i)].map(k => [t.id, k]));
  if (!keys.length) { S.msg = `${ts.map(t => t.name).join(', ')}: no instrument and no fx`; return render(); }
  const isOpen = ([id, k]) => S.plugwins.some(p => p.key === id + ':' + k);
  if (keys.every(isOpen)) S.plugwins = S.plugwins.filter(p => !keys.some(([id, k]) => p.key === id + ':' + k));
  else keys.forEach(x => { if (!isOpen(x)) openPlug(x[0], x[1]); });
  render();
}
function selectTrack(tid, add, fromMixer) {
  if (add) { S.sel.has(tid) ? S.sel.delete(tid) : S.sel.add(tid); } else S.sel = new Set([tid]);
  S.openParams = null;
  if (!fromMixer) S.pathSel = new Set(S.sel);
  render();
}
let drag = null;
win.addEventListener('pointerdown', e => {
  if (e.button !== 0 || !e.ctrlKey || e.metaKey || e.shiftKey || e.altKey) return;
  const cv = e.target.closest && e.target.closest('[data-act="lane"]');
  if (cv && S.tool === 'select') { const r = cv.getBoundingClientRect(), row = hitLanes(e.clientX - r.left, e.clientY - r.top).row; if (!row || row.kind !== 'auto') return; }
  e.stopPropagation();
}, true);
win.addEventListener('pointerdown', e => {
  if (e.button !== 0) return;
  focusWin(); hideTip();
  if (!e.target.closest('.menu, .pop')) closeFloats();
  const tg = e.target.closest('[data-tg]');
  if (tg) {
    e.preventDefault();
    const t = byId(tg.dataset.t), key = tg.dataset.tg;
    if (key === 'fmt') { t.fmt = t.fmt === 'mono' ? 'stereo' : 'mono'; return render(); }
    if (key === 'phase') { tg.classList.toggle('on'); return; }
    if (key === 'frozen') { t.frozen = !t.frozen; S.msg = t.frozen ? `Freeze “${t.name}”` : `Unfreeze “${t.name}”`; return render(); }
    const val = !t[key];
    if (e.altKey && key !== 'group') { if (key === 'solo') { T.forEach(x => x.solo = false); t.solo = true; } else T.forEach(x => { if (isShown(x) && !(key === 'arm' && x.kind === 'click')) x[key] = val; }); return render(); }
    const ids = (key === 'mute' || key === 'solo') && S.sel.has(t.id) ? [...S.sel] : [t.id];
    ids.forEach(id => { byId(id)[key] = val; win.querySelectorAll(`[data-tg="${key}"][data-t="${id}"]`).forEach(b => b.classList.toggle('on', val)); });
    S.click = !byId('click').mute;
    drag = { kind: 'swipe', key, val, done: new Set(ids) };
    return;
  }
  const dr = e.target.closest('[data-drag]'), btn = e.target.closest('[data-act]');
  if (dr && !(btn && dr.contains(btn))) {
    e.preventDefault();
    const k = dr.dataset.drag, tid = dr.dataset.t;
    const t = tid && tid !== 'master' ? byId(tid) : null;
    if (k === 'eqh') { const f = byId(tid).fx[+dr.dataset.v], b = eqBands(f)[+dr.dataset.b];
      if (e.detail >= 2) { Object.assign(b, { g: 0, q: b.t === 'bell' ? 1 : .7 }); refreshBuiltin(tid, +dr.dataset.v); return; }
      const svg = dr.closest('svg').getBoundingClientRect(); drag = { kind: 'eqh', tid, i: +dr.dataset.v, b, svg, x: e.clientX, y: e.clientY, f0: b.f, g0: b.g, q0: b.q }; return; }
    if (k === 'pw') { const p = S.plugwins.find(p => p.key === dr.dataset.k); const el = dr.parentElement; drag = { kind: 'pw', p, el, x: e.clientX, y: e.clientY, ox: p.x, oy: p.y }; return; }
    if (k === 'tempo') { drag = { kind: 'tempo', y: e.clientY, v: S.bpm }; return; }
    if (k === 'param') { dr.parentElement.classList.add('held'); drag = { kind: 'param', el: dr, x: e.clientX, w: dr.clientWidth, v: parseFloat(dr.firstElementChild.style.width) / 100 }; return; }
    if (t && (k === 'hpan' || k === 'hvol' || k === 'pan' || k === 'fader')) { if (!S.sel.has(t.id)) { S.sel = new Set([t.id]); if (!dr.closest('.strip')) S.pathSel = new Set(S.sel); win.querySelectorAll('.hdr').forEach(h => h.classList.toggle('sel', h.dataset.t === t.id)); } }
    if (k === 'fader') { const r = dr.getBoundingClientRect(); drag = { kind: 'vol', t, y: e.clientY, h: r.height, v: t ? dbToPos(t.vol) : dbToPos(0), vert: true }; return; }
    if (k === 'hvol') { drag = { kind: 'vol', t, x: e.clientX, h: 120, v: dbToPos(t.vol) }; return; }
    if (k === 'hpan' || k === 'pan') { drag = { kind: 'pan', t, x: e.clientX, y: e.clientY, v: t ? t.pan : 0 }; return; }
    return;
  }
  const a = e.target.closest('[data-act]');
  if (a && a.tagName !== 'INPUT') {
    const k = a.dataset.act;
    if (k === 'ruler' || k === 'lane' || k === 'edcv') return canvasPress(k, a, e);
    if (k === 'bypass') e.stopPropagation();
    act(k, a, e); return;
  }
  const h = e.target.closest('.hdr[data-t], .strip[data-t], .trow[data-t]');
  if (h && h.dataset.t && !e.target.closest('.sheet')) selectTrack(h.dataset.t, e.metaKey || e.shiftKey, h.classList.contains('strip'));
});
win.addEventListener('dblclick', e => {
  const dr = e.target.closest('[data-drag]'); if (!dr) return;
  const t = dr.dataset.t && dr.dataset.t !== 'master' ? byId(dr.dataset.t) : null;
  if (!t) return;
  if (dr.dataset.drag === 'fader' || dr.dataset.drag === 'hvol') { t.vol = 0; syncValues(t); }
  if (dr.dataset.drag === 'pan' || dr.dataset.drag === 'hpan') { t.pan = 0; syncValues(t); }
});
window.addEventListener('pointermove', e => {
  if (!drag) return;
  const fine = e.shiftKey ? .2 : 1;
  if (drag.kind === 'swipe') {
    const el = document.elementFromPoint(e.clientX, e.clientY)?.closest(`[data-tg="${drag.key}"]`);
    if (el && !drag.done.has(el.dataset.t) && !(drag.key === 'arm' && el.dataset.t === 'click')) { drag.done.add(el.dataset.t); byId(el.dataset.t)[drag.key] = drag.val; win.querySelectorAll(`[data-tg="${drag.key}"][data-t="${el.dataset.t}"]`).forEach(b => b.classList.toggle('on', drag.val)); }
    return;
  }
  if (drag.kind === 'eqh') {
    const b = drag.b, W = 344, H = 130, sc = W / drag.svg.width;
    if (e.altKey) b.q = Math.max(.1, Math.min(10, drag.q0 * 2 ** ((drag.y - e.clientY) / 60 * fine)));
    else { b.f = Math.max(20, Math.min(20000, xHz(hzX(drag.f0, W) + (e.clientX - drag.x) * sc * fine, W))); if (b.t !== 'cut') b.g = Math.max(-24, Math.min(24, Math.round(yDb(dbY(drag.g0, H) + (e.clientY - drag.y) * sc * fine, H) * 10) / 10)); }
    refreshBuiltin(drag.tid, drag.i); return; }
  if (drag.kind === 'pw') { drag.p.x = drag.ox + e.clientX - drag.x; drag.p.y = Math.max(0, drag.oy + e.clientY - drag.y); drag.el.style.left = drag.p.x + 'px'; drag.el.style.top = drag.p.y + 'px'; return; }
  if (drag.kind === 'tempo') { S.bpm = Math.round(Math.max(40, Math.min(240, drag.v + (drag.y - e.clientY) * .25 * fine))); const b = win.querySelector('#bpm'); if (b) b.textContent = S.bpm; return; }
  if (drag.kind === 'param') { const p = Math.max(0, Math.min(1, drag.v + (e.clientX - drag.x) / drag.w * fine)); drag.el.firstElementChild.style.width = p * 100 + '%'; return; }
  if (drag.kind === 'vol') {
    const d = drag.vert ? (drag.y - e.clientY) / drag.h : (e.clientX - drag.x) / drag.h;
    const p = Math.max(0, Math.min(1, drag.v + d * fine)); const db = Math.round(posToDb(p) * 10) / 10;
    if (drag.t) { drag.t.vol = db < -100 ? -150 : db; syncValues(drag.t); }
    return;
  }
  if (drag.kind === 'pan' && drag.t) { drag.t.pan = Math.round(Math.max(-100, Math.min(100, drag.v + (e.clientX - drag.x + drag.y - e.clientY) * 1.4 * fine))); syncValues(drag.t); }
});
window.addEventListener('pointerup', () => {
  if (!drag) return;
  const k = drag.kind, t = drag.t, b = drag.b; if (k === 'param') drag.el.parentElement.classList.remove('held'); drag = null;
  if (k === 'eqh') { S.msg = `EQ band: ${hzText(b.f)} Hz${b.t === 'cut' ? '' : ', ' + b.g.toFixed(1) + ' dB'}, Q ${b.q.toFixed(2)}`; render(); }
  if (k === 'vol' && t) S.msg = `Volume ${t.name}: ${dbText(t.vol)} dB`;
  if (k === 'pan' && t) S.msg = `Pan ${t.name}: ${panText(t.pan)}`;
  if (k === 'swipe' || k === 'vol' || k === 'pan') render();
});
win.addEventListener('wheel', e => {
  const h = e.target.closest('[data-drag="eqh"]'); if (!h) return;
  e.preventDefault(); const b = eqBands(byId(h.dataset.t).fx[+h.dataset.v])[+h.dataset.b];
  b.q = Math.max(.1, Math.min(10, b.q * 2 ** (-e.deltaY / 400))); refreshBuiltin(h.dataset.t, +h.dataset.v);
}, { passive: false });
function syncValues(t) {
  const id = t.id;
  win.querySelectorAll(`[data-cap="${id}"]`).forEach(c => c.style.top = (1 - dbToPos(t.vol)) * 100 + '%');
  win.querySelectorAll(`[data-vol-text="${id}"]`).forEach(c => c.textContent = dbText(t.vol) + (c.classList.contains('lvl') ? ' dB' : ''));
  win.querySelectorAll(`[data-vol-bar="${id}"]`).forEach(c => c.style.width = dbToPos(t.vol) * 40 + 'px');
  win.querySelectorAll(`[data-gain="${id}"]`).forEach(c => c.style.setProperty('--gain', dbToPos(t.vol).toFixed(3)));
  win.querySelectorAll(`[data-hknob="${id}"]`).forEach(c => { const k = document.createElement('div'); k.innerHTML = hknob(t); c.replaceWith(k.querySelector('svg')); });
  win.querySelectorAll(`[data-pan-text="${id}"]`).forEach(c => c.textContent = panText(t.pan));
  win.querySelectorAll(`[data-knob="${id}"]`).forEach(c => c.innerHTML = knobInner(t.pan));
}
win.addEventListener('input', e => { if (e.target.id === 'tfilter') { S.filter = e.target.value; const lz = win.querySelector('.lzbody'); lz.innerHTML = renderTrackList(); const f = win.querySelector('#tfilter'); f.focus(); f.setSelectionRange(f.value.length, f.value.length); } });
win.addEventListener('change', e => { const a = e.target.dataset?.act; if (a === 'ptoggle' || a === 'mtoggle') act(a, e.target, e); });
win.addEventListener('keydown', e => {
  if (e.target.tagName === 'INPUT') { if (e.key === 'Escape') { e.target.blur(); focusWin(); } return; }
  const k = e.key.toLowerCase();
  if (keys2(e, k)) { e.preventDefault(); return; }
  if (e.key === 'Escape') { if (drag) return; closeFloats(); if (S.sheet) { S.sheet = null; render(); } else if (S.detail) { S.detail = null; render(); } else if (S.plugwins.length) { S.plugwins.pop(); render(); } e.preventDefault(); return; }
  if (e.metaKey) return;
  if (e.ctrlKey && k === 't') { S.left = S.left === 'tracks' ? null : 'tracks'; render(); e.preventDefault(); return; }
  if (e.ctrlKey && k === 'h') { [...S.sel].forEach(id => S.hidden.add(id)); S.sel.clear(); S.pathSel.clear(); render(); e.preventDefault(); return; }
  if (e.ctrlKey && k === 'g') { toggleGlobalLanes(); e.preventDefault(); return; }
  if (e.ctrlKey && k === '0') { S.hidden.clear(); S.set = null; render(); e.preventDefault(); return; }
  if (e.ctrlKey || e.altKey) return;
  if (e.key === ' ') { e.preventDefault(); return play(); }
  if (e.key === 'Enter') { e.preventDefault(); S.playing = false; S.recording = false; return render(); }
  if (k === 'r') { S.recording = !S.recording; if (S.recording && !S.playing) { S.playFrom = S.pos; S.playing = true; last = performance.now(); } return render(); }
  if (k === 'l') { S.loop = !S.loop; return render(); }
  if (k === 'c') { S.click = !S.click; byId('click').mute = !S.click; return render(); }
  if (k === 'i') { S.left = S.left === 'inspector' ? null : 'inspector'; return render(); }
  if (k === 'v') return vKey();
  if (/^[1-8]$/.test(k)) return setTool(TOOLS[+k - 1][0]);
  if (k === '9') { S.msg = 'The Listen tool is not built yet'; return render(); }
});
let last = performance.now();
function updateLcd() { const p = posText(); const a = win.querySelector('#lcdBars'), b = win.querySelector('#lcdTime'); if (a) a.textContent = p.bars; if (b) b.textContent = p.time; const g = win.querySelector('#sig'); if (g) g.textContent = sigAt(S.pos); }
function tick(now) {
  const dt = Math.min(.1, (now - last) / 1000); last = now; extraTick(dt);
  if (S.playing) {
    S.pos += dt * S.bpm / 60 / 4;
    if (S.loop && S.range && S.range.on && !S.recording && S.pos >= S.range.b && S.playFrom < S.range.b) S.pos = S.range.a;
    const lw = (win.querySelector('.rows')?.clientWidth || 1000) - 248, vis = lw / PXB;
    if (S.pos > S.viewStart + vis * .92) { S.viewStart = Math.max(0, S.pos - 1); drawLanes(); }
    if (S.pos < S.viewStart) { S.viewStart = Math.max(0, S.pos - vis + 3); drawLanes(); }
    placePlayhead(); updateLcd();
  }
  let mL = 0;
  for (const t of T) {
    const L = levels[t.id]; const playingHere = S.playing && audible(t) && (ITEMS[t.id] || LANES[t.id] || t.kind === 'click' || t.kind === 'folder' || t.id === 'fx') && S.pos > 2 && S.pos < 26.2;
    const target = playingHere ? (t.kind === 'click' ? .55 : .62 + Math.random() * .25) * dbToPos(t.vol) / .78 : (t.arm ? .15 + Math.random() * .1 : 0);
    L.l = target > L.l ? target : Math.max(0, L.l - dt * .9); L.r = Math.max(0, Math.min(1, L.l * (0.9 + Math.random() * .1) + (t.pan / 100) * .05));
    mL = Math.max(mL, L.l * (t.kind === 'folder' ? 0 : 1));
  }
  levels.master.l = Math.max(mL * .95, levels.master.l - dt * .9); levels.master.r = levels.master.l * .97;
  const M = S.monitor || {}; levels.monitor = levels.monitor || {}; levels.monitor.l = M.mute ? 0 : levels.master.l * (M.dim ? .7 : 1); levels.monitor.r = M.mute ? 0 : (M.mono ? levels.monitor.l : levels.master.r * (M.dim ? .7 : 1));
  for (const id in levels) { const L = levels[id]; win.querySelectorAll(`[data-ml="${id}"]`).forEach(b => { b.style.height = L.l * 100 + '%'; b.style.background = L.l > .82 ? 'var(--hot)' : ''; }); win.querySelectorAll(`[data-mr="${id}"]`).forEach(b => { b.style.height = L.r * 100 + '%'; b.style.background = L.r > .82 ? 'var(--hot)' : ''; });
    for (const ch of ['l', 'r']) { const v = L[ch] || 0, pk = L['p' + ch] = Math.max(v, (L['p' + ch] || 0) - dt * .12);
      win.querySelectorAll(`[data-rail${ch}="${id}"]`).forEach(b => b.style.width = v * 100 + '%');
      win.querySelectorAll(`[data-peak${ch}="${id}"]`).forEach(b => { b.style.left = pk * 100 + '%'; b.style.opacity = pk > .02 ? 1 : 0; }); } }
  const il = win.querySelector('#inlvl'); if (il) il.style.width = (T.some(t => t.arm) ? 25 + Math.random() * 15 : 5) + '%';
  const load = S.playing ? 18 + Math.random() * 8 : 3; ['#loadbar', '#loadbar2'].forEach(s => { const el = win.querySelector(s); if (el) el.style.width = load + '%'; }); const lt = win.querySelector('#loadtxt'); if (lt && Math.random() < .1) lt.textContent = Math.round(load) + '%';
  const md = win.querySelector('#mididot'); if (md) md.style.background = S.playing && Math.random() < .3 ? 'var(--meter)' : 'var(--faint)';
  requestAnimationFrame(tick);
}
const DEMOS = {
  default: () => { resetExtras(); S.left = null; S.lower = true; S.mixerMode = 'shown'; S.sheet = null; S.plugwins = []; S.detail = null; S.layout = 'record'; S.hpreset = 'record'; S.header = buckets(HPRESET.record); S.hidden.clear(); S.set = null; S.sel = new Set(['gl']); S.pathSel = new Set(['gl']); T.forEach(t => { if (t.kind === 'folder') t.open = true; }); },
  path: () => { S.panel = 'mixer'; S.sel = new Set(['gl']); S.pathSel = new Set(['gl']); S.mixerMode = 'path'; S.lower = true; S.sheet = null; },
  inspector: () => { S.sel = new Set(['drums']); S.pathSel = new Set(['drums']); S.left = 'inspector'; S.sheet = null; S.isec = {}; },
  plugin: () => { S.sel = new Set(['gl']); S.sheet = null; S.plugwins = []; openPlug('gl', 0); },
  builtin: () => { S.sel = new Set(['vox']); S.pathSel = new Set(['vox']); S.sheet = null; S.plugwins = []; S.detail = null; openPlug('vox', 0); },
  newfx: () => { S.sel = new Set(['gr']); S.pathSel = new Set(['gr']); S.sheet = null; S.plugwins = []; S.detail = null; openPlug('gr', 1); openPlug('vox', 2); openPlug('bass', 0); openPlug('gl', 1); S.plugwins.forEach((p, k) => { p.x = 150 + k * 250; p.y = 120 + (k % 2) * 30; }); },
  lrecord: () => applyLayout('record'), ledit: () => applyLayout('edit'), lmix: () => applyLayout('mix'), lscreens: () => applyLayout('screens'),
  tracks: () => { S.left = 'tracks'; S.sheet = null; S.hidden = new Set(['vox']); },
  compact: () => { calm(); S.lower = false; S.hpreset = 'compact'; S.header = buckets(HPRESET.compact); S.sheet = null; },
};
document.querySelectorAll('[data-demo]').forEach(b => b.addEventListener('click', () => { DEMOS[b.dataset.demo](); render(); win.scrollIntoView({ behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth', block: 'center' }); focusWin(); }));
