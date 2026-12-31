'use strict';
/** The look of the page: light or dark, the colours of the frame, a picture behind the conversation, the size of the text.
 * Everything is kept on this computer only: words in localStorage, the picture in IndexedDB. lookView is the only name it adds. */
(() => {
  const KEY = 'dd-look', MODE = 'dd-theme'; // dd-theme is the key slack.js reads as well
  const root = document.documentElement, media = matchMedia('(prefers-color-scheme: light)');
  const PRESETS = [
    { id: 'night', name: 'Xanh đêm', frame: '#1c1f47', top: '#121433', cur: '#4a52b5', same: true },
    { id: 'black', name: 'Đen', frame: '#121212', top: '#000000', cur: '#3d3d42' },
    { id: 'purple', name: 'Tím', frame: '#3f0e40', top: '#350d36', cur: '#1164a3' },
    { id: 'green', name: 'Xanh lá', frame: '#143d2b', top: '#0d2b1e', cur: '#2e7d4f' },
    { id: 'earth', name: 'Cam đất', frame: '#5b2a16', top: '#47200f', cur: '#b85a2b' },
    { id: 'light', name: 'Sáng', frame: '#f3f1ec', top: '#e6e2da', cur: '#d6d0c4' },
  ];
  const OWN = [['frame', 'Khung'], ['side', 'Thanh bên'], ['cur', 'Dòng đang chọn'], ['accent', 'Màu nhấn của trợ lý']];
  const SET = ['--frame', '--frame-2', '--frame-ink', '--frame-soft', '--frame-hover', '--frame-cur', '--frame-cur-ink',
    '--side', '--side-ink', '--side-soft', '--side-hover', '--accent', '--on', '--text'];
  const BASE = { preset: 'night', own: {}, size: 15, veil: 85, blur: 0 };

  const read = () => {
    try {
      const v = JSON.parse(localStorage.getItem(KEY) || '{}');
      return { ...BASE, ...v, own: { ...(v && typeof v.own === 'object' ? v.own : {}) } };
    } catch { return { ...BASE, own: {} }; }
  };
  let st = read();
  const keep = () => localStorage.setItem(KEY, JSON.stringify(st));
  const mode = () => { const m = localStorage.getItem(MODE); return m === 'light' || m === 'system' ? m : 'dark'; };
  const shown = () => mode() === 'system' ? (media.matches ? 'light' : 'dark') : mode();

  // ---- colours ----
  const hex6 = /^#([0-9a-f]{6})$/i;
  function rgb(s) {
    s = String(s || '').trim();
    let m = /^#([0-9a-f])([0-9a-f])([0-9a-f])$/i.exec(s);
    if (m) return m.slice(1).map((c) => parseInt(c + c, 16));
    if ((m = hex6.exec(s))) return [0, 2, 4].map((i) => parseInt(m[1].slice(i, i + 2), 16));
    if ((m = /^rgba?\(\s*(\d+)[\s,]+(\d+)[\s,]+(\d+)/i.exec(s))) return m.slice(1, 4).map(Number);
    return null;
  }
  const hex = (c) => '#' + c.map((v) => Math.round(Math.max(0, Math.min(255, v))).toString(16).padStart(2, '0')).join('');
  const lin = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; };
  const lum = (c) => 0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2]);
  const contrast = (a, b) => { const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p); return (x + 0.05) / (y + 0.05); };
  const mix = (a, b, t) => a.map((v, i) => v + (b[i] - v) * t);
  const WHITE = [255, 255, 255], INK = [29, 28, 29];
  /** The text colour that reads best on all of these grounds. */
  const inkOn = (...gs) => Math.min(...gs.map((g) => contrast(WHITE, g))) >= Math.min(...gs.map((g) => contrast(INK, g))) ? WHITE : INK;
  /** A quieter text colour: as close to the ground as it may go while it still reads at 4.5:1. */
  function softOn(ink, ...gs) {
    for (let t = 0.4; t > 0; t -= 0.05) { const c = mix(ink, gs[0], t); if (gs.every((g) => contrast(c, g) >= 4.5)) return c; }
    return ink;
  }
  /** The colour itself, or the nearest one that reads at 4.5:1 on the ground. */
  function readable(c, g) {
    if (contrast(c, g) >= 4.5) return c;
    const to = lum(g) > 0.18 ? [0, 0, 0] : WHITE;
    for (let t = 0.05; t <= 1; t += 0.05) { const d = mix(c, to, t); if (contrast(d, g) >= 4.5) return d; }
    return to;
  }
  const hover = (c) => lum(c) > 0.35 ? 'rgba(0,0,0,.07)' : 'rgba(255,255,255,.08)';
  const darker = (c) => mix(c, [0, 0, 0], 0.22);
  /** A ground on which neither light nor dark words reach 4.5:1 is made a little darker, and that is said. */
  function fixGround(c, name, said) {
    if (Math.max(contrast(WHITE, c), contrast(INK, c)) >= 4.5) return c;
    for (let t = 0.04; t <= 1; t += 0.04) {
      const d = mix(c, [0, 0, 0], t);
      if (contrast(WHITE, d) >= 4.5) { said.push(`${name} ${hex(c)} làm chữ khó đọc, nên dùng ${hex(d)}.`); return d; }
    }
    return [0, 0, 0];
  }

  // ---- putting it in place ----
  let notes = [], seen = '', drawn = new Set();
  const put = (k, v) => root.style.setProperty(k, Array.isArray(v) ? hex(v) : v);
  function apply() {
    const t = shown();
    if (root.dataset.theme !== t) { seen = t; root.dataset.theme = t; }
    for (const k of SET) root.style.removeProperty(k);
    const bg = rgb(getComputedStyle(root).getPropertyValue('--bg')) || (t === 'light' ? WHITE : [26, 29, 33]);
    const pre = PRESETS.find((p) => p.id === st.preset) || PRESETS[0], own = st.own, said = [];
    // "Xanh đêm" is the frame as slack.css draws it, in both light and dark.
    let frame = rgb(own.frame) || (pre.same ? null : rgb(pre.frame));
    if (frame) {
      if (own.frame) frame = fixGround(frame, 'Màu khung', said);
      const top = own.frame ? darker(frame) : rgb(pre.top), ink = inkOn(frame, top);
      put('--frame', frame); put('--frame-2', top); put('--frame-ink', ink); put('--frame-soft', softOn(ink, frame, top)); put('--frame-hover', hover(frame));
    }
    root.toggleAttribute('data-frame-light', !!frame && lum(frame) > 0.35);
    let cur = rgb(own.cur) || (pre.same ? null : rgb(pre.cur));
    if (cur) { if (own.cur) cur = fixGround(cur, 'Màu dòng đang chọn', said); put('--frame-cur', cur); put('--frame-cur-ink', inkOn(cur)); }
    let side = rgb(own.side);
    if (side) { side = fixGround(side, 'Màu thanh bên', said); const ink = inkOn(side); put('--side', side); put('--side-ink', ink); put('--side-soft', softOn(ink, side)); put('--side-hover', hover(side)); }
    root.toggleAttribute('data-side', !!side);
    root.toggleAttribute('data-side-light', !!side && lum(side) > 0.35);
    const accent = rgb(own.accent);
    if (accent) {
      const ok = readable(accent, bg);
      if (hex(ok) !== hex(accent)) said.push(`Màu nhấn ${hex(accent)} khó đọc trên nền ${t === 'light' ? 'sáng' : 'tối'}, nên dùng ${hex(ok)} cho chữ.`);
      put('--accent', ok); put('--on', inkOn(ok));
    }
    const size = Math.max(13, Math.min(18, Math.round(Number(st.size) || 15)));
    if (size !== 15) put('--text', size + 'px');
    root.toggleAttribute('data-text', size !== 15);
    notes = said;
    ground(bg);
    for (const f of [...drawn]) f();
  }
  // Another part may set the theme itself (the old switch in slack.js); the colours follow.
  new MutationObserver(() => { if (root.dataset.theme !== seen) { seen = root.dataset.theme; apply(); } }).observe(root, { attributes: true, attributeFilter: ['data-theme'] });
  media.addEventListener('change', () => apply());
  addEventListener('storage', (e) => { if (e.key === KEY || e.key === MODE) { st = read(); apply(); } });

  // ---- the picture behind the conversation: in IndexedDB, on this computer only ----
  const store = () => new Promise((ok, no) => {
    const r = indexedDB.open('dd-look', 1);
    r.onupgradeneeded = () => r.result.createObjectStore('pic');
    r.onsuccess = () => ok(r.result);
    r.onerror = () => no(r.error);
  });
  async function db(how, v) {
    const d = await store();
    try {
      return await new Promise((ok, no) => {
        const tx = d.transaction('pic', how === 'get' ? 'readonly' : 'readwrite'), s = tx.objectStore('pic');
        const r = how === 'get' ? s.get('talk') : how === 'put' ? s.put(v, 'talk') : s.delete('talk');
        tx.oncomplete = () => ok(r.result);
        tx.onerror = tx.onabort = () => no(tx.error);
      });
    } finally { d.close(); }
  }
  const asUrl = (b) => new Promise((ok, no) => { const f = new FileReader(); f.onload = () => ok(f.result); f.onerror = () => no(f.error); f.readAsDataURL(b); });
  const canvasBlob = (c, kind, q) => new Promise((ok, no) => c.toBlob((b) => b ? ok(b) : no(new Error('canvas')), kind, q));
  let pic = null, blurred = { blob: null, blur: -1, url: '' }, lastBg = WHITE, work = 0, wait = 0;
  /** Scales a chosen file to at most 2560 px, as JPEG. */
  async function shrink(file) {
    const b = await createImageBitmap(file), k = Math.min(1, 2560 / Math.max(b.width, b.height));
    const c = Object.assign(document.createElement('canvas'), { width: Math.max(1, Math.round(b.width * k)), height: Math.max(1, Math.round(b.height * k)) });
    c.getContext('2d').drawImage(b, 0, 0, c.width, c.height);
    b.close?.();
    return canvasBlob(c, 'image/jpeg', 0.86);
  }
  /** The picture as a data: address (the page may show no other kind), blurred when asked. */
  async function picUrl(blur) {
    if (blurred.blob === pic && blurred.blur === blur) return blurred.url;
    let url;
    if (!blur) url = await asUrl(pic);
    else {
      // A blurred picture loses nothing when it is smaller first, and is much quicker to make.
      const b = await createImageBitmap(pic), k = Math.min(1, 1280 / Math.max(b.width, b.height)), w = Math.round(b.width * k), h = Math.round(b.height * k);
      const c = Object.assign(document.createElement('canvas'), { width: Math.max(1, w), height: Math.max(1, h) }), g = c.getContext('2d'), r = blur * k * 2;
      g.filter = `blur(${r}px)`;
      g.drawImage(b, -r * 2, -r * 2, w + r * 4, h + r * 4); // drawn larger, so the edges do not fade
      b.close?.();
      url = await asUrl(await canvasBlob(c, 'image/jpeg', 0.8));
    }
    blurred = { blob: pic, blur, url };
    return url;
  }
  /** Lays the picture under a veil of the page's own ground colour, so the words above it stay readable. */
  function ground(bg) {
    if (bg) lastBg = bg;
    clearTimeout(wait);
    if (!pic) { root.style.removeProperty('--talkpic'); root.removeAttribute('data-pic'); return; }
    wait = setTimeout(async () => {
      const mine = ++work, dim = Math.max(75, Math.min(97, Number(st.veil) || 85)) / 100;
      try {
        const url = await picUrl(Math.max(0, Math.min(20, Number(st.blur) || 0)));
        if (mine !== work || !pic) return;
        const veil = `rgba(${lastBg.map(Math.round).join(',')},${dim})`;
        root.style.setProperty('--talkpic', `linear-gradient(${veil},${veil}),url("${url}")`);
        root.setAttribute('data-pic', '');
      } catch { /* the picture cannot be drawn here; the plain ground stays */ }
    }, 120);
  }


  async function loadPic() {
    try { const b = await db('get'); pic = b instanceof Blob ? b : null; } catch { pic = null; }
    ground();
    for (const f of [...drawn]) f();
  }
  let started = false;
  function start() {
    if (started) return;
    started = true;
    apply();
    if (window.indexedDB) loadPic();
  }

  /** The theme button in the rail: from what is shown now to the other one. */
  function next() {
    localStorage.setItem(MODE, shown() === 'light' ? 'dark' : 'light');
    apply();
  }

  function lookView(x) {
    const el = x.el;
    let id = 0;
    const uid = (w) => w + Math.random().toString(36).slice(2, 8) + ++id;

    function panel() {
      const box = el('section.look', { 'aria-label': 'Giao diện' });
      const say = el('p.say.look-note', { role: 'status', 'aria-live': 'polite' });
      const change = (f) => { f(); keep(); apply(); };

      // light or dark
      const g1 = uid('lm');
      const modes = [['system', 'Theo hệ thống'], ['light', 'Sáng'], ['dark', 'Tối']].map(([v, w]) =>
        el('label.tick', null, el('input', { type: 'radio', name: g1, value: v, onchange: () => { localStorage.setItem(MODE, v); apply(); } }), w));

      // ready themes, each with a small picture of the frame
      const g2 = uid('lp');
      const presets = PRESETS.map((p) => {
        const pv = el('span.lpv', { 'aria-hidden': 'true' }, el('i.lpv-top'), el('i.lpv-rail'), el('i.lpv-side', null, el('b'), el('b.lpv-cur'), el('b')), el('i.lpv-body', null, el('b'), el('b')));
        pv.style.setProperty('--pf', p.frame); pv.style.setProperty('--pt', p.top); pv.style.setProperty('--pc', p.cur);
        pv.style.setProperty('--pi', hex(inkOn(rgb(p.frame))));
        return el('label.lpick', null, el('input', { type: 'radio', name: g2, value: p.id, onchange: () => change(() => { st.preset = p.id; st.own.frame = st.own.side = st.own.cur = undefined; }) }), pv, el('span', null, p.name));
      });

      // own colours. The assistant's accent and its bubble are there only while the assistant is open.
      const aiOn = typeof x.on === 'function' ? !!x.on() : true;
      const owns = OWN.filter(([k]) => aiOn || k !== 'accent').map(([k, w]) => {
        const input = el('input.lcol', { type: 'color', 'aria-label': w, oninput: () => change(() => { st.own[k] = input.value; }) });
        const off = el('button.link', { type: 'button', 'aria-label': 'Bỏ màu riêng: ' + w, onclick: () => change(() => { st.own[k] = undefined; }) }, 'Bỏ');
        return { k, input, off, row: el('div.lrow', null, el('label.lname', null, input, el('span', null, w)), off) };
      });

      // the picture
      const file = el('input', { type: 'file', accept: 'image/*', hidden: true, onchange: async () => {
        const f = file.files[0];
        file.value = '';
        if (!f) return;
        if (!/^image\//.test(f.type)) return x.toast('File này không phải ảnh.');
        try {
          const b = await shrink(f);
          await db('put', b);
          pic = b;
          change(() => {});
          x.toast('Đã đặt ảnh nền. Ảnh chỉ nằm trên máy này.');
        } catch { x.toast('Không mở được ảnh này. Thử ảnh JPG hoặc PNG.'); }
      } });
      const choose = el('button.btn', { type: 'button', onclick: () => file.click() }, 'Chọn ảnh');
      const none = el('button.btn', { type: 'button', onclick: async () => { try { await db('del'); } catch { /* nothing kept */ } pic = null; change(() => {}); } }, 'Không dùng ảnh');
      const slider = (k, w, lo, hi, unit, then) => {
        const out = el('output.dim');
        const input = el('input', { type: 'range', min: lo, max: hi, step: 1, 'aria-label': w, oninput: () => { st[k] = Number(input.value); keep(); out.textContent = input.value + unit; then(); } });
        return { k, input, out, unit, row: el('label.field.lslide', null, el('span', null, w, ' ', out), input) };
      };
      const dim = slider('veil', 'Làm mờ ảnh cho dễ đọc chữ', 75, 97, '%', () => ground()), blur = slider('blur', 'Làm nhoè', 0, 20, ' px', () => ground());
      const size = slider('size', 'Cỡ chữ', 13, 18, ' px', apply);

      const reset = el('button.link.bad', { type: 'button', onclick: async () => {
        if (!await x.sure('Về giao diện mặc định?', 'Màu riêng, ảnh nền và cỡ chữ trở về như lúc đầu.', 'Về mặc định')) return;
        try { await db('del'); } catch { /* nothing kept */ }
        pic = null; st = { ...BASE, own: {} }; localStorage.setItem(MODE, 'dark'); keep(); apply();
      } }, 'Về mặc định');

      const picBits = [dim.row, blur.row];
      function sync() {
        // Forgotten once it has been on the page and is gone from it.
        if (box.isConnected) box.dataset.was = '1'; else if (box.dataset.was) { drawn.delete(sync); return; }
        for (const l of modes) l.firstChild.checked = l.firstChild.value === mode();
        const own = OWN.some(([k]) => st.own[k] && k !== 'accent');
        for (const l of presets) { l.firstChild.checked = !own && l.firstChild.value === st.preset; }
        const css = getComputedStyle(root);
        for (const o of owns) {
          const set = !!st.own[o.k];
          o.off.hidden = !set;
          const now = set ? st.own[o.k] : (rgb(css.getPropertyValue({ frame: '--frame', side: '--frame', cur: '--frame-cur', accent: '--accent' }[o.k])));
          const h = typeof now === 'string' ? now : now ? hex(now) : '#000000';
          if (document.activeElement !== o.input && hex6.test(h)) o.input.value = h;
        }
        for (const s of [dim, blur, size]) { s.input.value = String(st[s.k]); s.out.textContent = st[s.k] + s.unit; }
        for (const p of picBits) p.hidden = !pic;
        none.hidden = !pic;
        say.textContent = notes.join(' ');
      }
      box.append(
        el('fieldset.pickrepo', null, el('legend', null, 'Sáng hay tối'), el('div.lmodes', null, modes)),
        el('fieldset.pickrepo', null, el('legend', null, 'Màu có sẵn'), el('div.lpicks', null, presets)),
        el('fieldset.pickrepo', null, el('legend', null, 'Màu riêng'), el('div.lowns', null, owns.map((o) => o.row)),
          el('p.dim', null, 'Màu chữ tự đổi theo để luôn dễ đọc.')),
        say,
        el('fieldset.pickrepo', null, el('legend', null, 'Ảnh nền cuộc trò chuyện'), el('div.row', null, choose, none, file), picBits,
          el('p.dim', null, 'Ảnh chỉ lưu trên máy này, không gửi đi đâu.')),
        el('fieldset.pickrepo', null, el('legend', null, 'Chữ'), size.row),
        aiOn ? codeSwitch() : null,
        el('div.row', null, reset));
      drawn.add(sync);
      sync();
      return box;
    }
    /** The page "Code" is off unless switched on here; kept on this computer, in the key app.js reads. */
    function codeSwitch() {
      const input = el('input', { type: 'checkbox', checked: localStorage.getItem('dd-code') === '1', onchange: () => {
        if (input.checked) localStorage.setItem('dd-code', '1'); else localStorage.removeItem('dd-code');
        x.draw?.(true);
      } });
      return el('fieldset.pickrepo', null, el('legend', null, 'Trang Code'), el('label.tick', null, input, 'Hiện trang Code (trình sửa code riêng của RSP)'),
        el('p.dim', null, 'Tắt thì không có nút Code và trang đó không tải gì. File trong việc vẫn mở được bằng VS Code trên máy này.'));
    }
    return { panel, start };
  }
  lookView.next = next;
  window.lookView = lookView;
})();
