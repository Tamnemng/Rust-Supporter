'use strict';
/** Trợ lý trong Slack: where the assistant is seen (a bubble, a button in the head of a chat, a button in the box, a row
 * atop the chat list, a tab at the right edge), its picture, shape, size, colour, name, greeting and shortcut.
 * Kept in localStorage 'dd-aide'. The old switches on, everywhere and move stay in 'dd-bubble', which look.js reads too.
 * An own picture stays in IndexedDB on this computer. bubble.js asks read(), face(), key() and ding(); write.js and
 * talk.js call attach() and head(). aideView is the only name it adds. */
function aideView(x) {
  const el = x.el, KEY = 'dd-aide', OLD = 'dd-bubble', AT = 'dd-bubble-at', SEEN = 'dd-aide-seen', NS = 'http://www.w3.org/2000/svg';
  const inBubble = window.RSP?.bubble === true || window.RSP?.extra === true, inApp = !!window.RSP?.ask && !inBubble;
  const PLACES = [['bubble', 'Bong bóng nổi'], ['head', 'Nút ở đầu mỗi chat'], ['box', 'Nút trong ô soạn tin'], ['list', 'Dòng trên cùng danh sách chat'], ['edge', 'Thẻ ở mép phải']];
  const KEYS = [['Control+Shift+J', 'Ctrl+Shift+J'], ['Control+Shift+K', 'Ctrl+Shift+K'], ['Control+Shift+Space', 'Ctrl+Shift+Space'], ['Alt+Shift+A', 'Alt+Shift+A']];
  const SHAPES = [['round', 'Tròn'], ['square', 'Vuông bo góc'], ['none', 'Không nền']];
  // Small figures of our own, 48 by 48. b: body (accent), f: face (card), i: ink; s…: a line instead of a fill.
  const FIGS = {
    bot: ['Rô-bốt', [['path', { d: 'M24 5V12', 'stroke-width': 3, 'stroke-linecap': 'round' }, 'si'], ['circle', { cx: 24, cy: 5, r: 3 }, 'b'], ['rect', { x: 7, y: 12, width: 34, height: 28, rx: 9 }, 'b'],
      ['rect', { x: 12, y: 17, width: 24, height: 17, rx: 6 }, 'f'], ['circle', { cx: 19, cy: 25, r: 3 }, 'i'], ['circle', { cx: 29, cy: 25, r: 3 }, 'i'], ['rect', { x: 19, y: 30, width: 10, height: 2.4, rx: 1.2 }, 'i']]],
    cat: ['Mèo', [['path', { d: 'M9 21L11 6L21 14ZM39 21L37 6L27 14Z' }, 'b'], ['circle', { cx: 24, cy: 27, r: 16 }, 'b'], ['ellipse', { cx: 24, cy: 30, rx: 11, ry: 9 }, 'f'],
      ['circle', { cx: 18, cy: 24, r: 2.6 }, 'i'], ['circle', { cx: 30, cy: 24, r: 2.6 }, 'i'], ['path', { d: 'M22 30h4l-2 2.5Z' }, 'i']]],
    owl: ['Cú', [['path', { d: 'M10 11L16 17M38 11L32 17', 'stroke-width': 3, 'stroke-linecap': 'round' }, 'sb'], ['ellipse', { cx: 24, cy: 27, rx: 16, ry: 17 }, 'b'], ['circle', { cx: 18, cy: 23, r: 7 }, 'f'],
      ['circle', { cx: 30, cy: 23, r: 7 }, 'f'], ['circle', { cx: 18, cy: 23, r: 3 }, 'i'], ['circle', { cx: 30, cy: 23, r: 3 }, 'i'], ['path', { d: 'M21.5 30h5L24 34Z' }, 'i']]],
    fox: ['Cáo', [['path', { d: 'M6 8L18 16H30L42 8L38 26L24 42L10 26Z' }, 'b'], ['path', { d: 'M14 27L24 42L34 27L24 31Z' }, 'f'], ['circle', { cx: 18, cy: 23, r: 2.6 }, 'i'],
      ['circle', { cx: 30, cy: 23, r: 2.6 }, 'i'], ['circle', { cx: 24, cy: 39, r: 2.2 }, 'i']]],
    leaf: ['Lá', [['path', { d: 'M24 4C38 12 41 28 24 44C7 28 10 12 24 4Z' }, 'b'], ['path', { d: 'M24 29V40', 'stroke-width': 2, 'stroke-linecap': 'round' }, 'sf'],
      ['circle', { cx: 19, cy: 22, r: 2.4 }, 'i'], ['circle', { cx: 29, cy: 22, r: 2.4 }, 'i']]],
    spark: ['Sao', [['path', { d: 'M24 3L29.5 17L44 18L33 28L36.5 43L24 35L11.5 43L15 28L4 18L18.5 17Z' }, 'b'], ['circle', { cx: 19.5, cy: 25, r: 2.4 }, 'i'], ['circle', { cx: 28.5, cy: 25, r: 2.4 }, 'i'],
      ['path', { d: 'M21 30q3 2.5 6 0', 'stroke-width': 1.8, 'stroke-linecap': 'round' }, 'si']]],
  };
  const BASE = { where: { bubble: true, head: false, box: false, list: false, edge: false }, face: 'fig:bot', emoji: '🤖', shape: 'round', size: 52, color: '', idle: 100,
    screen: false, sound: false, badge: true, name: 'Trợ lý', hello: '', key: KEYS[0][0] };
  const live = () => (typeof x.on === 'function' ? !!x.on() : true);
  const json = (k) => { try { const v = JSON.parse(localStorage.getItem(k) || '{}'); return v && typeof v === 'object' ? v : {}; } catch { return {}; } };
  const clamp = (v, lo, hi, d) => { const n = Math.round(Number(v)); return Number.isFinite(n) ? Math.max(lo, Math.min(hi, n)) : d; };
  const isEmoji = (s) => typeof s === 'string' && s.length > 0 && s.length <= 16 && /\p{Extended_Pictographic}/u.test(s);
  const isFace = (f) => f === 'pic' || f === 'emoji' || (typeof f === 'string' && f.startsWith('fig:') && Object.hasOwn(FIGS, f.slice(4)));

  /** Everything, checked. on, everywhere and move come from 'dd-bubble', as before. */
  function read() {
    const a = json(KEY), b = json(OLD), where = { ...BASE.where };
    for (const k of Object.keys(where)) if (a.where && typeof a.where[k] === 'boolean') where[k] = a.where[k];
    where.bubble = b.on !== false;
    return {
      where, everywhere: !!b.everywhere, move: b.move !== false,
      face: isFace(a.face) ? a.face : BASE.face, emoji: isEmoji(a.emoji) ? a.emoji : BASE.emoji,
      shape: SHAPES.some((s) => s[0] === a.shape) ? a.shape : BASE.shape, size: clamp(a.size, 36, 96, BASE.size), idle: clamp(a.idle, 30, 100, BASE.idle),
      color: /^#[0-9a-f]{6}$/i.test(a.color || '') ? a.color : '', screen: inApp && a.screen === true, sound: a.sound === true, badge: a.badge !== false,
      name: String(a.name ?? '').replace(/\s+/g, ' ').trim().slice(0, 24) || BASE.name, hello: String(a.hello ?? '').trim().slice(0, 200),
      key: KEYS.some((k) => k[0] === a.key) ? a.key : BASE.key,
    };
  }
  const keyWord = (k) => (KEYS.find((o) => o[0] === k) || KEYS[0])[1];
  /** The shortcut as a test on a key event. */
  function key(e, v = read()) {
    const parts = v.key.split('+'), last = parts.pop(), want = (m) => parts.includes(m);
    const code = last === 'Space' ? 'Space' : 'Key' + last;
    return e.code === code && e.ctrlKey === want('Control') && e.shiftKey === want('Shift') && e.altKey === want('Alt') && !e.metaKey;
  }

  // ---- the picture: a figure, an emoji, or the owner's own, kept in IndexedDB ----
  let picUrl = '', picN = 0;
  const store = () => new Promise((ok, no) => {
    const r = indexedDB.open('dd-aide', 1);
    r.onupgradeneeded = () => r.result.createObjectStore('pic');
    r.onsuccess = () => ok(r.result);
    r.onerror = () => no(r.error);
  });
  async function db(how, v) {
    const d = await store();
    try {
      return await new Promise((ok, no) => {
        const tx = d.transaction('pic', how === 'get' ? 'readonly' : 'readwrite'), s = tx.objectStore('pic');
        const r = how === 'get' ? s.get('face') : how === 'put' ? s.put(v, 'face') : s.delete('face');
        tx.oncomplete = () => ok(r.result);
        tx.onerror = tx.onabort = () => no(tx.error);
      });
    } finally { d.close(); }
  }
  const asUrl = (b) => new Promise((ok, no) => { const f = new FileReader(); f.onload = () => ok(String(f.result)); f.onerror = () => no(f.error); f.readAsDataURL(b); });
  /** At most 256 px on its longer side, as PNG so a clear background stays clear. */
  async function shrink(file) {
    const b = await createImageBitmap(file), k = Math.min(1, 256 / Math.max(b.width, b.height));
    const c = Object.assign(document.createElement('canvas'), { width: Math.max(1, Math.round(b.width * k)), height: Math.max(1, Math.round(b.height * k)) });
    c.getContext('2d').drawImage(b, 0, 0, c.width, c.height);
    b.close?.();
    return new Promise((ok, no) => c.toBlob((x2) => (x2 ? ok(x2) : no(new Error('canvas'))), 'image/png'));
  }
  async function loadPic() {
    try { const b = await db('get'); picUrl = b instanceof Blob ? await asUrl(b) : ''; } catch { picUrl = ''; }
    picN++;
    paint();
    dispatchEvent(new Event('dd-bubble'));
  }

  function svg(id, px) {
    const s = document.createElementNS(NS, 'svg');
    for (const [k, v] of Object.entries({ viewBox: '0 0 48 48', width: px, height: px, 'aria-hidden': 'true', focusable: 'false', class: 'af' })) s.setAttribute(k, v);
    for (const [tag, a, c] of (FIGS[id] || FIGS.bot)[1]) {
      const e = document.createElementNS(NS, tag);
      for (const [k, v] of Object.entries(a)) e.setAttribute(k, v);
      e.setAttribute('class', 'af-' + c);
      s.append(e);
    }
    return s;
  }
  /** The assistant's picture at `px`, as the owner chose it. */
  function face(px, v = read()) {
    if (v.face === 'pic' && picUrl) return el('img.af-pic', { src: picUrl, alt: '', width: px, height: px, draggable: false });
    if (v.face === 'emoji') { const e = el('span.af-emo', { 'aria-hidden': 'true' }, v.emoji); e.style.setProperty('font-size', Math.round(px * 0.86) + 'px'); return e; }
    return svg(v.face.startsWith('fig:') ? v.face.slice(4) : 'bot', px);
  }
  const faceSig = (v) => [v.face, v.emoji, picN, v.name].join('|');
  /** The same picture for the bubble on the desktop, which has none of the page's colours: a data: address or an emoji. */
  function deskLook(v) {
    let img = '', emoji = '';
    if (v.face === 'emoji') emoji = v.emoji;
    else if (v.face === 'pic' && picUrl) img = picUrl;
    else {
      const s = svg(v.face.slice(4) || 'bot', 48), css = getComputedStyle(document.documentElement), col = { b: '--accent', f: '--card', i: '--ink' };
      s.setAttribute('xmlns', NS);
      s.removeAttribute('class');
      for (const e of s.querySelectorAll('[class]')) {
        const c = e.getAttribute('class').slice(3), val = css.getPropertyValue(col[c.slice(-1)]).trim() || '#888888';
        if (c.startsWith('s')) { e.setAttribute('fill', 'none'); e.setAttribute('stroke', val); } else e.setAttribute('fill', val);
        e.removeAttribute('class');
      }
      img = 'data:image/svg+xml,' + encodeURIComponent(new XMLSerializer().serializeToString(s));
    }
    return { img, emoji, shape: v.shape, size: v.size, color: v.color, idle: v.idle / 100, badge: v.badge, move: v.move, name: v.name };
  }

  /** A soft short tone when something new waits, if the owner wants one. */
  let audio = null;
  function ding() {
    if (!read().sound) return;
    try {
      audio ||= new AudioContext();
      const o = audio.createOscillator(), g = audio.createGain(), t = audio.currentTime;
      o.frequency.value = 660;
      g.gain.setValueAtTime(0.0001, t); g.gain.exponentialRampToValueAtTime(0.05, t + 0.02); g.gain.exponentialRampToValueAtTime(0.0001, t + 0.25);
      o.connect(g).connect(audio.destination);
      o.start(t); o.stop(t + 0.3);
    } catch { /* no sound here */ }
  }


  // ---- the places, other than the bubble ----
  let zz = null; // the Slack client's shared object, given by the first hook
  const openAide = () => dispatchEvent(new Event('dd-aide-open'));
  const waiting = () => (x.state?.()?.tasks || []).filter((t) => (t.status === 'waiting' || t.status === 'asking') && t.kind !== 'fyi').length;
  const shown = () => live() && !inBubble;
  const boxBtns = new Set(), headBtns = new Map();
  let row = null, edge = null;
  const count = (n, v) => (n && v.badge ? el('span.badge.ad-n', { 'aria-hidden': 'true' }, n > 99 ? '99+' : String(n)) : null);
  const label = (v, n) => `Mở ${v.name}${n ? `, ${n} việc chờ bạn` : ''} (${keyWord(v.key)})`;

  /** talk.js: the assistant's own button in the head of a chat. */
  function head(c, p, z) {
    zz ||= z;
    const v = read();
    if (!shown() || !v.where.head || !c) return null;
    let b = headBtns.get(c.id);
    if (!b) { b = el('button.btn.ad-hb', { type: 'button', onclick: openAide }); headBtns.set(c.id, b); }
    const n = waiting(), sig = faceSig(v) + n + v.badge;
    if (b.dataset.sig !== sig) {
      b.dataset.sig = sig;
      b.replaceChildren(...x.kids(face(18, v), el('span', null, v.name), count(n, v)));
      b.title = label(v, n); b.setAttribute('aria-label', b.title);
    }
    return b;
  }
  /** write.js: a small button among the tools of every box. */
  function attach(w, z, box) {
    zz ||= z;
    if (!w?.swSl || inBubble) return;
    const b = el('button.tb.ad-bb', { type: 'button', hidden: true, onmousedown: (e) => e.preventDefault(), onclick: openAide });
    w.wtools.prepend(b);
    boxBtns.add(b);
    paintBox(b, read());
  }
  function paintBox(b, v) {
    b.hidden = !(shown() && v.where.box);
    if (b.hidden || b.dataset.sig === faceSig(v)) return;
    b.dataset.sig = faceSig(v);
    b.replaceChildren(...x.kids(face(18, v)));
    b.title = label(v, 0); b.setAttribute('aria-label', b.title);
  }
  function paint() {
    const v = read(), on = shown(), n = on ? waiting() : 0;
    for (const b of boxBtns) if (b.isConnected) paintBox(b, v); else boxBtns.delete(b);
    // A row at the top of the chat list, in the bar of the Slack part, above its filter.
    const bar = on && v.where.list ? x.slack?.()?.bar : null;
    if (bar) {
      row ||= el('button.ad-row', { type: 'button', onclick: () => x.go('tasks', 'assistant') });
      const sig = faceSig(v) + n + v.badge;
      if (row.dataset.sig !== sig) { row.dataset.sig = sig; row.replaceChildren(...x.kids(face(20, v), el('span.ad-rn', null, v.name), count(n, v))); row.setAttribute('aria-label', label(v, n)); }
      const find = bar.querySelector(':scope>.find');
      if (row.parentNode !== bar) bar.insertBefore(row, find || bar.children[1] || null);
    } else row?.remove();
    // A tab at the right edge of the window.
    if (on && v.where.edge) {
      edge ||= el('button.ad-edge', { type: 'button', onclick: openAide });
      const sig = faceSig(v) + n + v.badge;
      if (edge.dataset.sig !== sig) { edge.dataset.sig = sig; edge.replaceChildren(...x.kids(face(20, v), el('span.ad-en', null, v.name), count(n, v))); edge.setAttribute('aria-label', label(v, n)); }
      if (!edge.isConnected) document.body.append(edge);
    } else edge?.remove();
  }

  // ---- keeping it ----
  function save(v, tell = true) {
    const was = read();
    const { where, everywhere, move, ...rest } = v;
    localStorage.setItem(KEY, JSON.stringify({ ...rest, where: { ...where } }));
    localStorage.setItem(OLD, JSON.stringify({ ...json(OLD), on: !!where.bubble, everywhere: !!everywhere, move: !!move }));
    dispatchEvent(new Event('dd-bubble'));
    paint();
    if (tell) desk(read(), was.screen !== !!v.screen);
    x.draw?.();
  }
  // look.js's old section writes 'dd-bubble' and says so; everything here follows.
  addEventListener('dd-bubble', () => { paint(); desk(read(), false); });
  addEventListener('storage', (e) => { if (e.key === KEY || e.key === OLD || e.key === AT) { paint(); dispatchEvent(new Event('dd-bubble')); } });

  // ---- the bubble on the desktop, through the shell's own 'bubble' message ----
  let sent = '';
  function desk(v, force) {
    if (!inApp) return;
    const look = deskLook(v), s = JSON.stringify(look);
    if (v.screen && (force || s !== sent)) { sent = s; x.ask('bubble', { on: true, look }); } else if (!v.screen && force) { sent = ''; x.ask('bubble', { on: false }); }
  }
  if (inApp) {
    const R = window.RSP, before = typeof R.bubbled === 'function' ? R.bubbled : null;
    // The tray menu can switch it too: the choice here follows, and nothing is sent back for that.
    R.bubbled = (on) => {
      try { before?.(on); } catch { /* theirs */ }
      const v = read();
      if (!!on !== v.screen) save({ ...v, screen: !!on }, false); else if (on) desk(v, false);
    };
  }

  // ---- once: a pointer to where it is ----
  function tip() {
    if (inBubble || localStorage.getItem(SEEN) || !live()) return false;
    const v = read(), at = { bubble: '.bubble:not([hidden]) .bub', head: '.ad-hb', box: '.ad-bb:not([hidden])', list: '.ad-row', edge: '.ad-edge' };
    const t = PLACES.map(([k]) => v.where[k] && document.querySelector(at[k])).find((e) => e && e.getClientRects().length);
    if (!t) return false;
    localStorage.setItem(SEEN, '1');
    const done = () => { d.remove(); removeEventListener('keydown', esc, true); };
    const esc = (e) => { if (e.key === 'Escape' && d.isConnected) done(); };
    const d = el('div.ad-tip', { role: 'region', 'aria-label': 'Chỗ của ' + v.name },
      el('p', { role: 'status' }, `${v.name} ở đây. Bấm để mở, hoặc nhấn ${keyWord(v.key)} ở bất cứ đâu.`),
      el('div.row', null, el('button.btn', { type: 'button', onclick: () => { done(); zz?.settings?.('aidelook'); } }, 'Đổi chỗ'), el('button.btn.go', { type: 'button', onclick: done }, 'Đã hiểu')));
    document.body.append(d);
    const r = t.getBoundingClientRect(), w = d.offsetWidth, h = d.offsetHeight, M = 10;
    let l = r.left + r.width / 2 - w / 2, top = r.bottom + M;
    if (top + h > innerHeight - M) top = r.top - h - M;
    if (r.left > innerWidth * 0.7 && r.height > r.width) { l = r.left - w - M; top = r.top + r.height / 2 - h / 2; }
    d.style.setProperty('--tx', Math.max(M, Math.min(innerWidth - w - M, l)) + 'px');
    d.style.setProperty('--ty', Math.max(M, Math.min(innerHeight - h - M, top)) + 'px');
    addEventListener('keydown', esc, true);
    return true;
  }

  // Counts change with the tasks; a slow look keeps the badges and the pointer in step.
  let looks = 0;
  setInterval(() => {
    if (document.hidden) return;
    paint();
    if (looks < 600 && !localStorage.getItem(SEEN)) { looks++; tip(); }
  }, 1500);
  if (window.indexedDB && !inBubble) loadPic(); else requestAnimationFrame(paint);


  // ---- the settings page, with a small picture of the window that follows every change ----
  const ANCHORS = [['tl', 'Trên trái', { side: 'top', f: 0 }], ['t', 'Trên giữa', { side: 'top', f: 0.5 }], ['tr', 'Trên phải', { side: 'top', f: 1 }],
    ['l', 'Giữa trái', { side: 'left', f: 0.5 }], ['c', 'Chính giữa', { side: 'free', fx: 0.5, fy: 0.5 }], ['r', 'Giữa phải', { side: 'right', f: 0.5 }],
    ['bl', 'Dưới trái', { side: 'bottom', f: 0 }], ['b', 'Dưới giữa', { side: 'bottom', f: 0.5 }], ['br', 'Dưới phải', { side: 'bottom', f: 1 }]];
  /** Where the bubble stands, as shares of the window from its top left corner. */
  function spot(a = json(AT)) {
    const f = Math.max(0, Math.min(1, Number(a.f) || 0));
    if (a.side === 'free') return [Math.max(0, Math.min(1, Number(a.fx) || 0)), Math.max(0, Math.min(1, Number(a.fy) || 0))];
    return a.side === 'left' ? [0, f] : a.side === 'top' ? [f, 0] : a.side === 'bottom' ? [f, 1] : a.side === 'right' ? [1, f] : [1, 0.82];
  }
  function panel() {
    let uid = 0;
    const id = (w) => 'ad' + w + Math.random().toString(36).slice(2, 7) + ++uid;
    const box = el('section.ad-prefs', { 'aria-label': 'Trợ lý trong Slack' });
    const pv = el('div.ad-prev', { role: 'img' });
    const change = (f) => { const v = read(); f(v); save(v); sync(); };
    const tick = (w, get, set) => { const c = el('input', { type: 'checkbox', onchange: () => change((v) => set(v, c.checked)) }); return { c, get, row: el('label.tick', null, c, w) }; };
    const radios = (list, get, set) => { const g = id('g'); return list.map(([k, w]) => { const r = el('input', { type: 'radio', name: g, value: k, onchange: () => change((v) => set(v, k)) }); return { r, get, k, row: el('label.tick', null, r, w) }; }); };
    const slider = (w, lo, hi, unit, k) => {
      const out = el('output.dim'), r = el('input', { type: 'range', min: lo, max: hi, step: 1, 'aria-label': w, oninput: () => { out.textContent = r.value + unit; change((v) => { v[k] = Number(r.value); }); } });
      return { r, out, k, unit, row: el('label.field.ad-slide', null, el('span', null, w, ' ', out), r) };
    };

    const places = PLACES.map(([k, w]) => tick(w, (v) => v.where[k], (v, on) => { v.where[k] = on; }));
    const every = tick('Bong bóng hiện cả khi đang xem chat', (v) => v.everywhere, (v, on) => { v.everywhere = on; });
    const none = el('p.dim', { role: 'status' });
    const screen = inApp ? radios([['window', 'Nằm trong cửa sổ RSP'], ['screen', 'Nổi trên mọi cửa sổ của máy']], (v) => (v.screen ? 'screen' : 'window'), (v, k) => { v.screen = k === 'screen'; }) : [];
    const g9 = id('a');
    const anchors = ANCHORS.map(([k, w, at]) => {
      const r = el('input', { type: 'radio', name: g9, value: k, 'aria-label': w, onchange: () => { localStorage.setItem(AT, JSON.stringify(at)); dispatchEvent(new Event('dd-bubble')); sync(); } });
      return { r, k, at, row: el('label.ad-a', { title: w }, r, el('i', { 'aria-hidden': 'true' })) };
    });
    const size = slider('Cỡ', 36, 96, ' px', 'size'), idle = slider('Độ rõ khi không dùng', 30, 100, '%', 'idle');
    const shapes = radios(SHAPES, (v) => v.shape, (v, k) => { v.shape = k; });
    const colour = el('input.lcol', { type: 'color', 'aria-label': 'Màu nền bong bóng', oninput: () => change((v) => { v.color = colour.value; }) });
    const plain = el('button.link', { type: 'button', onclick: () => change((v) => { v.color = ''; }) }, 'Màu mặc định');
    const move = tick('Cho bong bóng chuyển động', (v) => v.move, (v, on) => { v.move = on; });
    const sound = tick('Kêu khẽ khi có việc mới chờ bạn', (v) => v.sound, (v, on) => { v.sound = on; });
    const badge = tick('Hiện số việc chờ bạn', (v) => v.badge, (v, on) => { v.badge = on; });

    const gf = id('f');
    const figs = Object.entries(FIGS).map(([k, [w]]) => {
      const r = el('input', { type: 'radio', name: gf, value: 'fig:' + k, onchange: () => change((v) => { v.face = 'fig:' + k; }) });
      return { r, row: el('label.ad-pick', { title: w }, r, svg(k, 32), el('span', null, w)) };
    });
    const emo = el('input.ad-emo', { type: 'text', maxLength: 16, 'aria-label': 'Emoji', placeholder: '🤖', oninput: () => { const s = emo.value.trim(); if (isEmoji(s)) change((v) => { v.emoji = s; v.face = 'emoji'; }); } });
    const emoR = el('input', { type: 'radio', name: gf, value: 'emoji', onchange: () => change((v) => { v.face = 'emoji'; }) });
    const picR = el('input', { type: 'radio', name: gf, value: 'pic', disabled: true, onchange: () => change((v) => { v.face = 'pic'; }) });
    const file = el('input', { type: 'file', accept: 'image/*', hidden: true, onchange: async () => {
      const f = file.files[0];
      file.value = '';
      if (!f) return;
      if (!/^image\//.test(f.type)) return x.toast('File này không phải ảnh.');
      try { await db('put', await shrink(f)); await loadPic(); change((v) => { v.face = 'pic'; }); x.toast('Đã đặt hình. Hình chỉ nằm trên máy này.'); } catch { x.toast('Không mở được ảnh này. Thử ảnh JPG hoặc PNG.'); }
    } });
    const pickPic = el('button.btn', { type: 'button', onclick: () => file.click() }, 'Chọn ảnh…');
    const dropPic = el('button.link.bad', { type: 'button', onclick: async () => { try { await db('del'); } catch { /* nothing kept */ } picUrl = ''; picN++; change((v) => { if (v.face === 'pic') v.face = BASE.face; }); } }, 'Bỏ ảnh');

    const text = (w, k, max, ph) => { const i = el('input', { type: 'text', maxLength: max, placeholder: ph, onchange: () => change((v) => { v[k] = i.value; }) }); return { i, k, row: x.field ? x.field(w, i) : el('label.field', null, el('span', null, w), i) }; };
    const name = text('Tên', 'name', 24, 'Trợ lý'), hello = text('Lời chào khi mở', 'hello', 200, 'Nhắn việc bạn muốn làm…');
    const keySel = el('select', { 'aria-label': 'Phím tắt', onchange: () => change((v) => { v.key = keySel.value; }) }, KEYS.map(([k, w]) => el('option', { value: k }, w)));
    const reset = el('button.link.bad', { type: 'button', onclick: async () => {
      if (!await x.sure('Về mặc định?', 'Chỗ, hình, tên và phím tắt của trợ lý trở về như lúc đầu. Ảnh riêng vẫn giữ trên máy.', 'Về mặc định')) return;
      localStorage.removeItem(AT);
      save({ ...BASE, where: { ...BASE.where }, everywhere: false, move: true, screen: read().screen });
      sync();
    } }, 'Về mặc định');

    function draw(v) {
      const [px, py] = spot(), s = Math.max(14, Math.round(v.size * 0.4));
      const bub = v.where.bubble && !v.screen ? el('span.ad-pv-bub.ad-' + v.shape, null, face(Math.round(s * 0.62), v)) : null;
      if (bub) { bub.style.setProperty('--px', px); bub.style.setProperty('--py', py); bub.style.setProperty('--ps', s + 'px'); bub.style.setProperty('--pa', v.idle / 100); if (v.color) bub.style.setProperty('--pb', v.color); }
      const chip = (cls) => el('span.' + cls, null, face(11, v), el('span', null, v.name));
      pv.replaceChildren(...x.kids(
        el('div.ad-pv-side', null, v.where.list ? chip('ad-pv-row') : null, el('i'), el('i'), el('i'), el('i')),
        el('div.ad-pv-main', null, el('div.ad-pv-head', null, el('i'), v.where.head ? chip('ad-pv-chip') : null), el('div.ad-pv-msgs', null, el('i'), el('i'), el('i.s')),
          el('div.ad-pv-box', null, el('i'), v.where.box ? el('span.ad-pv-bb', null, face(11, v)) : null)),
        v.where.edge ? el('span.ad-pv-edge', null, v.name) : null, bub));
      const on = PLACES.filter(([k]) => v.where[k] && (k !== 'bubble' || !v.screen)).map(([, w]) => w.toLowerCase());
      pv.setAttribute('aria-label', 'Xem trước: ' + (on.length ? on.join(', ') : 'không hiện ở đâu') + (v.screen ? ', bong bóng nổi trên màn hình' : ''));
    }
    function sync() {
      const v = read(), [px, py] = spot();
      for (const t of [...places, every, move, sound, badge]) t.c.checked = !!t.get(v);
      for (const t of [...screen, ...shapes]) t.r.checked = t.get(v) === t.k;
      const free = json(AT).side === 'free';
      for (const a of anchors) { const [ax, ay] = spot(a.at); a.r.checked = (a.at.side === 'free') === free && Math.abs(ax - px) < 0.05 && Math.abs(ay - py) < 0.05; }
      for (const s of [size, idle]) { if (document.activeElement !== s.r) s.r.value = String(v[s.k]); s.out.textContent = v[s.k] + s.unit; }
      if (document.activeElement !== colour) colour.value = v.color || '#5a5a64';
      plain.hidden = !v.color;
      for (const f of figs) f.r.checked = f.r.value === v.face;
      emoR.checked = v.face === 'emoji'; picR.checked = v.face === 'pic'; picR.disabled = !picUrl; dropPic.hidden = !picUrl;
      if (document.activeElement !== emo) emo.value = v.emoji;
      for (const t of [name, hello]) if (document.activeElement !== t.i) t.i.value = t.k === 'name' && v.name === BASE.name ? '' : v[t.k];
      keySel.value = v.key;
      none.textContent = PLACES.some(([k]) => v.where[k]) || v.screen ? '' : `Không chọn chỗ nào thì vẫn mở được bằng ${keyWord(v.key)}.`;
      draw(v);
    }
    box.append(...x.kids(
      pv,
      el('fieldset.pickrepo', null, el('legend', null, 'Hiện ở đâu'), places.map((t) => t.row), every.row, none),
      el('fieldset.pickrepo', null, el('legend', null, 'Bong bóng'), screen.length ? el('div.ad-row2', null, screen.map((t) => t.row)) : null,
        el('div.ad-at', null, el('div.ad-grid', { role: 'radiogroup', 'aria-label': 'Chỗ của bong bóng' }, anchors.map((a) => a.row)), el('p.dim', null, 'Hoặc kéo bong bóng tới đúng chỗ bạn muốn. Alt và phím mũi tên cũng dời được.')),
        size.row, idle.row, el('div.ad-row2', { role: 'radiogroup', 'aria-label': 'Hình dạng' }, shapes.map((t) => t.row)),
        el('div.ad-row2', null, el('label.lname', null, colour, el('span', null, 'Màu nền')), plain), move.row, sound.row, badge.row),
      el('fieldset.pickrepo', null, el('legend', null, 'Hình'), el('div.ad-picks', { role: 'radiogroup', 'aria-label': 'Hình của trợ lý' }, figs.map((f) => f.row)),
        el('div.ad-row2', null, el('label.tick', null, emoR, 'Emoji'), emo), el('div.ad-row2', null, el('label.tick', null, picR, 'Ảnh riêng'), pickPic, dropPic, file),
        el('p.dim', null, 'Ảnh được thu nhỏ còn 256 px và chỉ lưu trên máy này.')),
      el('fieldset.pickrepo', null, el('legend', null, 'Tên và lời chào'), name.row, hello.row),
      el('fieldset.pickrepo', null, el('legend', null, 'Phím tắt'), keySel, el('p.dim', null, 'Mở hoặc đóng trợ lý ở bất cứ đâu trong RSP.')),
      el('div.row', null, reset)));
    // Forgotten once it has been on the page and is gone from it.
    const follow = () => { if (box.isConnected) { box.dataset.was = '1'; sync(); } else if (box.dataset.was) removeEventListener('dd-bubble', follow); };
    addEventListener('dd-bubble', follow);
    sync();
    return box;
  }

  return { id: 'aidelook', name: 'Trợ lý trong Slack', panel, read, face, key, keyWord, ding, attach, head, pics: () => picN };
}
