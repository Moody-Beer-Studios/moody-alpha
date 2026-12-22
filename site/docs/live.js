// The live windows in the docs: <figure class="live" data-demo="takes" data-h="320">. Each is a page of its own in
// a frame (../demo/), which has the drawing of Moody and the hand that shows it; this file has what is around it:
// when a frame is loaded, its size, and the bar with the words and the buttons. Without scripts, or when a frame
// does not come up, the figure's picture stays.
(() => {
  'use strict';
  const calm = matchMedia('(prefers-reduced-motion: reduce)').matches, GLYPH = { ctrl: '⌃', alt: '⌥', shift: '⇧', meta: '⌘' }, NAMES = { ctrl: 'Control', alt: 'Option', shift: 'Shift', meta: 'Command' };
  const NARROW = 760, SMALLEST = .62; // a window is drawn at least this wide, and shrunk at most this far; then it is panned
  const ICON = { play: '<path d="M4 2.5v11l9-5.5z"/>', pause: '<path d="M3.5 2.5h3v11h-3zM9.5 2.5h3v11h-3z"/>', again: '<path d="M8 3a5 5 0 1 1-4.7 3.3" fill="none" stroke="currentColor" stroke-width="1.7"/><path d="M8.6.4v5.2L4.6 3z"/>' };
  const make = (tag, cls, more = {}) => Object.assign(document.createElement(tag), { className: cls, ...more });
  const all = [];

  function live(fig) {
    const L = { fig, state: 'off', step: 0, seen: false, begun: false, held: false, latch: {} }, img = fig.querySelector('img'), cap = fig.querySelector('figcaption'), H = +fig.dataset.h || 320, W = +fig.dataset.w || NARROW;
    const pan = make('div', 'live-pan'), box = make('div', 'live-box'), bar = make('div', 'live-bar'), main = make('button', 'live-main', { type: 'button' }), says = make('p', 'live-says'), dots = make('div', 'live-dots'), side = make('div', 'live-side');
    pan.append(box); bar.append(main, says, side, dots); fig.insertBefore(pan, fig.firstChild); pan.after(bar);
    if (img) img.hidden = true; if (cap) cap.hidden = true; fig.hidden = false; fig.classList.add('on');
    const tell = (what, more = {}) => L.frame && L.frame.contentWindow.postMessage({ moody: 'page', do: what, ...more }, '*');

    L.size = () => {
      const room = pan.clientWidth, k = Math.max(SMALLEST, Math.min(1, room / W)), w = Math.max(W, Math.floor(room / k));
      L.k = k; box.style.width = Math.floor(w * k) + 'px'; box.style.height = pan.style.minHeight = Math.round(H * k) + 'px';
      if (L.frame) Object.assign(L.frame.style, { width: w + 'px', height: H + 'px', transform: k < 1 ? `scale(${k})` : '' });
    };
    L.load = () => {
      if (L.frame) return; L.frame = make('iframe', '', { title: `A live drawing of Moody: ${cap ? cap.textContent : fig.dataset.demo}`, allow: 'autoplay', src: `../demo/index.html#${fig.dataset.demo}` }); L.frame.tabIndex = -1; box.append(L.frame); L.size();
      L.late = setTimeout(() => { pan.remove(); bar.remove(); fig.classList.remove('on'); if (img) img.hidden = false; else fig.hidden = true; if (cap) cap.hidden = false; all.splice(all.indexOf(L), 1); }, 20000);
    };
    L.play = () => { all.forEach(o => o !== L && o.pause()); L.begun = true; L.held = false; tell('play'); };
    L.pause = held => { if (L.state === 'playing') { L.held = !!held; tell('pause'); } };
    L.sleep = on => { tell('sleep', { on }); if (on) L.pause(); };

    const button = (text, act, cls = '') => { const b = make('button', 'live-btn ' + cls, { type: 'button', textContent: text }); b.addEventListener('click', act); return b; };
    const sound = button('Sound', () => { L.sound = !L.sound; tell('sound', { on: L.sound }); draw(); }, 'live-sound');
    const keys = Object.keys(GLYPH).map(k => { const b = button(GLYPH[k], () => { L.latch[k] = !L.latch[k]; tell('latch', { keys: L.latch }); draw(); }, 'live-key'); b.title = `Hold ${NAMES[k]}, for a screen without keys`; b.setAttribute('aria-label', `Hold ${NAMES[k]}`); return [k, b]; });
    const take = button('Try it yourself', () => { tell('hands'); L.frame.focus(); });
    main.addEventListener('click', () => L.state === 'playing' ? L.pause(true) : L.play());

    function draw() {
      const mine = L.state === 'hands' || L.state === 'done', on = L.state === 'playing', name = on ? 'Pause' : mine ? 'Show me again' : 'Play', ic = on ? 'pause' : mine ? 'again' : 'play';
      if (main.dataset.ic !== ic) { main.dataset.ic = ic; main.innerHTML = `<svg viewBox="0 0 16 16" aria-hidden="true">${ICON[ic]}</svg>`; main.title = name; main.setAttribute('aria-label', name); }
      says.textContent = !L.about ? '' : mine ? L.about.yours : L.about.steps[L.step] || '';
      [...dots.children].forEach((d, i) => { d.classList.toggle('past', mine || i < L.step); d.toggleAttribute('aria-current', !mine && i === L.step); });
      sound.classList.toggle('lit', !!L.sound); sound.setAttribute('aria-pressed', !!L.sound); keys.forEach(([k, b]) => { b.classList.toggle('lit', !!L.latch[k]); b.setAttribute('aria-pressed', !!L.latch[k]); });
      take.hidden = L.state === 'hands'; keys.forEach(([, b]) => b.hidden = L.state !== 'hands'); fig.classList.toggle('mine', L.state === 'hands');
    }
    L.hear = m => {
      if (m.ready) {
        clearTimeout(L.late); L.about = m; L.state = 'idle'; L.step = 0; fig.classList.add('ready');
        dots.replaceChildren(...m.steps.map((s, i) => { const b = make('button', '', { type: 'button', title: s }); b.setAttribute('aria-label', `Step ${i + 1}: ${s}`); b.addEventListener('click', () => { all.forEach(o => o !== L && o.pause()); L.begun = true; L.held = false; tell('step', { step: i }); }); return b; }));
        side.replaceChildren(...(m.sound ? [sound] : []), ...keys.filter(([k]) => m.keys.includes(k)).map(([, b]) => b), take);
        // the bar keeps the height of its longest line, so that the page never moves
        says.style.minHeight = ''; let h = 0; draw(); for (const s of [...m.steps, m.yours]) { says.textContent = s; h = Math.max(h, says.offsetHeight); } says.style.minHeight = h + 'px'; draw(); next();
      }
      if (m.state) { L.state = m.state; L.step = Math.max(0, m.step); if (m.state === 'hands') { L.begun = true; all.forEach(o => o !== L && o.pause()); } draw(); if (m.state === 'done') next(); }
      if (m.sound === true && !m.ready) { L.sound = true; draw(); }
      if ('x' in m && pan.scrollWidth > pan.clientWidth + 4) { const x = m.x * L.k, a = pan.scrollLeft, w = pan.clientWidth, to = x < a + w * .25 ? x - w * .4 : x > a + w * .75 ? x - w * .6 : null; if (to != null && !L.gliding) { L.gliding = true; pan.scrollTo({ left: to, behavior: calm ? 'auto' : 'smooth' }); setTimeout(() => L.gliding = false, 450); } }
    };
    L.size(); draw(); return L;
  }

  // One plays at a time: the first in sight that has not been seen yet, or that was playing when it left the screen.
  function next() {
    if (calm || document.hidden || all.some(L => L.seen && (L.state === 'playing' || L.state === 'hands'))) return;
    const L = all.find(L => L.seen && !L.held && (L.state === 'paused' || L.state === 'idle' && !L.begun)); if (L) L.play();
  }
  document.querySelectorAll('figure.live').forEach(f => all.push(live(f)));
  addEventListener('message', e => { const L = e.data && e.data.moody === 'demo' && all.find(L => L.frame && L.frame.contentWindow === e.source); if (L) L.hear(e.data); });
  const of = el => all.find(L => L.fig === el);
  const near = new IntersectionObserver(es => es.forEach(e => { const L = of(e.target); if (e.isIntersecting && L) { L.load(); near.unobserve(e.target); } }), { rootMargin: '600px' });
  const seen = new IntersectionObserver(es => { es.forEach(e => { const L = of(e.target); if (!L) return; const was = L.seen; L.seen = e.intersectionRatio >= .55 || e.intersectionRect.height > innerHeight * .5; if (was !== L.seen) L.sleep(!L.seen); }); next(); }, { threshold: [0, .3, .55, .8, 1] });
  all.forEach(L => { near.observe(L.fig); seen.observe(L.fig); });
  document.addEventListener('visibilitychange', () => { all.forEach(L => document.hidden && L.sleep(true)); if (!document.hidden) { all.forEach(L => L.seen && L.sleep(false)); next(); } });
  let w = innerWidth; addEventListener('resize', () => { if (w === innerWidth) return; w = innerWidth; all.forEach(L => { L.size(); if (L.about) L.hear({ ...L.about, ready: false }); }); });
})();
