'use strict';
function renderArr() {
  const A = curArr(), flat = A ? arrFlat(A) : [];
  const tabs = [['', 'Timeline'], ...ARRS.map(a => [a.id, a.name])].map(([id, n]) => sbt(esc(n), (S.arr || '') === id, 'arrchoose', id, tip(id ? `Play the arrangement “${n}”` : 'The timeline plays as it lies', '', 'arrangement.choose'))).join('');
  const btns = [['New', 'An arrangement of the sections as they lie'], ['Duplicate', 'A copy of this one'], ['Rename', 'The palette asks for the name'], ['Delete', 'Removes this arrangement'], ['Apply', 'Makes the timeline lie as the arrangement plays']].map(([n, d]) => `<button class="sbt" ${n !== 'New' && !A ? 'aria-disabled="true"' : ''} data-act="arr${n.toLowerCase()}" ${tip(d, '', 'arrangement.' + (n === 'New' ? 'new' : n.toLowerCase()))}>${n}</button>`).join('');
  const total = A ? A.entries.reduce((s, en) => s + secLen(secById(en.s)) * en.n, 0) : 0;
  const plays = !A ? `<div class="ahint">The timeline plays as it lies.<br>New makes an arrangement of the sections as they lie; choose one above to play and change it.</div>` : !A.entries.length ? `<div class="ahint">Nothing plays yet: double-click a section, or drag it here</div>` :
    A.entries.map((en, i) => { const s = secById(en.s), lit = S.playing && !S.loop && flat[S.arrAt] && flat[S.arrAt].e === i;
      return `<div class="aent ${lit ? 'lit' : ''}" draggable="true" data-ent="${i}" data-act="arrgo" data-v="${i}" style="--sc:var(--t${s.c})"><span class="ix">${i + 1}</span><span class="nm">${esc(s.n)}</span><span class="len">${mss(secLen(s) * en.n)}</span><button class="sq" data-act="arrrep" data-v="${i}:-1" ${tip('One time fewer', '', 'arrangement.set_repeats')}>−</button><span class="rep ${en.n > 1 ? 'many' : ''}">×${en.n}</span><button class="sq" data-act="arrrep" data-v="${i}:1" ${tip('Once more (up to 99)', '', 'arrangement.set_repeats')}>+</button><button class="sq" data-act="arrdel" data-v="${i}" ${tip('Take it out of the arrangement', '', 'arrangement.remove_entry')}>${ic('close', 's12')}</button></div>`; }).join('');
  const secs = SECTIONS.length ? [...SECTIONS].sort((p, q) => p.a - q.a).map(s => `<div class="aent" draggable="true" data-sec="${s.id}" data-act="arradd" data-v="${s.id}" style="--sc:var(--t${s.c})" ${tip('Double-click to add it, or drag it into the list', '', 'arrangement.add_entry')}><span class="nm">${esc(s.n)}</span><span class="len">${mss(secLen(s))}</span></div>`).join('') : `<div class="ahint">There are no sections yet: double-click in the Sections lane</div>`;
  return `<div class="lower arrp" data-zone="arrpanel"><div class="lhead"></div>
    <div class="lbody"><div class="atabs">${tabs}</div><div class="alist plays"><div class="ah">${A ? `Plays · ${A.entries.length} section${A.entries.length === 1 ? '' : 's'} · ${mss(total)}` : 'Plays'}</div><div class="ab" data-drop="plays">${plays}</div></div><div class="alist secs"><div class="ah">Sections</div><div class="ab">${secs}</div></div><div class="abtns">${btns}</div></div></div>`;
}
let adnd = null;
win.addEventListener('dragstart', e => { const el = e.target.closest && e.target.closest('.aent'); if (!el) return; adnd = el.dataset.ent != null ? { ent: +el.dataset.ent } : { sec: el.dataset.sec }; e.dataTransfer.effectAllowed = 'move'; try { e.dataTransfer.setData('text/plain', 'x'); } catch (_) {} });
win.addEventListener('dragover', e => { if (!adnd || !curArr() || !e.target.closest('.alist.plays')) return; e.preventDefault(); const o = e.target.closest('.aent[data-ent]'); win.querySelectorAll('.aent.over').forEach(x => x.classList.remove('over')); if (o) o.classList.add('over'); });
win.addEventListener('drop', e => { const A = curArr(); if (!adnd || !A || !e.target.closest('.alist.plays')) return; e.preventDefault();
  const o = e.target.closest('.aent[data-ent]'); let at = o ? +o.dataset.ent : A.entries.length;
  if (adnd.sec) { A.entries.splice(at, 0, { s: adnd.sec, n: 1 }); S.msg = `Added “${secById(adnd.sec).n}” to ${A.name}`; } else { const [en] = A.entries.splice(adnd.ent, 1); if (adnd.ent < at) at--; A.entries.splice(at, 0, en); S.msg = `Moved “${secById(en.s).n}” in ${A.name}`; }
  adnd = null; render(); });
win.addEventListener('dragend', () => { adnd = null; });
const CM = [
  { id: 'c0', tgt: { k: 'song' }, msgs: [['Mila', 'Sat 10:48', 'Should this one end cold, or fade? We have played it both ways.']] },
  { id: 'c1', tgt: { k: 'items', its: [ITEMS.vox[0]] }, msgs: [['Mila', 'Tue 21:40', 'The second line is flat around bar 12. Tune it, or sing it again?'], ['You', 'Tue 22:05', 'Again. Thursday, with the other microphone.']] },
  { id: 'c2', tgt: { k: 'range', a: 18, b: 26 }, msgs: [['Joris', 'today 09:12', 'Riffage drags. Four beats a minute faster from here?']], unread: true },
  { id: 'c3', tgt: { k: 'point', b: 13 }, msgs: [['Mila', 'Mon 20:15', 'The fill into the last round: one bar or two?'], ['Joris', 'Mon 20:31', 'Two. One sounds like a mistake. @Mila agreed?'], ['You', 'Mon 21:02', 'Two it is, I will play it in.']] },
  { id: 'c4', tgt: { k: 'items', its: [ITEMS.bass[0], ITEMS.bass[1]] }, msgs: [['You', 'Sun 16:20', 'Are these two the DI or the amp? They sound unlike the third.']] },
  { id: 'c5', tgt: { k: 'track', tid: 'drums' }, msgs: [['Joris', 'Sun 17:02', 'The kick is loud against the bass since the new kit.'], ['You', 'Sun 17:40', 'Pulled the kick down 2 dB in the plug-in.']], done: ['You', 'Sun 17:40'] },
  { id: 'c6', tgt: { k: 'section', s: 'intro' }, msgs: [['Mila', 'Sat 11:05', 'Twice as long when we play it live?']] },
  { id: 'c7', tgt: { k: 'track', tid: 'vox' }, msgs: [['Joris', 'today 09:20', 'Too much delay on the voice for my taste.']], unread: true },
  { id: 'c8', tgt: { k: 'items', its: [ITEMS.drums[2]] }, msgs: [
    ['You', 'today 21:40', 'Can you add some hi-hats and improve the timing a bit @Moody'],
    ['You', 'today 21:44', '@Moody can you take a look?'],
    ['Moody', 'today 21:44', 'The kick and snare drift up to 40 ms from the sixteenths, mostly late on the snare in bars 5 and 6. Quantizing all 49 notes at full strength tightens them; I left the hi-hats for the next step, as one proposal does one thing.', { prop: 'Quantize all 49 notes in the MIDI item onto the sixteenth-note grid', applied: ['You', '21:45'] }],
    ['You', 'today 21:46', '@Moody now the hi-hats please'],
    ['Moody', 'today 21:46', 'Closed hi-hats on every eighth, a little softer on the off-beats so the snare stays in front. Audition it against the kick first: the open hat at the end of bar 6 stays as you played it.', { prop: 'Add closed hi-hat eighth notes (pitch 42, vel 76 on the beat, 62 between) on every eighth from bar 5 beat 1 to bar 6 beat 4.5 of the MIDI item' }],
  ] },
];
let cmSeq = 9;
S.cshow = false;
const cmAll = () => S.draft ? [...CM, S.draft] : CM;
const cmById = id => id === 'draft' ? S.draft : CM.find(c => c.id === id);
const cmLit = c => !!S.thread && S.thread.id === c.id;
const cmPin = c => S.cshow !== false && (!c.done || (S.cfilter || 'open') !== 'open' || cmLit(c));
function cmOwner(it) { for (const [tid, l] of Object.entries(ITEMS)) if (l.includes(it)) return tid; for (const [tid, L] of Object.entries(LANES)) if (L.some(l => l.items.includes(it))) return tid; return null; }
const cmBars = (a, b) => { const p = Math.floor(a) + 1, q = Math.ceil(b); return q > p ? `bars ${p}–${q}` : `bar ${p}`; };
function cmInfo(c) {
  const g = c.tgt;
  if (g.k === 'song') return { what: 'The song', sub: 'as a whole', b: -2 };
  if (g.k === 'track') { const t = byId(g.tid); return { what: t.name, sub: t.kind === 'folder' ? 'Folder' : 'Track', b: -1, tid: g.tid }; }
  if (g.k === 'section') { const s = secById(g.s); return s ? { what: s.n, sub: `Section · ${cmBars(s.a, s.b)}`, b: s.a } : { what: 'A section', sub: 'the section was removed', b: 0, gone: true }; }
  if (g.k === 'point') return { what: `Bar ${Math.floor(g.b) + 1}${g.b % 1 ? '.' + (Math.floor((g.b % 1) * 4) + 1) : ''}`, sub: 'A place in the song', b: g.b };
  if (g.k === 'range') return { what: cmBars(g.a, g.b).replace('b', 'B'), sub: 'A stretch of the song', b: g.a };
  const live = g.its.filter(cmOwner), n = g.its.length, name = n > 1 ? `${n} items` : (g.its[0].label || 'Item');
  if (!live.length) return { what: name, sub: n > 1 ? 'the items were deleted' : 'the item was deleted', b: g.its[0].a, gone: true };
  const a = Math.min(...live.map(i => i.a)), b = Math.max(...live.map(i => i.b)), tids = [...new Set(live.map(cmOwner))];
  return { what: name, sub: `${n > 1 ? '' : 'Item · '}${tids.map(t => byId(t).name).join(', ')} · ${cmBars(a, b)}`, b: a, tid: tids[0] };
}
function cmBubble(x, C, px, py, c, store) {
  const n = c.msgs.length;
  x.save(); x.globalAlpha = 1; x.fillStyle = c.done ? C.panel : C.acc; x.strokeStyle = c.done ? C.dim : C.bg; x.lineWidth = 1;
  x.beginPath(); x.roundRect(px + .5, py + .5, 15, 11, 3); x.fill(); x.stroke();
  x.beginPath(); x.moveTo(px + 3, py + 11); x.lineTo(px + 3, py + 14.5); x.lineTo(px + 7.5, py + 11); x.closePath(); x.fill();
  x.fillStyle = c.done ? C.dim : C.bg;
  if (n > 1) { x.font = '700 9px Inter, sans-serif'; const s = String(n); x.fillText(s, px + 8 - x.measureText(s).width / 2, py + 9.5); } else { x.fillRect(px + 4, py + 4, 8, 1.2); x.fillRect(px + 4, py + 7, 5, 1.2); }
  if (c.unread) { x.fillStyle = C.armed; x.strokeStyle = C.bg; x.beginPath(); x.arc(px + 15, py + 1.5, 3, 0, 7); x.fill(); x.stroke(); }
  if (cmLit(c)) { x.strokeStyle = C.text; x.lineWidth = 1.5; x.beginPath(); x.roundRect(px - 1.5, py - 1.5, 19, 15, 4.5); x.stroke(); }
  x.restore(); store.push({ x: px - 2, y: py - 2, w: 20, h: 18, id: c.id });
}
const cmPinAt = (list, mx, my) => [...(list || [])].reverse().find(p => mx >= p.x && mx < p.x + p.w && my >= p.y && my < p.y + p.h);
function cmItemPins(x, C, it, X0, X1, T0, B0, lane) {
  const open = S.thread && cmById(S.thread.id);
  if (open && open.tgt.k === 'items' && open.tgt.its.includes(it)) { x.save(); x.strokeStyle = C.text; x.lineWidth = 1.5; x.setLineDash([4, 3]); x.beginPath(); x.roundRect(X0 + 1, T0 + 1, X1 - X0 - 2, B0 - T0 - 2, lane ? 3 : 4); x.stroke(); x.restore(); }
  cmAll().filter(c => c.tgt.k === 'items' && cmPin(c) && c.tgt.its.find(cmOwner) === it).forEach((c, i) => cmBubble(x, C, Math.max(X0 + 2, X1 - 22 - i * 19), Math.max(T0 + 1, B0 - 18), c, S._pins));
}
function cmTrackPins(t) { return cmAll().filter(c => c.tgt.k === 'track' && c.tgt.tid === t.id && cmPin(c)).map(c => `<button class="cpin ${c.done ? 'done' : ''} ${cmLit(c) ? 'lit' : ''} ${c.unread ? 'new' : ''}" data-cpin="${c.id}" data-act="cthread" data-v="${c.id}" ${tip(c.msgs[0] ? `${c.msgs[0][0]}: ${c.msgs[0][2]}` : 'A new comment', '', 'comment.open')}>${ic('comment', 's12')}${c.msgs.length > 1 ? c.msgs.length : ''}</button>`).join(''); }
function cmLaneDraw(y, C, oy, lh) {
  const bx = C.bx, L = cmAll().filter(c => (c.tgt.k === 'point' || c.tgt.k === 'range') && cmPin(c)).map(c => [c, c.tgt.k === 'point' ? c.tgt.b : c.tgt.a]).sort((p, q) => p[1] - q[1]);
  L.forEach(([c, a], i) => { const g = c.tgt, X = bx(a), nx = L[i + 1];
    if (g.k === 'range') { y.fillStyle = C.acc; y.globalAlpha = c.done ? .1 : cmLit(c) ? .42 : .22; y.fillRect(X, oy + 3, bx(g.b) - X - 1, lh - 5); y.globalAlpha = 1; S._gpins.push({ x: X, y: oy, w: bx(g.b) - X, h: lh, id: c.id }); }
    else { y.fillStyle = C.acc; y.globalAlpha = c.done ? .4 : 1; y.fillRect(Math.round(X), oy + 1, 1, lh - 1); y.globalAlpha = 1; }
    cmBubble(y, C, X + 3, oy + 3, c, S._gpins);
    const m = c.msgs[0], room = Math.min(g.k === 'range' ? bx(g.b) - X : 190, nx ? bx(nx[1]) - X : 1e4) - 28;
    if (m && room > 30) { y.font = '500 10px Inter, sans-serif'; y.fillStyle = c.done ? C.dim : C.text; y.fillText(fitText(y, `${m[0]}: ${m[2]}`, room), X + 23, oy + lh - 6); } });
}
function cmLanesDraw(x, C, total) {
  const c = S.thread && cmById(S.thread.id); if (!c) return; const g = c.tgt;
  if (g.k === 'point') { x.fillStyle = C.acc; x.globalAlpha = .7; x.fillRect(Math.round(C.bx(g.b)), 0, 1, total); x.globalAlpha = 1; }
  if (g.k === 'range') { x.fillStyle = C.acc; x.globalAlpha = .07; x.fillRect(C.bx(g.a), 0, C.bx(g.b) - C.bx(g.a), total); x.globalAlpha = .5; x.fillRect(C.bx(g.a), 0, 1, total); x.fillRect(C.bx(g.b), 0, 1, total); x.globalAlpha = 1; }
}
function cmAnchor(id) {
  const wr = win.getBoundingClientRect(), hb = win.querySelector(`[data-cpin="${id}"]`);
  if (hb) { const r = hb.getBoundingClientRect(); return [r.left - wr.left, r.bottom - wr.top + 4]; }
  for (const [sel, list] of [['#lanes', S._pins], ['#globals', S._gpins]]) { const p = (list || []).filter(q => q.id === id).pop(), cv = win.querySelector(sel); if (p && cv) { const r = cv.getBoundingClientRect(); return [r.left - wr.left + p.x, r.top - wr.top + p.y + p.h + 3]; } }
  const row = win.querySelector(`.crow[data-v="${id}"]`); if (row) { const r = row.getBoundingClientRect(); return [r.left - wr.left - 316, r.top - wr.top]; }
  return [wr.width / 2 - 150, 190];
}
function drawThread() {
  const th = S.thread, c = th && cmById(th.id); if (!c) { win.querySelectorAll('.cpop').forEach(e => e.remove()); S.thread = null; return; }
  const old = win.querySelector('.cpop'), keep = old && old.dataset.id === c.id ? old.querySelector('.cin').value : '';
  const I = cmInfo(c), p = document.createElement('div'); p.className = 'cpop'; p.dataset.id = c.id;
  const inwin = cmInWin(th);
  p.innerHTML = `<div class="ch">${inwin ? `<button class="b cback" data-act="cback" ${tip('Back to the list', 'Esc', 'comment.back')}>${ic('right', 's12')}</button>` : ''}<span class="ct"><b>${esc(I.what)}</b><span>${esc(I.sub)}</span></span>${c === S.draft ? '' : `<button class="sbt" data-act="${c.done ? 'creopen' : 'cresolve'}" data-v="${c.id}" ${tip(c.done ? 'Open it again' : 'It is dealt with: the pin goes, the conversation stays in the list', '', c.done ? 'comment.reopen' : 'comment.resolve')}>${c.done ? 'Reopen' : 'Resolve'}</button>`}${inwin ? '' : `${c === S.draft ? '' : `<button class="b" data-act="cinwin" data-v="${c.id}" ${tip('Open in the window: the whole conversation, beside the lanes', '', 'comment.open_in_window')}>${ic('open', 's12')}</button>`}<button class="b" data-act="cclose" ${tip('Close', 'Esc')}>${ic('close', 's12')}</button>`}</div>
    <div class="cms">${c.msgs.map(([who, when, text, x]) => `<div class="cm ${who === 'You' ? 'me' : who === CM_AI ? 'ai' : ''}"><div class="cw"><b>${esc(who)}</b>${who === CM_AI ? '<i>assistant</i>' : ''}<span>${esc(when)}</span></div><div class="cx ${x && x.wait ? 'wait' : ''}">${cmText(text)}</div>${x && x.prop ? `<div class="cprop ${inwin ? 'whole' : ''}"><span>${esc(x.prop)}</span>${x.applied ? '' : `<button class="sbt" data-act="toast" data-v="Plays it with the change, and changes nothing" ${tip('Hear it with the change; nothing is changed yet', '', 'proposal.audition')}>Audition</button><button class="sbt on" data-act="toast" data-v="Applies it as one undo step" ${tip('Make the change, as one undo step', '', 'proposal.apply')}>Apply</button>`}</div>` : ''}${x && x.applied ? `<div class="capplied">Applied by ${esc(x.applied[0])} · ${esc(x.applied[1])}</div>` : ''}</div>`).join('') || '<div class="ahint">Nothing is kept until the first message is sent.</div>'}${c.done ? `<div class="cdone">Resolved by ${esc(c.done[0])} · ${esc(c.done[1])}</div>` : ''}</div>
    <input class="cin" placeholder="${c === S.draft ? 'Comment, then Enter · @ names someone' : c.done ? 'Reply, and it is open again' : 'Reply, then Enter · @ names someone'}" autocomplete="off">`;
  if (old) old.remove(); win.querySelectorAll('.cpop').forEach(e => e.remove());
  const slot = inwin && win.querySelector('.owin[data-ow="comments"] .cslot');
  if (slot) { p.classList.add('cread'); slot.appendChild(p); } else { const [ax, ay] = cmAnchor(c.id); placeFloat(p, ax, ay); }
  if (th.text) p.querySelector('.cin').value = th.text;
  const ms = p.querySelector('.cms'); ms.scrollTop = ms.scrollHeight;
  if (th.focus) { try { p.querySelector('.cin').focus({ preventScroll: true }); } catch (e) {} }
}
const cmInWin = th => !!(th && th.win && S.task.comments);
function cmClose() { S.thread = null; S.draft = null; win.querySelectorAll('.cpop').forEach(e => e.remove()); }
function cmTarget(v, tid) {
  const sel = allItems().filter(i => i.sel), R = S.range;
  if (v === 'song') return { k: 'song' };
  if (v === 'track') return { k: 'track', tid };
  if (v === 'section') return { k: 'section', s: tid };
  if (v === 'here') { const b = S.ctxB ?? S.pos; return R && R.on && b >= R.a && b < R.b ? { k: 'range', a: R.a, b: R.b } : { k: 'point', b: Math.round(b * 2) / 2 }; }
  if (sel.length) return { k: 'items', its: sel };
  if (S.pick && S.pick.s) return { k: 'section', s: S.pick.s };
  if (R && R.on && R.b > R.a) return { k: 'range', a: R.a, b: R.b };
  return { k: 'point', b: Math.round(S.pos * 2) / 2 };
}
function cmSend(text) {
  text = text.trim(); const c = S.thread && cmById(S.thread.id); if (!c || !text) return;
  if (c === S.draft) { c.id = 'c' + cmSeq++; CM.push(c); S.draft = null; S.thread.id = c.id; S.msg = `Comment on ${cmInfo(c).what}`; }
  else S.msg = c.done ? `Replied on ${cmInfo(c).what}: it is open again` : `Replied on ${cmInfo(c).what}`;
  c.msgs.push(['You', 'now', text]); c.done = null; S.thread.focus = true; S.thread.text = '';
  if (new RegExp('@' + CM_AI + '\\b', 'i').test(text)) cmAsk(c);
  render();
}
const CM_AI = 'Moody';
const cmNames = () => [CM_AI, ...new Set(CM.flatMap(c => c.msgs.map(m => m[0])).filter(n => n !== 'You' && n !== CM_AI))];
const cmText = t => esc(t).replace(/@([A-Z][a-z]+)/g, (m, n) => cmNames().includes(n) ? `<span class="at ${n === CM_AI ? 'ai' : ''}">@${n}</span>` : m);
function cmAsk(c) {
  const I = cmInfo(c), g = c.tgt, wait = [CM_AI, 'now', 'is looking at ' + I.what + '…', { wait: true }]; c.msgs.push(wait);
  setTimeout(() => { const i = c.msgs.indexOf(wait); if (i < 0) return;
    c.msgs[i] = g.k === 'items' ? [CM_AI, 'now', `${g.its.length > 1 ? 'These items differ' : 'This item swings'} by about 6 dB from phrase to phrase. Evening the levels would hold ${g.its.length > 1 ? 'them' : 'it'} within 2 dB without a compressor.`, { prop: `Even out item levels · ${g.its.length} item${g.its.length > 1 ? 's' : ''}` }]
      : g.k === 'range' || g.k === 'point' ? [CM_AI, 'now', `The playing here sits behind the click by 20 to 30 ms. Four beats a minute more from bar ${Math.floor(I.b) + 1} would stretch the audio that follows the tempo by 3%.`, { prop: `Set tempo · 131 from bar ${Math.floor(I.b) + 1}` }]
      : [CM_AI, 'now', `I can say more about a stretch or an item than about ${g.k === 'song' ? 'the song as a whole' : 'a whole ' + g.k}: name me in a comment on one.`];
    if (cmLit(c)) render(); else { c.unread = true; render(); } }, 1400);
}
function cmSuggest(inp) {
  const pop = inp.closest('.cpop'), m = /@(\w*)$/.exec(inp.value.slice(0, inp.selectionStart ?? inp.value.length)); let el = pop.querySelector('.csug');
  const L = m ? cmNames().filter(n => n.toLowerCase().startsWith(m[1].toLowerCase())) : [];
  if (!L.length) { if (el) el.remove(); return; }
  if (!el) { el = document.createElement('div'); el.className = 'csug'; pop.insertBefore(el, inp); }
  el.innerHTML = L.map((n, i) => `<div class="mi ${i ? '' : 'hi'}" data-at="${n}"><span class="at ${n === CM_AI ? 'ai' : ''}">@${n}</span><span class="k">${n === CM_AI ? 'the assistant: it answers here' : 'sees it as new'}</span></div>`).join('');
}
function cmComplete(inp, n) { const at = inp.selectionStart ?? inp.value.length; inp.value = inp.value.slice(0, at).replace(/@\w*$/, '@' + n + ' ') + inp.value.slice(at); if (S.thread) S.thread.text = inp.value; const s = inp.closest('.cpop').querySelector('.csug'); if (s) s.remove(); inp.focus(); }
win.addEventListener('input', e => { if (e.target.classList && e.target.classList.contains('cin')) { if (S.thread) S.thread.text = e.target.value; cmSuggest(e.target); } }, true);
win.addEventListener('pointerdown', e => { const a = e.target.closest && e.target.closest('.csug [data-at]'); if (!a) return; e.preventDefault(); e.stopPropagation(); cmComplete(a.closest('.cpop').querySelector('.cin'), a.dataset.at); }, true);
function renderComments() {
  if (cmInWin(S.thread) && cmById(S.thread.id)) return `<div class="lower cmp" data-zone="cmpanel"><div class="lbody"><div class="cslot"></div></div></div>`;
  const f = S.cfilter || 'open', n = { open: CM.filter(c => !c.done).length, resolved: CM.filter(c => c.done).length, all: CM.length };
  const tabs = [['open', 'Open'], ['resolved', 'Resolved'], ['all', 'All']].map(([k, t]) => sbt(`${t} <span class="mono">${n[k]}</span>`, f === k, 'cfilter', k, tip(k === 'open' ? 'The conversations still open' : k === 'resolved' ? 'The resolved ones, and their pins in the timeline, pale' : 'Every conversation, and every pin'))).join('');
  const list = CM.filter(c => f === 'all' || (f === 'resolved') === !!c.done).map(c => [c, cmInfo(c)]).sort((p, q) => p[1].b - q[1].b);
  const rows = list.map(([c, I]) => { const m = c.msgs[0], last = c.msgs[c.msgs.length - 1], more = c.msgs.length - 1;
    return `<div class="crow ${cmLit(c) ? 'lit' : ''} ${c.done ? 'done' : ''} ${I.gone ? 'gone' : ''}" data-act="cgo" data-v="${c.id}" ${tip(I.gone ? 'What it was on is gone: it stays here until it is resolved' : 'Go there and open the conversation', '', 'comment.open')}><div class="c1"><b>${esc(I.what)}</b><span>${esc(I.sub)}</span></div><div class="c2"><b>${esc(m[0])}</b> ${esc(m[2])}</div><div class="c3">${more ? `${more} repl${more > 1 ? 'ies' : 'y'} · latest ${esc(last[0])}, ${esc(last[1])}` : esc(m[1])}${c.done ? `<span class="st">resolved</span>` : c.unread ? `<span class="st new">new</span>` : ''}</div></div>`; }).join('');
  return `<div class="lower cmp" data-zone="cmpanel"><div class="lbody"><div class="atabs">${tabs}</div><div class="clist">${rows || `<div class="ahint">${f === 'resolved' ? 'Nothing is resolved yet.' : 'No comments. ⌥C adds one on what is selected.'}</div>`}</div>
    <div class="abtns"><button class="sbt" data-act="cadd" ${tip('A comment on the selected items; else the picked section, the time range, or the bar at the playhead', '⌥C', 'comment.add')}>Add comment</button><button class="sbt" data-act="cadd" data-v="song" ${tip('A comment on the song as a whole', '', 'comment.add')}>On the song</button><button class="sbt ${S.cshow === false ? '' : 'on'}" data-act="ctoggle" ${tip('Show or hide every pin and the Comments lane', '', 'view.toggle_comments')}>Pins</button></div></div></div>`;
}
function cmStatus() { const n = S.cshow === false ? 0 : CM.filter(c => c.unread && !c.done).length; return n ? `<button class="pc cnew" data-act="panelshow" data-v="comments" ${tip('Comments written by others since you last looked', '⌘5', 'comment.window')}>${ic('comment', 's12')}${n} new</button>` : ''; }
function cmStep(d) {
  const L = CM.filter(c => !c.done).map(c => [c, cmInfo(c)]).filter(p => p[1].b >= 0 && !p[1].gone).sort((p, q) => p[1].b - q[1].b), nx = d > 0 ? L.find(p => p[1].b > S.pos + 1e-6) : [...L].reverse().find(p => p[1].b < S.pos - 1e-6);
  if (!nx) return setMsg(d > 0 ? 'No comment after the playhead' : 'No comment before the playhead'); ACT2.cgo(nx[0].id);
}
const CMACT = {
  cwin: () => ACT2.panelshow('comments'),
  cthread: v => { const c = cmById(v); if (!c) return; if (S.draft && c !== S.draft) S.draft = null; c.unread = false; S.thread = { id: v }; closeFloats(); render(); },
  cclose: () => { cmClose(); render(); },
  cresolve: v => { const c = cmById(v); c.done = ['You', 'now']; c.unread = false; S.thread = null; S.msg = `Resolved the conversation on ${cmInfo(c).what}`; render(); },
  creopen: v => { const c = cmById(v); c.done = null; S.msg = `The conversation on ${cmInfo(c).what} is open again`; render(); },
  cfilter: v => { S.cfilter = v; render(); },
  ctoggle: () => { S.cshow = S.cshow === false; if (S.cshow === false) { cmClose(); S.clane = S.glanes.comments; S.glanes.comments = false; } else S.glanes.comments = S.clane ?? true; S.msg = S.cshow === false ? 'Hid the comments: their pins and their lane' : 'Showed the comments'; closeFloats(); render(); },
  cadd: (v, tid) => { const tgt = cmTarget(v, tid); S.cshow = true; if (tgt.k === 'point' || tgt.k === 'range') S.glanes.comments = true;
    S.draft = { id: 'draft', tgt, msgs: [] }; S.thread = { id: 'draft', focus: true }; closeFloats(); render(); },
  caddhere: () => ACT2.cadd('here'),
  caddsec: v => ACT2.cadd('section', v),
  cgo: v => { const c = cmById(v), I = cmInfo(c), g = c.tgt; c.unread = false; S.draft = null; S.cshow = true;
    if (!I.gone) { if (I.b >= 0) { S.pos = I.b; if (I.b < S.viewStart || I.b > S.viewStart + 24) S.viewStart = Math.max(0, Math.floor(I.b) - 2); }
      if (g.k === 'items') { desel(); g.its.forEach(i => i.sel = true); } if (g.k === 'track') { S.sel = new Set([g.tid]); S.pathSel = new Set([g.tid]); } if (g.k === 'section') S.pick = { s: g.s };
      if (g.k === 'point' || g.k === 'range') S.glanes.comments = true; if (g.k === 'section') S.glanes.sections = true; }
    S.thread = { id: v, win: !!S.task.comments }; closeFloats(); render(); },
  cinwin: v => { const keep = S.thread && S.thread.id === v ? (win.querySelector('.cpop .cin') || {}).value || S.thread.text : '';
    if (!S.task.comments) S.task.comments = TASK0('comments'); S.thread = { id: v, win: true, text: keep, focus: true }; S.msg = `Reading the conversation on ${cmInfo(cmById(v)).what} in the Comments window`; closeFloats(); render(); },
  cback: () => { cmClose(); render(); },
  cnext: () => cmStep(1), cprev: () => cmStep(-1),
};
win.addEventListener('keydown', e => {
  if (!e.target.classList || !e.target.classList.contains('cin')) return; e.stopPropagation();
  const sug = e.target.closest('.cpop').querySelector('.csug .hi');
  if (sug && (e.key === 'Enter' || e.key === 'Tab')) { e.preventDefault(); return cmComplete(e.target, sug.dataset.at); }
  if (sug && e.key === 'Escape') { e.preventDefault(); return sug.parentElement.remove(); }
  if (e.key === 'Enter') { e.preventDefault(); cmSend(e.target.value); }
  if (e.key === 'Escape' && cmInWin(S.thread) && e.target.value) { e.preventDefault(); e.target.value = ''; S.thread.text = ''; return; }
  if (e.key === 'Escape') { e.preventDefault(); cmClose(); render(); focusWin(); }
}, true);
win.addEventListener('pointerdown', e => {
  if (!S.thread || cmInWin(S.thread) || e.button || !e.target.closest || e.target.closest('.cpop, .cpin, .crow, .menu')) return;
  const cv = e.target.closest('canvas'); if (cv) { const r = cv.getBoundingClientRect(); if (cmPinAt(cv.id === 'lanes' ? S._pins : cv.id === 'globals' ? S._gpins : [], e.clientX - r.left, e.clientY - r.top)) return; }
  cmClose(); drawLanes();
}, true);
