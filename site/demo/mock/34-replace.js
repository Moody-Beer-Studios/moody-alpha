'use strict';
document.head.insertAdjacentHTML('beforeend', `<style>
.plugwin .pt .t.rp { flex: 0 0 auto; margin-right: auto; cursor: pointer; border-radius: 4px; padding: 1px 4px; margin-left: 0; display: inline-flex; align-items: center; gap: 3px; }
.plugwin .pt .t.rp:hover { background: var(--btn); }
.plugwin .pt .t.rp svg { opacity: .55; }
.plugwin .pt .chip { flex: 0 1 auto; min-width: 0; overflow: hidden; white-space: nowrap; }
.rpdrop { width: 230px; padding: 6px; display: grid; gap: 2px; }
.rpdrop input { font: 12px var(--f-ui, inherit); padding: 5px 7px; border: 1px solid var(--accent); border-radius: 5px; background: var(--groove, transparent); color: var(--text); margin-bottom: 2px; outline: none; }
.rpdrop .r { padding: 4px 7px; border-radius: 4px; cursor: pointer; display: flex; gap: 6px; } .rpdrop .r small { color: var(--faint); margin-left: auto; }
.rpdrop .r:hover, .rpdrop .r.hi { background: var(--btn); color: var(--accent); } .rpdrop .r.now { color: var(--faint); cursor: default; background: none; }
.plugwin .rpnone { padding: 18px 12px; color: var(--faint); font-size: 11px; }
</style>`);
const RP_INSTRUMENTS = [['Piano', 'built-in'], ['Drum machine', 'built-in'], ['Sampler', 'built-in'], ['Modular', 'built-in'], ['EZdrummer 3', 'Toontrack'], ['Surge XT', 'Surge Synth Team']];
const rpEffects = () => CMDS.find(c => c.id === 'fx.add').choose().filter(([n]) => !RP_INSTRUMENTS.some(([i]) => i === n));
const rpName = (t, v) => v === 'inst' ? t.inst : t.fx[+v].n;
function rpOpen(tid, v) {
  const t = byId(tid), was = rpName(t, v), list = v === 'inst' ? RP_INSTRUMENTS : rpEffects();
  closeFloats(); hideTip(); S.about = null;
  S.pal = { mode: 'choose', q: '', hi: Math.max(0, list.findIndex(([n]) => n === was)), cmd: {
    n: `Replace ${was} on ${t.name} with`,
    choose: () => list.map(([n, note]) => [n, n === was ? 'in its place now' : note]),
    pick: n => rpDo(tid, v, n, list.find(([m]) => m === n)[1]),
  } };
  drawPal();
}
function rpDo(tid, v, n, note) {
  const t = byId(tid), was = rpName(t, v);
  if (n === was) return setMsg(`${was} stays: it is already there`);
  if (v === 'inst') t.inst = n; else { const f = t.fx[+v]; f.n = n; f.plug = note !== 'built-in'; }
  S.detail = null; S.msg = `Replaced ${was} with ${n} on ${t.name}, in its place and ${v !== 'inst' && !t.fx[+v].on ? 'still bypassed' : 'on'}: one undo step, ⌘Z brings ${was} back`;
  render(); toast(`${was} → ${n}`);
}
function rpDrop(tid, v, anchor) {
  const t = byId(tid), was = rpName(t, v), list = v === 'inst' ? RP_INSTRUMENTS : rpEffects();
  closeFloats(); hideTip(); const wr = win.getBoundingClientRect(), r = anchor.getBoundingClientRect();
  const d = document.createElement('div'); d.className = 'pop rpdrop'; d.dataset.rp = tid + ':' + v; let q = '', hi = 0;
  const rows = () => list.filter(([n]) => n.toLowerCase().includes(q.toLowerCase()));
  const fill = () => { const xs = rows(), pick = xs.filter(([n]) => n !== was); hi = Math.min(hi, Math.max(0, pick.length - 1));
    d.querySelector('.rs').innerHTML = xs.slice(0, 8).map(([n, note]) => n === was ? `<div class="r now">${esc(n)}<small>in its place now</small></div>`
      : `<div class="r ${pick[hi] && pick[hi][0] === n ? 'hi' : ''}" data-n="${esc(n)}">${esc(n)}<small>${esc(note)}</small></div>`).join('') || '<div class="r now">Nothing found</div>'; };
  d.innerHTML = `<input placeholder="Replace ${esc(was)} with…" aria-label="Replace with"><div class="rs"></div>`;
  placeFloat(d, r.left - wr.left - 4, r.bottom - wr.top + 4); fill();
  const inp = d.querySelector('input'); setTimeout(() => inp.focus(), 0);
  inp.addEventListener('input', () => { q = inp.value; hi = 0; fill(); });
  inp.addEventListener('keydown', e => { e.stopPropagation(); const pick = rows().filter(([n]) => n !== was);
    if (e.key === 'Escape') { d.remove(); focusWin(); } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); hi = Math.max(0, Math.min(pick.length - 1, hi + (e.key === 'ArrowDown' ? 1 : -1))); fill(); }
    else if (e.key === 'Enter' && pick[hi]) { d.remove(); rpDo(tid, v, pick[hi][0], pick[hi][1]); } });
  d.addEventListener('pointerdown', e => { e.stopPropagation(); const row = e.target.closest('.r[data-n]'); if (!row) return; e.preventDefault();
    const n = row.dataset.n; d.remove(); rpDo(tid, v, n, list.find(([m]) => m === n)[1]); });
}
win.addEventListener('contextmenu', e => {
  const line = e.target.closest('.irow[data-act="plug"], .slot[data-act="plug"], .slot[data-act="params"]');
  if (!line || !line.dataset.t || line.dataset.v === undefined) return;
  e.preventDefault(); e.stopImmediatePropagation(); hideTip();
  const wr = win.getBoundingClientRect(), x = e.clientX - wr.left, y = e.clientY - wr.top, tid = line.dataset.t, v = line.dataset.v, t = byId(tid);
  const inst = v === 'inst', f = inst ? null : t.fx[+v];
  menu(x, y, [{ h: `${rpName(t, v)} · ${t.name}` }, { n: 'Open its window', act: 'plug', t: tid, v },
    { n: inst ? 'Replace instrument…' : 'Replace…', act: 'rpopen', t: tid, v }, '-',
    ...(inst ? [] : [{ n: f.on ? 'Bypass' : 'Turn on', act: 'bypass', t: tid, v }, '-']), { n: 'Remove', act: 'rmfx', t: tid, v }]);
}, true);
ACT2.rpopen = (v, tid, el) => setTimeout(() => el && el.closest && el.closest('.plugwin') ? rpDrop(tid, v, el) : rpOpen(tid, v), 0);
const drawPlugWinBeforeRp = drawPlugWin;
drawPlugWin = p => { drawPlugWinBeforeRp(p);
  const w = [...win.querySelectorAll('.plugwin')].find(d => d.dataset.pw === p.key), name = w && w.querySelector('.pt .t'); if (!name) return;
  name.classList.add('rp'); name.dataset.act = 'rpopen'; name.dataset.t = p.t; name.dataset.v = p.v; name.insertAdjacentHTML('beforeend', ic('down', 's12'));
  name.setAttribute('data-tip', 'Replace with another fx, in its place||fx.replace'); };
const rpWinName = (tid, v) => [...win.querySelectorAll('.plugwin')].find(d => d.dataset.pw === tid + ':' + v)?.querySelector('.pt .t');
const builtinInnerBeforeRp = builtinInner;
builtinInner = (t, i) => builtinInnerBeforeRp(t, i) || `<div class="rpnone">${esc(t.fx[i].n)}: its panel, at its defaults</div>`;
function rpReset() { const v = byId('vox'); v.fx = [{ n: 'EQ', on: true }, { n: 'Compressor', on: true }, { n: 'Delay', on: false }]; byId('drums').inst = 'EZdrummer 3'; byId('gl').fx = [{ n: 'Helix Native', on: true, plug: true }, { n: 'Tuner', on: true }]; }
Object.assign(DEMOS, {
  replacemenu: () => { rpReset(); calm(); S.sel = new Set(['vox']); S.pathSel = new Set(['vox']); S.plugwins = []; S.detail = null;
    setTimeout(() => { const chip = win.querySelector('.hdr[data-t="vox"] [data-act="fxpop"]'); if (!chip) return; fxPop('vox', chip);
      const line = win.querySelector('.pop .irow[data-act="plug"][data-v="2"]'); if (!line) return; const r = line.getBoundingClientRect();
      line.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: r.left + 60, clientY: r.top + r.height / 2 })); }, 0);
    S.msg = 'A right click on Delay in Vocal’s fx list: Replace… puts another fx in its place'; },
  replacechoose: () => { rpReset(); calm(); S.sel = new Set(['vox']); S.pathSel = new Set(['vox']); S.plugwins = []; S.detail = null; setTimeout(() => { rpOpen('vox', 2); fillPal(); }, 0);
    S.msg = 'The palette asks what takes Delay’s place: type to narrow, Enter replaces it'; },
  replacewin: () => { rpReset(); calm(); S.sel = new Set(['vox']); S.pathSel = new Set(['vox']); S.plugwins = []; S.detail = null; openPlug('vox', 1);
    setTimeout(() => { const n = rpWinName('vox', 1); if (n) rpDrop('vox', '1', n); }, 0);
    S.msg = 'The Compressor’s window: a click on its name opens the list under it, and the window stays, showing what took its place'; },
  replaceplug: () => { rpReset(); calm(); S.sel = new Set(['gl']); S.pathSel = new Set(['gl']); S.plugwins = []; S.detail = null; openPlug('gl', 0);
    setTimeout(() => { const n = rpWinName('gl', 0); if (n) rpDrop('gl', '0', n); }, 0);
    S.msg = 'Helix Native’s own window: its name in Moody’s bar over the editor opens the list; the new fx opens where it was'; },
  replaceinst: () => { rpReset(); calm(); S.sel = new Set(['drums']); S.pathSel = new Set(['drums']); S.plugwins = []; S.detail = null; setTimeout(() => rpOpen('drums', 'inst'), 0);
    S.msg = 'An instrument is replaced by an instrument: the notes and the drum map stay'; },
});
