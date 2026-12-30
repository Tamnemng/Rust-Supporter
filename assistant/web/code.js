'use strict';
// The page "Code": files, editor, history and source control, and the assistant in a panel, for the repositories the
// assistant knows. git.js (gitView) draws the history, the timeline of a file and blame.
(() => {
  // ---- the key, as in app.js: behind the # of the link, never sent, and taken out of the address bar at once ----
  const here = ['127.0.0.1', 'localhost'].includes(location.hostname);
  const vault = here ? localStorage : sessionStorage;
  const given = location.hash.slice(1);
  if (/^[\w-]{43}$/.test(given)) {
    vault.setItem('dd-key', given);
    history.replaceState(null, '', location.pathname);
  }
  const app = document.getElementById('app');
  const secret = vault.getItem('dd-key');
  const R = window.RSP;
  // The page is <door>/code; its questions go to <door>/ask and the rest beside it.
  const base = location.pathname.replace(/code$/, '');

  // ---- small tools. Text is always set as text, never as HTML ----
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
  /** replaceChildren that leaves out what is not there: null would be put in as the word "null". */
  const put = (node, ...kids) => node.replaceChildren(...kids.flat(9).filter((x) => x != null && x !== false && x !== ''));
  // The repository's own store is never shown, searched or opened.
  const inGit = (p) => /(^|\/)\.git(\/|$)/i.test(String(p || '').replace(/\\/g, '/'));
  const uuid = () => crypto.randomUUID();
  const later = (ms) => new Promise((go) => setTimeout(go, ms));
  const nameOf = (p) => String(p).split('/').pop();
  const dirOf = (p) => p.includes('/') ? p.slice(0, p.lastIndexOf('/')) : '';
  const extOf = (p) => { const n = nameOf(p).toLowerCase(); return n.includes('.') ? n.split('.').pop() : n; };
  const same = (a, b) => String(a || '').replace(/\\/g, '/').replace(/\/+$/, '').toLowerCase() === String(b || '').replace(/\\/g, '/').replace(/\/+$/, '').toLowerCase();
  /** For matching what is typed: without case and without the marks of Vietnamese. */
  const fold = (s) => String(s || '').normalize('NFD').replace(/\p{M}/gu, '').replace(/đ/g, 'd').replace(/Đ/g, 'D').toLowerCase();
  const short = (h) => String(h || '').slice(0, 7);
  const sizeOf = (n) => n < 1024 ? n + ' B' : n < 1048576 ? (n / 1024).toFixed(0) + ' KB' : (n / 1048576).toFixed(1) + ' MB';
  /** "3 ngày trước", from seconds since 1970. */
  function ago(sec) {
    const s = Math.max(0, Date.now() / 1000 - sec), m = s / 60, h = m / 60, d = h / 24;
    if (s < 60) return 'vừa xong';
    if (m < 60) return Math.floor(m) + ' phút trước';
    if (h < 24) return Math.floor(h) + ' giờ trước';
    if (d < 7) return Math.floor(d) + ' ngày trước';
    if (d < 31) return Math.floor(d / 7) + ' tuần trước';
    if (d < 365) return Math.floor(d / 30.4) + ' tháng trước';
    return Math.floor(d / 365) + ' năm trước';
  }
  const when = (sec) => new Date(sec * 1000).toLocaleString('vi-VN', { dateStyle: 'medium', timeStyle: 'short' });

  function toast(words) {
    document.querySelector('.toast')?.remove();
    const t = el('div.toast', { role: 'status' }, words);
    document.body.append(t);
    setTimeout(() => t.remove(), 4500);
  }

  function closed(title, words) {
    app.replaceChildren(el('div.lock', null, el('h1', null, title), el('p', null, words)));
  }
  if (!secret) return closed('Code', 'Trang này cần link đầy đủ do trợ lý đưa.');
  if (!crypto.subtle || !window.DecompressionStream) return closed('Code', 'Trình duyệt này quá cũ. Bạn dùng Chrome, Edge hoặc Firefox bản mới nhé.');

  // ---- sealed talk with the computer, the same as app.js ----
  const enc = new TextEncoder();
  const b64 = (b) => { let s = ''; for (let i = 0; i < b.length; i += 32768) s += String.fromCharCode(...b.subarray(i, i + 32768)); return btoa(s).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, ''); };
  const raw = (s) => Uint8Array.from(atob(s.replace(/-/g, '+').replace(/_/g, '/')), (c) => c.charCodeAt(0));
  const through = async (b, s) => new Uint8Array(await new Response(new Blob([b]).stream().pipeThrough(s)).arrayBuffer());
  const key = crypto.subtle.importKey('raw', raw(secret), 'AES-GCM', false, ['encrypt', 'decrypt']);

  async function call(what, v, limit = 30000) {
    const iv = crypto.getRandomValues(new Uint8Array(12));
    const z = await through(enc.encode(JSON.stringify(v)), new CompressionStream('deflate-raw'));
    const c = new Uint8Array(await crypto.subtle.encrypt({ name: 'AES-GCM', iv, additionalData: enc.encode('web-up/' + what) }, await key, z));
    const all = new Uint8Array(12 + c.length);
    all.set(iv); all.set(c, 12);
    const r = await fetch(base + what, { method: 'POST', body: b64(all), signal: AbortSignal.timeout(limit), cache: 'no-store' });
    if (r.status === 404 || r.status === 403) throw Object.assign(new Error('Link này hết hiệu lực'), { closed: true });
    if (!r.ok) throw new Error('máy tính báo lỗi ' + r.status);
    const got = raw(await r.text());
    const plain = await crypto.subtle.decrypt({ name: 'AES-GCM', iv: got.subarray(0, 12), additionalData: enc.encode('web-down/' + what) }, await key, got.subarray(12));
    return JSON.parse(new TextDecoder().decode(await through(plain, new DecompressionStream('deflate-raw'))));
  }

  /** One question of the workbench. A refusal comes back as an error with the computer's words. */
  async function desk(what, v = {}, limit) {
    const repo = K.repo?.name;
    const r = await call('ask', { what, repo, ...v }, limit);
    // The owner went to another repository meanwhile: this answer is for nobody.
    if (what !== 'desk_repos' && repo !== K.repo?.name) throw Object.assign(new Error('đã đổi repo'), { stale: true });
    if (r && r.no) throw new Error(r.no);
    return r;
  }
  /** The same, telling the owner when it did not work. */
  async function try_(what, v, limit) {
    try { return await desk(what, v, limit); } catch (e) { if (!e.stale) toast(e.closed ? 'Link này hết hiệu lực' : e.message); return null; }
  }

  /** One question of a kind at a time. While one runs only the newest waiting one is kept, and an answer that a newer
   * question has overtaken comes back as null, so what is drawn is always for what was asked last. */
  const lanes = {};
  function lane(kind, f) {
    const L = (lanes[kind] ||= { n: 0, run: Promise.resolve() });
    const mine = ++L.n;
    const p = L.run.then(async () => {
      if (mine !== L.n) return null;
      try { const r = await f(); return mine === L.n ? r : null; } catch (e) { if (mine === L.n) throw e; return null; }
    });
    L.run = p.catch(() => {});
    return p;
  }

  let skew = 0;
  /** An order, the same as from the assistant's page. The computer counts every id once, so a second try is safe. */
  async function order(v) {
    const msg = { ...v, id: v.id || uuid(), at: Date.now() + skew };
    for (let n = 0; ; n++) {
      try {
        const r = await call('do', msg);
        if (r.no) throw Object.assign(new Error(r.no), { final: true });
        return msg.id;
      } catch (e) {
        if (n === 2 || e.final || e.closed) throw e;
        await later(800 * (n + 1));
      }
    }
  }

  // ---- questions ----
  function dialog(title, kids, ok, danger) {
    return new Promise((done) => {
      const d = el('dialog', null, el('form', { method: 'dialog' }, el('h2', null, title), kids,
        el('div.row', null, el('button.btn' + (danger ? '.bad' : '.go'), { value: 'yes' }, ok), el('button.btn', { value: 'no', type: 'button', onclick: () => d.close('no') }, 'Thôi'))));
      d.addEventListener('close', () => { d.remove(); done(d.returnValue === 'yes' ? d : null); });
      document.body.append(d);
      d.showModal();
    });
  }
  const sure = (title, words, ok, danger) => dialog(title, el('p', null, words), ok, danger);
  async function ask(title, label, value = '') {
    const input = el('input', { value, 'aria-label': label, spellcheck: false });
    const d = dialog(title, el('label.field', null, el('span', null, label), input), 'Được');
    requestAnimationFrame(() => { input.focus(); input.select(); });
    return (await d) ? input.value.trim() : null;
  }


  // ---- what is known ----
  const K = {
    repos: [], repo: null, view: 'files', changes: null,
    open: new Set(), kids: {}, found: null, q: '', rq: '', replacing: false, exact: false,
    sessions: [], sid: '', log: [], feed: [], last: 0, have: {}, lost: '', ready: false, ai: false,
    side: 260, panel: 220, noside: false, nopanel: false, pos: null, picked: '', busy: false,
    recent: [], timeline: false, margin: false,
  };
  const narrow = () => innerWidth < 900;
  /** The open files, shared by the tabs that show them: model, stamp, line ends, whether it has edits. */
  const docs = new Map();
  /** Models are kept for this many files; the rest are read again when they are looked at. */
  const MODELS = 20;
  /** Larger files open read-only, without minimap, folding, colours of brackets and blame. */
  const BIG = 2 * 1024 * 1024;

  const LANGS = {
    js: ['javascript', 'JavaScript'], mjs: ['javascript', 'JavaScript'], cjs: ['javascript', 'JavaScript'], jsx: ['javascript', 'JavaScript JSX'],
    ts: ['typescript', 'TypeScript'], tsx: ['typescript', 'TypeScript JSX'], json: ['json', 'JSON'], jsonc: ['json', 'JSON'],
    css: ['css', 'CSS'], scss: ['scss', 'SCSS'], less: ['less', 'Less'], html: ['html', 'HTML'], htm: ['html', 'HTML'], vue: ['html', 'Vue'],
    xml: ['xml', 'XML'], csproj: ['xml', 'XML'], props: ['xml', 'XML'], config: ['xml', 'XML'], svg: ['xml', 'SVG'], xaml: ['xml', 'XAML'],
    md: ['markdown', 'Markdown'], cs: ['csharp', 'C#'], cshtml: ['razor', 'Razor'], razor: ['razor', 'Razor'], vb: ['vb', 'Visual Basic'], fs: ['fsharp', 'F#'],
    java: ['java', 'Java'], kt: ['kotlin', 'Kotlin'], kts: ['kotlin', 'Kotlin'], py: ['python', 'Python'], rs: ['rust', 'Rust'], go: ['go', 'Go'],
    c: ['cpp', 'C'], h: ['cpp', 'C'], cpp: ['cpp', 'C++'], hpp: ['cpp', 'C++'], sql: ['sql', 'SQL'], yml: ['yaml', 'YAML'], yaml: ['yaml', 'YAML'],
    sh: ['shell', 'Shell'], ps1: ['powershell', 'PowerShell'], psm1: ['powershell', 'PowerShell'], bat: ['bat', 'Batch'], cmd: ['bat', 'Batch'],
    php: ['php', 'PHP'], rb: ['ruby', 'Ruby'], swift: ['swift', 'Swift'], dart: ['dart', 'Dart'], lua: ['lua', 'Lua'], r: ['r', 'R'],
    ini: ['ini', 'INI'], toml: ['ini', 'TOML'], env: ['ini', 'Env'], graphql: ['graphql', 'GraphQL'],
  };
  const lang = (path) => {
    const n = nameOf(path).toLowerCase();
    if (n === 'dockerfile') return ['dockerfile', 'Dockerfile'];
    if (n.startsWith('.env')) return LANGS.env;
    return LANGS[n.includes('.') ? n.split('.').pop() : ''] || ['plaintext', 'Văn bản'];
  };
  // Small letters for the kind of a file, in a few quiet colours.
  const BADGE = {
    js: ['JS', 'y'], mjs: ['JS', 'y'], cjs: ['JS', 'y'], jsx: ['JSX', 'b'], ts: ['TS', 'b'], tsx: ['TSX', 'b'], json: ['{}', 'y'], jsonc: ['{}', 'y'],
    css: ['#', 'b'], scss: ['#', 'p'], less: ['#', 'b'], html: ['<>', 'o'], htm: ['<>', 'o'], xml: ['<>', 'o'], xaml: ['<>', 'p'], csproj: ['<>', 'p'], svg: ['SVG', 'y'],
    md: ['M', 'b'], rs: ['RS', 'o'], cs: ['C#', 'p'], cshtml: ['@', 'p'], razor: ['@', 'p'], vb: ['VB', 'b'], fs: ['F#', 'b'], py: ['PY', 'b'], go: ['GO', 'b'],
    java: ['J', 'r'], kt: ['KT', 'p'], c: ['C', 'b'], h: ['H', 'p'], cpp: ['C++', 'b'], hpp: ['H', 'p'], sql: ['SQL', 'y'], yml: ['Y', 'r'], yaml: ['Y', 'r'],
    toml: ['T', 's'], ini: ['≡', 's'], sh: ['$', 'g'], ps1: ['PS', 'b'], bat: ['BAT', 'g'], cmd: ['BAT', 'g'], php: ['PHP', 'p'], rb: ['RB', 'r'],
    txt: ['≡', 's'], log: ['≡', 's'], lock: ['L', 's'], png: ['IMG', 'p'], jpg: ['IMG', 'p'], jpeg: ['IMG', 'p'], gif: ['IMG', 'p'], webp: ['IMG', 'p'],
    bmp: ['IMG', 'p'], ico: ['IMG', 'p'], avif: ['IMG', 'p'], pdf: ['PDF', 'r'], xlsx: ['XLS', 'g'], xlsm: ['XLS', 'g'], xls: ['XLS', 'g'], ods: ['XLS', 'g'],
    csv: ['CSV', 'g'], docx: ['DOC', 'b'], pptx: ['PPT', 'o'], pptm: ['PPT', 'o'], ppsx: ['PPT', 'o'], potx: ['PPT', 'o'], glb: ['3D', 'o'], gltf: ['3D', 'o'], obj: ['3D', 'o'], stl: ['3D', 'o'], fbx: ['3D', 'o'], ply: ['3D', 'o'],
    dockerfile: ['D', 'b'], env: ['ENV', 'y'], gitignore: ['G', 'o'], sln: ['SLN', 'p'],
  };
  const badge = (path) => {
    const n = nameOf(path).toLowerCase();
    const [t, c] = BADGE[n.startsWith('.env') ? 'env' : extOf(n)] || [(extOf(n).slice(0, 2) || '·').toUpperCase(), 's'];
    return el('span.fi.' + c, { 'aria-hidden': 'true' }, t);
  };
  // What the viewer frame shows. The first kind opens there at once; the second is text and has a preview.
  const SEEN = new Set(['xlsx', 'xlsm', 'xls', 'ods', 'docx', 'pptx', 'pptm', 'ppsx', 'potx', 'pdf', 'png', 'jpg', 'jpeg', 'gif', 'webp', 'bmp', 'ico', 'avif', 'glb', 'gltf', 'obj', 'stl', 'fbx', 'ply']);
  const PREVIEW = new Set(['html', 'htm', 'md', 'markdown', 'csv', 'svg']);

  // ---- our own small line icons, 24 units square ----
  const ICONS = {
    files: 'M6 3h8l4 4v14H6z|M14 3v4h4',
    find: 'M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14z|M20 20l-4-4',
    scm: 'M6 3v12|M18 9a3 3 0 1 0 0-6 3 3 0 0 0 0 6z|M6 21a3 3 0 1 0 0-6 3 3 0 0 0 0 6z|M18 9a9 9 0 0 1-9 9',
    history: 'M12 21a9 9 0 1 0-9-9|M3 12l-1.5-2|M3 12l2.2-1.4|M12 7v5l3 2',
    tasks: 'M10 6h10|M10 12h10|M10 18h10|M4 6l1.5 1.5L8 5|M4 12l1.5 1.5L8 11|M4 18l1.5 1.5L8 17',
    menu: 'M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6z|M12 2v3|M12 19v3|M2 12h3|M19 12h3|M4.9 4.9l2.1 2.1|M17 17l2.1 2.1|M4.9 19.1L7 17|M17 7l2.1-2.1',
    newfile: 'M6 3h8l4 4v14H6z|M12 11v6|M9 14h6',
    newdir: 'M3 6h6l2 2h10v11H3z|M12 11v5|M9.5 13.5h5',
    again: 'M20 11a8 8 0 1 0-2.3 5.7|M20 5v6h-6',
    fold: 'M5 12h14|M8 6l4 3 4-3|M8 18l4-3 4 3',
    right: 'M9 6l6 6-6 6', down: 'M6 9l6 6 6-6',
    split: 'M4 4h16v16H4z|M12 4v16',
    replace: 'M4 7h11l-3-3|M20 17H9l3 3',
    filter: 'M4 5h16l-6 8v6l-4-2v-4z',
    compare: 'M7 4v16|M17 4v16|M3 8l4-4 4 4|M13 16l4 4 4-4',
    close: 'M6 6l12 12|M18 6L6 18',
    aa: 'M3 18l5-12 5 12|M5 14h6|M15 13a3 3 0 1 0 6 0v5|M21 15a3 3 0 0 1-6 0',
    panel: 'M4 4h16v16H4z|M4 15h16',
  };
  function glyph(name, size = 22) {
    const ns = 'http://www.w3.org/2000/svg', s = document.createElementNS(ns, 'svg');
    for (const [k, v] of [['viewBox', '0 0 24 24'], ['width', size], ['height', size], ['fill', 'none'], ['stroke', 'currentColor'], ['stroke-width', '1.7'], ['stroke-linecap', 'round'], ['stroke-linejoin', 'round'], ['aria-hidden', 'true'], ['focusable', 'false']]) s.setAttribute(k, String(v));
    for (const p of (ICONS[name] || '').split('|')) { const e = document.createElementNS(ns, 'path'); e.setAttribute('d', p); s.append(e); }
    return s;
  }
  /** A small button with an icon, for the heads of the side bar and the panel. */
  const ib = (icon, name, f, more = {}) => el('button.ib', { type: 'button', title: name, 'aria-label': name, onclick: f, ...more }, glyph(icon, 16));

  // ---- what is kept between visits, per repository ----
  const store = () => 'dd-code:' + (K.repo?.name || '');
  let keeping = 0;
  function keep() {
    clearTimeout(keeping);
    keeping = setTimeout(() => {
      if (!K.repo) return;
      localStorage.setItem('dd-code-repo', K.repo.name);
      localStorage.setItem('dd-code-look', JSON.stringify({ side: K.side, panel: K.panel, noside: K.noside, nopanel: K.nopanel, margin: K.margin }));
      localStorage.setItem(store(), JSON.stringify({
        groups: groups.map((g) => ({ tabs: g.tabs.filter((t) => t.kind !== 'preview' && !t.mine).map(saved), active: g.active })), focus: groups.indexOf(focused()),
        view: K.view, open: [...K.open], sid: K.sid, recent: K.recent.slice(0, 15), timeline: K.timeline,
      }));
    }, 300);
  }
  const saved = (t) => ({ kind: t.kind, path: t.path, staged: t.staged, from: t.from, rev: t.rev, base: t.base, hash: t.hash, label: t.label });
  function kept(k = store()) {
    try { return JSON.parse(localStorage.getItem(k) || '{}'); } catch { return {}; }
  }
  Object.assign(K, (({ side, panel, noside, nopanel, margin }) => ({ side: side || 260, panel: panel || 220, noside: !!noside && !narrow(), nopanel: !!nopanel, margin: !!margin }))(kept('dd-code-look')));
  function seen(path) {
    K.recent = [path, ...K.recent.filter((p) => p !== path)].slice(0, 15);
    keep();
  }


  // ---- the editor: Monaco when its files are there, else a plain text box and a diff drawn here ----
  let M = null, loading = null;
  const dark = matchMedia('(prefers-color-scheme: dark)');
  /** Monaco in the colours of the page, read from the page's own variables. */
  function theme() {
    if (!M) return;
    const css = getComputedStyle(document.documentElement), v = (n) => css.getPropertyValue(n).trim();
    const name = dark.matches ? 'rsp-dark' : 'rsp-light';
    try {
      M.editor.defineTheme(name, { base: dark.matches ? 'vs-dark' : 'vs', inherit: true, rules: [], colors: {
        'editor.background': v('--bg'), 'editorGutter.background': v('--bg'), 'minimap.background': v('--bg'), 'editorStickyScroll.background': v('--bg'),
        'editor.lineHighlightBackground': v('--code'), 'editor.lineHighlightBorder': v('--code'), 'editorWidget.background': v('--card'),
        'editorLineNumber.foreground': v('--soft') + '99', 'editorLineNumber.activeForeground': v('--ink'),
      } });
      M.editor.setTheme(name);
    } catch { M.editor.setTheme(dark.matches ? 'vs-dark' : 'vs'); }
  }
  dark.addEventListener('change', theme);
  function monaco() {
    loading ||= new Promise((done) => {
      if (window.monaco) return done(window.monaco);
      // Only the plain editor worker is there; languages that want their own simply go without.
      window.MonacoEnvironment = { getWorker: () => new Worker(base + 'vendor/editor.worker.js') };
      document.head.append(el('link', { rel: 'stylesheet', href: base + 'vendor/monaco.css' }));
      const s = el('script', { src: base + 'vendor/monaco.js' });
      s.addEventListener('load', () => done(window.monaco || null));
      s.addEventListener('error', () => done(null));
      setTimeout(() => done(window.monaco || null), 30000);
      document.head.append(s);
    }).then((m) => { M = m?.editor ? m : null; theme(); return M; });
    return loading;
  }

  const BASE = { automaticLayout: true, fontSize: 13, scrollBeyondLastLine: false, fixedOverflowWidgets: true, mouseWheelZoom: true, ariaLabel: 'Trình soạn thảo', renderLineHighlight: 'all', smoothScrolling: true };
  const FULL = { minimap: { enabled: true, renderCharacters: false }, folding: true, showFoldingControls: 'mouseover', bracketPairColorization: { enabled: true }, guides: { bracketPairs: 'active', indentation: true },
    stickyScroll: { enabled: true }, renderWhitespace: 'selection', occurrencesHighlight: 'singleFile', matchBrackets: 'always', links: true };
  const LIGHT = { minimap: { enabled: false }, folding: false, bracketPairColorization: { enabled: false }, guides: { bracketPairs: false, indentation: false },
    stickyScroll: { enabled: false }, renderWhitespace: 'none', occurrencesHighlight: 'off', matchBrackets: 'never', links: false };
  /** Heavy parts only for files of a usual size, and the minimap only where there is room. */
  function fit(g, heavy, ro) {
    g.ed.updateOptions({ ...(heavy ? FULL : LIGHT), readOnly: !!ro, minimap: { enabled: heavy && !narrow(), renderCharacters: false } });
    G.margin(g);
  }
  const owner = new WeakMap();

  function editorOf(g) {
    if (g.ed) return g.ed;
    const e = g.ed = M.editor.create(g.edBox, { ...BASE, ...FULL });
    e.onDidChangeCursorPosition((ev) => { if (focused() === g) { K.pos = ev.position; drawStatus(); } G.cursor(g); });
    e.onDidFocusEditorText(() => focusGroup(g, true));
    e.onDidChangeModelContent(() => { const d = owner.get(e.getModel()); if (d) dirty(d, d.model.getAlternativeVersionId() !== d.clean); G.cursor(g); });
    G.attach(g, e);
    return e;
  }
  function twinOf(g) {
    g.twin ||= M.editor.createDiffEditor(g.twinBox, { ...BASE, readOnly: true, originalEditable: false, renderSideBySide: !narrow(), minimap: { enabled: false },
      hideUnchangedRegions: { enabled: true }, renderOverviewRuler: true, ignoreTrimWhitespace: false });
    return g.twin;
  }
  addEventListener('resize', () => {
    for (const g of groups) {
      g.twin?.updateOptions({ renderSideBySide: !narrow() });
      const t = tabOf(g), d = t?.kind === 'file' ? docs.get(t.path) : null;
      if (g.ed && d?.model) g.ed.updateOptions({ minimap: { enabled: !d.large && !narrow(), renderCharacters: false } });
      if (t && !M && t.pair) show(g, true);
    }
  });

  // ---- documents: one per open file, whatever number of tabs show it ----
  function docOf(path) {
    let d = docs.get(path);
    if (!d) { d = { path, used: 0, state: 'cold' }; docs.set(path, d); }
    d.used = Date.now();
    return d;
  }
  const textOf = (d) => d.model ? d.model.getValue() : d.text ?? '';
  function dirty(d, on) {
    if (d.dirty === on) return;
    d.dirty = on;
    for (const g of groups) if (g.tabs.some((t) => t.kind === 'file' && t.path === d.path)) drawTabs(g);
  }

  /** Puts a document's text in, from a read of the file. Its own edits are gone then. */
  function fill(d, v) {
    Object.assign(d, { stamp: v.stamp, eol: v.eol, bom: !!v.bom, size: v.size || 0, mtime: v.mtime || 0, outside: false, why: '' });
    d.state = v.secret ? 'secret' : v.big ? 'big' : v.binary ? 'binary' : '';
    d.large = d.size > BIG;
    if (d.state) return;
    const text = v.text.replace(/\r\n/g, '\n');
    d.saved = text;
    if (M) {
      if (!d.model) { d.model = M.editor.createModel(text, d.large ? 'plaintext' : lang(d.path)[0]); owner.set(d.model, d); }
      // Pushed as an edit, so the cursor stays and undo still works.
      else if (d.model.getValue() !== text) d.model.pushEditOperations([], [{ range: d.model.getFullModelRange(), text }], () => null);
      d.clean = d.model.getAlternativeVersionId();
    } else {
      d.text = text;
      if (d.area) d.area.value = text;
    }
    d.dirty = false;
    G.forget(d.path);
  }

  /** Reads a document. False when a newer read overtook this one. */
  async function load(d) {
    let why = '';
    const v = await lane('read:' + d.path, () => desk('desk_read', { path: d.path, sure: !!d.sure, large: !!d.wantLarge })).catch((e) => { why = e.message; return undefined; });
    if (v === null) return false;
    await monaco();
    if (!v) { d.state = 'gone'; d.why = why; return true; }
    fill(d, v);
    trim();
    return true;
  }

  /** Keeps models of the files looked at last; others give theirs back and are read again when shown. */
  function trim() {
    const shown = new Set(groups.map((g) => g.ed?.getModel()).filter(Boolean));
    const live = [...docs.values()].filter((d) => d.model).sort((a, b) => b.used - a.used);
    for (const d of live.slice(MODELS)) {
      if (d.dirty || shown.has(d.model)) continue;
      d.model.dispose(); d.model = null; d.state = 'cold';
    }
    const used = (p) => groups.some((g) => g.tabs.some((t) => t.kind === 'file' && t.path === p));
    for (const [p, d] of docs) if (!d.model && !used(p)) docs.delete(p);
  }


  // ---- the diff, drawn here when Monaco is missing ----
  function steps(a, b) {
    const A = a.split('\n'), B = b.split('\n');
    let p = 0;
    while (p < A.length && p < B.length && A[p] === B[p]) p++;
    let s = 0;
    while (s < A.length - p && s < B.length - p && A[A.length - 1 - s] === B[B.length - 1 - s]) s++;
    const x = A.slice(p, A.length - s), y = B.slice(p, B.length - s), n = x.length, m = y.length;
    const out = [];
    for (let k = 0; k < p; k++) out.push([' ', k, k]);
    if (n * m <= 4e6) {
      const w = m + 1, L = new Uint32Array((n + 1) * w);
      for (let i = n - 1; i >= 0; i--) for (let j = m - 1; j >= 0; j--) L[i * w + j] = x[i] === y[j] ? L[(i + 1) * w + j + 1] + 1 : Math.max(L[(i + 1) * w + j], L[i * w + j + 1]);
      let i = 0, j = 0;
      while (i < n && j < m) {
        if (x[i] === y[j]) out.push([' ', p + i++, p + j++]);
        else if (L[(i + 1) * w + j] >= L[i * w + j + 1]) out.push(['-', p + i++, null]);
        else out.push(['+', null, p + j++]);
      }
      while (i < n) out.push(['-', p + i++, null]);
      while (j < m) out.push(['+', null, p + j++]);
    } else {
      x.forEach((_, i) => out.push(['-', p + i, null]));
      y.forEach((_, j) => out.push(['+', null, p + j]));
    }
    for (let k = 0; k < s; k++) out.push([' ', A.length - s + k, B.length - s + k]);
    return { A, B, out };
  }
  function drawn(a, b) {
    const { A, B, out } = steps(a.replace(/\r\n/g, '\n'), b.replace(/\r\n/g, '\n'));
    const side = !narrow(), rows = [];
    const num = (n) => el('td.n', null, n == null ? '' : String(n + 1));
    const cell = (kind, s) => el('td.t' + (kind === '-' ? '.del' : kind === '+' ? '.add' : ''), null, s ?? '');
    // Long runs that did not change are shortened, as in any diff.
    const plain = [];
    out.forEach((o, i) => { plain[i] = o[0] === ' ' && out.slice(Math.max(0, i - 3), i + 4).every((x) => x[0] === ' '); });
    for (let i = 0; i < out.length; i++) {
      if (plain[i]) {
        let k = i;
        while (k < out.length && plain[k]) k++;
        if (k - i > 1) { rows.push(el('tr.gap', null, el('td', { colSpan: side ? 4 : 3 }, `… ${k - i} dòng giống nhau`))); i = k - 1; continue; }
      }
      const [kind, ai, bi] = out[i];
      if (!side) { rows.push(el('tr', null, num(ai), num(bi), cell(kind, (kind === '+' ? '+ ' : kind === '-' ? '- ' : '  ') + (kind === '+' ? B[bi] : A[ai])))); continue; }
      if (kind === ' ') { rows.push(el('tr', null, num(ai), cell(' ', A[ai]), num(bi), cell(' ', B[bi]))); continue; }
      // A block of removed lines is set beside the added lines that follow it.
      let k = i;
      const gone = [], came = [];
      while (k < out.length && out[k][0] === '-') gone.push(out[k++][1]);
      while (k < out.length && out[k][0] === '+') came.push(out[k++][2]);
      for (let r = 0; r < Math.max(gone.length, came.length); r++) {
        const a1 = gone[r], b1 = came[r];
        rows.push(el('tr', null, num(a1), a1 == null ? el('td.t.none') : cell('-', A[a1]), num(b1), b1 == null ? el('td.t.none') : cell('+', B[b1])));
      }
      i = k - 1;
    }
    return el('div.diff', { tabIndex: 0, 'aria-label': 'Khác biệt' }, el('table', null, el('tbody', null, rows)));
  }

  // ---- editor groups: one, or two side by side (Ctrl+\) ----
  let groups = [], focusAt = 0, drag = null;
  const groupsEl = el('div.groups');
  const focused = () => groups[Math.min(focusAt, groups.length - 1)];
  const tabOf = (g) => g?.tabs.find((t) => t.key === g.active) || null;
  const current = () => tabOf(focused());
  function makeGroup() {
    const g = { tabs: [], active: null, ed: null, twin: null, n: 0, shown: null };
    g.tabsEl = el('div.tabs', { role: 'tablist', 'aria-label': 'File đang mở' });
    g.crumbs = el('nav.crumbs', { 'aria-label': 'Đường dẫn' });
    g.bar = el('div.bar', { role: 'status', hidden: true });
    g.edBox = el('div.mon', { hidden: true });
    g.twinBox = el('div.mon', { hidden: true });
    g.other = el('div.other', { hidden: true });
    g.views = el('div.views', { hidden: true });
    g.box = el('section.group', { 'aria-label': 'Nhóm soạn thảo' }, g.tabsEl, g.crumbs, el('div.ed', null, g.bar, g.edBox, g.twinBox, g.other, g.views));
    g.box.addEventListener('pointerdown', () => focusGroup(g), true);
    g.box.addEventListener('focusin', () => focusGroup(g));
    // Dropped on the empty part of the strip: to the end.
    g.tabsEl.addEventListener('dragover', (e) => { if (drag) e.preventDefault(); });
    g.tabsEl.addEventListener('drop', (e) => { if (!drag) return; e.preventDefault(); moveTab(drag.g, drag.t, g, g.tabs.length); });
    return g;
  }
  function drawGroups() {
    put(groupsEl, groups.map((g) => g.box));
    groupsEl.classList.toggle('two', groups.length > 1);
    for (const g of groups) g.box.classList.toggle('focus', g === focused());
    groups[1]?.box.setAttribute('aria-label', 'Nhóm soạn thảo bên phải');
  }
  function focusGroup(g) {
    const i = groups.indexOf(g);
    if (i < 0 || i === focusAt) return;
    focusAt = i;
    for (const x of groups) x.box.classList.toggle('focus', x === g);
    const t = tabOf(g);
    K.pos = t && g.ed && g.shown === t && (t.kind === 'file' || t.kind === 'at') ? g.ed.getPosition() : null;
    title(); drawStatus(); G.follow();
  }
  async function split() {
    const t = current();
    if (groups.length > 1) { const o = groups[1 - focusAt]; focusGroup(o); (o.shown && o.ed && !o.edBox.hidden ? o.ed : o.tabsEl.querySelector('[aria-selected=true]'))?.focus(); return; }
    const g = makeGroup();
    groups.push(g);
    drawGroups();
    if (t && t.kind !== 'preview' && !t.mine) await openTab(saved(t), { g }); else { focusGroup(g); show(g); }
  }
  function unsplit(g) {
    const i = groups.indexOf(g);
    if (i < 0 || groups.length < 2) return;
    for (const t of g.tabs) drop(t);
    g.ed?.dispose(); g.twin?.dispose();
    groups.splice(i, 1);
    focusAt = 0;
    drawGroups(); title(); drawStatus(); keep();
  }

  // ---- tabs ----
  const keyOf = (d) => ({
    file: () => 'f:' + d.path, diff: () => `d:${d.mine ? 'm' : d.staged ? 's' : 'o'}:${d.path}`, rev: () => `r:${d.base || ''}:${d.rev}:${d.path}`,
    at: () => `a:${d.hash}:${d.path}`, view: () => 'v:' + d.path, preview: () => 'p:' + d.path,
  }[d.kind] || (() => d.kind))();
  function tabName(t) {
    const n = nameOf(t.path);
    if (t.kind === 'diff') return [n, t.mine ? 'so với bản trên máy' : t.staged ? 'đã stage' : 'thay đổi'];
    if (t.kind === 'rev') return [n, t.label || (t.base ? short(t.base) + ' ↔ ' : '') + short(t.rev)];
    if (t.kind === 'at') return [n, short(t.hash)];
    if (t.kind === 'view') return [n, 'xem'];
    if (t.kind === 'preview') return [n, 'xem trước khi thay'];
    return [n, ''];
  }
  function title() {
    const t = current(), d = t?.kind === 'file' ? docs.get(t.path) : null;
    document.title = (d?.dirty ? '● ' : '') + (t ? nameOf(t.path) + ' · ' : '') + 'Code · RSP';
  }
  function drawTabs(g) {
    const one = (t) => {
      const on = t.key === g.active, d = t.kind === 'file' ? docs.get(t.path) : null, unsaved = !!d?.dirty;
      const [name, desc] = tabName(t);
      const b = el('button.tab' + (t.kind !== 'file' ? '.ro' : ''), {
        type: 'button', role: 'tab', 'aria-selected': String(on), tabIndex: on ? 0 : -1, title: t.path + (desc ? ' · ' + desc : ''), 'data-k': t.key,
        onclick: () => pick(g, t), onkeydown: (e) => tabKeys(e, g, t),
      }, badge(t.path), el('span.nm', null, name), desc ? el('span.desc', null, desc) : null);
      const x = el('button.x' + (unsaved ? '.dirty' : ''), { type: 'button', title: (unsaved ? 'Chưa lưu. ' : '') + 'Đóng (Ctrl+W)', 'aria-label': (unsaved ? 'Chưa lưu. ' : '') + 'Đóng ' + name, tabIndex: -1,
        onclick: (e) => { e.stopPropagation(); close(g, t); } }, el('span', { 'aria-hidden': 'true' }, '×'));
      const w = el('div.tabwrap' + (on ? '.on' : ''), {
        draggable: true,
        onauxclick: (e) => { if (e.button === 1) { e.preventDefault(); close(g, t); } },
        onmousedown: (e) => { if (e.button === 1) e.preventDefault(); },
        ondragstart: (e) => { drag = { g, t }; e.dataTransfer.effectAllowed = 'move'; e.dataTransfer.setData('text/plain', t.path); w.classList.add('drag-me'); },
        ondragend: () => { drag = null; w.classList.remove('drag-me'); },
        ondragover: (e) => { if (!drag) return; e.preventDefault(); e.stopPropagation(); w.classList.add('over'); },
        ondragleave: () => w.classList.remove('over'),
        ondrop: (e) => { if (!drag) return; e.preventDefault(); e.stopPropagation(); w.classList.remove('over'); moveTab(drag.g, drag.t, g, g.tabs.indexOf(t)); },
      }, b, x);
      return w;
    };
    put(g.tabsEl, g.tabs.map(one));
    g.tabsEl.querySelector('.tabwrap.on')?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    if (g === focused()) title();
    drawCrumbs(g);
  }
  function tabKeys(e, g, t) {
    const i = g.tabs.indexOf(t);
    if ((e.key === 'ArrowLeft' || e.key === 'ArrowRight') && !e.ctrlKey) {
      e.preventDefault();
      const n = g.tabs[(i + (e.key === 'ArrowLeft' ? -1 : 1) + g.tabs.length) % g.tabs.length];
      pick(g, n, true);
      g.tabsEl.querySelector(`[data-k="${CSS.escape(n.key)}"]`)?.focus();
    } else if ((e.key === 'PageUp' || e.key === 'PageDown') && e.ctrlKey && e.shiftKey) {
      e.preventDefault();
      moveTab(g, t, g, Math.max(0, i + (e.key === 'PageUp' ? -1 : 2)));
      g.tabsEl.querySelector(`[data-k="${CSS.escape(t.key)}"]`)?.focus();
    } else if (e.key === 'Delete') { e.preventDefault(); close(g, t); }
  }
  /** A tab to another place in its strip, or to the other group. */
  function moveTab(from, t, to, at) {
    const i = from.tabs.indexOf(t);
    if (i < 0) return;
    if (from === to) {
      from.tabs.splice(i, 1);
      from.tabs.splice(Math.min(at > i ? at - 1 : at, from.tabs.length), 0, t);
      drawTabs(from); keep();
      return;
    }
    from.tabs.splice(i, 1);
    if (from.active === t.key) from.active = from.tabs[Math.min(i, from.tabs.length - 1)]?.key ?? null;
    const there = to.tabs.find((x) => x.key === t.key);
    if (there) drop(t); else { if (t.frame) { t.frame.remove(); t.frame = null; t.cold = true; } to.tabs.splice(Math.min(at, to.tabs.length), 0, t); }
    to.active = t.key;
    if (!from.tabs.length && groups.length > 1) unsplit(from); else { drawTabs(from); show(from, true); }
    focusGroup(to); drawTabs(to); show(to); keep();
  }

  // ---- breadcrumbs: the folders of the file, each one shown in the explorer when clicked ----
  function drawCrumbs(g) {
    const t = tabOf(g);
    if (!t) return put(g.crumbs);
    const parts = t.path.split('/'), kids = [];
    parts.forEach((p, i) => {
      if (i) kids.push(el('span.sep', { 'aria-hidden': 'true' }, '›'));
      const at = parts.slice(0, i + 1).join('/'), last = i === parts.length - 1;
      kids.push(el('button' + (last ? '.last' : ''), { type: 'button', title: last ? 'Hiện trong cây file' : 'Mở thư mục ' + at, onclick: () => reveal(at) }, p));
    });
    if (t.kind === 'rev' || t.kind === 'at') kids.push(el('span.rev', null, tabName(t)[1]));
    if (t.kind === 'file' && PREVIEW.has(extOf(t.path))) kids.push(el('span.grow'), el('button', { type: 'button', title: 'Xem trước ' + nameOf(t.path), onclick: () => openView(t.path) }, 'Xem trước'));
    put(g.crumbs, kids);
  }


  // ---- opening: a tab is made at once, next to the one open, and filled when it is first looked at ----
  async function openTab(desc, o = {}) {
    const g = o.g || focused(), k = keyOf(desc);
    let t = g.tabs.find((x) => x.key === k);
    if (!t) {
      t = { ...desc, key: k, cold: true };
      const at = g.tabs.findIndex((x) => x.key === g.active);
      g.tabs.splice(at < 0 ? g.tabs.length : at + 1, 0, t);
    } else if (o.fresh) Object.assign(t, desc, { cold: true });
    g.active = k;
    focusGroup(g);
    drawTabs(g);
    if (desc.kind === 'file') seen(desc.path);
    await show(g, o.quiet);
    if (o.line && tabOf(g) === t) goLine(g, o.line);
    keep();
    return t;
  }
  const openFile = (path, line) => SEEN.has(extOf(path)) ? openView(path) : openTab({ kind: 'file', path }, { line });
  const openDiff = (path, staged, from) => openTab({ kind: 'diff', path, staged: !!staged, from: from || '' }, { fresh: true });
  /** A file in one commit against its parent, or between two commits. */
  const openRev = (d) => openTab({ kind: 'rev', path: d.path, from: d.from || '', rev: d.rev, base: d.base || '', label: d.label || '' });
  const openAt = (hash, path) => openTab({ kind: 'at', hash, path });
  const openView = (path) => openTab({ kind: 'view', path });
  function pick(g, t, quiet) {
    g.active = t.key;
    focusGroup(g);
    drawTabs(g);
    show(g, quiet);
    keep();
  }

  /** Two models side by side for a tab, made or filled again. */
  function pair(t, old, now) {
    t.old = old; t.new = now;
    if (!M || t.state) return;
    const l = lang(t.path)[0];
    if (t.pair) { t.pair.original.setValue(old); t.pair.modified.setValue(now); }
    else t.pair = { original: M.editor.createModel(old, l), modified: M.editor.createModel(now, l) };
  }
  const stateOf = (v) => !v ? 'gone' : v.secret ? 'secret' : v.big ? 'big' : v.binary ? 'binary' : v.gone ? 'none' : '';

  /** Fills a tab from the computer. False when this was overtaken by a newer question for the same tab. */
  async function fetchTab(t) {
    const ask = (what, v) => lane('tab:' + t.key, () => desk(what, v)).catch((e) => { t.why = e.message; return undefined; });
    if (t.kind === 'file') {
      const d = docOf(t.path);
      if (d.state === 'cold' || (M && !d.model && !d.state)) { if (!await load(d)) return false; } else fresh(d);
    } else if (t.kind === 'preview' || t.mine) {
      await monaco();
      t.state = '';
      pair(t, t.old, t.new);
    } else if (t.kind === 'diff') {
      const v = await ask('desk_diff', { path: t.path, staged: !!t.staged, from: t.from || '', sure: !!t.sure });
      if (v === null) return false;
      await monaco();
      t.state = stateOf(v);
      pair(t, v?.old ?? '', v?.new ?? '');
    } else if (t.kind === 'rev') {
      const v = await ask('desk_diff', { path: t.path, from: t.from || '', rev: t.rev, base: t.base || '', sure: !!t.sure });
      if (v === null) return false;
      await monaco();
      t.state = stateOf(v);
      pair(t, v?.old ?? '', v?.new ?? '');
    } else if (t.kind === 'at') {
      const v = await ask('desk_file_at', { hash: t.hash, path: t.path, sure: !!t.sure });
      if (v === null) return false;
      await monaco();
      t.state = stateOf(v);
      t.text = v?.text ?? '';
      if (M && !t.state) { t.model?.dispose(); t.model = M.editor.createModel(t.text, lang(t.path)[0]); }
    } else if (t.kind === 'preview') {
      await monaco();
      pair(t, t.old, t.new);
    }
    t.cold = false;
    return true;
  }

  /** Shows the open tab of a group. A tab not filled yet is filled first; for a moment its place stays as it is. */
  async function show(g, quiet) {
    const t = tabOf(g), n = ++g.n;
    remember(g);
    drawCrumbs(g);
    // A file whose model was given back is read again, as is a tab never filled.
    if (t && t.kind !== 'view' && (t.cold || (t.kind === 'file' && docOf(t.path).state === 'cold'))) {
      const veil = setTimeout(() => { if (n === g.n) placeholder(g); }, 120);
      const ok = await fetchTab(t);
      clearTimeout(veil);
      if (!ok || n !== g.n || tabOf(g) !== t) return;
    }
    paint(g, t, quiet);
  }
  function placeholder(g) {
    for (const x of [g.edBox, g.twinBox, g.views]) x.hidden = true;
    g.other.hidden = false;
    put(g.other, el('div.empty', { 'aria-busy': 'true' }, el('p.soft', null, 'Đang mở…')));
  }
  function remember(g) {
    const t = g.shown;
    if (t && g.ed && !g.edBox.hidden && g.tabs.includes(t)) t.view = g.ed.saveViewState();
  }
  const btn = (name, f, more = '') => el('button.btn' + more, { type: 'button', onclick: f }, name);
  const bar = (g, kids) => { g.bar.hidden = false; g.bar.append(...kids.flat().filter(Boolean)); };

  function paint(g, t, quiet) {
    for (const x of [g.edBox, g.twinBox, g.other, g.views]) x.hidden = true;
    put(g.bar);
    g.bar.hidden = true;
    g.shown = t;
    if (!t) {
      g.other.hidden = false;
      put(g.other, welcome());
      if (g === focused()) { K.pos = null; drawStatus(); }
      return G.cursor(g);
    }
    const d = t.kind === 'file' ? docOf(t.path) : null, state = d ? d.state : t.state;
    if (d?.outside) bar(g, [el('span', null, 'File vừa đổi ở ngoài.'), btn('Tải bản mới', () => outside(g, d, 'take')), btn('Giữ bản của tôi', () => outside(g, d, 'mine')), btn('So sánh', () => outside(g, d, 'look'))]);
    if (d?.large && !state) bar(g, [el('span', null, `File lớn (${sizeOf(d.size)}): chỉ đọc, không có minimap, gập dòng và blame.`)]);
    if (t.kind === 'rev' && !state) bar(g, [el('span.soft', null, t.label || `Commit ${short(t.rev)}${t.base ? ' so với ' + short(t.base) : ''}`), btn('Mở file ở bản này', () => openAt(t.rev, t.path)), btn('Mở bản trên máy', () => openFile(t.path))]);
    if (t.kind === 'at' && !state) bar(g, [el('span.soft', null, `Bản ở commit ${short(t.hash)}, chỉ đọc.`), btn('Mở bản trên máy', () => openFile(t.path))]);
    if (t.kind === 'preview') bar(g, [el('span', null, `Thay ${t.count} chỗ trong file này.`), btn('Thay', () => replaceIn(t.path, g, t), '.go'), btn('Thôi', () => close(g, t))]);
    if (state) {
      g.other.hidden = false;
      put(g.other, message(g, t, d, state));
    } else if (t.kind === 'view') {
      g.views.hidden = false;
      viewIn(g, t);
    } else if ((t.kind === 'file' || t.kind === 'at') && M) {
      g.edBox.hidden = false;
      const e = editorOf(g), model = d ? d.model : t.model;
      if (e.getModel() !== model) { e.setModel(model); if (t.view) e.restoreViewState(t.view); }
      fit(g, !(d?.large), t.kind === 'at' || d?.large);
      if (!quiet) requestAnimationFrame(() => e.focus());
    } else if (t.kind === 'file') {
      if (!d.area) {
        d.area = el('textarea.plain', { value: d.text ?? '', spellcheck: false, wrap: 'off', 'aria-label': 'Nội dung ' + t.path });
        d.area.addEventListener('input', () => { d.text = d.area.value; dirty(d, d.text !== d.saved); });
        for (const ev of ['keyup', 'click', 'select']) d.area.addEventListener(ev, () => { K.pos = posOf(d.area); drawStatus(); });
      }
      g.other.hidden = false;
      put(g.other, d.area);
      if (!quiet) requestAnimationFrame(() => d.area.focus());
    } else if (t.kind === 'at') {
      g.other.hidden = false;
      put(g.other, el('textarea.plain', { value: t.text, readOnly: true, wrap: 'off', 'aria-label': 'Nội dung ' + t.path }));
    } else if (M) {
      g.twinBox.hidden = false;
      twinOf(g).setModel(t.pair);
    } else {
      g.other.hidden = false;
      put(g.other, drawn(t.old, t.new));
    }
    if (g === focused()) { K.pos = g.ed && !g.edBox.hidden ? g.ed.getPosition() : K.pos; drawStatus(); }
    G.cursor(g);
  }
  const posOf = (a) => { const before = a.value.slice(0, a.selectionStart); return { lineNumber: before.split('\n').length, column: before.length - before.lastIndexOf('\n') }; };

  function message(g, t, d, state) {
    const who = d || t;
    const again = () => { who.sure = true; t.cold = true; if (d) d.state = 'cold'; show(g); };
    const words = {
      secret: ['File này có thể chứa mật khẩu hay khoá bí mật nên chưa mở.', btn('Vẫn mở', again)],
      big: d && !d.wantLarge ? [`File lớn hơn 2 MB (${sizeOf(d.size || 0)}).`, btn('Vẫn mở, chỉ đọc', () => { d.wantLarge = true; again(); })]
        : [t.kind === 'file' ? 'File lớn hơn 8 MB nên không mở ở đây.' : 'File lớn hơn 2 MB nên không so sánh ở đây.'],
      binary: ['File này không phải văn bản.', t.kind === 'file' ? btn('Thử xem bằng trình xem', () => openView(t.path)) : null],
      none: ['Ở bản này không có file này.'],
      gone: [who.why || 'Chưa mở được file này.', btn('Thử lại', () => { t.cold = true; if (d) d.state = 'cold'; show(g); })],
    }[state] || [''];
    return el('div.empty', null, el('p', null, words[0]), words[1] || null);
  }

  /** The file changed on disk while it has edits of the owner here. */
  async function outside(g, d, how) {
    const v = await try_('desk_read', { path: d.path, sure: true, large: !!d.wantLarge });
    if (!v || v.text == null) return;
    if (how === 'take') fill(d, v);
    if (how === 'mine') { d.stamp = v.stamp; d.mtime = v.mtime; d.size = v.size; d.outside = false; }
    if (how === 'look') return openTab({ kind: 'diff', path: d.path, mine: true, old: v.text.replace(/\r\n/g, '\n'), new: textOf(d) }, { g, fresh: true });
    for (const x of groups) { drawTabs(x); if (tabOf(x)?.path === d.path) show(x, true); }
  }

  async function save(t) {
    const d = t?.kind === 'file' ? docs.get(t.path) : null;
    if (!d || d.state || d.large) return;
    const text = textOf(d), version = d.model?.getAlternativeVersionId();
    const r = await try_('desk_write', { path: d.path, text, stamp: d.stamp }, 60000);
    if (!r) return;
    if (r.changed) { d.outside = true; for (const g of groups) if (tabOf(g)?.path === d.path) show(g, true); return toast('Chưa lưu: file vừa đổi ở ngoài'); }
    d.stamp = r.stamp; d.saved = text; d.outside = false; d.mtime = 0;
    if (d.model) { d.clean = version; dirty(d, d.model.getAlternativeVersionId() !== version); } else dirty(d, d.text !== text);
    G.forget(d.path);
    for (const g of groups) if (tabOf(g)?.path === d.path) { drawTabs(g); show(g, true); }
    title();
    changes();
  }

  function goLine(g, line, col = 1) {
    const t = tabOf(g), d = t?.kind === 'file' ? docs.get(t.path) : null;
    if (g.ed && !g.edBox.hidden) {
      g.ed.revealLineInCenter(line);
      g.ed.setPosition({ lineNumber: line, column: col });
      g.ed.focus();
    } else if (d?.area) {
      const at = d.area.value.split('\n').slice(0, line - 1).reduce((n, l) => n + l.length + 1, 0);
      d.area.focus();
      d.area.setSelectionRange(at, at);
    }
  }

  /** A file kept here may have changed on disk: its size and time tell, before anything is read again. */
  async function fresh(d) {
    if (!d.model && d.text == null) return;
    const v = await lane('stat:' + d.path, () => desk('desk_stat', { paths: [d.path] })).catch(() => null);
    const s = v?.[0];
    if (!s || s.gone || (s.size === d.size && s.mtime === d.mtime)) return;
    await reread(d);
  }
  async function reread(d) {
    const v = await lane('read:' + d.path, () => desk('desk_read', { path: d.path, sure: true, large: !!d.wantLarge })).catch(() => null);
    if (!v || v.text == null) return;
    if (v.stamp === d.stamp) { d.mtime = v.mtime; d.size = v.size; return; }
    // Without own edits it simply follows the file; with them the owner chooses.
    if (d.dirty) { d.outside = true; d.mtime = v.mtime; d.size = v.size; } else fill(d, v);
    for (const g of groups) if (tabOf(g)?.kind === 'file' && tabOf(g).path === d.path) show(g, true);
  }

  // ---- files that are not text: the viewer page shows them, in a frame that can reach nothing ----
  function viewIn(g, t) {
    if (!t.frame) {
      const f = document.createElement('iframe');
      // Set before the address, so the page never runs without its sandbox.
      f.setAttribute('sandbox', 'allow-scripts');
      f.title = 'Xem ' + nameOf(t.path);
      f.src = base + 'view';
      Object.assign(t, { frame: f, veil: el('div.veil', { role: 'status' }), ready: false, sent: false, done: false, bytes: null });
      veil(t, 'Đang mở…');
      clearTimeout(t.wait);
      t.wait = setTimeout(() => { if (t.frame === f && !t.ready) failView(t, 'Trình xem chưa chạy được.'); }, 15000);
      fetchBytes(t);
    }
    for (const x of g.views.children) x.hidden = x !== t.frame && x !== t.veil;
    if (t.frame.parentNode !== g.views) g.views.append(t.frame);
    if (t.veil.parentNode !== g.views) g.views.append(t.veil);
    t.frame.hidden = false;
    t.veil.hidden = t.done;
  }
  const veil = (t, words, ...kids) => { put(t.veil, el('p', null, words), kids.length ? el('div.row', null, kids) : null); t.veil.hidden = false; };
  async function fetchBytes(t) {
    const f = t.frame;
    let buf = null, at = 0, size = 0, name = nameOf(t.path);
    try {
      for (;;) {
        const v = await desk('desk_bytes', { path: t.path, at }, 60000);
        if (t.frame !== f) return;
        if (!buf) { size = v.size; name = v.name || name; buf = new Uint8Array(size); }
        if (v.size !== size) throw new Error('File vừa đổi, bạn thử lại nhé.');
        const part = raw(v.data || '');
        buf.set(part, at);
        at += part.length;
        if (!t.done) veil(t, size > 3145728 ? `Đang tải ${Math.floor(at * 100 / size)}%` : 'Đang mở…');
        if (!v.more || !part.length) break;
      }
      t.bytes = { name, size, buf: buf.buffer };
      sendView(t);
    } catch (e) {
      if (t.frame === f && !e.stale) failView(t, e.message);
    }
  }
  function sendView(t) {
    if (!t.ready || !t.bytes || t.sent || !t.frame?.contentWindow) return;
    const { name, size, buf } = t.bytes;
    // The frame has no origin of its own, so it can only be reached with "*"; what it may answer is checked by source.
    t.frame.contentWindow.postMessage({ rsp: 'show', name, size, bytes: buf, theme: dark.matches ? 'dark' : 'light' }, '*', [buf]);
    t.sent = true;
    t.bytes = null;
  }
  function failView(t, why) {
    t.done = false;
    veil(t, why || 'Không xem được file này.', btn('Thử lại', () => retryView(t)), PREVIEW.has(extOf(t.path)) || !SEEN.has(extOf(t.path)) ? btn('Mở như văn bản', () => openTab({ kind: 'file', path: t.path })) : null);
  }
  function retryView(t) {
    drop(t);
    for (const g of groups) if (tabOf(g) === t) show(g);
  }
  addEventListener('message', (e) => {
    const m = e.data;
    if (!m || typeof m !== 'object' || typeof m.rsp !== 'string') return;
    const t = groups.flatMap((g) => g.tabs).find((x) => x.frame && x.frame.contentWindow === e.source);
    if (!t) return;
    if (m.rsp === 'ready') {
      t.ready = true;
      clearTimeout(t.wait);
      // A second "ready" is a page that started again: what was sent is gone with it.
      if (t.sent) { t.sent = false; t.done = false; fetchBytes(t); } else sendView(t);
    } else if (m.rsp === 'done') {
      t.done = true;
      t.veil.hidden = true;
    } else if (m.rsp === 'fail') failView(t, String(m.why || '').slice(0, 300));
  });

  /** What a tab holds of its own, given back. */
  function drop(t) {
    for (const g of groups) {
      if (t.pair && g.twin?.getModel()?.modified === t.pair.modified) g.twin.setModel(null);
      if (t.model && g.ed?.getModel() === t.model) g.ed.setModel(null);
    }
    if (t.pair) { t.pair.original.dispose(); t.pair.modified.dispose(); t.pair = null; }
    if (t.model) { t.model.dispose(); t.model = null; }
    if (t.frame) { t.frame.remove(); t.veil?.remove(); t.frame = null; clearTimeout(t.wait); }
    t.cold = true;
  }

  async function close(g, t, force) {
    const d = t.kind === 'file' ? docs.get(t.path) : null;
    const last = d && !groups.some((x) => x.tabs.some((y) => y !== t && y.kind === 'file' && y.path === t.path));
    if (last && d.dirty && !force && !await sure('Đóng mà không lưu?', nameOf(t.path) + ' có thay đổi chưa lưu. Đóng thì mất những thay đổi đó.', 'Đóng, không lưu', true)) return false;
    const i = g.tabs.indexOf(t);
    if (i < 0) return true;
    g.tabs.splice(i, 1);
    if (g.shown === t) remember(g);
    drop(t);
    // Edits that were not kept leave with the last tab; a clean file keeps its model a while, for coming back.
    if (last && d.dirty) {
      for (const x of groups) if (x.ed?.getModel() === d.model) x.ed.setModel(null);
      d.model?.dispose();
      docs.delete(d.path);
    }
    if (g.active === t.key) g.active = g.tabs[Math.min(i, g.tabs.length - 1)]?.key ?? null;
    if (!g.tabs.length && groups.length > 1) { unsplit(g); return true; }
    keep(); drawTabs(g); show(g); trim();
    return true;
  }

  // ---- the welcome page, where no file is open ----
  const keysOf = (k) => k.split('+').flatMap((x, i) => [i ? '+' : null, el('kbd', null, x)]);
  function welcome() {
    const keys = [['Ctrl+P', 'Mở file theo tên'], ['Ctrl+Shift+P', 'Mọi lệnh'], ['Ctrl+Shift+F', 'Tìm trong code'], ['Ctrl+Shift+H', 'Tìm và thay'],
      ['Ctrl+Shift+O', 'Tới hàm, lớp trong file'], ['Ctrl+G', 'Tới dòng'], ['Ctrl+B', 'Ẩn hiện thanh bên'], ['Ctrl+\\', 'Chia đôi trình soạn'],
      K.ai ? ['Ctrl+`', 'Ẩn hiện trợ lý'] : null, ['Ctrl+Shift+G', 'Source control']].filter(Boolean);
    const recent = K.recent.slice(0, 10);
    return el('div.hello', null, el('h1', null, K.repo ? K.repo.name : 'Code'), el('div.cols', null,
      el('section.recent', { 'aria-label': 'Mở gần đây' }, el('h2', null, 'Mở gần đây'),
        recent.length ? recent.map((p) => el('button', { type: 'button', title: p, onclick: () => openFile(p) }, badge(p), el('span.nm', null, nameOf(p)), el('span.soft', null, dirOf(p))))
          : el('p.soft', null, K.repo ? 'Chưa mở file nào.' : K.ready ? 'Chọn một repo ở thanh bên.' : 'Đang nối với máy tính…')),
      el('section', null, el('h2', null, 'Phím tắt'), el('div.keys', null, keys.map(([k, w]) => [el('span', null, keysOf(k)), el('span', null, w)])))));
  }


  // ---- windowed lists: only the rows in sight are in the page. One tab stop; the arrows move in the list ----
  const ROW = 22;
  function vlist(o) {
    const box = el('div.vl', { tabIndex: 0, role: o.role || 'listbox', 'aria-label': o.label });
    const pad = el('div.vpad'), layer = el('div.vlayer');
    box.append(pad, layer);
    let raf = 0;
    const api = {
      box, cur: 0, top: 0,
      paint() {
        raf = 0;
        const n = o.count();
        api.cur = Math.max(0, Math.min(api.cur, n - 1));
        pad.style.height = n * ROW + 'px';
        const top = box.scrollTop, seen = box.clientHeight || 600;
        const a = Math.max(0, Math.floor(top / ROW) - 10), b = Math.min(n, Math.ceil((top + seen) / ROW) + 10), rows = [];
        for (let i = a; i < b; i++) {
          const r = o.row(i);
          r.classList.add('vr');
          if (i === api.cur) r.classList.add('cur');
          r.style.top = i * ROW + 'px';
          r.id = o.id + '-' + i;
          r.setAttribute('aria-setsize', String(n));
          r.setAttribute('aria-posinset', String(i + 1));
          r.addEventListener('click', (e) => { api.cur = i; o.pick?.(i, e); });
          rows.push(r);
        }
        layer.replaceChildren(...rows);
        if (n) box.setAttribute('aria-activedescendant', o.id + '-' + api.cur); else box.removeAttribute('aria-activedescendant');
        api.top = top;
        o.after?.(b, n);
      },
      soon() { raf ||= requestAnimationFrame(api.paint); },
      reveal(i) {
        const y = i * ROW;
        if (y < box.scrollTop) box.scrollTop = y;
        else if (y + ROW > box.scrollTop + box.clientHeight) box.scrollTop = y + ROW - box.clientHeight;
        api.paint();
      },
      go(i) { const n = o.count(); if (!n) return; api.cur = Math.max(0, Math.min(n - 1, i)); api.reveal(api.cur); o.moved?.(api.cur); },
      /** After the list was out of the page: back where it was. */
      back() { box.scrollTop = api.top; api.paint(); },
    };
    box.addEventListener('scroll', api.soon, { passive: true });
    new ResizeObserver(api.soon).observe(box);
    box.addEventListener('keydown', (e) => {
      if (e.ctrlKey || e.altKey || e.metaKey) return;
      const page = Math.max(1, Math.floor(box.clientHeight / ROW) - 1);
      const by = { ArrowDown: 1, ArrowUp: -1, PageDown: page, PageUp: -page }[e.key];
      if (by) { e.preventDefault(); return api.go(api.cur + by); }
      if (e.key === 'Home' || e.key === 'End') { e.preventDefault(); return api.go(e.key === 'Home' ? 0 : o.count() - 1); }
      if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); return o.pick?.(api.cur, e); }
      o.key?.(e, api.cur);
    });
    return api;
  }

  // ---- the side bar, with the activity bar beside it ----
  const side = el('aside.side', { 'aria-label': 'Thanh bên' });
  const shead = el('div.shead'), srepo = el('div.srepo'), sbody = el('div.sbody');
  side.append(shead, srepo, sbody);
  const VIEWS = [['files', 'Explorer', 'Ctrl+Shift+E'], ['find', 'Tìm', 'Ctrl+Shift+F'], ['scm', 'Source control', 'Ctrl+Shift+G'], ['history', 'Lịch sử', ''], ['tasks', 'Việc của trợ lý', '']];
  const views = () => VIEWS.filter(([k]) => k !== 'tasks' || K.ai);
  const count = () => (K.changes?.staged.length || 0) + (K.changes?.open.length || 0);

  function drawSide() {
    if (!views().some(([k]) => k === K.view)) K.view = 'files';
    const focusedK = document.activeElement?.dataset?.k;
    const head = { files: () => [ib('newfile', 'File mới', () => make(false)), ib('newdir', 'Thư mục mới', () => make(true)), ib('again', 'Tải lại', again), ib('fold', 'Thu gọn tất cả', foldAll)],
      find: () => [ib('replace', 'Hiện ô thay (Ctrl+Shift+H)', () => { K.replacing = !K.replacing; drawSide(); }, { 'aria-pressed': String(K.replacing) })],
      scm: () => [ib('again', 'Xem lại thay đổi', () => changes())], history: () => G.tools(), tasks: () => [] }[K.view]();
    put(shead, el('h2', null, VIEWS.find((v) => v[0] === K.view)[1]), head);
    put(srepo, repoPick());
    const was = sbody.firstChild;
    if (was === filesRoot) tree.top = tree.box.scrollTop;
    const root = { files: () => filesRoot, find: findView, scm: scmView, history: () => G.history(), tasks: tasksView }[K.view]();
    if (was !== root) put(sbody, root);
    if (root === filesRoot) { drawTree(); if (was !== root) tree.back(); }
    if (K.view === 'history' && was !== root) G.shown();
    if (focusedK) side.querySelector(`[data-k="${CSS.escape(focusedK)}"]`)?.focus({ preventScroll: true });
    drawAct();
  }

  function repoPick() {
    if (!K.repos.length) return el('p.soft', null, K.ready ? 'Trợ lý chưa biết repo nào.' : 'Đang nối với máy tính…');
    return el('select.repo', { 'aria-label': 'Repo', 'data-k': 'repo', onchange: (e) => choose(K.repos.find((r) => r.name === e.target.value)) },
      K.repos.map((r) => el('option', { value: r.name, selected: r.name === K.repo?.name }, r.name + (r.branch ? ' · ' + r.branch : '') + (r.changed ? ` · ${r.changed} thay đổi` : ''))));
  }

  // ---- files: a tree read folder by folder and drawn in a window ----
  const join = (dir, name) => dir ? dir + '/' + name : name;
  let flat = [];
  const asked = new Set();
  function kids(dir) {
    asked.add(dir);
    return lane('tree:' + dir, () => desk('desk_tree', { dir })).then((v) => {
      if (v) K.kids[dir] = v.filter((e) => !inGit(join(dir, e.name)));
    }).catch((e) => { if (!e.stale) { K.kids[dir] = []; toast(e.message); } }).finally(() => { asked.delete(dir); drawTree(); });
  }
  function drawTree() {
    const out = [];
    const walk = (dir, depth) => {
      const list = K.kids[dir];
      if (!list) { out.push({ wait: true, depth }); if (!asked.has(dir)) kids(dir); return; }
      for (const e of list) {
        const path = join(dir, e.name);
        out.push({ e, path, depth });
        if (e.dir && K.open.has(path)) walk(path, depth + 1);
      }
    };
    if (K.repo) walk('', 0);
    flat = out;
    marks = new Map([...(K.changes?.staged || []), ...(K.changes?.open || [])].map((c) => [c.path, c.state]));
    tree.paint();
  }
  let marks = new Map();
  const tree = vlist({
    id: 'tree', role: 'tree', label: 'File',
    count: () => flat.length,
    row(i) {
      const r = flat[i];
      if (r.wait) { const x = el('div', { role: 'treeitem', 'aria-level': String(r.depth + 1), 'aria-busy': 'true', 'aria-label': 'Đang mở' }, el('span.twist'), el('span.ghost')); x.style.paddingLeft = 4 + r.depth * 12 + 'px'; return x; }
      const { e, path, depth } = r, open = e.dir && K.open.has(path), mark = !e.dir && marks.get(path);
      const x = el('div' + (K.picked === path ? '.sel' : ''), { role: 'treeitem', 'aria-level': String(depth + 1), 'aria-expanded': e.dir ? String(open) : null, 'aria-selected': String(K.picked === path), title: path },
        el('span.twist', null, e.dir ? glyph(open ? 'down' : 'right', 12) : null), e.dir ? null : badge(e.name), el('span.nm', null, e.name),
        e.heavy ? el('span.tag', null, 'lớn') : null, e.secret ? el('span.tag', null, 'bí mật') : null, e.link ? el('span.tag', null, 'link') : null,
        mark ? el('span.st.st' + (mark === '?' ? 'N' : mark), { title: STATES[mark] || mark }, LETTER[mark] || mark) : null);
      x.style.paddingLeft = 4 + depth * 12 + 'px';
      return x;
    },
    pick(i) {
      const r = flat[i];
      if (!r || r.wait) return;
      K.picked = r.path;
      if (r.e.dir) toggle(r.path); else { openFile(r.path); tree.paint(); }
    },
    key(ev, i) {
      const r = flat[i];
      if (!r || r.wait) return;
      if (ev.key === 'ArrowRight' && r.e.dir) { ev.preventDefault(); if (!K.open.has(r.path)) toggle(r.path); else tree.go(i + 1); }
      else if (ev.key === 'ArrowLeft') {
        ev.preventDefault();
        if (r.e.dir && K.open.has(r.path)) toggle(r.path);
        else { const up = flat.findIndex((x) => x.path === dirOf(r.path)); if (up >= 0) tree.go(up); }
      } else if (ev.key === 'F2') { ev.preventDefault(); K.picked = r.path; rename(r.path); }
      else if (ev.key === 'Delete') { ev.preventDefault(); K.picked = r.path; dropFile(r.path); }
    },
  });
  // History, the timeline of a file and blame are drawn by git.js.
  const G = gitView({
    el, put, glyph, ib, badge, vlist, ago, when, short, fold, nameOf, dirOf, extOf, toast, sure, dialog, desk, lane, K, docs, keep, btn,
    monaco: () => M, focused, tabOf, current, groups: () => groups, openRev, openAt, openFile, drawStatus: () => drawStatus(), view: (k) => view(k),
    states: () => STATES, letters: () => LETTER, eolOf: (d) => d.eol, big: BIG,
  });
  const filesRoot = el('div.pane', null, tree.box, G.timeline());
  function toggle(path) {
    if (K.open.has(path)) K.open.delete(path); else K.open.add(path);
    keep();
    drawTree();
  }
  function foldAll() { K.open.clear(); keep(); drawTree(); }
  /** Opens the folders down to a path and shows it in the tree. */
  async function reveal(path) {
    const parts = path.split('/');
    for (let i = 1; i < parts.length; i++) K.open.add(parts.slice(0, i).join('/'));
    K.picked = path;
    if (K.view !== 'files' || K.noside) view('files');
    for (let i = 0; i < parts.length; i++) { const d = parts.slice(0, i).join('/'); if (!K.kids[d]) await kids(d); }
    drawTree();
    const at = flat.findIndex((x) => x.path === path);
    if (at >= 0) { tree.cur = at; tree.reveal(at); tree.box.focus({ preventScroll: true }); }
    keep();
  }

  // ---- making, renaming and dropping files ----
  const pickedDir = () => {
    const p = K.picked;
    if (!p) return '';
    const e = (K.kids[dirOf(p)] || []).find((x) => x.name === nameOf(p));
    return e?.dir ? p : dirOf(p);
  };
  async function make(dir) {
    const at = pickedDir();
    const name = await ask(dir ? 'Thư mục mới' : 'File mới', 'Tên, có thể kèm thư mục con: a/b.txt' + (at ? ` (trong ${at})` : ''));
    if (!name) return;
    const r = await try_('desk_new', { path: join(at, name.replace(/\\/g, '/')), dir });
    if (!r) return;
    if (at) K.open.add(at);
    await again();
    if (!dir) openFile(r.path);
  }
  async function rename(path) {
    if (!path) return toast('Chọn một file hoặc thư mục trước');
    const name = await ask('Đổi tên', 'Tên mới', nameOf(path));
    if (!name || name === nameOf(path)) return;
    const r = await try_('desk_rename', { path, to: join(dirOf(path), name) });
    if (!r) return;
    const moved = (p) => p === path || p.startsWith(path + '/');
    for (const g of groups) {
      for (const t of g.tabs.filter((x) => moved(x.path) && (x.kind === 'file' || x.kind === 'view'))) {
        const was = t.key, d = docs.get(t.path);
        if (d) { docs.delete(t.path); d.path = r.path + t.path.slice(path.length); docs.set(d.path, d); }
        t.path = r.path + t.path.slice(path.length);
        t.key = keyOf(t);
        if (g.active === was) g.active = t.key;
      }
      drawTabs(g);
    }
    K.recent = K.recent.map((p) => moved(p) ? r.path + p.slice(path.length) : p);
    K.picked = r.path;
    keep();
    await again();
  }
  async function dropFile(path) {
    if (!path) return toast('Chọn một file hoặc thư mục trước');
    if (!await sure('Bỏ vào thùng rác?', path + '. Lấy lại được từ thùng rác của Windows.', 'Bỏ vào thùng rác', true)) return;
    if (!await try_('desk_drop', { path })) return;
    for (const g of groups) for (const t of g.tabs.filter((x) => x.path === path || x.path.startsWith(path + '/'))) await close(g, t, true);
    K.picked = '';
    await again();
  }
  /** The tree and the changes as they are now on disk. Only the folders that are open are read. */
  async function again() {
    const open = ['', ...K.open];
    K.kids = Object.fromEntries(Object.entries(K.kids).filter(([d]) => open.includes(d)));
    await Promise.all(open.map((d) => kids(d)));
    for (const d of [...K.open]) if (K.kids[dirOf(d)] && !K.kids[dirOf(d)].some((x) => x.name === nameOf(d))) K.open.delete(d);
    drawTree();
    changes();
  }

  // ---- search in files, with replace and a look at each file before ----
  const findBox = el('input', { type: 'search', placeholder: 'Tìm', 'aria-label': 'Tìm trong code', 'data-k': 'q', spellcheck: false,
    onkeydown: (e) => { if (e.key === 'Enter') { e.preventDefault(); search(findBox.value); } } });
  const swapBox = el('input', { placeholder: 'Thay bằng', 'aria-label': 'Thay bằng', 'data-k': 'rq', spellcheck: false, oninput: () => { K.rq = swapBox.value; drawFound(); } });
  const exactBtn = ib('aa', 'Phân biệt hoa thường', () => { K.exact = !K.exact; exactBtn.setAttribute('aria-pressed', String(K.exact)); drawFound(); }, { 'aria-pressed': 'false' });
  const found = el('div.scroll', { role: 'region', 'aria-label': 'Kết quả tìm', 'aria-live': 'polite' });
  const findRoot = el('div.pane', null, el('div.finder', null, el('div.line', null, findBox, exactBtn), el('div.line', null, swapBox)), found);
  async function search(q) {
    K.q = q;
    if (!q.trim()) { K.found = null; return drawFound(); }
    K.found = { busy: true };
    drawFound();
    const got = await lane('find', () => desk('desk_find', { q })).catch((e) => { toast(e.message); return { files: [], hits: [] }; });
    if (got === null) return;
    K.found = { ...got, q, files: (got.files || []).filter((p) => !inGit(p)), hits: (got.hits || []).filter((h) => !inGit(h.path)) };
    drawFound();
  }
  const esc = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const finder = (q) => new RegExp(esc(q), K.exact ? 'g' : 'gi');
  /** A line with what was found marked, and what it becomes when a replacement is typed. */
  function marked(text, q) {
    const out = [], re = finder(q), swap = K.replacing && K.rq !== '';
    let at = 0, m;
    while ((m = re.exec(text)) && out.length < 40) {
      out.push(text.slice(at, m.index), el('mark' + (swap ? '.gone' : ''), null, m[0]), swap ? el('ins', null, K.rq) : null);
      at = m.index + m[0].length;
      if (!m[0].length) re.lastIndex++;
    }
    out.push(text.slice(at));
    return out;
  }
  function findView() {
    findBox.value = K.q;
    swapBox.value = K.rq;
    swapBox.parentNode.hidden = !K.replacing;
    drawFound();
    return findRoot;
  }
  function drawFound() {
    const f = K.found;
    if (!f) return put(found, el('p.soft.pad', null, 'Gõ rồi bấm Enter.'));
    if (f.busy) return put(found, el('p.soft.pad', null, 'Đang tìm…'));
    const hits = K.exact ? f.hits.filter((h) => h.text.includes(f.q)) : f.hits;
    const by = new Map();
    for (const h of hits) { if (!by.has(h.path)) by.set(h.path, []); by.get(h.path).push(h); }
    const swap = K.replacing && f.q;
    put(found,
      swap && by.size ? el('div.row.pad', null, btn(`Thay trong ${by.size} file`, () => replaceAll([...by.keys()]), '.go')) : null,
      el('h3.group', null, `Tên file (${f.files.length})`),
      f.files.map((p) => el('button.item', { type: 'button', title: p, 'data-k': 'f:' + p, onclick: () => openFile(p) }, badge(p), el('span.nm', null, nameOf(p)), el('span.soft', null, dirOf(p)))),
      el('h3.group', null, `Trong code (${hits.length}${f.more ? '+' : ''})`),
      [...by].map(([p, hs]) => [
        el('div.hitfile', { title: p }, badge(p), el('span.nm', null, nameOf(p)), el('span.soft', null, dirOf(p)), el('span.grow'),
          swap ? el('button.tool.sign', { type: 'button', title: 'Xem trước khi thay', 'aria-label': 'Xem trước khi thay trong ' + p, onclick: () => previewSwap(p) }, '⇄') : null),
        hs.map((h) => el('button.item.hit', { type: 'button', 'data-k': `h:${p}:${h.line}`, onclick: () => openFile(p, h.line) },
          el('span.soft', null, String(h.line)), el('span.code', null, marked(h.text, f.q))))]),
      !f.files.length && !hits.length ? el('p.soft.pad', null, 'Không thấy gì.') : null);
  }
  /** The file with every match replaced, beside the file as it is, before anything is written. */
  async function previewSwap(path) {
    const v = await try_('desk_read', { path });
    if (!v || v.text == null) return toast('Không đọc được ' + path);
    const old = v.text.replace(/\r\n/g, '\n'), n = (old.match(finder(K.found.q)) || []).length;
    if (!n) return toast('Trong ' + nameOf(path) + ' không còn chỗ nào để thay');
    await openTab({ kind: 'preview', path, old, new: old.replace(finder(K.found.q), () => K.rq), count: n, stamp: v.stamp }, { fresh: true });
  }
  async function replaceIn(path, g, t) {
    if (await swapFile(path, t?.stamp)) { toast('Đã thay trong ' + nameOf(path)); if (g && t) close(g, t, true); search(K.q); }
  }
  async function replaceAll(paths) {
    if (!await sure('Thay trong ' + paths.length + ' file?', `"${K.found.q}" thành "${K.rq}". Mỗi file được đọc lại ngay trước khi ghi; file đang sửa dở thì bỏ qua.`, 'Thay')) return;
    let n = 0;
    for (const p of paths) if (await swapFile(p)) n++;
    toast(`Đã thay trong ${n}/${paths.length} file`);
    search(K.q);
  }
  /** Replaces in one file, only over what was just read; a file with unsaved edits here is left alone. */
  async function swapFile(path, stamp) {
    if (docs.get(path)?.dirty) { toast(nameOf(path) + ' đang có thay đổi chưa lưu nên chưa thay'); return false; }
    const v = await try_('desk_read', { path });
    if (!v || v.text == null || (stamp && v.stamp !== stamp)) { if (v && stamp) toast(nameOf(path) + ' vừa đổi, bạn xem trước lại nhé'); return false; }
    const text = v.text.replace(/\r\n/g, '\n'), to = text.replace(finder(K.found.q), () => K.rq);
    if (to === text) return false;
    const r = await try_('desk_write', { path, text: to, stamp: v.stamp });
    if (!r || r.changed) return false;
    const d = docs.get(path);
    if (d) await reread(d);
    return true;
  }


  // ---- the picker: files (Ctrl+P), commands (">", Ctrl+Shift+P), symbols ("@", Ctrl+Shift+O) and a line (":") ----
  function picker(start = '') {
    document.querySelector('dialog.quick')?.close();
    const input = el('input', { value: start, 'aria-label': 'Tìm', spellcheck: false, role: 'combobox', 'aria-expanded': 'true', 'aria-controls': 'qlist', 'aria-autocomplete': 'list' });
    const list = el('div.qlist', { role: 'listbox', id: 'qlist', 'aria-label': 'Kết quả' });
    const note = el('p.qnote', { role: 'status' });
    let items = [], at = 0, wait = 0;
    const done = (it) => { d.close(); it?.run(); };
    const draw = () => {
      put(list, items.map((it, i) => el('div.qitem' + (i === at ? '.on' : ''), { role: 'option', id: 'q-' + i, 'aria-selected': String(i === at), onclick: () => done(it) },
        it.icon || null, el('span.nm', null, it.label), it.detail ? el('span.soft', null, it.detail) : null, it.keys ? el('span.soft', null, keysOf(it.keys)) : null)));
      input.setAttribute('aria-activedescendant', items.length ? 'q-' + at : '');
      list.querySelector('.on')?.scrollIntoView({ block: 'nearest' });
    };
    const look = async () => {
      const q = input.value, mode = q[0] === '>' ? 'cmd' : q[0] === '@' ? 'sym' : q[0] === ':' ? 'line' : 'file', word = mode === 'file' ? q.trim() : q.slice(1).trim();
      note.textContent = '';
      if (mode === 'cmd') items = commands().filter((c) => fold(c.label).includes(fold(word)));
      else if (mode === 'sym') { items = symbols(word); if (!items.length) note.textContent = current()?.kind === 'file' ? 'Không thấy hàm hay lớp nào.' : 'Mở một file trước.'; }
      else if (mode === 'line') {
        const n = parseInt(word, 10), g = focused();
        items = n > 0 ? [{ label: 'Tới dòng ' + n, run: () => goLine(g, n) }] : [];
        note.textContent = 'Gõ số dòng rồi Enter.';
      } else if (!word) items = K.recent.map((p) => fileItem(p, 'mở gần đây'));
      else {
        const v = await lane('quick', () => desk('desk_find', { q: word })).catch(() => ({ files: [] }));
        if (v === null) return;
        const w = fold(nameOf(word));
        items = (v.files || []).filter((p) => !inGit(p)).sort((a, b) => (fold(nameOf(a)).startsWith(w) ? 0 : 1) - (fold(nameOf(b)).startsWith(w) ? 0 : 1)).slice(0, 60).map((p) => fileItem(p));
        if (!items.length) note.textContent = 'Không thấy file nào.';
      }
      at = 0;
      draw();
    };
    input.addEventListener('input', () => { clearTimeout(wait); wait = setTimeout(look, input.value[0] === '>' || input.value[0] === '@' ? 0 : 120); });
    input.addEventListener('keydown', (e) => {
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); at = items.length ? (at + (e.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length : 0; draw(); }
      if (e.key === 'Enter') { e.preventDefault(); done(items[at]); }
    });
    const d = el('dialog.quick', { 'aria-label': 'Tìm nhanh' }, input, note, list);
    d.addEventListener('close', () => d.remove());
    document.body.append(d);
    d.showModal();
    input.focus();
    look();
  }
  const fileItem = (p, why) => ({ icon: badge(p), label: nameOf(p), detail: why || dirOf(p), run: () => openFile(p) });

  /** Functions, classes and the like in the open file, found by their shape: Monaco has no language service here. */
  const SHAPES = [
    [/^\s*(?:export\s+)?(?:default\s+)?(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?(?:unsafe\s+)?(?:static\s+)?(function\*?|class|interface|enum|struct|trait|impl|fn|def|func|type|record|namespace|module|mod)\s+([A-Za-z_$][\w$]*)/, 2, 1],
    [/^\s*(?:export\s+)?(?:const|let|var)\s+([A-Za-z_$][\w$]*)\s*=\s*(?:async\s*)?(?:function|\([^)]*\)\s*=>|[A-Za-z_$][\w$]*\s*=>)/, 1, 'function'],
    [/^\s*(?:(?:public|private|protected|internal|static|virtual|override|abstract|async|sealed|partial|readonly)\s+)+[\w<>[\],.?\s]*?\s([A-Za-z_]\w*)\s*\(/, 1, 'method'],
    [/^\s{2,}(?:async\s+)?(?:static\s+)?(?!if\b|for\b|while\b|switch\b|catch\b|return\b|function\b)([A-Za-z_$][\w$]*)\s*\([^)]*\)\s*\{\s*$/, 1, 'method'],
    [/^(#{1,4})\s+(.+)$/, 2, 'heading'],
  ];
  function symbols(word) {
    const t = current(), d = t?.kind === 'file' ? docs.get(t.path) : null, g = focused();
    const text = d ? textOf(d) : '';
    if (!text || text.length > BIG) return [];
    const out = [], w = fold(word), md = extOf(t.path) === 'md';
    text.split('\n').forEach((line, i) => {
      for (const [re, n, kind] of SHAPES) {
        if ((kind === 'heading') !== md) continue;
        const m = re.exec(line);
        if (!m) continue;
        const name = m[n], k = typeof kind === 'number' ? m[kind] : kind;
        if (!w || fold(name).includes(w)) out.push({ label: name, detail: `${k} · dòng ${i + 1}`, run: () => goLine(g, i + 1, Math.max(1, line.indexOf(name) + 1)) });
        break;
      }
    });
    return out.slice(0, 300);
  }

  /** Everything the page can do, for the command list. */
  function commands() {
    const t = current();
    return [
      ['Mở file…', 'Ctrl+P', () => picker()],
      ['Tới hàm, lớp trong file…', 'Ctrl+Shift+O', () => picker('@')],
      ['Tới dòng…', 'Ctrl+G', () => picker(':')],
      ['Lưu', 'Ctrl+S', () => save(current())],
      ['Đóng tab', 'Ctrl+W', () => { const g = focused(), x = tabOf(g); if (x) close(g, x); }],
      ['Đóng mọi tab', '', closeAll],
      ['Chia đôi trình soạn', 'Ctrl+\\', split],
      ['Ẩn hiện thanh bên', 'Ctrl+B', flipSide],
      K.ai ? ['Ẩn hiện trợ lý', 'Ctrl+`', flipPanel] : null,
      ['Explorer', 'Ctrl+Shift+E', () => view('files')],
      ['Tìm trong code', 'Ctrl+Shift+F', () => view('find')],
      ['Tìm và thay trong code', 'Ctrl+Shift+H', () => { K.replacing = true; view('find'); }],
      ['Source control', 'Ctrl+Shift+G', () => view('scm')],
      ['Lịch sử: mọi commit', '', () => view('history')],
      ['Lịch sử: so sánh hai nhánh hay commit…', '', () => G.compare()],
      t?.kind === 'file' ? ['Lịch sử của file này', '', () => G.fileHistory(t.path)] : null,
      t?.kind === 'file' ? ['Blame: xem commit của dòng này', '', () => G.lineCommit()] : null,
      ['Blame: ' + (K.margin ? 'ẩn' : 'hiện') + ' cột tên người viết', '', () => G.flipMargin()],
      t?.kind === 'file' ? ['Hiện trong cây file', '', () => reveal(t.path)] : null,
      t && PREVIEW.has(extOf(t.path)) ? ['Xem trước file này', '', () => openView(t.path)] : null,
      ['Đổi nhánh…', '', branchMenu],
      ['Commit', 'Ctrl+Enter', () => view('scm')],
      ['Push nhánh này', '', push],
      ['Tải lại cây file', '', again],
      ['Thu gọn cây file', '', foldAll],
      ['Tải lại trang', '', () => location.reload()],
    ].filter(Boolean).map(([label, keys, run]) => ({ label, keys, run }));
  }
  async function closeAll() {
    for (const g of [...groups].reverse()) for (const t of [...g.tabs]) if (!await close(g, t)) return;
  }


  // ---- source control ----
  const STATES = { M: 'Đã sửa', A: 'Thêm mới', D: 'Đã xoá', R: 'Đổi tên', C: 'Chép', T: 'Đổi kiểu', U: 'Xung đột', '?': 'Chưa theo dõi' };
  const LETTER = { '?': 'U', U: '!' };
  /** git status of the open repository only, one at a time; the answer of an older one is dropped. */
  async function changes() {
    if (!K.repo) return;
    const v = await lane('status', () => desk('desk_changes')).catch(() => null);
    if (!v) return;
    const was = K.changes?.branch;
    K.changes = v;
    const r = K.repos.find((x) => x.name === K.repo.name);
    if (r) { r.branch = v.branch; r.changed = count(); }
    if (K.view === 'scm') drawSide(); else drawAct();
    if (K.view === 'files') drawTree();
    drawStatus();
    if (was && was !== v.branch) G.reload();
  }
  let note = '';
  async function commit() {
    if (!note.trim()) return toast('Bạn viết lời nhắn cho commit trước nhé');
    if (!K.changes?.staged.length) return toast('Chưa có file nào được stage');
    K.busy = true; drawSide();
    const r = await try_('desk_commit', { message: note }, 60000);
    K.busy = false;
    if (r) { note = ''; toast('Đã commit'); G.reload(); }
    await changes();
    drawSide();
  }
  async function push() {
    const b = K.changes?.branch || '';
    if (!await sure('Push nhánh này lên server?', `Người khác trong nhóm sẽ thấy nhánh ${b}.`, 'Push')) return;
    K.busy = true; drawSide();
    const r = await try_('desk_push', {}, 130000);
    K.busy = false;
    if (r) { toast('Đã push nhánh ' + r.branch); G.reload(); }
    await changes();
  }
  async function act(what, paths) {
    if (!paths.length) return;
    if (what === 'desk_discard' && !await sure('Bỏ thay đổi?', `Bỏ thay đổi của ${paths.length === 1 ? paths[0] : paths.length + ' file'}. Bản trước khi bỏ được giữ 7 ngày trong thư mục dữ liệu của trợ lý.`, 'Bỏ thay đổi', true)) return;
    await try_(what, { paths });
    await changes();
    if (what === 'desk_discard') await recheck(true);
    for (const g of groups) {
      const t = tabOf(g);
      if (t?.kind === 'diff' && !t.mine && paths.includes(t.path)) { t.cold = true; show(g, true); }
      for (const x of g.tabs) if (x.kind === 'diff' && !x.mine && paths.includes(x.path) && x !== t) x.cold = true;
    }
  }
  function change(e, staged) {
    const tracked = e.state !== '?';
    const tool = (sign, name, f) => el('button.tool.sign', { type: 'button', title: name, 'aria-label': name + ' ' + e.path, onclick: (ev) => { ev.stopPropagation(); f(); } }, sign);
    return el('div.change', null,
      el('button.item', { type: 'button', title: e.from ? `${e.from} → ${e.path}` : e.path, 'data-k': `c:${staged ? 's' : 'o'}:${e.path}`, onclick: () => openDiff(e.path, staged, e.from) },
        badge(e.path), el('span.nm', null, nameOf(e.path)), el('span.soft', null, e.from ? nameOf(e.from) + ' →' : dirOf(e.path)),
        el('span.st.st' + (e.state === '?' ? 'N' : e.state), { title: STATES[e.state] || e.state }, LETTER[e.state] || e.state)),
      staged ? tool('−', 'Bỏ stage', () => act('desk_unstage', [e.path]))
        : [tracked && e.state !== 'U' ? tool('↺', 'Bỏ thay đổi', () => act('desk_discard', [e.path])) : null, tool('+', 'Stage', () => act('desk_stage', [e.path]))]);
  }
  function scmView() {
    const c = K.changes;
    if (!K.repo) return el('div.scroll');
    if (!c) return el('div.scroll', null, el('p.soft.pad', null, 'Đang xem thay đổi…'));
    const box = el('textarea.cmsg', { rows: 3, placeholder: 'Lời nhắn commit (Ctrl+Enter để commit)', 'aria-label': 'Lời nhắn commit', value: note, 'data-k': 'msg',
      oninput: (e) => { note = e.target.value; }, onkeydown: (e) => { if (e.key === 'Enter' && e.ctrlKey) { e.preventDefault(); commit(); } } });
    const tracked = c.open.filter((e) => e.state !== '?' && e.state !== 'U').map((e) => e.path);
    const group = (name, list, staged, ...tools) => el('section.group', null, el('div.ghead', null, el('h3', null, `${name} (${list.length})`), tools),
      list.length ? list.slice(0, 1000).map((e) => change(e, staged)) : el('p.soft.pad', null, 'Không có.'), list.length > 1000 ? el('p.soft.pad', null, `và ${list.length - 1000} file nữa`) : null);
    const all = (sign, name, f) => el('button.tool.sign', { type: 'button', title: name, 'aria-label': name, onclick: f }, sign);
    return el('div.scroll', null, el('div.commit', null, box, el('div.row', null,
      el('button.btn.go', { type: 'button', disabled: K.busy, 'data-k': 'commit', onclick: commit }, 'Commit'),
      el('button.btn', { type: 'button', disabled: K.busy, 'data-k': 'push', onclick: push, title: 'Đẩy nhánh đang mở lên server' }, 'Push' + (c.ahead ? ` ↑${c.ahead}` : '')),
      el('button.btn', { type: 'button', 'data-k': 'branch', onclick: branchMenu, title: 'Đổi nhánh' }, '⎇ ' + (c.branch || '?') + (c.behind ? ` ↓${c.behind}` : '')))),
    group('Đã stage', c.staged, true, c.staged.length ? all('−', 'Bỏ stage tất cả', () => act('desk_unstage', c.staged.map((e) => e.path))) : null),
    group('File thay đổi', c.open, false, tracked.length ? all('↺', 'Bỏ mọi thay đổi', () => act('desk_discard', tracked)) : null,
      c.open.length ? all('+', 'Stage tất cả', () => act('desk_stage', c.open.map((e) => e.path))) : null));
  }

  async function branchMenu() {
    if (!K.repo) return;
    const v = await try_('desk_branches');
    if (!v) return;
    const go = async (b) => {
      d.close();
      if (await try_('desk_switch', { branch: b })) { toast('Đã đổi sang nhánh ' + b); await again(); await recheck(true); G.reload(); }
    };
    const one = (b, to) => el('button.qitem', { type: 'button', 'aria-current': String(b === v.current), onclick: () => go(to) }, el('span.nm', null, b), b === v.current ? el('span.soft', null, 'đang mở') : null);
    const fresh_ = async () => {
      d.close();
      const b = await ask('Nhánh mới', 'Tên nhánh, tạo từ nhánh đang mở');
      if (b && await try_('desk_new_branch', { branch: b })) { toast('Đã tạo nhánh ' + b); changes(); G.reload(); }
    };
    const d = el('dialog.quick', { 'aria-label': 'Đổi nhánh' }, el('div.qhead', null, el('h2', null, 'Đổi nhánh'), btn('Nhánh mới…', fresh_), btn('Đóng', () => d.close())),
      el('div.qlist', null, el('h3.group', null, 'Trên máy'), v.local.map((b) => one(b, b)),
        v.remote.length ? [el('h3.group', null, 'Trên server'), v.remote.map((b) => one(b, b.slice(b.indexOf('/') + 1)))] : null));
    d.addEventListener('close', () => d.remove());
    document.body.append(d);
    d.showModal();
    d.querySelector('[aria-current=true]')?.focus();
  }

  // ---- tasks of the assistant that have code ----
  function tasksView() {
    const mine = K.repos.filter((r) => r.task);
    if (!mine.length) return el('div.scroll', null, el('p.soft.pad', null, 'Chưa có việc nào của trợ lý đang sửa code.'));
    return el('div.scroll', null, mine.map((r) => el('button.item', { type: 'button', 'aria-current': String(r.name === K.repo?.name), 'data-k': 'task:' + r.task, onclick: () => choose(r) },
      el('span.nm', null, 'Việc #' + r.task), el('span.soft', null, (r.branch || '') + (r.changed ? ` · ${r.changed} thay đổi` : '')), el('span.soft', null, r.name))));
  }

  // ---- the activity bar ----
  const rail = el('nav.act', { 'aria-label': 'Các mục' });
  function drawAct() {
    const n = count();
    put(rail, views().map(([k, name, keys]) => el('button', {
      type: 'button', title: name + (keys ? ` (${keys})` : ''), 'aria-label': name + (k === 'scm' && n ? `: ${n} thay đổi` : ''), 'aria-pressed': String(!K.noside && K.view === k), 'data-k': 'v:' + k,
      onclick: () => view(k, true),
    }, glyph(k), k === 'scm' && n ? el('span.badge', { 'aria-hidden': 'true' }, n > 99 ? '99+' : String(n)) : null)),
    el('button.end', { type: 'button', title: 'Thêm', 'aria-label': 'Thêm', 'aria-haspopup': 'menu', onclick: menu }, glyph('menu')));
  }
  function view(k, flip) {
    if (flip && K.view === k && !K.noside) K.noside = true;
    else { K.view = k; K.noside = false; }
    keep();
    frame();
    drawSide();
    if (k === 'scm') changes();
    if (!K.noside) requestAnimationFrame(() => (k === 'find' ? findBox : k === 'files' ? tree.box : side.querySelector('.sbody button,.sbody select,.sbody input,.sbody textarea,.sbody .vl'))?.focus());
  }
  const flipSide = () => { K.noside = !K.noside; keep(); frame(); if (!K.noside) drawSide(); };
  function menu(e) {
    const items = [
      R?.code ? ['Mở Code trong trình duyệt', '', () => R.ask('browse')] : null,
      R?.code ? ['Về Slack', '', () => R.ask('view', { view: 'slack' })] : null,
      ['Mọi lệnh', 'Ctrl+Shift+P', () => picker('>')],
      ['Mở file', 'Ctrl+P', () => picker()],
      ['Ẩn hiện thanh bên', 'Ctrl+B', flipSide],
      K.ai ? ['Ẩn hiện trợ lý', 'Ctrl+`', flipPanel] : null,
      ['Tải lại trang', '', () => location.reload()],
    ].filter(Boolean);
    document.querySelector('.menu')?.remove();
    const m = el('div.menu', { role: 'menu' }, items.map(([name, keys, f]) => el('button', { type: 'button', role: 'menuitem', onclick: () => { m.remove(); f(); } }, el('span', null, name), keys ? el('span.soft', null, keysOf(keys)) : null)));
    m.addEventListener('keydown', (ev) => {
      const all = [...m.querySelectorAll('button')], i = all.indexOf(document.activeElement);
      if (ev.key === 'Escape') { m.remove(); e.target.closest('button')?.focus(); }
      if (ev.key === 'ArrowDown' || ev.key === 'ArrowUp') { ev.preventDefault(); all[(i + (ev.key === 'ArrowDown' ? 1 : all.length - 1)) % all.length].focus(); }
    });
    setTimeout(() => addEventListener('pointerdown', function gone(ev) { if (!m.contains(ev.target)) { m.remove(); removeEventListener('pointerdown', gone, true); } }, true));
    document.body.append(m);
    m.querySelector('button').focus();
  }


  // ---- the panel below: the assistant's chat, with the same questions and orders as the Claude tab of the assistant ----
  const panel = el('section.panel', { 'aria-label': 'Trợ lý' });
  const phead = el('div.phead');
  const plog = el('div.plog', { tabIndex: 0, 'aria-label': 'Cuộc trò chuyện với Claude', 'aria-live': 'polite' });
  const pbox = el('textarea.pbox', { rows: 2, placeholder: 'Nhắn cho Claude (Enter để gửi, Shift+Enter xuống dòng)', 'aria-label': 'Nhắn cho Claude', 'data-k': 'pbox' });
  const tickFile = el('input', { type: 'checkbox', checked: true });
  const tickSel = el('input', { type: 'checkbox', checked: true });
  pbox.addEventListener('keydown', (e) => { if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) { e.preventDefault(); send(); } });
  panel.append(phead, plog, el('div.pfoot', null,
    el('div.ticks', null, el('label', null, tickFile, 'Gửi kèm file đang mở'), el('label', null, tickSel, 'Gửi kèm đoạn đang chọn')),
    el('div.pin', null, pbox, el('button.btn.go', { type: 'button', onclick: () => send() }, 'Gửi'))));
  let pending = [];
  const ours = () => K.sessions.filter((s) => same(s.cwd, K.repo?.path));
  function flipPanel() {
    if (!K.ai) return;
    K.nopanel = !K.nopanel;
    keep();
    frame();
    if (!K.nopanel) requestAnimationFrame(() => pbox.focus());
  }
  /** What is selected in the editor of the open group. */
  function chosen() {
    const g = focused(), t = tabOf(g), d = t?.kind === 'file' ? docs.get(t.path) : null;
    if (!d) return '';
    if (d.model && g.ed?.getModel() === d.model) { const s = g.ed.getSelection(); return s ? d.model.getValueInRange(s) : ''; }
    if (d.area) return d.area.value.slice(d.area.selectionStart, d.area.selectionEnd);
    return '';
  }

  async function sessionsLoad() {
    if (!K.ai) return;
    const v = await call('ask', { what: 'sessions' }, 40000).catch(() => null);
    if (!v) return;
    K.sessions = v.items || [];
    drawPrompt();
  }
  async function logLoad() {
    if (!K.sid || !K.ai) { K.log = []; return drawPrompt(); }
    const sid = K.sid;
    const v = await call('ask', { what: 'session', sid }).catch(() => null);
    if (!v || sid !== K.sid) return;
    K.log = v.lines || [];
    drawPrompt();
    order({ type: 'watch', sid }).catch(() => {});
  }

  async function send() {
    const said = pbox.value.trim();
    if (!said || !K.repo || !K.ai) return;
    let text = said;
    const t = current(), part = tickSel.checked ? chosen() : '';
    if (tickFile.checked && t?.kind === 'file') text += `\n\nFile đang mở: ${t.path}`;
    if (part.trim()) text += `\n\nĐoạn đang chọn${t ? ' trong ' + t.path : ''}:\n\`\`\`\n${part}\n\`\`\``;
    const id = uuid();
    pending.push({ cid: id, text, at: Date.now() });
    pbox.value = '';
    drawPrompt();
    try {
      if (K.sid) await order({ type: 'prompt', sid: K.sid, text, id });
      else {
        const sid = uuid();
        await order({ type: 'new_session', sid, cwd: K.repo.path, text, id });
        K.sid = sid;
        keep();
        setTimeout(sessionsLoad, 4000);
      }
    } catch (e) {
      pending = pending.filter((p) => p.cid !== id);
      if (!pbox.value) pbox.value = said;
      toast('Chưa gửi được: ' + (e.closed ? 'link này hết hiệu lực' : e.message || 'mất nối với máy tính'));
    }
    drawPrompt();
  }

  /** Code blocks as code, the rest as it was written. */
  function rich(text) {
    return String(text || '').split(/^```[^\n]*\n([\s\S]*?)^```[ \t]*$/m).map((part, i) => i % 2 ? el('pre', null, part.replace(/\n$/, '')) : part.trim() ? el('div.txt', null, part.replace(/^\n+|\n+$/g, '')) : null);
  }
  const clock = (t) => { if (!t) return ''; const d = new Date(t); return String(d.getHours()).padStart(2, '0') + ':' + String(d.getMinutes()).padStart(2, '0'); };
  const steps_ = {};
  function talk() {
    if (!K.repo) return [];
    if (!K.sid) return [el('p.soft', null, `Phiên mới: Claude làm việc trong ${K.repo.path}, tự đọc, sửa file và chạy lệnh ở đó.`)];
    const log = K.log.map((l) => ({ ...l, type: l.how === 'me' ? 'me' : l.how === 'tool' ? 'tool' : 'text' }));
    const news = K.feed.filter((v) => v.sid === K.sid && !(v.task > 0) && ['me', 'text', 'session_msg', 'events', 'fail'].includes(v.type)
      && !(v.text && log.some((l) => String(l.text).trim() === String(v.text).trim() && Math.abs((l.at || 0) - (v.at || 0)) < 432e5)));
    const wait = pending.filter((p) => !K.feed.some((v) => v.cid === p.cid)).map((p) => ({ type: 'me', text: p.text, at: p.at, state: 'Đang chuyển…' }));
    const rows = [...log, ...news].sort((a, b) => (a.at || 0) - (b.at || 0)).concat(wait);
    const out = [];
    let run_ = [];
    const flush = () => {
      if (!run_.length) return;
      const k = 'p' + (run_[0].n ?? run_[0].at), last = run_.at(-1);
      out.push(el('details.steps', { open: steps_[k] ?? false, ontoggle: (e) => { steps_[k] = e.target.open; } },
        el('summary', null, `${run_.length} bước · ${String(last.text || '').replace(/\s+/g, ' ').slice(0, 90)}`),
        run_.map((s) => el('div.step', null, (s.how === 'tool' ? '● ' : '') + String(s.text || '').replace('\t', '  ')))));
      run_ = [];
    };
    for (const v of rows) {
      if (v.type === 'events') { run_.push(...(v.items || []).map((s) => ({ ...s, n: v.n }))); continue; }
      if (v.type === 'tool' || v.how === 'tool') { run_.push(v); continue; }
      flush();
      if (v.type === 'me') out.push(el('div.msg.me', null, el('div.txt', null, v.text), el('span.who', null, v.state || clock(v.at))));
      else if (v.type === 'fail') out.push(el('div.msg.warn', null, el('div.txt', null, 'Chưa gửi được: ' + (v.error || ''))));
      else out.push(el('div.msg', null, rich(v.text || v.error), el('span.who', null, clock(v.at))));
    }
    flush();
    return out.length ? out : [el('p.soft', null, 'Đang mở phiên…')];
  }

  function drawPrompt() {
    if (!K.ai) return put(phead), put(plog);
    const list = ours(), x = K.sessions.find((s) => s.sid === K.sid);
    const pickS = el('select', { 'aria-label': 'Phiên Claude', 'data-k': 'sid', onchange: (e) => { K.sid = e.target.value; K.log = []; keep(); drawPrompt(); logLoad(); } },
      el('option', { value: '', selected: !K.sid }, 'Phiên mới trong repo này'),
      list.map((s) => el('option', { value: s.sid, selected: s.sid === K.sid }, (s.name || 'Phiên chưa đặt tên') + (s.busy ? ' · đang chạy' : ''))),
      K.sid && !list.some((s) => s.sid === K.sid) ? el('option', { value: K.sid, selected: true }, x?.name || 'Phiên vừa mở') : null);
    const had = document.activeElement?.dataset?.k === 'sid';
    put(phead, el('h2', null, 'Trợ lý'), pickS,
      x?.busy ? btn('Dừng', () => order({ type: 'stop_session', sid: K.sid }).catch(() => toast('Chưa gửi được')), '.bad') : null,
      el('span.grow'), ib('close', 'Ẩn trợ lý (Ctrl+`)', flipPanel));
    if (had) pickS.focus();
    const low = plog.scrollHeight - plog.scrollTop - plog.clientHeight < 40;
    put(plog, talk());
    if (low) plog.scrollTop = plog.scrollHeight;
  }


  // ---- the status line ----
  const status = el('footer.status', { 'aria-label': 'Trạng thái' });
  /** Tells the page around this frame which repository and file are open, so the assistant knows where the owner is. */
  let told = '';
  function tellPlace() {
    if (window.parent === window) return;
    const repo = K.repo?.name || '', t = current(), file = t ? t.path : '';
    if (told === repo + '\n' + file) return;
    told = repo + '\n' + file;
    try { window.parent.postMessage({ rsp: 'place', repo, file }, location.origin); } catch { /* not the same origin: nothing is told */ }
  }
  function drawStatus() {
    tellPlace();
    const t = current(), c = K.changes, d = t?.kind === 'file' ? docs.get(t.path) : null;
    const model = d?.model || (t?.kind === 'at' ? t.model : null), o = model?.getOptions?.(), b = G.status();
    const text = t && (t.kind === 'file' || t.kind === 'at') && !(d?.state);
    put(status,
      el('button.sb', { type: 'button', title: 'Đổi nhánh', onclick: () => branchMenu() }, '⎇ ' + (c?.branch || '–')),
      c && (c.ahead || c.behind) ? el('span.sb', { title: `${c.ahead} commit chưa push, ${c.behind} commit chưa kéo về` }, `↑${c.ahead} ↓${c.behind}`) : null,
      el('span.grow'),
      b ? el('button.sb.blame', { type: 'button', title: b.title, onclick: b.open }, b.text) : null,
      text && K.pos ? el('button.sb', { type: 'button', title: 'Tới dòng (Ctrl+G)', onclick: () => picker(':') }, `Dòng ${K.pos.lineNumber}, cột ${K.pos.column}`) : null,
      text && o ? el('span.sb.wide', null, o.insertSpaces ? `Dấu cách: ${o.indentSize ?? o.tabSize}` : `Tab: ${o.tabSize}`) : null,
      d && !d.state ? el('span.sb.wide', null, d.bom ? 'UTF-8 BOM' : 'UTF-8') : null,
      d && !d.state && d.eol ? el('span.sb.wide', null, d.eol.toUpperCase()) : null,
      t ? el('span.sb', null, lang(t.path)[1]) : null,
      el('span.sb' + (K.lost ? '.off' : ''), { role: 'status' }, el('i.dot' + (K.lost ? '.off' : '')), K.lost || (K.ready ? 'Đã nối' : 'Đang nối…'), loading && !M ? ' · trình soạn đơn giản' : ''));
  }

  // ---- the frame, with its two grips; their sizes are kept ----
  const dragSide = el('div.drag', { role: 'separator', 'aria-orientation': 'vertical', 'aria-label': 'Độ rộng thanh bên', tabIndex: 0, 'aria-valuemin': '160', 'aria-valuemax': '600' });
  const dragPanel = el('div.drag.h', { role: 'separator', 'aria-orientation': 'horizontal', 'aria-label': 'Độ cao ô trợ lý', tabIndex: 0, 'aria-valuemin': '90' });
  const work = el('main.work', null, groupsEl, dragPanel, panel);
  const shell = el('div.shell', null, rail, side, dragSide, work, status);
  function frame() {
    K.side = Math.max(160, Math.min(600, K.side));
    K.panel = Math.max(90, Math.min(Math.max(120, innerHeight - 220), K.panel));
    shell.classList.toggle('noside', K.noside);
    work.classList.toggle('nopanel', K.nopanel || !K.ai);
    shell.style.setProperty('--side', K.side + 'px');
    work.style.setProperty('--panel', K.panel + 'px');
    dragSide.setAttribute('aria-valuenow', String(K.side));
    dragPanel.setAttribute('aria-valuenow', String(K.panel));
    drawAct();
  }
  function handle(h, x) {
    const get = () => x ? K.side : K.panel;
    const set = (n) => { if (x) K.side = n; else K.panel = n; frame(); };
    h.addEventListener('pointerdown', (e) => {
      e.preventDefault();
      h.setPointerCapture(e.pointerId);
      h.classList.add('on');
      const start = x ? e.clientX : e.clientY, from = get();
      const move = (ev) => set(from + (x ? ev.clientX - start : start - ev.clientY));
      const up = () => { h.classList.remove('on'); h.removeEventListener('pointermove', move); h.removeEventListener('pointerup', up); h.removeEventListener('pointercancel', up); keep(); };
      h.addEventListener('pointermove', move);
      h.addEventListener('pointerup', up);
      h.addEventListener('pointercancel', up);
    });
    h.addEventListener('dblclick', () => { set(x ? 260 : 220); keep(); });
    h.addEventListener('keydown', (e) => {
      const step = e.shiftKey ? 50 : 10;
      const by = x ? { ArrowLeft: -step, ArrowRight: step } : { ArrowUp: step, ArrowDown: -step };
      if (by[e.key]) { e.preventDefault(); set(get() + by[e.key]); keep(); }
    });
  }
  handle(dragSide, true);
  handle(dragPanel, false);
  addEventListener('resize', frame);

  // ---- keys, as in VS Code ----
  function nextTab(by) {
    const g = focused();
    if (!g.tabs.length) return;
    const i = g.tabs.findIndex((t) => t.key === g.active);
    pick(g, g.tabs[(i + by + g.tabs.length) % g.tabs.length]);
  }
  addEventListener('keydown', (e) => {
    if (!(e.ctrlKey || e.metaKey) || e.altKey) return;
    const k = e.key.toLowerCase(), c = e.code, s = e.shiftKey, stop = () => { e.preventDefault(); e.stopPropagation(); };
    if (k === 's' && !s) { stop(); save(current()); }
    else if (k === 'p') { stop(); picker(s ? '>' : ''); }
    else if (k === 'o' && s) { stop(); picker('@'); }
    else if (k === 'g' && !s) { stop(); picker(':'); }
    else if (k === 'f' && s) { stop(); view('find'); }
    else if (k === 'h' && s) { stop(); K.replacing = true; view('find'); }
    else if (k === 'e' && s) { stop(); view('files'); }
    else if (k === 'g' && s) { stop(); view('scm'); }
    else if (k === 'w' && !s) { stop(); const g = focused(), t = tabOf(g); if (t) close(g, t); }
    else if (k === 'b' && !s) { stop(); flipSide(); }
    else if (c === 'Backslash' && !s) { stop(); split(); }
    else if (c === 'Backquote') { stop(); flipPanel(); }
    else if (k === 'tab' || k === 'pagedown' || k === 'pageup') { if ((k === 'pagedown' || k === 'pageup') && s) return; stop(); nextTab(k === 'pageup' || (k === 'tab' && s) ? -1 : 1); }
    else if (c === 'Digit1' || c === 'Digit2') { const g = groups[c === 'Digit1' ? 0 : 1]; if (g) { stop(); focusGroup(g); (g.ed && !g.edBox.hidden ? g.ed : g.tabsEl.querySelector('[aria-selected=true]'))?.focus(); } }
  }, true);
  addEventListener('beforeunload', (e) => { if ([...docs.values()].some((d) => d.dirty)) e.preventDefault(); });

  // ---- what changed elsewhere: Claude, git, another window. git status only for the open repo, and only then ----
  let rechecking = false, soonAt = 0;
  async function recheck(now) {
    if (!K.repo || (rechecking && !now)) return;
    rechecking = true;
    try {
      await changes();
      const open = [...docs.values()].filter((d) => (d.model || d.text != null) && !d.state);
      if (open.length) {
        const v = await desk('desk_stat', { paths: open.map((d) => d.path) }).catch(() => null);
        for (const s of v || []) {
          const d = docs.get(s.path);
          if (d && !s.gone && (s.size !== d.size || s.mtime !== d.mtime)) await reread(d);
        }
      }
      for (const g of groups) {
        for (const t of g.tabs) if (t.kind === 'diff' && !t.mine) t.cold = true;
        if (tabOf(g)?.kind === 'diff' && !tabOf(g).mine) show(g, true);
      }
    } finally { rechecking = false; }
  }
  const soon = () => { clearTimeout(soonAt); soonAt = setTimeout(() => recheck(), 1500); };
  addEventListener('focus', soon);
  document.addEventListener('visibilitychange', () => { if (!document.hidden) soon(); });
  setInterval(() => { if (!document.hidden && document.hasFocus()) recheck(); }, 30000);
  setInterval(() => { if (!document.hidden && K.repo && K.ai) { sessionsLoad(); if (K.sessions.find((s) => s.sid === K.sid)?.busy) logLoad(); } }, 20000);


  /** News of the assistant, held open as the assistant's page does, for the answers of Claude and whether it is connected. */
  async function run() {
    let wait = 1000, misses = 0;
    for (;;) {
      try {
        const v = await call('state', { have: K.have, feed: K.last, wait: K.ready && !K.lost }, 45000);
        const first = !K.ready, back = !!K.lost;
        skew = v.now - Date.now();
        for (const [name, p] of Object.entries(v.parts || {})) K.have[name] = p.sum;
        if (v.last < K.last) K.feed = [];
        const known = new Set(K.feed.map((x) => x.n)), fresh_ = (v.feed || []).filter((x) => !known.has(x.n));
        K.feed = [...K.feed, ...fresh_].slice(-1500);
        K.last = v.last;
        pending = pending.filter((p) => !K.feed.some((x) => x.cid === p.cid));
        K.ready = true; K.lost = ''; wait = 1000; misses = 0;
        // Nothing of the assistant is shown before Claude is connected.
        const ai = v.claude?.state === 'ready' || v.claude?.state === 'lost';
        if (ai !== K.ai) { K.ai = ai; frame(); drawSide(); drawPrompt(); if (ai) { sessionsLoad(); logLoad(); } }
        if (first || back) { drawStatus(); drawPrompt(); }
        else if (fresh_.some((x) => x.sid)) {
          drawPrompt();
          if (fresh_.some((x) => x.sid && x.type !== 'me')) { soon(); if (!K.sessions.some((s) => s.sid === K.sid)) sessionsLoad(); }
        }
      } catch (e) {
        if (e.closed && ++misses >= 3) { vault.removeItem('dd-key'); return closed('Link này hết hiệu lực', 'Trợ lý đã đổi khoá, tắt bản web, hoặc đã khởi động lại.'); }
        if (!K.lost) { K.lost = 'Mất nối với máy tính'; drawStatus(); }
        await later(wait);
        wait = Math.min(wait * 2, 15000);
      }
    }
  }

  // ---- one repository at a time ----
  async function choose(r) {
    if (!r || r.name === K.repo?.name) return;
    if ([...docs.values()].some((d) => d.dirty) && !await sure('Đổi repo?', 'Có file chưa lưu. Đổi repo thì mất những thay đổi đó.', 'Đổi repo', true)) return drawSide();
    for (const g of groups) for (const t of g.tabs) drop(t);
    for (const g of groups) { g.ed?.setModel(null); g.twin?.setModel(null); }
    for (const d of docs.values()) d.model?.dispose();
    docs.clear();
    for (const g of groups.slice(1)) { g.ed?.dispose(); g.twin?.dispose(); }
    groups = [groups[0]];
    Object.assign(groups[0], { tabs: [], active: null, shown: null });
    focusAt = 0;
    K.repo = r;
    const s = kept();
    // Pages of an older version kept one list of tabs.
    const was = s.groups || (s.tabs ? [{ tabs: s.tabs, active: null }] : []);
    Object.assign(K, { view: s.view || 'files', open: new Set(s.open || []), kids: {}, sid: s.sid || '', log: [], changes: null, found: null, picked: '', recent: s.recent || [], timeline: !!s.timeline });
    localStorage.setItem('dd-code-repo', r.name);
    G.repo();
    was.slice(0, 2).forEach((sg, i) => {
      if (i === 1) groups.push(makeGroup());
      const g = groups[i];
      for (const x of sg.tabs || []) {
        if (!['file', 'diff', 'rev', 'at', 'view'].includes(x.kind) || !x.path || inGit(x.path)) continue;
        const t = { ...x, key: keyOf(x), cold: true };
        if (!g.tabs.some((y) => y.key === t.key)) g.tabs.push(t);
      }
      g.active = g.tabs.some((t) => t.key === sg.active) ? sg.active : g.tabs[0]?.key ?? null;
    });
    if (groups[1] && !groups[1].tabs.length) groups.pop();
    focusAt = Math.min(s.focus || 0, groups.length - 1);
    frame(); drawGroups(); drawSide(); drawPrompt();
    for (const g of groups) { drawTabs(g); show(g, true); }
    changes();
    logLoad();
  }

  async function start() {
    groups = [makeGroup()];
    frame(); drawGroups(); drawSide(); drawTabs(groups[0]); paint(groups[0], null); drawStatus(); drawPrompt();
    app.replaceChildren(shell);
    monaco().then(() => drawStatus());
    run();
    for (let n = 0; ; n++) {
      try {
        // Names at once; branch and changes of each a moment later.
        K.repos = await desk('desk_repos', { quick: true }, 30000);
        break;
      } catch (e) {
        if (e.closed && n >= 2) return;
        await later(Math.min(15000, 1000 * 2 ** n));
      }
    }
    K.ready = true;
    const was = localStorage.getItem('dd-code-repo');
    if (K.repos.length) await choose(K.repos.find((r) => r.name === was) || K.repos[0]); else drawSide();
    desk('desk_repos', {}, 60000).then((all) => {
      for (const x of all || []) { const r = K.repos.find((y) => y.name === x.name); if (r) Object.assign(r, { branch: x.branch, changed: x.changed }); }
      put(srepo, repoPick());
      if (K.view === 'tasks') drawSide();
    }).catch(() => {});
  }
  // The page around this frame may ask for a file to be opened, such as from the changes of a job. Only that page, from
  // this origin, and only a repository and a path inside it, as any other way of opening takes them.
  addEventListener('message', async (e) => {
    const m = e.data;
    if (window.parent === window || e.source !== window.parent || e.origin !== location.origin || !m || m.rsp !== 'open') return;
    const repo = typeof m.repo === 'string' ? m.repo : '', path = typeof m.path === 'string' ? m.path.slice(0, 1000) : '';
    if (!repo || !path || inGit(path)) return;
    for (let n = 0; n < 150 && !K.repos?.length; n++) await later(200);
    const r = (K.repos || []).find((x) => x.name === repo);
    if (!r) return toast('Trang Code chưa biết repo ' + repo);
    if (r.name !== K.repo?.name) await choose(r);
    if (K.repo?.name === r.name) openFile(path);
  });
  start();
})();
