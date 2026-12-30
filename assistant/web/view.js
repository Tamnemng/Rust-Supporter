'use strict';
/** One file of another person, shown in a page of its own that can reach nothing: no address, no storage, no key.
 * The page that opened it sends the bytes ({rsp:'show'}); this page draws them and says {rsp:'done'} or {rsp:'fail', why}.
 * A link in a file is only passed up ({rsp:'link'}): the owner decides. Keys it does not use go up too ({rsp:'key'}). */
(() => {
  const app = document.getElementById('app');
  // unpacked: a 50 MB slide deck full of pictures unpacks to a little more than itself; 300 MB still stops a zip bomb.
  const LIMIT = { bytes: 50.5e6, unpacked: 300e6, entries: 20000, ratio: 200, rows: 500000, cells: 3e6, time: 30000, pages: 2000, tris: 8e6, lines: 1e6, pixels: 120e6 };
  const up = (m, move) => parent.postMessage(m, '*', move || []);
  const el = (tag, props, ...kids) => {
    const [name, ...cls] = tag.split('.');
    const e = document.createElement(name);
    if (cls.length) e.className = cls.join(' ');
    for (const [k, v] of Object.entries(props || {})) {
      if (v == null || v === false) continue;
      if (k.startsWith('on')) e.addEventListener(k.slice(2), v);
      else if (k in e && k !== 'list') e[k] = v;
      else e.setAttribute(k, v === true ? '' : v);
    }
    e.append(...kids.flat(9).filter((x) => x != null && x !== false && x !== ''));
    return e;
  };
  /** An error whose words are meant for the owner as they are. */
  class Shown extends Error {}
  const mb = (n) => n >= 1e6 ? (n / 1e6).toFixed(1).replace('.', ',') + ' MB' : Math.ceil(n / 1e3) + ' KB';
  const num = (n, d = 2) => Number(n).toLocaleString('vi-VN', { maximumFractionDigits: d });
  const short = (s) => String(s || '').replace(/\s+/g, ' ').slice(0, 160);
  const abs = (p) => new URL(p, location.href).href;
  const ext = (name) => (/\.([a-z0-9]{1,8})$/i.exec(name)?.[1] || '').toLowerCase();
  const btn = (label, on, title) => el('button.btn', { type: 'button', onclick: on, title: title || null }, label);
  const tool = (label, on, title) => el('button.ib', { type: 'button', onclick: on, title, 'aria-label': title }, label);
  const flip = (label, on, pressed = false) => {
    const b = el('button.btn.flip', { type: 'button', 'aria-pressed': String(pressed), onclick: () => { const v = b.getAttribute('aria-pressed') !== 'true'; b.setAttribute('aria-pressed', String(v)); on(v); } }, label);
    return b;
  };
  const bar = (...kids) => el('div.tb', { role: 'toolbar' }, kids);
  // After a file failed or ran out of time, what its opener still draws is dropped.
  let live = false;
  const put = (...nodes) => { if (live) app.replaceChildren(...nodes.flat(9).filter(Boolean)); };

  // ---- what is open now: undone when the next file comes ----
  let job = 0, stop = [], seek = null, copier = null;
  const later = (f) => stop.push(f);
  function clear() {
    for (const f of stop.splice(0).reverse()) try { f(); } catch { /* already gone */ }
    seek = null; copier = null;
    finder.close();
    CSS.highlights?.clear();
    app.replaceChildren();
  }
  const blobUrl = (b, type) => { const u = URL.createObjectURL(new Blob([b], { type: type || 'application/octet-stream' })); later(() => URL.revokeObjectURL(u)); return u; };

  // ---- scripts of the libraries, each loaded the first time it is needed ----
  const loaded = {};
  function load(src) {
    return loaded[src] ||= new Promise((ok, no) => {
      const s = el('script', { src, onload: ok, onerror: () => { delete loaded[src]; no(new Shown('Không tải được phần mềm xem file này.')); } });
      document.head.append(s);
    });
  }
  /** A worker made from a small blob that loads a script of this computer by its full address. */
  function blobWorker(code) {
    const u = URL.createObjectURL(new Blob([code], { type: 'text/javascript' }));
    try { return new Worker(u); } finally { setTimeout(() => URL.revokeObjectURL(u), 10000); }
  }
  const race = (p, ms, why) => new Promise((ok, no) => {
    const t = setTimeout(() => no(new Shown(why || 'File này mở quá lâu nên đã dừng.')), ms);
    p.then((v) => { clearTimeout(t); ok(v); }, (e) => { clearTimeout(t); no(e); });
  });

  // ---- the look: as the page that opened this one says ----
  const COLORS = ['--bg', '--card', '--code', '--ink', '--soft', '--line', '--accent', '--on', '--link', '--hl', '--field', '--menu', '--hover', '--alert', '--good'];
  function look(theme, colors) {
    const root = document.documentElement;
    root.dataset.theme = theme === 'light' ? 'light' : 'dark';
    for (const k of COLORS) {
      const v = String(colors?.[k] || '').trim();
      if (/^(#[0-9a-f]{3,8}|rgba?\([\d.,\s%]+\))$/i.test(v)) root.style.setProperty(k, v); else root.style.removeProperty(k);
    }
  }

  // ---- links: never followed here, only passed up ----
  function safeUrl(s) {
    try { const u = new URL(String(s)); return ['http:', 'https:', 'mailto:'].includes(u.protocol) && u.href.length <= 2048 ? u.href : null; } catch { return null; }
  }
  function onLink(e) {
    const a = e.target.closest?.('a[href], area[href]');
    if (!a) return;
    e.preventDefault();
    const h = a.getAttribute('href') || '';
    if (h.startsWith('#')) {
      const id = decodeURIComponent(h.slice(1));
      const to = id && (document.getElementById(id) || document.getElementsByName(id)[0]);
      to?.scrollIntoView({ block: 'start' });
      return;
    }
    const u = safeUrl(a.href);
    if (u && e.type === 'click') up({ rsp: 'link', url: u });
  }
  document.addEventListener('click', onLink, true);
  document.addEventListener('auxclick', onLink, true);
  // Forms in a document go nowhere.
  document.addEventListener('submit', (e) => e.preventDefault(), true);

  // ---- finding words: one bar, and each kind of file says how it finds ----
  const finder = (() => {
    const input = el('input', { type: 'search', placeholder: 'Tìm trong file', 'aria-label': 'Tìm trong file', spellcheck: false });
    const count = el('span.dim', { 'aria-live': 'polite' });
    let hits = 0, at = 0, token = 0, wait = 0;
    const box = el('div.find', { hidden: true, role: 'search' }, input, count,
      tool('↑', () => go(-1), 'Kết quả trước'), tool('↓', () => go(1), 'Kết quả sau'), tool('×', () => close(), 'Đóng tìm kiếm'));
    const tell = () => { count.textContent = !input.value.trim() ? '' : hits ? `${at + 1}/${hits}${hits >= 5000 ? '+' : ''}` : 'Không thấy'; };
    async function run() {
      const mine = ++token, q = input.value.trim().toLowerCase();
      if (!seek) return;
      if (!q) { hits = 0; seek.run(''); tell(); return; }
      count.textContent = 'Đang tìm…';
      const n = await seek.run(q, () => mine !== token);
      if (mine !== token) return;
      hits = n || 0; at = 0;
      if (hits) seek.go(0);
      tell();
    }
    function go(d) {
      if (!hits || !seek) return;
      at = (at + d + hits) % hits;
      seek.go(at);
      tell();
    }
    input.addEventListener('input', () => { clearTimeout(wait); wait = setTimeout(run, 200); });
    input.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') { e.preventDefault(); go(e.shiftKey ? -1 : 1); } else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); close(); }
    });
    function open() {
      if (!seek) return;
      box.hidden = false;
      if (!box.isConnected) document.body.append(box);
      input.focus();
      input.select();
    }
    function close() {
      if (box.hidden) return;
      box.hidden = true;
      token++;
      seek?.run('');
      hits = 0; count.textContent = '';
    }
    return { open, close, get on() { return !box.hidden; } };
  })();

  /** Finding in drawn text: the CSS highlights mark the words without touching the document. */
  function domSeek(root) {
    let ranges = [];
    const mark = (name, list) => { if (!window.Highlight) return; if (list.length) CSS.highlights.set(name, new Highlight(...list)); else CSS.highlights.delete(name); };
    return {
      run(q) {
        ranges = [];
        if (q) {
          const walk = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
          for (let n = walk.nextNode(); n && ranges.length < 5000; n = walk.nextNode()) {
            const t = n.data.toLowerCase();
            for (let i = t.indexOf(q); i >= 0 && ranges.length < 5000; i = t.indexOf(q, i + q.length)) {
              const r = new Range(); r.setStart(n, i); r.setEnd(n, i + q.length); ranges.push(r);
            }
          }
        }
        mark('hits', ranges); mark('hit', []);
        return ranges.length;
      },
      go(i) {
        const r = ranges[i];
        if (!r) return;
        mark('hit', [r]);
        r.startContainer.parentElement?.scrollIntoView({ block: 'center', inline: 'nearest' });
      },
    };
  }

  // ---- keys: what this page does not use goes up to the page that opened it ----
  addEventListener('keydown', (e) => {
    const typing = /^(INPUT|TEXTAREA|SELECT)$/.test(e.target.tagName || '') || e.target.isContentEditable;
    if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === 'f') { if (seek) { e.preventDefault(); finder.open(); } return; }
    if (e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey) return;
    if (e.key === 'Escape') { if (finder.on) finder.close(); else up({ rsp: 'key', key: 'Escape' }); return; }
    if (!typing && (e.key === 'ArrowLeft' || e.key === 'ArrowRight')) up({ rsp: 'key', key: e.key });
  });
  document.addEventListener('copy', (e) => {
    if (!copier || /^(INPUT|TEXTAREA)$/.test(document.activeElement?.tagName || '')) return;
    const t = copier();
    if (t == null) return;
    e.preventDefault();
    e.clipboardData.setData('text/plain', t);
  });


  // ---- what a file is: by its name, and by its first bytes when the name says nothing ----
  const KINDS = {
    sheet: 'xlsx xlsm xlsb xls ods csv tsv', word: 'docx docm dotx', slides: 'pptx pptm ppsx potx ppsm potm', doc: 'doc dot rtf ppt pps pot', model: 'glb gltf obj stl fbx ply',
    html: 'html htm xhtml', pdf: 'pdf', pic: 'png jpg jpeg gif webp bmp svg avif ico', md: 'md markdown',
    audio: 'mp3 wav ogg oga m4a aac flac opus', video: 'mp4 webm mov m4v ogv', zip: 'zip jar apk',
    text: 'txt log json jsonl xml yml yaml toml ini cfg conf env js mjs cjs ts tsx jsx css scss less rs py go java kt c h cpp hpp cc cs rb php sh bash ps1 bat cmd sql swift lua r pl diff patch gradle properties vue svelte dart scala ex exs erl hs ml fs clj gitignore dockerfile makefile tex srt vtt',
  };
  const BY_EXT = Object.fromEntries(Object.entries(KINDS).flatMap(([k, v]) => v.split(' ').map((e) => [e, k])));
  const starts = (b, ...sig) => sig.every((v, i) => b[i] === v);
  function kindOf(name, b) {
    const e = ext(name);
    if (starts(b, 0x25, 0x50, 0x44, 0x46)) return 'pdf';
    // An old name on a new (zip) file: shown as what it really is.
    if (BY_EXT[e] === 'doc' && starts(b, 0x50, 0x4b)) return e.startsWith('p') ? 'slides' : 'word';
    if (BY_EXT[e]) return BY_EXT[e];
    if (starts(b, 0x89, 0x50, 0x4e, 0x47) || starts(b, 0xff, 0xd8, 0xff) || starts(b, 0x47, 0x49, 0x46, 0x38)) return 'pic';
    if (starts(b, 0x50, 0x4b, 3, 4) || starts(b, 0x50, 0x4b, 5, 6)) return 'zip';
    if (starts(b, 0x67, 0x6c, 0x54, 0x46)) return 'model';
    const head = b.subarray(0, 4096);
    return head.length && !head.includes(0) ? 'text' : 'none';
  }
  /** Text in UTF-8 or UTF-16 as its marks say; else the old Windows letters. */
  function textOf(b) {
    if (starts(b, 0xff, 0xfe)) return new TextDecoder('utf-16le').decode(b.subarray(2));
    if (starts(b, 0xfe, 0xff)) return new TextDecoder('utf-16be').decode(b.subarray(2));
    try { return new TextDecoder('utf-8', { fatal: true }).decode(b); } catch { return new TextDecoder('windows-1258').decode(b); }
  }

  // ---- zip: the list at its end, read here; nothing is unpacked before its sizes are known ----
  function zipList(b) {
    const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
    let end = -1;
    for (let i = b.length - 22; i >= Math.max(0, b.length - 65557); i--) if (v.getUint32(i, true) === 0x06054b50) { end = i; break; }
    if (end < 0) throw new Shown('File nén bị hỏng: không thấy mục lục.');
    const n = v.getUint16(end + 10, true);
    let p = v.getUint32(end + 16, true);
    if (n === 0xffff || p === 0xffffffff) throw new Shown('File nén dạng ZIP64 chưa xem được ở đây.');
    if (n > LIMIT.entries) throw new Shown(`File nén có ${num(n)} mục, nhiều hơn ${num(LIMIT.entries)} mục xem được.`);
    const items = [], dec = new TextDecoder();
    let total = 0;
    for (let k = 0; k < n; k++) {
      if (p + 46 > b.length || v.getUint32(p, true) !== 0x02014b50) throw new Shown('File nén bị hỏng.');
      const flag = v.getUint16(p + 8, true), method = v.getUint16(p + 10, true), time = v.getUint16(p + 12, true), date = v.getUint16(p + 14, true);
      const csize = v.getUint32(p + 20, true), usize = v.getUint32(p + 24, true), nl = v.getUint16(p + 28, true), xl = v.getUint16(p + 30, true), cl = v.getUint16(p + 32, true);
      const at = v.getUint32(p + 42, true);
      if (csize === 0xffffffff || usize === 0xffffffff) throw new Shown('File nén dạng ZIP64 chưa xem được ở đây.');
      const name = dec.decode(b.subarray(p + 46, p + 46 + nl));
      total += usize;
      const when = date ? new Date(1980 + (date >> 9), ((date >> 5) & 15) - 1, date & 31, time >> 11, (time >> 5) & 63) : null;
      items.push({ name, csize, usize, method, at, locked: !!(flag & 1), dir: name.endsWith('/'), when });
      p += 46 + nl + xl + cl;
    }
    return { items, total };
  }
  const bomb = () => new Shown('File nén này nở ra quá lớn khi giải nén (có thể là zip bom), nên không mở.');
  /** Checks what the list of a zip says, before a library unpacks it. */
  function safeZip(b) {
    const z = zipList(b);
    if (z.total > LIMIT.unpacked) throw bomb();
    for (const f of z.items) if (f.usize > 20e6 && f.usize > f.csize * LIMIT.ratio) throw bomb();
    return z;
  }
  /** The list may lie. Every part is unpacked once here, counting, and stopped as soon as it grows past what it said. */
  async function inflateCheck(b, z) {
    if (typeof DecompressionStream !== 'function') return;
    const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
    let total = 0;
    for (const f of z.items) {
      if (f.method !== 8 || f.dir) continue;
      if (f.at + 30 > b.length || v.getUint32(f.at, true) !== 0x04034b50) throw new Shown('File nén bị hỏng.');
      const from = f.at + 30 + v.getUint16(f.at + 26, true) + v.getUint16(f.at + 28, true);
      const most = f.usize + 1024;
      const r = new Blob([b.subarray(from, from + f.csize)]).stream().pipeThrough(new DecompressionStream('deflate-raw')).getReader();
      let got = 0;
      try {
        for (;;) {
          const { value, done } = await r.read();
          if (done) break;
          got += value.length; total += value.length;
          if (got > most || total > LIMIT.unpacked) { r.cancel().catch(() => {}); throw bomb(); }
        }
      } catch (e) { if (e instanceof Shown) throw e; /* a broken part is the library's to report */ }
    }
  }

  // ---- text, one line drawn per row and only the rows in sight ----
  function lines(text, label) {
    const all = text.replace(/\r\n?/g, '\n').split('\n', LIMIT.lines + 1);
    const cut = all.length > LIMIT.lines;
    if (cut) all.length = LIMIT.lines;
    const LH = 20, wide = String(all.length).length;
    let longest = 0;
    for (const l of all) if (l.length > longest) longest = l.length;
    const view = el('div.tv', { tabindex: 0, role: 'region', 'aria-label': label || 'Nội dung' });
    const size = el('div.tz'), rows = el('div.tr');
    size.style.height = all.length * LH + 'px';
    size.style.width = `calc(${Math.min(longest, 4000) + wide + 3}ch + 24px)`;
    size.append(rows);
    view.append(size);
    let raf = 0, q = '', hits = [], cur = -1;
    const show = (l) => l.length > 4000 ? l.slice(0, 4000) + ' …' : l;
    function draw() {
      raf = 0;
      const a = Math.max(0, Math.floor(view.scrollTop / LH) - 10), z = Math.min(all.length, Math.ceil((view.scrollTop + view.clientHeight) / LH) + 10);
      rows.style.transform = `translateY(${a * LH}px)`;
      const out = [], found = [], here = [];
      for (let i = a; i < z; i++) {
        const t = el('span.tx', null, show(all[i]));
        out.push(el('div.ln', null, el('span.no', { 'aria-hidden': 'true' }, String(i + 1).padStart(wide)), t));
        if (q) {
          const low = all[i].toLowerCase();
          for (let k = low.indexOf(q); k >= 0 && k < 4000; k = low.indexOf(q, k + q.length)) {
            const node = t.firstChild;
            if (!node || k + q.length > node.length) break;
            const r = new Range(); r.setStart(node, k); r.setEnd(node, k + q.length);
            (hits[cur]?.[0] === i && hits[cur][1] === k ? here : found).push(r);
          }
        }
      }
      rows.replaceChildren(...out);
      if (window.Highlight) {
        if (found.length) CSS.highlights.set('hits', new Highlight(...found)); else CSS.highlights.delete('hits');
        if (here.length) CSS.highlights.set('hit', new Highlight(...here)); else CSS.highlights.delete('hit');
      }
    }
    const ask = () => { if (!raf) raf = requestAnimationFrame(draw); };
    view.addEventListener('scroll', ask, { passive: true });
    const seen = new ResizeObserver(ask);
    seen.observe(view);
    later(() => { seen.disconnect(); cancelAnimationFrame(raf); });
    seek = {
      run(word) {
        q = word; hits = []; cur = -1;
        if (word) for (let i = 0; i < all.length && hits.length < 5000; i++) {
          const low = all[i].toLowerCase();
          for (let k = low.indexOf(word); k >= 0 && hits.length < 5000; k = low.indexOf(word, k + word.length)) hits.push([i, k]);
        }
        ask();
        return hits.length;
      },
      go(i) {
        cur = i;
        const [line] = hits[i];
        if (line * LH < view.scrollTop || (line + 1) * LH > view.scrollTop + view.clientHeight) view.scrollTop = line * LH - view.clientHeight / 2;
        ask();
      },
    };
    // The line numbers cannot be selected (view.css), so a copy has only the text.
    return { view, cut, count: all.length };
  }

  function openText(b, name) {
    const t = lines(textOf(b), name);
    put(bar(el('span.dim', null, `${num(t.count)} dòng${t.cut ? ' (chỉ hiện ' + num(LIMIT.lines) + ' dòng đầu)' : ''} · ${mb(b.length)}`), el('span.grow'), btn('Tìm', () => finder.open(), 'Ctrl+F')), t.view);
    t.view.focus();
  }

  function openZip(b) {
    const z = zipList(b);
    const files = z.items.filter((f) => !f.dir);
    const shown = z.items.slice(0, 5000);
    const list = el('div.zl', { role: 'table', 'aria-label': 'Các mục trong file nén' },
      el('div.zr.zh', { role: 'row' }, ['Tên', 'Cỡ', 'Nén còn', 'Ngày'].map((h) => el('span', { role: 'columnheader' }, h))),
      shown.map((f) => el('div.zr' + (f.dir ? '.dir' : ''), { role: 'row' },
        el('span', { role: 'cell', title: f.name }, f.name, f.locked ? el('span.dim', null, ' · có mật khẩu') : null),
        el('span', { role: 'cell' }, f.dir ? '' : mb(f.usize)), el('span', { role: 'cell' }, f.dir ? '' : mb(f.csize)),
        el('span', { role: 'cell' }, f.when && !isNaN(f.when) ? f.when.toLocaleDateString('vi-VN') : ''))));
    put(bar(el('span.dim', null, `${num(files.length)} file · giải nén ra ${mb(z.total)}${z.items.length > shown.length ? ' · chỉ liệt kê 5 000 mục đầu' : ''}`), el('span.grow'), btn('Tìm', () => finder.open(), 'Ctrl+F')), el('div.scroll', null, list));
    seek = domSeek(list);
  }


  // ---- pictures: zoom and drag; the size is read from the bytes before any is decoded ----
  function picSize(b) {
    const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
    try {
      if (starts(b, 0x89, 0x50, 0x4e, 0x47)) return [v.getUint32(16), v.getUint32(20)];
      if (starts(b, 0x47, 0x49, 0x46)) return [v.getUint16(6, true), v.getUint16(8, true)];
      if (starts(b, 0x42, 0x4d)) return [Math.abs(v.getInt32(18, true)), Math.abs(v.getInt32(22, true))];
      if (starts(b, 0x52, 0x49, 0x46, 0x46) && b[12] === 0x56 && b[15] === 0x58) return [1 + (v.getUint32(24, true) & 0xffffff), 1 + (v.getUint32(27, true) & 0xffffff)];
      if (starts(b, 0xff, 0xd8)) {
        for (let p = 2; p + 9 < b.length;) {
          if (b[p] !== 0xff) { p++; continue; }
          const m = b[p + 1];
          if (m >= 0xc0 && m <= 0xcf && m !== 0xc4 && m !== 0xc8 && m !== 0xcc) return [v.getUint16(p + 7), v.getUint16(p + 5)];
          p += 2 + v.getUint16(p + 2);
        }
      }
    } catch { /* too short: the decoder will say */ }
    return null;
  }
  const PIC = { png: 'image/png', jpg: 'image/jpeg', jpeg: 'image/jpeg', gif: 'image/gif', webp: 'image/webp', bmp: 'image/bmp', svg: 'image/svg+xml', avif: 'image/avif', ico: 'image/x-icon' };
  async function openPic(b, name) {
    const dim = picSize(b);
    if (dim && dim[0] * dim[1] > LIMIT.pixels) throw new Shown(`Ảnh ${num(dim[0])} × ${num(dim[1])} px quá lớn để mở ở đây.`);
    const svg = ext(name) === 'svg' || /^\s*(<\?xml[^>]*>\s*)?<svg[\s>]/i.test(new TextDecoder().decode(b.subarray(0, 300)));
    const img = el('img.pi', { alt: name, src: blobUrl(b, svg ? 'image/svg+xml' : PIC[ext(name)] || '') });
    try { await img.decode(); } catch { throw new Shown('Ảnh bị hỏng hoặc máy này không đọc được định dạng này.'); }
    const w = img.naturalWidth || 300, h = img.naturalHeight || 150;
    const stage = el('div.pv', { tabindex: 0, 'aria-label': 'Ảnh, kéo để xem phần khác' }, el('div.pz', null, img));
    const info = el('span.dim', null, `${num(w)} × ${num(h)} px · ${mb(b.length)}`), pct = el('span.dim', { 'aria-live': 'polite' });
    let zoom = 1, fitted = true;
    const fit = () => Math.min(1, (stage.clientWidth - 24) / w, (stage.clientHeight - 24) / h) || 1;
    function set(z, cx, cy) {
      const old = zoom, r = stage.getBoundingClientRect();
      zoom = Math.max(0.02, Math.min(16, z));
      img.style.width = w * zoom + 'px'; img.style.height = h * zoom + 'px';
      pct.textContent = Math.round(zoom * 100) + '%';
      if (cx != null) {
        const x = stage.scrollLeft + cx - r.left, y = stage.scrollTop + cy - r.top;
        stage.scrollLeft = x * zoom / old - (cx - r.left); stage.scrollTop = y * zoom / old - (cy - r.top);
      }
    }
    const by = (k) => { fitted = false; set(zoom * k); };
    put(bar(info, el('span.grow'), pct, tool('−', () => by(0.8), 'Thu nhỏ'), tool('+', () => by(1.25), 'Phóng to'),
      btn('Vừa khung', () => { fitted = true; set(fit()); }), btn('100%', () => { fitted = false; set(1); })), stage);
    set(fit());
    const seen = new ResizeObserver(() => { if (fitted) set(fit()); });
    seen.observe(stage);
    later(() => seen.disconnect());
    stage.addEventListener('wheel', (e) => { if (!e.ctrlKey) return; e.preventDefault(); fitted = false; set(zoom * (e.deltaY < 0 ? 1.15 : 1 / 1.15), e.clientX, e.clientY); }, { passive: false });
    let drag = null;
    stage.addEventListener('pointerdown', (e) => { if (e.button !== 0) return; drag = [e.clientX, e.clientY, stage.scrollLeft, stage.scrollTop]; stage.setPointerCapture(e.pointerId); stage.classList.add('drag'); });
    stage.addEventListener('pointermove', (e) => { if (!drag) return; stage.scrollLeft = drag[2] - (e.clientX - drag[0]); stage.scrollTop = drag[3] - (e.clientY - drag[1]); });
    const end = () => { drag = null; stage.classList.remove('drag'); };
    stage.addEventListener('pointerup', end); stage.addEventListener('pointercancel', end);
    stage.addEventListener('keydown', (e) => {
      if (e.key === '+' || e.key === '=') by(1.25); else if (e.key === '-') by(0.8); else if (e.key === '0') { fitted = true; set(fit()); } else return;
      e.preventDefault();
    });
    stage.focus();
  }

  // ---- sound and video: the player of the system ----
  async function openMedia(b, name, kind) {
    const m = el(kind, { controls: true, preload: 'metadata', src: blobUrl(b, ''), 'aria-label': name });
    later(() => { m.pause(); m.removeAttribute('src'); m.load(); });
    await race(new Promise((ok, no) => {
      m.addEventListener('loadedmetadata', ok, { once: true });
      m.addEventListener('error', () => no(new Shown('Máy này không phát được định dạng này.')), { once: true });
    }), 10000, 'Máy này không phát được file này.');
    const t = Number.isFinite(m.duration) ? `${Math.floor(m.duration / 60)}:${String(Math.floor(m.duration % 60)).padStart(2, '0')}` : '';
    const sz = kind === 'video' && m.videoWidth ? `${m.videoWidth} × ${m.videoHeight} px` : '';
    put(bar(el('span.dim', null, [t, sz, mb(b.length)].filter(Boolean).join(' · '))), el('div.mv' + (kind === 'audio' ? '.au' : ''), null, m));
    m.focus();
  }

  // ---- Markdown, turned into nodes here: the words of a stranger are never read as HTML ----
  const LIST = /^(\s*)([-*+]|\d{1,9}[.)])\s+(.*)$/;
  const lead = (s) => /^\s*/.exec(s)[0].replace(/\t/g, '    ').length;
  function mdBlocks(src, depth = 0) {
    const L = src.split('\n'), out = [];
    let i = 0;
    const blank = (s) => /^\s*$/.test(s);
    while (i < L.length) {
      const l = L[i];
      let m;
      if (blank(l)) { i++; continue; }
      if ((m = /^\s{0,3}(```+|~~~+)/.exec(l))) {
        const buf = [];
        for (i++; i < L.length && !L[i].trimStart().startsWith(m[1]); i++) buf.push(L[i]);
        i++;
        out.push(el('pre', null, el('code', null, buf.join('\n'))));
        continue;
      }
      if ((m = /^\s{0,3}(#{1,6})\s+(.*?)\s*#*\s*$/.exec(l))) { out.push(el('h' + m[1].length, null, inline(m[2]))); i++; continue; }
      if (/^\s{0,3}([-*_])(\s*\1){2,}\s*$/.test(l)) { out.push(el('hr')); i++; continue; }
      if (/^\s{0,3}>/.test(l)) {
        const buf = [];
        while (i < L.length && /^\s{0,3}>/.test(L[i])) buf.push(L[i++].replace(/^\s{0,3}>\s?/, ''));
        out.push(el('blockquote', null, depth < 8 ? mdBlocks(buf.join('\n'), depth + 1) : buf.join('\n')));
        continue;
      }
      if (l.includes('|') && i + 1 < L.length && /^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$/.test(L[i + 1])) {
        const cells = (s) => s.trim().replace(/^\||\|$/g, '').split('|').map((c) => c.trim());
        const head = cells(l), align = cells(L[i + 1]).map((c) => c.endsWith(':') ? (c.startsWith(':') ? 'center' : 'right') : '');
        const body = [];
        for (i += 2; i < L.length && L[i].includes('|') && !blank(L[i]); i++) body.push(cells(L[i]));
        const td = (tag, t, k) => { const c = el(tag, null, inline(t || '')); if (align[k]) c.style.textAlign = align[k]; return c; };
        out.push(el('div.mt', null, el('table', null, el('thead', null, el('tr', null, head.map((t, k) => td('th', t, k)))), el('tbody', null, body.map((r) => el('tr', null, head.map((_, k) => td('td', r[k], k))))))));
        continue;
      }
      if ((m = LIST.exec(l))) {
        const ind = lead(l), ordered = /\d/.test(m[2]), items = [];
        while (i < L.length) {
          const n = LIST.exec(L[i]);
          if (n && lead(L[i]) === ind && /\d/.test(n[2]) === ordered) { items.push([n[3]]); i++; continue; }
          if (!items.length) break;
          if (!blank(L[i]) && lead(L[i]) > ind) { items[items.length - 1].push(L[i].replace(/^\s+/, (s) => s.slice(Math.min(s.length, ind + 2)))); i++; continue; }
          if (blank(L[i]) && i + 1 < L.length && lead(L[i + 1]) > ind && !blank(L[i + 1])) { items[items.length - 1].push(''); i++; continue; }
          break;
        }
        const li = (it) => {
          let first = it[0], box = null;
          const t = /^\[([ xX])\]\s+(.*)$/.exec(first);
          if (t) { box = el('span.box', { 'aria-hidden': 'true' }, t[1] === ' ' ? '☐ ' : '☑ '); first = t[2]; }
          const rest = it.slice(1);
          return el('li', null, box, rest.length && depth < 8 ? mdBlocks([first, ...rest].join('\n'), depth + 1) : inline([first, ...rest].join('\n')));
        };
        const start = ordered ? parseInt(m[2], 10) : 1;
        out.push(el(ordered ? 'ol' : 'ul', { start: ordered && start !== 1 ? start : null }, items.map(li)));
        continue;
      }
      const buf = [l];
      for (i++; i < L.length && !blank(L[i]) && !/^\s{0,3}(#{1,6}\s|```|~~~|>)/.test(L[i]) && !(LIST.test(L[i]) && lead(L[i]) <= 3); i++) buf.push(L[i]);
      out.push(el('p', null, inline(buf.join('\n'))));
    }
    // A single paragraph inside a list item reads better without its margins.
    return depth && out.length === 1 && out[0].tagName === 'P' ? [...out[0].childNodes] : out;
  }
  const INLINE = /(`+)([\s\S]*?[^`])\1(?!`)|!\[([^\]]*)\]\(\s*([^)\s]*)[^)]*\)|\[([^\]]+)\]\(\s*([^)\s]*)[^)]*\)|<((?:https?:\/\/|mailto:)[^>\s]+)>|(https?:\/\/[^\s<>()]*[^\s<>().,;:!?'"])|\*\*([^*][\s\S]*?)\*\*|__([^_][\s\S]*?)__|~~([\s\S]+?)~~|\*([^*\s](?:[^*]*[^*\s])?)\*|(?<![\p{L}\p{N}])_([^_\s](?:[^_]*[^_\s])?)_(?![\p{L}\p{N}])|( {2,}|\\)\n/gu;
  function inline(s, depth = 0) {
    if (s.length > 20000 || depth > 4) return [s];
    const out = [];
    let last = 0, m;
    INLINE.lastIndex = 0;
    const re = new RegExp(INLINE);
    while ((m = re.exec(s))) {
      if (m.index > last) out.push(s.slice(last, m.index));
      last = re.lastIndex;
      const deep = (t) => inline(t, depth + 1);
      if (m[1]) out.push(el('code', null, m[2].replace(/^ (.*) $/s, '$1')));
      else if (m[4] !== undefined) out.push(/^data:image\/(png|jpeg|gif|webp);base64,/i.test(m[4]) && m[4].length < 2e6 ? el('img.mi', { src: m[4], alt: m[3] }) : el('span.dim', null, `[ảnh: ${m[3] || 'không tên'}]`));
      else if (m[5] !== undefined) out.push(anchor(m[6], deep(m[5])));
      else if (m[7] || m[8]) out.push(anchor(m[7] || m[8], m[7] || m[8]));
      else if (m[9] || m[10]) out.push(el('strong', null, deep(m[9] || m[10])));
      else if (m[11]) out.push(el('del', null, deep(m[11])));
      else if (m[12] || m[13]) out.push(el('em', null, deep(m[12] || m[13])));
      else if (m[14]) out.push(el('br'));
    }
    if (last < s.length) out.push(s.slice(last));
    return out;
  }
  const anchor = (url, kids) => { const u = safeUrl(url); return u ? el('a', { href: u, title: u }, kids) : el('span', null, kids); };
  function openMd(b, name) {
    const text = textOf(b).replace(/\r\n?/g, '\n');
    const doc = el('article.md', null, mdBlocks(text.length > 2e6 ? text.slice(0, 2e6) : text));
    const wrap = el('div.scroll', { tabindex: 0 }, doc);
    const source = lines(text, name);
    const first = seek;
    source.view.hidden = true;
    seek = domSeek(doc);
    const docSeek = seek;
    put(bar(el('span.dim', null, `${num(source.count)} dòng · ${mb(b.length)}`), el('span.grow'),
      flip('Xem mã', (on) => { wrap.hidden = on; source.view.hidden = !on; finder.close(); seek = on ? first : docSeek; (on ? source.view : wrap).focus(); }),
      btn('Tìm', () => finder.open(), 'Ctrl+F')), wrap, source.view);
    wrap.focus();
  }

  // ---- HTML: in a frame of its own with no scripts, no forms and nothing from outside ----
  const FRAME_RULE = "default-src 'none'; img-src data:; style-src 'unsafe-inline'; font-src data:";
  function openHtml(b, name) {
    const text = textOf(b);
    const page = el('iframe.hv', { title: 'Trang ' + name, sandbox: '', referrerPolicy: 'no-referrer', allow: '' });
    page.srcdoc = `<!doctype html><meta http-equiv="Content-Security-Policy" content="${FRAME_RULE}"><meta name="referrer" content="no-referrer"><base target="_self">` + text;
    const source = lines(text, name);
    source.view.hidden = true;
    const srcSeek = seek;
    seek = null;
    const find = btn('Tìm', () => finder.open(), 'Ctrl+F');
    find.hidden = true;
    put(bar(el('span.dim', null, 'Trang được hiện không có script và không tải gì từ mạng.'), el('span.grow'),
      flip('Xem mã', (on) => { page.hidden = on; source.view.hidden = !on; find.hidden = !on; finder.close(); seek = on ? srcSeek : null; if (on) source.view.focus(); }), find), page, source.view);
  }

  // ---- sheets: read by SheetJS in a worker, so a bad file stops there and not here ----
  /** Uses nothing from outside: it is sent to the worker as its own text, and runs here only when no worker starts. */
  function buildModel(X, input, lim) {
    const wb = input.text != null ? X.read(input.text, { type: 'string', dense: true, cellNF: true, sheetRows: lim.rows })
      : X.read(input.bytes, { type: 'array', dense: true, cellStyles: true, cellNF: true, cellDates: false, sheetRows: lim.rows });
    const styles = [null], keys = new Map();
    const hex = (c) => c && typeof c.rgb === 'string' && /^[0-9a-f]{6,8}$/i.test(c.rgb) ? '#' + c.rgb.slice(-6) : '';
    function style(s) {
      if (!s) return 0;
      const f = s.font || {}, a = s.alignment || {};
      const o = { bg: s.patternType && s.patternType !== 'none' ? hex(s.fgColor) : '', fg: hex(f.color), b: !!f.bold, i: !!f.italic, u: !!f.underline,
        h: ['left', 'center', 'right'].includes(a.horizontal) ? a.horizontal : '', wrap: !!a.wrapText };
      if (!o.bg && !o.fg && !o.b && !o.i && !o.u && !o.h && !o.wrap) return 0;
      const k = JSON.stringify(o);
      let n = keys.get(k);
      if (n == null) { n = styles.push(o) - 1; keys.set(k, n); }
      return n;
    }
    let cells = 0, cut = false;
    const meta = (wb.Workbook && wb.Workbook.Sheets) || [], sheets = [];
    for (let s = 0; s < wb.SheetNames.length; s++) {
      const name = String(wb.SheetNames[s]), ws = wb.Sheets[name] || {};
      const ref = ws['!ref'] ? X.utils.decode_range(ws['!ref']) : { e: { r: -1, c: -1 } };
      const full = ws['!fullref'] ? X.utils.decode_range(ws['!fullref']).e.r + 1 : 0;
      const rows = Math.min(ref.e.r + 1, lim.rows), cols = Math.min(ref.e.c + 1, 16384);
      const src = ws['!data'] || [], data = [];
      for (let r = 0; r < rows && !cut; r++) {
        const row = src[r];
        if (!row) continue;
        const out = [];
        for (let c = 0; c < Math.min(row.length, cols); c++) {
          const x = row[c];
          if (!x) continue;
          const st = style(x.s);
          if (x.v == null && !x.f && !st) continue;
          if (++cells > lim.cells) { cut = true; break; }
          const w = x.w != null ? String(x.w) : x.v == null ? '' : x.t === 'b' ? (x.v ? 'TRUE' : 'FALSE') : String(x.v);
          out[c] = [w, x.t === 'n' && typeof x.v === 'number' && isFinite(x.v) ? x.v : null, x.f ? String(x.f) : '', st];
        }
        data[r] = out;
      }
      const colW = [];
      (ws['!cols'] || []).forEach((c, i) => { if (c && i < cols) colW[i] = c.hidden ? 0 : Math.round(c.wpx || (c.wch ? c.wch * 7 + 5 : 0) || (c.width ? c.width * 7 : 0)) || null; });
      const rowH = [];
      (ws['!rows'] || []).forEach((o, r) => { if (o && r < rows) { const h = o.hidden ? 0 : Math.round(o.hpx || (o.hpt ? o.hpt * 4 / 3 : 0)); if (h || o.hidden) rowH.push([r, h]); } });
      const merges = (ws['!merges'] || []).slice(0, 20000).filter((m) => m.s.r < rows && m.s.c < cols).map((m) => [m.s.r, m.s.c, Math.min(m.e.r, rows - 1), Math.min(m.e.c, cols - 1)]);
      sheets.push({ name, rows, cols, data, colW, rowH, merges, hidden: !!(meta[s] && meta[s].Hidden), full: full > rows ? full : 0, cut });
    }
    const views = wb.Workbook && wb.Workbook.Views;
    return { sheets, styles, cut, active: (views && views[0] && views[0].activeTab) || 0 };
  }
  function sheetWorker(input) {
    return new Promise((ok, no) => {
      const retry = () => no(Object.assign(new Error('worker'), { retry: true }));
      let w;
      try {
        w = blobWorker(`self.window=self;importScripts(${JSON.stringify(abs('vendor/office.js'))});const build=${buildModel.toString()};`
          + 'onmessage=(e)=>{try{postMessage({ok:build(self.Office.XLSX,e.data.input,e.data.lim)})}catch(err){postMessage({err:String(err&&err.message||err)})}};postMessage({ready:1});');
      } catch { return retry(); }
      later(() => w.terminate());
      let sent = false;
      w.onerror = (e) => { e.preventDefault(); w.terminate(); if (sent) no(new Shown('Không đọc được bảng tính này.')); else retry(); };
      w.onmessage = (e) => {
        const m = e.data || {};
        if (m.ready) { sent = true; w.postMessage({ input, lim: LIMIT }, input.bytes ? [input.bytes.buffer] : []); return; }
        w.terminate();
        if (m.err) no(new Shown('Không đọc được bảng tính này: ' + short(m.err))); else ok(m.ok);
      };
    });
  }
  async function openSheet(b, name) {
    const e = ext(name), csv = e === 'csv' || e === 'tsv';
    if (!csv && starts(b, 0x50, 0x4b)) await inflateCheck(b, safeZip(b));
    const input = csv ? { text: textOf(b) } : { bytes: b };
    let model;
    try { model = await sheetWorker(input); } catch (err) {
      if (!err.retry) throw err;
      // No worker here: read on this page, after the checks above, with the same limits.
      await load('vendor/office.js');
      model = buildModel(window.Office.XLSX, input, LIMIT);
    }
    if (!model.sheets.length) throw new Shown('Bảng tính này không có trang nào.');
    grid(model, name);
  }

  // ---- colours of a sheet, kept readable on the ground of this page ----
  const rgbOf = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
  const lumOf = (c) => { const l = c.map((v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }); return 0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2]; };
  const ratio = (a, b) => { const [x, y] = [lumOf(a), lumOf(b)].sort((p, q) => q - p); return (x + 0.05) / (y + 0.05); };
  function paints(styles) {
    const ground = rgbOf(document.documentElement.dataset.theme === 'light' ? '#ffffff' : '#1a1d21');
    return styles.map((s) => {
      if (!s) return null;
      const bg = s.bg ? rgbOf(s.bg) : null, under = bg || ground, fg = s.fg ? rgbOf(s.fg) : null;
      const ink = fg && ratio(fg, under) >= 3 ? s.fg : bg ? (lumOf(bg) > 0.3 ? '#1d1c1d' : '#f2f2f2') : '';
      let cls = 'gx';
      if (s.b) cls += ' b'; if (s.i) cls += ' i'; if (s.u) cls += ' u'; if (s.wrap) cls += ' w'; if (s.h) cls += ' h-' + s.h;
      return { bg: s.bg, ink, cls, h: s.h };
    });
  }
  const colName = (c) => { let s = ''; for (c++; c > 0; c = Math.floor((c - 1) / 26)) s = String.fromCharCode(65 + (c - 1) % 26) + s; return s; };
  const tsvCell = (t) => /[\t\n\r"]/.test(t) ? '"' + t.replace(/"/g, '""') + '"' : t;


  /** The grid: letters and numbers that stay in place, and only the cells in sight are drawn. */
  function grid(model, name) {
    const CH = 24, DW = 72, DH = 22, MAX = 6000;
    const paint = paints(model.styles);
    const scroller = el('div.gs', { tabindex: 0, role: 'grid', 'aria-label': 'Bảng ' + name, 'aria-multiselectable': 'true' });
    const sizer = el('div.gz'), head = el('div.gh'), corner = el('div.gc', { title: 'Chọn tất cả' }), side = el('div.gr'), layer = el('div.gl');
    const box = el('div.gsel'), act = el('div.gact');
    head.append(corner); layer.append(box, act); sizer.append(head, side, layer); scroller.append(sizer);
    const where = el('span.fa'), what = el('span.fv', { 'aria-live': 'polite' }), stat = el('span.gst', { 'aria-live': 'polite' }), note = el('span.dim');
    const tabs = el('div.tabs', { role: 'tablist', 'aria-label': 'Các trang' });
    const pool = [], hpool = [], rpool = [];
    let S, rows, cols, top, left, RW = 40, sel, raf = 0, sheet = -1, hits = [];
    const at = (arr, n, y) => { let lo = 0, hi = n - 1; while (lo < hi) { const mid = (lo + hi + 1) >> 1; if (arr[mid] <= y) lo = mid; else hi = mid - 1; } return lo; };
    const rng = () => ({ r0: Math.min(sel.ar, sel.fr), r1: Math.max(sel.ar, sel.fr), c0: Math.min(sel.ac, sel.fc), c1: Math.max(sel.ac, sel.fc) });
    const mergeOf = (r, c) => S.merges.find((m) => r >= m[0] && r <= m[2] && c >= m[1] && c <= m[3]) || null;
    const ask = () => { if (!raf) raf = requestAnimationFrame(draw); };

    function use(i) {
      sheet = i; S = model.sheets[i];
      rows = Math.max(S.rows, 60); cols = Math.max(S.cols, 26);
      const rh = new Map(S.rowH);
      top = new Float64Array(rows + 1);
      for (let r = 0; r < rows; r++) top[r + 1] = top[r] + (rh.has(r) ? rh.get(r) : DH);
      left = new Float64Array(cols + 1);
      for (let c = 0; c < cols; c++) left[c + 1] = left[c] + (S.colW[c] == null ? DW : S.colW[c]);
      RW = Math.max(44, String(rows).length * 9 + 18);
      const W = RW + left[cols], H = CH + top[rows];
      Object.assign(sizer.style, { width: W + 'px', height: H + 'px' });
      Object.assign(head.style, { width: W + 'px' });
      Object.assign(corner.style, { width: RW + 'px' });
      Object.assign(side.style, { width: RW + 'px', height: top[rows] + 'px' });
      Object.assign(layer.style, { left: RW + 'px', top: CH + 'px', width: left[cols] + 'px', height: top[rows] + 'px' });
      scroller.setAttribute('aria-rowcount', rows); scroller.setAttribute('aria-colcount', cols);
      for (const t of tabs.children) t.setAttribute('aria-selected', String(Number(t.dataset.i) === i));
      tabs.children[i]?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
      note.textContent = S.full ? `Chỉ hiện ${num(S.rows)} / ${num(S.full)} hàng đầu.` : S.cut ? `Bảng quá lớn: chỉ hiện ${num(LIMIT.cells)} ô đầu.` : '';
      sel = { ar: 0, ac: 0, fr: 0, fc: 0 };
      scroller.scrollTop = 0; scroller.scrollLeft = 0;
      selected();
    }

    function draw() {
      raf = 0;
      const y = scroller.scrollTop, x = scroller.scrollLeft, h = Math.max(0, scroller.clientHeight - CH), w = Math.max(0, scroller.clientWidth - RW);
      const r0 = at(top, rows, y), r1 = at(top, rows, y + h), c0 = at(left, cols, x), c1 = at(left, cols, x + w);
      const near = S.merges.length ? S.merges.filter((m) => m[2] >= r0 && m[0] <= r1 && m[3] >= c0 && m[1] <= c1) : [];
      const g = rng();
      let k = 0;
      const cell = (r, c, m) => {
        const x0 = left[c], y0 = top[r], x1 = left[m ? m[3] + 1 : c + 1], y1 = top[m ? m[2] + 1 : r + 1];
        if (x1 <= x0 || y1 <= y0 || k >= MAX) return;
        const d = pool[k] || (pool[k] = layer.insertBefore(el('div.gx'), box));
        k++;
        const v = S.data[r]?.[c], p = v ? paint[v[3]] : null;
        d.hidden = false;
        d.style.transform = `translate(${x0}px,${y0}px)`;
        d.style.width = x1 - x0 + 'px';
        d.style.height = y1 - y0 + 'px';
        if (d.textContent !== (v ? v[0] : '')) d.textContent = v ? v[0] : '';
        d.className = (p ? p.cls : 'gx') + (m ? ' m' : '') + (v && v[1] != null && !p?.h ? ' n' : '');
        d.style.background = p?.bg || '';
        d.style.color = p?.ink || '';
      };
      for (let r = r0; r <= r1; r++) {
        if (top[r + 1] <= top[r]) continue;
        for (let c = c0; c <= c1; c++) {
          const m = near.length ? near.find((o) => r >= o[0] && r <= o[2] && c >= o[1] && c <= o[3]) : null;
          if (m) { if (r === Math.max(m[0], r0) && c === Math.max(m[1], c0)) cell(m[0], m[1], m); continue; }
          cell(r, c, null);
        }
      }
      for (let i = k; i < pool.length && !pool[i].hidden; i++) pool[i].hidden = true;
      let hk = 0;
      for (let c = c0; c <= c1; c++) {
        if (left[c + 1] <= left[c]) continue;
        const d = hpool[hk] || (hpool[hk] = head.appendChild(el('div.hx')));
        hk++;
        d.hidden = false;
        d.textContent = colName(c);
        d.style.transform = `translateX(${RW + left[c]}px)`;
        d.style.width = left[c + 1] - left[c] + 'px';
        d.classList.toggle('on', c >= g.c0 && c <= g.c1);
      }
      for (let i = hk; i < hpool.length && !hpool[i].hidden; i++) hpool[i].hidden = true;
      let rk = 0;
      for (let r = r0; r <= r1; r++) {
        if (top[r + 1] <= top[r]) continue;
        const d = rpool[rk] || (rpool[rk] = side.appendChild(el('div.rx')));
        rk++;
        d.hidden = false;
        d.textContent = String(r + 1);
        d.style.transform = `translateY(${top[r]}px)`;
        d.style.height = top[r + 1] - top[r] + 'px';
        d.classList.toggle('on', r >= g.r0 && r <= g.r1);
      }
      for (let i = rk; i < rpool.length && !rpool[i].hidden; i++) rpool[i].hidden = true;
    }

    function place() {
      const g = rng();
      Object.assign(box.style, { transform: `translate(${left[g.c0]}px,${top[g.r0]}px)`, width: left[g.c1 + 1] - left[g.c0] + 'px', height: top[g.r1 + 1] - top[g.r0] + 'px' });
      const m = mergeOf(sel.ar, sel.ac) || [sel.ar, sel.ac, sel.ar, sel.ac];
      Object.assign(act.style, { transform: `translate(${left[m[1]]}px,${top[m[0]]}px)`, width: left[m[3] + 1] - left[m[1]] + 'px', height: top[m[2] + 1] - top[m[0]] + 'px' });
      box.hidden = g.r0 === g.r1 && g.c0 === g.c1;
    }
    /** The bar above says what the chosen cell holds; the bar below adds up what is chosen. */
    function selected() {
      const v = S.data[sel.ar]?.[sel.ac];
      where.textContent = colName(sel.ac) + (sel.ar + 1);
      what.textContent = v ? (v[2] ? '=' + v[2] : v[0]) : '';
      const g = rng();
      let sum = 0, n = 0, cnt = 0, seen = 0;
      if (g.r0 !== g.r1 || g.c0 !== g.c1) {
        out: for (let r = g.r0; r <= g.r1 && r < S.data.length; r++) {
          const row = S.data[r];
          if (!row) continue;
          for (let c = g.c0; c <= g.c1 && c < row.length; c++) {
            const x = row[c];
            if (!x) continue;
            if (++seen > 3e6) break out;
            if (x[0] !== '') cnt++;
            if (x[1] != null) { sum += x[1]; n++; }
          }
        }
      }
      stat.textContent = n ? `Trung bình: ${num(sum / n, 6)}   Đếm: ${num(cnt)}   Tổng: ${num(sum, 6)}` : cnt > 1 ? `Đếm: ${num(cnt)}` : '';
      place();
      ask();
    }
    function reveal(r, c) {
      const vh = scroller.clientHeight - CH, vw = scroller.clientWidth - RW;
      if (top[r] < scroller.scrollTop) scroller.scrollTop = top[r]; else if (top[r + 1] > scroller.scrollTop + vh) scroller.scrollTop = top[r + 1] - vh;
      if (left[c] < scroller.scrollLeft) scroller.scrollLeft = left[c]; else if (left[c + 1] > scroller.scrollLeft + vw) scroller.scrollLeft = Math.min(left[c], left[c + 1] - vw);
    }
    const choose = (r, c, extend) => {
      r = Math.max(0, Math.min(rows - 1, r)); c = Math.max(0, Math.min(cols - 1, c));
      if (extend) { sel.fr = r; sel.fc = c; } else sel = { ar: r, ac: c, fr: r, fc: c };
      reveal(r, c);
      selected();
    };

    // ---- the mouse ----
    const cellAt = (e) => { const b = layer.getBoundingClientRect(); return [at(top, rows, e.clientY - b.top), at(left, cols, e.clientX - b.left)]; };
    let drag = null;
    layer.addEventListener('pointerdown', (e) => {
      if (e.button !== 0) return;
      const [r, c] = cellAt(e);
      if (e.shiftKey) { sel.fr = r; sel.fc = c; } else sel = { ar: r, ac: c, fr: r, fc: c };
      drag = 'cell';
      layer.setPointerCapture(e.pointerId);
      scroller.focus({ preventScroll: true });
      selected();
    });
    layer.addEventListener('pointermove', (e) => { if (drag !== 'cell') return; const [r, c] = cellAt(e); if (r !== sel.fr || c !== sel.fc) { sel.fr = r; sel.fc = c; selected(); } });
    layer.addEventListener('pointerup', () => { drag = null; });
    head.addEventListener('pointerdown', (e) => {
      scroller.focus({ preventScroll: true });
      if (e.target === corner) { sel = { ar: 0, ac: 0, fr: rows - 1, fc: cols - 1 }; selected(); return; }
      const c = at(left, cols, e.clientX - head.getBoundingClientRect().left - RW);
      if (e.shiftKey) { sel.fc = c; sel.fr = rows - 1; sel.ar = 0; } else sel = { ar: 0, ac: c, fr: rows - 1, fc: c };
      selected();
    });
    side.addEventListener('pointerdown', (e) => {
      scroller.focus({ preventScroll: true });
      const r = at(top, rows, e.clientY - side.getBoundingClientRect().top);
      if (e.shiftKey) { sel.fr = r; sel.fc = cols - 1; sel.ac = 0; } else sel = { ar: r, ac: 0, fr: r, fc: cols - 1 };
      selected();
    });

    // ---- the keys ----
    scroller.addEventListener('keydown', (e) => {
      const page = Math.max(1, Math.floor((scroller.clientHeight - CH) / DH) - 1), last = [Math.max(S.rows, 1) - 1, Math.max(S.cols, 1) - 1];
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'a') { e.preventDefault(); sel = { ar: 0, ac: 0, fr: rows - 1, fc: cols - 1 }; selected(); return; }
      const mv = { ArrowUp: [-1, 0], ArrowDown: [1, 0], ArrowLeft: [0, -1], ArrowRight: [0, 1], PageUp: [-page, 0], PageDown: [page, 0], Enter: [e.shiftKey ? -1 : 1, 0] }[e.key];
      const ext = e.shiftKey && e.key !== 'Enter';
      let r = ext ? sel.fr : sel.ar, c = ext ? sel.fc : sel.ac;
      if (e.key === 'Home') { c = 0; if (e.ctrlKey) r = 0; } else if (e.key === 'End' && e.ctrlKey) { r = last[0]; c = last[1]; } else if (mv && e.ctrlKey && e.key.startsWith('Arrow')) {
        if (mv[0]) r = mv[0] < 0 ? 0 : last[0]; else c = mv[1] < 0 ? 0 : last[1];
      } else if (mv) {
        // Rows and columns that are hidden are stepped over.
        do { r += mv[0]; c += mv[1]; } while (r > 0 && r < rows - 1 && top[r + 1] <= top[r] || c > 0 && c < cols - 1 && left[c + 1] <= left[c]);
      } else return;
      e.preventDefault();
      choose(r, c, ext);
    });
    copier = () => {
      if (document.activeElement !== scroller) return null;
      const g = rng();
      if ((g.r1 - g.r0 + 1) * (g.c1 - g.c0 + 1) > 2e6) return 'Vùng chọn quá lớn để chép.';
      const out = [];
      for (let r = g.r0; r <= g.r1; r++) {
        const row = S.data[r] || [], line = [];
        for (let c = g.c0; c <= g.c1; c++) line.push(tsvCell(row[c] ? row[c][0] : ''));
        out.push(line.join('\t'));
      }
      return out.join('\r\n');
    };
    seek = {
      run(q) {
        hits = [];
        if (q) for (let s = 0; s < model.sheets.length && hits.length < 5000; s++) {
          const data = model.sheets[s].data;
          for (let r = 0; r < data.length && hits.length < 5000; r++) {
            const row = data[r];
            if (row) for (let c = 0; c < row.length && hits.length < 5000; c++) { const x = row[c]; if (x && (x[0].toLowerCase().includes(q) || x[2] && x[2].toLowerCase().includes(q))) hits.push([s, r, c]); }
          }
        }
        return hits.length;
      },
      go(i) { const [s, r, c] = hits[i]; if (s !== sheet) use(s); choose(r, c, false); },
    };

    model.sheets.forEach((s, i) => tabs.append(el('button.tab' + (s.hidden ? '.hid' : ''), { type: 'button', role: 'tab', 'data-i': i, 'aria-selected': 'false', title: s.hidden ? 'Trang ẩn' : null, onclick: () => { use(i); scroller.focus(); } }, s.name)));
    const copy = () => { scroller.focus(); document.execCommand('copy'); };
    put(el('div.fx', null, where, el('span.fe', { 'aria-hidden': 'true' }, 'fx'), what, btn('Chép', copy, 'Chép vùng chọn (Ctrl+C)'), btn('Tìm', () => finder.open(), 'Ctrl+F')),
      scroller, el('div.gb', null, tabs, note, stat));
    scroller.addEventListener('scroll', ask, { passive: true });
    const seen = new ResizeObserver(ask);
    seen.observe(scroller);
    later(() => { seen.disconnect(); cancelAnimationFrame(raf); });
    const first = model.sheets[model.active] && !model.sheets[model.active].hidden ? model.active : Math.max(0, model.sheets.findIndex((s) => !s.hidden));
    use(first);
    scroller.focus();
  }

  // ---- zoom for pages that are drawn as HTML ----
  function zoomer(target, onZoom) {
    let z = 1;
    const pct = el('span.dim', { 'aria-live': 'polite' }, '100%');
    const set = (v) => { z = Math.max(0.3, Math.min(3, v)); if (onZoom) onZoom(z); else target.style.zoom = String(z); pct.textContent = Math.round(z * 100) + '%'; };
    return { get: () => z, set, tools: [pct, tool('−', () => set(z / 1.15), 'Thu nhỏ'), tool('+', () => set(z * 1.15), 'Phóng to'), btn('100%', () => set(1))] };
  }

  // ---- Word: docx-preview draws the pages, the headers and the pictures ----
  async function openWord(b) {
    await inflateCheck(b, safeZip(b));
    await load('vendor/office.js');
    const pages = el('div.wd');
    const wrap = el('div.scroll.wdw', { tabindex: 0, role: 'document' }, pages);
    put(bar(el('span.dim', null, mb(b.length))), wrap);
    await window.Office.docx.renderAsync(b, pages, null, {
      className: 'docx', inWrapper: true, breakPages: true, ignoreLastRenderedPageBreak: true, renderHeaders: true, renderFooters: true,
      renderFootnotes: true, renderEndnotes: true, renderComments: false, useBase64URL: false, experimental: false, trimXmlDeclaration: true, debug: false,
    });
    const z = zoomer(pages);
    const n = pages.querySelectorAll('section.docx').length;
    put(bar(el('span.dim', null, `${n ? num(n) + ' trang · ' : ''}${mb(b.length)}`), el('span.grow'), z.tools, btn('Tìm', () => finder.open(), 'Ctrl+F')), wrap);
    seek = domSeek(pages);
    wrap.addEventListener('wheel', (e) => { if (!e.ctrlKey) return; e.preventDefault(); z.set(z.get() * (e.deltaY < 0 ? 1.1 : 1 / 1.1)); }, { passive: false });
    wrap.focus();
  }

  // ---- PDF: pdf.js in a worker made from a blob; when no worker starts, its worker script runs on this page ----
  function pdfWorker(P) {
    return new Promise((ok, no) => {
      let w;
      try { w = blobWorker(`importScripts(${JSON.stringify(abs('vendor/pdf.worker.js'))});`); } catch (e) { no(e); return; }
      const t = setTimeout(() => { w.terminate(); no(new Error('slow')); }, 8000);
      w.onerror = (e) => { e.preventDefault(); clearTimeout(t); w.terminate(); no(new Error('worker')); };
      w.onmessage = (e) => {
        if (e.data?.action !== 'ready') return;
        clearTimeout(t);
        w.onmessage = null; w.onerror = null;
        later(() => w.terminate());
        ok(new P.PDFWorker({ port: w }));
      };
    });
  }
  async function openPdf(b) {
    await load('vendor/pdf.js');
    const P = window.Pdf;
    let worker = null;
    try { worker = await pdfWorker(P); } catch { await load('vendor/pdf.worker.js'); }
    const task = P.getDocument({ data: b, worker, isEvalSupported: false, useWasm: false, useWorkerFetch: false, useSystemFonts: true, enableXfa: false,
      disableAutoFetch: true, disableStream: true, stopAtErrors: false, maxImageSize: 50e6, verbosity: 0 });
    later(() => { task.destroy().catch(() => {}); worker?.destroy(); });
    let doc;
    try { doc = await task.promise; } catch (e) {
      if (e?.name === 'PasswordException') throw new Shown('File PDF này có mật khẩu nên không xem được ở đây.');
      if (e?.name === 'InvalidPDFException') throw new Shown('File PDF bị hỏng.');
      throw e;
    }
    const count = Math.min(doc.numPages, LIMIT.pages);
    const first = await doc.getPage(1), base = first.getViewport({ scale: 1 });
    const wrap = el('div.scroll.pdf', { tabindex: 0, role: 'document', 'aria-label': 'Các trang PDF' });
    const pages = [];
    let zoom = 1, drawn = new Set(), hits = [], cur = -1, raf = 0;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    for (let i = 0; i < count; i++) {
      const div = el('div.pg', { 'data-i': i, 'aria-label': `Trang ${i + 1}` });
      pages.push({ div, w: base.width, h: base.height, page: i === 0 ? first : null, job: null, text: null, items: null });
      wrap.append(div);
    }
    const sizeAll = () => { for (const p of pages) { p.div.style.width = Math.floor(p.w * zoom) + 'px'; p.div.style.height = Math.floor(p.h * zoom) + 'px'; } };
    function drop(p) {
      p.gen = (p.gen || 0) + 1;
      p.job?.cancel(); p.job = null;
      p.text?.cancel?.(); p.text = null;
      p.div.replaceChildren();
      p.page?.cleanup();
      drawn.delete(p);
    }
    async function render(p, i) {
      if (p.div.firstChild || p.busy) return;
      p.busy = true;
      const gen = p.gen || 0, gone = () => (p.gen || 0) !== gen;
      try {
        p.page ||= await doc.getPage(i + 1);
        if (gone()) return;
        const v1 = p.page.getViewport({ scale: 1 });
        if (v1.width !== p.w || v1.height !== p.h) { p.w = v1.width; p.h = v1.height; p.div.style.width = Math.floor(p.w * zoom) + 'px'; p.div.style.height = Math.floor(p.h * zoom) + 'px'; }
        const vp = p.page.getViewport({ scale: zoom });
        let k = dpr;
        if (vp.width * vp.height * k * k > 16e6) k = Math.sqrt(16e6 / (vp.width * vp.height));
        const canvas = el('canvas', { width: Math.floor(vp.width * k), height: Math.floor(vp.height * k) });
        canvas.style.width = Math.floor(vp.width) + 'px'; canvas.style.height = Math.floor(vp.height) + 'px';
        const layer = el('div.textLayer');
        p.div.style.setProperty('--scale-factor', String(zoom));
        p.div.style.setProperty('--total-scale-factor', String(zoom));
        p.div.style.setProperty('--user-unit', '1');
        p.div.replaceChildren(canvas, layer);
        drawn.add(p);
        p.job = p.page.render({ canvasContext: canvas.getContext('2d'), canvas, viewport: vp, transform: k !== 1 ? [k, 0, 0, k, 0, 0] : null });
        await p.job.promise;
        p.job = null;
        if (gone()) return;
        p.text = new P.TextLayer({ textContentSource: p.page.streamTextContent(), container: layer, viewport: vp });
        await p.text.render();
        if (gone()) return;
        markPage(i);
      } catch (e) {
        if (e?.name !== 'RenderingCancelledException' && !gone()) p.div.replaceChildren(el('p.dim', null, 'Không vẽ được trang này.'));
      } finally {
        p.busy = false;
        // Undone while it was drawn (a new zoom): drawn again if it is still in sight.
        if (gone()) requestAnimationFrame(() => { const r = p.div.getBoundingClientRect(), w = wrap.getBoundingClientRect(); if (r.bottom > w.top - 800 && r.top < w.bottom + 800) render(p, i); });
      }
      // Pages far from sight give back their memory.
      if (drawn.size > 12) {
        const mid = shownPage();
        [...drawn].sort((a, c) => Math.abs(pages.indexOf(c) - mid) - Math.abs(pages.indexOf(a) - mid)).slice(0, drawn.size - 12).forEach(drop);
      }
    }
    const watch = new IntersectionObserver((list) => {
      for (const o of list) if (o.isIntersecting) { const i = Number(o.target.dataset.i); render(pages[i], i); }
    }, { root: wrap, rootMargin: '800px 0px' });
    for (const p of pages) watch.observe(p.div);
    later(() => watch.disconnect());

    const shownPage = () => { const y = wrap.scrollTop + wrap.clientHeight / 3; let i = 0; while (i < pages.length - 1 && pages[i + 1].div.offsetTop <= y) i++; return i; };
    const pageNo = el('input.pno', { type: 'number', min: 1, max: count, value: 1, 'aria-label': 'Số trang' });
    pageNo.addEventListener('change', () => { const i = Math.max(1, Math.min(count, Number(pageNo.value) || 1)) - 1; pages[i].div.scrollIntoView({ block: 'start' }); });
    wrap.addEventListener('scroll', () => { if (!raf) raf = requestAnimationFrame(() => { raf = 0; if (document.activeElement !== pageNo) pageNo.value = shownPage() + 1; }); }, { passive: true });
    function setZoom(v) {
      const keep = wrap.scrollTop / Math.max(1, wrap.scrollHeight);
      zoom = Math.max(0.25, Math.min(4, v));
      for (const p of [...drawn]) drop(p);
      sizeAll();
      wrap.scrollTop = keep * wrap.scrollHeight;
      // Watched again, so the pages in sight are drawn at the new size.
      watch.disconnect();
      for (const p of pages) watch.observe(p.div);
      pct.textContent = Math.round(zoom * 100) + '%';
    }
    const fit = () => (wrap.clientWidth - 40) / base.width;
    const pct = el('span.dim', { 'aria-live': 'polite' });
    put(bar(el('span.dim', null, 'Trang'), pageNo, el('span.dim', null, `/ ${num(doc.numPages)}${doc.numPages > count ? ' (chỉ hiện ' + num(count) + ' trang đầu)' : ''}`), el('span.grow'),
      pct, tool('−', () => setZoom(zoom / 1.2), 'Thu nhỏ'), tool('+', () => setZoom(zoom * 1.2), 'Phóng to'), btn('Vừa khung', () => setZoom(fit())), btn('Tìm', () => finder.open(), 'Ctrl+F')), wrap);
    setZoom(Math.min(1.5, Math.max(0.5, fit())));
    wrap.addEventListener('wheel', (e) => { if (!e.ctrlKey) return; e.preventDefault(); setZoom(zoom * (e.deltaY < 0 ? 1.1 : 1 / 1.1)); }, { passive: false });

    // ---- finding: the text of each page is asked for once, the words are marked in its text layer ----
    const texts = [];
    async function textAt(i) {
      if (texts[i]) return texts[i];
      const page = pages[i].page || await doc.getPage(i + 1);
      const tc = await page.getTextContent();
      return (texts[i] = tc.items.map((t) => (t.str || '').toLowerCase()));
    }
    function markPage(i) {
      const p = pages[i];
      if (!p.text) return;
      const divs = p.text.textDivs || [], strs = p.text.textContentItemsStr || [];
      // Which hit of this page is the current one: the layer is matched by its own words, not by position.
      const nth = cur >= 0 && hits[cur][0] === i ? hits.slice(0, cur).filter((h) => h[0] === i).length : -1;
      let n = 0;
      divs.forEach((d, k) => { const on = !!word && (strs[k] || '').toLowerCase().includes(word); d.classList.toggle('hit', on); d.classList.toggle('cur', on && n++ === nth); });
    }
    let word = '';
    seek = {
      async run(q, old) {
        hits = []; cur = -1; word = q;
        if (q) for (let i = 0; i < count && hits.length < 5000; i++) {
          const items = await textAt(i);
          if (old()) return 0;
          items.forEach((t, k) => { if (t.includes(q) && hits.length < 5000) hits.push([i, k]); });
        }
        for (const p of drawn) markPage(pages.indexOf(p));
        return hits.length;
      },
      go(i) {
        const was = hits[cur]?.[0];
        cur = i;
        const pi = hits[i][0];
        if (was != null && was !== pi) markPage(was);
        markPage(pi);
        const span = pages[pi].div.querySelector('.textLayer .cur');
        if (span) span.scrollIntoView({ block: 'center' }); else pages[pi].div.scrollIntoView({ block: 'start' });
      },
    };
    wrap.focus();
  }

  // ---- 3D: three.js; drawn only when something moves, and everything given back for the next file ----
  /** A .gltf of one file keeps its parts as data: addresses, which this page may not fetch. They are put in one GLB. */
  function gltfToGlb(b) {
    let json;
    try { json = JSON.parse(textOf(b)); } catch { throw new Shown('File .gltf bị hỏng.'); }
    const data = (u) => {
      const m = /^data:([^;,]*)(;base64)?,(.*)$/s.exec(u || '');
      if (!m) throw new Shown('File .gltf này cần thêm file đi kèm, chỉ xem được .gltf gói gọn trong một file hoặc .glb.');
      return [m[1], m[2] ? Uint8Array.from(atob(m[3]), (c) => c.charCodeAt(0)) : new TextEncoder().encode(decodeURIComponent(m[3]))];
    };
    const parts = [], offs = [];
    let size = 0;
    const add = (bytes) => { const at = size; parts.push([at, bytes]); size = (at + bytes.length + 3) & ~3; return at; };
    for (const buf of json.buffers || []) offs.push(buf.uri ? add(data(buf.uri)[1]) : (() => { throw new Shown('File .gltf này thiếu dữ liệu.'); })());
    for (const v of json.bufferViews || []) { v.byteOffset = (v.byteOffset || 0) + (offs[v.buffer] ?? 0); v.buffer = 0; }
    for (const img of json.images || []) {
      if (!img.uri) continue;
      if (!img.uri.startsWith('data:')) { delete img.uri; continue; }
      const [type, bytes] = data(img.uri);
      json.bufferViews ||= [];
      img.bufferView = json.bufferViews.push({ buffer: 0, byteOffset: add(bytes), byteLength: bytes.length }) - 1;
      img.mimeType = type || 'image/png';
      delete img.uri;
    }
    json.buffers = size ? [{ byteLength: size }] : [];
    const head = new TextEncoder().encode(JSON.stringify(json)), hlen = (head.length + 3) & ~3;
    const total = 12 + 8 + hlen + (size ? 8 + size : 0);
    if (total > LIMIT.unpacked) throw bomb();
    const out = new Uint8Array(total), v = new DataView(out.buffer);
    v.setUint32(0, 0x46546c67, true); v.setUint32(4, 2, true); v.setUint32(8, total, true);
    v.setUint32(12, hlen, true); v.setUint32(16, 0x4e4f534a, true); out.fill(0x20, 20, 20 + hlen); out.set(head, 20);
    if (size) {
      const at = 20 + hlen;
      v.setUint32(at, size, true); v.setUint32(at + 4, 0x004e4942, true);
      for (const [o, bytes] of parts) out.set(bytes, at + 8 + o);
    }
    return out.buffer;
  }
  async function openModel(b, name) {
    await load('vendor/three.js');
    const { THREE, OrbitControls, GLTFLoader, OBJLoader, STLLoader, FBXLoader, PLYLoader } = window.Three;
    const e = ext(name) || (starts(b, 0x67, 0x6c, 0x54, 0x46) ? 'glb' : '');
    const own = () => b.buffer.slice(b.byteOffset, b.byteOffset + b.byteLength);
    let obj, clips = [];
    if (e === 'glb' || e === 'gltf') {
      const buf = e === 'gltf' ? gltfToGlb(b) : own();
      // The loader would fetch its pictures, which this page may not; without createImageBitmap it uses <img> instead.
      const had = Object.getOwnPropertyDescriptor(window, 'createImageBitmap');
      const g = await new Promise((ok, no) => {
        window.createImageBitmap = undefined;
        try { new GLTFLoader().parse(buf, '', ok, (err) => no(new Shown('Không đọc được mô hình: ' + short(err?.message)))); } finally { if (had) Object.defineProperty(window, 'createImageBitmap', had); else delete window.createImageBitmap; }
      });
      obj = g.scene; clips = g.animations || [];
    } else if (e === 'obj') obj = new OBJLoader().parse(textOf(b));
    else if (e === 'fbx') { obj = new FBXLoader().parse(own(), ''); clips = obj.animations || []; }
    else if (e === 'stl' || e === 'ply') {
      const geo = e === 'stl' ? new STLLoader().parse(own()) : new PLYLoader().parse(own());
      if (!geo.attributes.normal && geo.index) geo.computeVertexNormals();
      const mat = new THREE.MeshStandardMaterial({ color: 0xb8b2a7, roughness: 0.6, metalness: 0.1, vertexColors: !!geo.attributes.color });
      obj = e === 'ply' && !geo.index && !geo.attributes.normal ? new THREE.Points(geo, new THREE.PointsMaterial({ size: 0.01, vertexColors: !!geo.attributes.color })) : new THREE.Mesh(geo, mat);
    } else throw new Shown('Chưa xem được loại mô hình này.');

    let tris = 0;
    obj.traverse((o) => {
      const g = o.geometry;
      if (!o.isMesh || !g) return;
      tris += Math.floor((g.index ? g.index.count : g.attributes.position?.count || 0) / 3) * (o.count || 1);
    });
    if (tris > LIMIT.tris) throw new Shown(`Mô hình có ${num(tris)} tam giác, quá nhiều để vẽ ở đây.`);
    let renderer;
    try { renderer = new THREE.WebGLRenderer({ antialias: true, powerPreference: 'low-power' }); } catch { throw new Shown('Máy này không vẽ được 3D (WebGL đang tắt).'); }
    const free = () => {
      renderer.setAnimationLoop(null);
      obj.traverse((o) => {
        o.geometry?.dispose();
        for (const m of [].concat(o.material || [])) { for (const v of Object.values(m)) if (v?.isTexture) v.dispose(); m.dispose(); }
      });
      renderer.dispose();
      renderer.forceContextLoss();
      renderer.domElement.remove();
    };
    later(free);
    const scene = new THREE.Scene(), camera = new THREE.PerspectiveCamera(45, 1, 0.01, 1000);
    scene.add(new THREE.HemisphereLight(0xffffff, 0x666666, 1.6));
    const sun = new THREE.DirectionalLight(0xffffff, 1.8);
    sun.position.set(1, 2, 1.5);
    scene.add(sun, obj);
    const box = new THREE.Box3().setFromObject(obj), size = box.getSize(new THREE.Vector3()), mid = box.getCenter(new THREE.Vector3());
    const big = Math.max(size.x, size.y, size.z) || 1;
    if (obj.isPoints) obj.material.size = big / 400;
    const step = 10 ** Math.ceil(Math.log10(big)), floor = new THREE.GridHelper(step * 2, 20, 0x888888, 0x555555);
    floor.position.set(mid.x, box.min.y, mid.z);
    scene.add(floor);
    const view = el('div.mv3', { tabindex: 0, 'aria-label': 'Mô hình 3D: kéo để xoay, lăn chuột để phóng' }, renderer.domElement);
    const controls = new OrbitControls(camera, renderer.domElement);
    controls.enableDamping = true;
    const mixer = clips.length ? new THREE.AnimationMixer(obj) : null, clock = new THREE.Clock();
    let playing = false, raf = 0, light = document.documentElement.dataset.theme === 'light';
    const ground = () => { scene.background = new THREE.Color(light ? 0xeeeeee : 0x1b1d21); };
    ground();
    function frame() {
      raf = 0;
      const moved = controls.update();
      if (playing) mixer.update(clock.getDelta());
      renderer.render(scene, camera);
      if (moved) ask();
    }
    const ask = () => { if (!raf && !playing) raf = requestAnimationFrame(frame); };
    later(() => cancelAnimationFrame(raf));
    controls.addEventListener('change', ask);
    function fit() {
      const d = big / (2 * Math.tan(Math.PI * camera.fov / 360)) * 1.6;
      camera.near = d / 100; camera.far = d * 100;
      camera.position.set(mid.x + d * 0.6, mid.y + d * 0.45, mid.z + d * 0.7);
      camera.updateProjectionMatrix();
      controls.target.copy(mid);
      controls.update();
      ask();
    }
    const resize = () => {
      const w = Math.max(1, view.clientWidth), h = Math.max(1, view.clientHeight);
      renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
      renderer.setSize(w, h, false);
      camera.aspect = w / h; camera.updateProjectionMatrix();
      ask();
    };
    const seen = new ResizeObserver(resize);
    seen.observe(view);
    later(() => seen.disconnect());
    renderer.domElement.addEventListener('webglcontextlost', (ev) => { ev.preventDefault(); if (stop.includes(free)) up({ rsp: 'fail', why: 'Máy đã dừng vẽ 3D (hết bộ nhớ đồ hoạ).' }); });
    const unit = (n) => num(n, n < 10 ? 3 : 1);
    const play = mixer ? flip('Chạy hoạt ảnh', (on) => {
      playing = on;
      if (on) { for (const c of clips) mixer.clipAction(c).play(); clock.getDelta(); renderer.setAnimationLoop(frame); } else { renderer.setAnimationLoop(null); ask(); }
    }) : null;
    put(bar(el('span.dim', null, `${num(tris)} tam giác · ${unit(size.x)} × ${unit(size.y)} × ${unit(size.z)} đơn vị`), el('span.grow'),
      btn('Vừa khung', fit), flip('Khung dây', (on) => { obj.traverse((o) => { for (const m of [].concat(o.material || [])) if ('wireframe' in m) m.wireframe = on; }); ask(); }),
      flip('Lưới', (on) => { floor.visible = on; ask(); }, true), flip('Nền sáng', (on) => { light = on; ground(); ask(); }, light), play), view);
    resize();
    fit();
    view.focus();
  }

  // ---- PowerPoint: drawn by slides.js, loaded the first time; it gets what it needs from here ----
  async function openSlides(b) {
    await load('view.slides.js');
    await window.Slides.open({ el, put, bar, btn, tool, num, mb, zoomer, domSeek, setSeek: (s) => { seek = s; }, finder, Shown, later, safeZip, inflateCheck, blobUrl }, b);
  }

  // ---- the old Word and PowerPoint formats: said plainly ----
  function openDoc(b, name) {
    if (['ppt', 'pps', 'pot'].includes(ext(name))) throw new Shown('Chưa xem được file PowerPoint đời cũ (.ppt) ở đây. Bạn lưu lại thành .pptx, hoặc tải về để mở bằng PowerPoint.');
    throw new Shown(ext(name) === 'rtf' ? 'Chưa xem được file RTF ở đây. Bạn tải về để mở bằng Word.' : 'Chưa xem được file Word đời cũ (.doc) ở đây. Bạn tải về để mở bằng Word.');
  }

  // ---- one file, shown ----
  const OPEN = { sheet: openSheet, word: openWord, slides: openSlides, doc: openDoc, model: openModel, html: openHtml, pdf: openPdf, pic: openPic, md: openMd, text: openText, zip: openZip,
    audio: (b, n) => openMedia(b, n, 'audio'), video: (b, n) => openMedia(b, n, 'video') };
  function fail(why) {
    clear();
    live = false;
    app.replaceChildren(el('div.gone', { role: 'alert' }, el('p', null, why)));
    up({ rsp: 'fail', why });
  }
  // A file that comes while another is still opening waits for it, so the two never draw over each other.
  let busy = false, next = null;
  async function show(m) {
    if (busy) { next = m; return; }
    busy = true;
    try { await showOne(m); } finally { busy = false; }
    if (next) { const n = next; next = null; show(n); }
  }
  async function showOne(m) {
    const mine = ++job;
    clear();
    look(m.theme, m.colors);
    const name = String(m.name || 'file').slice(0, 300);
    const bytes = m.bytes instanceof ArrayBuffer ? new Uint8Array(m.bytes) : null;
    if (!bytes) return fail('Không nhận được nội dung file.');
    if (bytes.length > LIMIT.bytes) return fail('File lớn hơn 50 MB nên không xem ở đây.');
    const kind = kindOf(name, bytes), open = OPEN[kind];
    if (!open) return fail('Chưa xem được loại file này ở đây. Bạn tải về để mở trên máy.');
    live = true;
    put(el('p.wait', { role: 'status' }, 'Đang mở…'));
    try {
      await race(Promise.resolve().then(() => open(bytes, name)), LIMIT.time);
      if (mine === job) up({ rsp: 'done' });
    } catch (e) {
      if (mine === job) fail(e instanceof Shown ? e.message : 'Không mở được file này' + (e?.message ? ': ' + short(e.message) : '.'));
    }
  }
  addEventListener('message', (e) => {
    const m = e.data;
    if (e.source !== parent || !m || typeof m !== 'object') return;
    if (m.rsp === 'show') show(m);
    else if (m.rsp === 'find') finder.open();
  });
  up({ rsp: 'ready' });
})();
