'use strict';
document.head.insertAdjacentHTML('beforeend', `<style>
.menu .mq { height: 24px; display: flex; align-items: center; gap: 6px; padding: 0 8px; margin-bottom: 4px; border-radius: 4px; background: var(--groove); color: var(--text); font-size: 12px; }
.menu .mq svg { color: var(--faint); flex: none; }
.menu .mq .caret { width: 1px; height: 13px; background: var(--text); margin-left: -5px; animation: mqblink 1s steps(1) infinite; }
@keyframes mqblink { 50% { opacity: 0; } }
.menu .mi.hi { background: var(--line); }
.menu .mi .in { color: var(--faint); margin-right: -6px; white-space: nowrap; }
.menu .mi b.m { font-weight: inherit; text-decoration: underline; text-underline-offset: 3px; }
.menu .mnone { padding: 4px 8px 6px; color: var(--faint); font-size: 11px; }
</style>`);
function menuFuzzy(query, text) {
  const t = [...text.toLowerCase()], q = [...query.toLowerCase()].filter(c => c.trim());
  const starts = i => i === 0 || !/[\p{L}\p{N}]/u.test(t[i - 1]);
  const read = initials => {
    let score = 0, at = 0, last = -2; const hit = [];
    for (const ch of q) {
      let found = -1;
      if (initials) for (let i = at; i < t.length; i++) if (t[i] === ch && starts(i)) { found = i; break; }
      if (found < 0) found = t.indexOf(ch, at);
      if (found < 0) return null;
      score += 10 + (starts(found) ? 8 : 0) + (last + 1 === found ? 6 : 0) - Math.min(found - at, 6);
      hit.push(found); at = found + 1; last = found;
    }
    return { s: score - Math.floor(t.length / 8), hit };
  };
  const a = read(false), b = read(true);
  return !a ? b : !b ? a : b.s > a.s ? b : a;
}
const markHits = (n, hit) => [...n].map((c, i) => hit.includes(i) ? `<b class="m">${esc(c)}</b>` : esc(c)).join('');
const menuRunnable = items => items.flatMap(i => i === '-' || i.h ? [] : i.sub ? menuRunnable(i.sub).map(s => ({ ...s, in: s.in || i.n })) : [i]);
const menuWas = menu;
menu = function (x, y, items) {
  menuWas(x, y, items);
  const m = win.querySelector(':scope > .menu'); if (!m) return;
  m._items = items; m._q = ''; m._at = { x, y };
};
function menuFilterDraw(m) {
  const q = m._q, head = m._items.filter(i => i.h);
  if (!q) {
    m.style.minWidth = ''; m.innerHTML = menuHTML(m._items); placeSubs(m, () => win.getBoundingClientRect()); return;
  }
  if (!m._w) m._w = m.offsetWidth;
  const rows = menuRunnable(m._items).map(i => ({ i, f: menuFuzzy(q, i.n) })).filter(r => r.f).sort((a, b) => b.f.s - a.f.s);
  m._rows = rows; m._hi = Math.min(m._hi || 0, Math.max(0, rows.length - 1));
  const field = `<div class="mq">${ic('search', 's12')}<span>${esc(q)}</span><i class="caret"></i></div>`;
  const lines = rows.map((r, n) => `<div class="mi ${n === m._hi ? 'hi' : ''}" data-act="${r.i.act}" data-v="${r.i.v || ''}" data-t="${r.i.t || ''}">${r.i.in ? `<span class="in">${esc(r.i.in)} ›</span>` : ''}<span>${markHits(r.i.n, r.f.hit)}</span>${r.i.k ? `<span class="k">${r.i.k}</span>` : ''}</div>`).join('');
  const none = rows.length ? '' : `<div class="mnone">Nothing in this menu matches</div><div class="mi hi" data-act="menupal" data-v="${esc(q)}">Search every action for “${esc(q)}”<span class="k">⌘K</span></div>`;
  m.innerHTML = head.map(h => `<div class="mh">${h.h}</div>`).join('') + field + lines + none;
  m.style.minWidth = m._w + 'px';
}
ACT2.menupal = q => { closeFloats(); openPal(); S.pal.q = q; drawPal(); };
win.addEventListener('keydown', e => {
  const m = win.querySelector(':scope > .menu'); if (!m || !m._items || S.pal) return;
  if (e.target.tagName === 'INPUT') return;
  const typed = e.key.length === 1 && !e.metaKey && !e.ctrlKey && (m._q || e.key !== ' ');
  if (typed) { m._q += e.key; m._hi = 0; }
  else if (e.key === 'Backspace' && m._q) m._q = e.altKey ? m._q.replace(/\S*\s*$/, '') : m._q.slice(0, -1);
  else if (e.key === 'Escape' && m._q) m._q = '';
  else if (m._q && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) { const n = (m._rows || []).length; if (n) m._hi = (m._hi + (e.key === 'ArrowDown' ? 1 : n - 1)) % n; }
  else if (m._q && e.key === 'Enter') { e.preventDefault(); e.stopImmediatePropagation(); const l = m.querySelector('.mi.hi'); if (l) l.click(); return; }
  else return;
  e.preventDefault(); e.stopImmediatePropagation(); menuFilterDraw(m);
}, true);
function menuFilterDemo(q) {
  calm(); S.playing = false; S.recording = false; desel(); S.sel = new Set(['vox']);
  setTimeout(() => {
    const c = win.querySelector('#lanes'); if (!c) return; const r = c.getBoundingClientRect(), it = ITEMS.vox[0];
    for (let y = 4; y < r.height; y += 6) for (let x = 40; x < r.width; x += 12) {
      if (hitLanes(x, y).it !== it || hitLanes(x + 30, y + 8).it !== it) continue;
      c.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: r.left + x + 30, clientY: r.top + y + 8 }));
      const m = win.querySelector(':scope > .menu'); if (m && q) { m._q = q; m._hi = 0; menuFilterDraw(m); } return;
    }
  }, 0);
}
Object.assign(DEMOS, {
  menufilter: () => { menuFilterDemo(''); S.msg = 'A right click on an item: type, and the menu narrows to what you typed'; },
  menufilterfade: () => { menuFilterDemo('fade'); S.msg = 'Typed “fade”: the fades come out of Gain and fades ›, Enter sets the fade in'; },
  menufilterinit: () => { menuFilterDemo('sic'); S.msg = 'Typed “sic”: initials work as in the palette, Split Items at Cursor first'; },
  menufilternone: () => { menuFilterDemo('loop'); S.msg = 'Nothing in this menu matches “loop”: Enter carries it to the palette'; },
});
let menuTouch = null, menuByFinger = false;
win.style.webkitTouchCallout = 'none';
const menuFingered = () => { const m = win.querySelector(':scope > .menu'); if (m && m._items) { m._finger = true; menuFingerField(m); } };
win.addEventListener('touchstart', e => {
  if (e.touches.length !== 1 || e.target.closest('.menu')) return;
  const t = e.touches[0], target = e.target;
  menuTouch = { x: t.clientX, y: t.clientY, timer: setTimeout(() => {
    menuTouch = null; menuByFinger = true;
    target.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: t.clientX, clientY: t.clientY }));
    menuByFinger = false; menuFingered();
  }, 500) };
}, { passive: true, capture: true });
const menuTouchEnd = () => { if (menuTouch) clearTimeout(menuTouch.timer); menuTouch = null; };
win.addEventListener('touchmove', e => { const t = e.touches[0]; if (menuTouch && Math.hypot(t.clientX - menuTouch.x, t.clientY - menuTouch.y) > 8) menuTouchEnd(); }, { passive: true, capture: true });
win.addEventListener('touchend', menuTouchEnd, true); win.addEventListener('touchcancel', menuTouchEnd, true);
win.addEventListener('contextmenu', () => { if (menuTouch && !menuByFinger) { menuTouchEnd(); setTimeout(menuFingered, 0); } }, true);
function menuFingerField(m) {
  if (!m._finger || m.querySelector('.mfield')) return;
  let line = m.querySelector('.mq');
  if (!line) { line = document.createElement('div'); line.className = 'mq'; line.innerHTML = `${ic('search', 's12')}`; const h = m.querySelector('.mh'); h ? h.after(line) : m.prepend(line); }
  line.querySelectorAll('span, .caret').forEach(x => x.remove());
  const f = document.createElement('input'); f.className = 'mfield'; f.placeholder = 'Type to filter'; f.value = m._q || '';
  f.setAttribute('autocomplete', 'off'); f.setAttribute('autocapitalize', 'off'); f.setAttribute('aria-label', 'Filter the menu');
  line.appendChild(f);
  f.addEventListener('input', () => { m._q = f.value.trimStart() ? f.value : ''; m._hi = 0; menuFilterDraw(m); });
  f.addEventListener('keydown', e => { if (e.key === 'Enter') { e.preventDefault(); m.querySelector('.mi.hi')?.click(); } });
}
const menuDrawWas = menuFilterDraw;
menuFilterDraw = function (m) {
  const had = m.querySelector('.mfield'), focused = had && document.activeElement === had;
  menuDrawWas(m);
  if (!m._finger) return;
  menuFingerField(m); const f = m.querySelector('.mfield'); if (focused) { f.focus(); f.setSelectionRange(f.value.length, f.value.length); }
};
document.head.insertAdjacentHTML('beforeend', `<style>
.menu .mfield { flex: 1; min-width: 0; border: 0; outline: 0; background: transparent; color: var(--text); font: 16px var(--f-ui); padding: 0; }
.menu .mfield::placeholder { color: var(--faint); }
@media (pointer: coarse) { .menu .mq { height: 32px; } .menu .mi { height: 34px; } }
</style>`);
