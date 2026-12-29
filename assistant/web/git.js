'use strict';
/** History, the timeline of a file and blame for the page "Code". code.js gives the tools in `x` and calls what this returns. */
function gitView(x) {
  const { el, put, glyph, ib, badge, vlist, ago, when, short, nameOf, dirOf, toast, desk, lane, K, btn } = x;
  const ZERO = /^0+$/;
  const firstLine = (s) => String(s || '').split('\n')[0];

  // ================= history: commits newest first, with their graph =================
  const H = { items: [], more: false, busy: false, error: '', q: '', author: '', path: '', branch: '', all: false, filters: false,
    open: new Set(), shows: new Map(), compare: null, one: null, branches: null };
  let lanes = [], colors = 0, widest = 1, rows = [];

  /** Where a commit stands in the graph: its column, the lanes above and below it, and the lines from it to its parents.
   * Lanes keep their column until they end, so lines that only pass are straight. */
  function place(c) {
    const top = lanes.slice();
    let col = lanes.findIndex((l) => l && l.h === c.hash), color;
    if (col < 0) { col = lanes.findIndex((l) => !l); if (col < 0) col = lanes.length; color = colors++; } else color = lanes[col].c;
    const into = [];
    lanes.forEach((l, j) => { if (l && l.h === c.hash && j !== col) { into.push(j); lanes[j] = null; } });
    lanes[col] = c.parents.length ? { h: c.parents[0], c: color } : null;
    const outs = c.parents.length ? [col] : [];
    for (const p of c.parents.slice(1)) {
      let k = lanes.findIndex((l) => l && l.h === p);
      if (k < 0) { k = lanes.findIndex((l) => !l); if (k < 0) k = lanes.length; lanes[k] = { h: p, c: colors++ }; }
      outs.push(k);
    }
    while (lanes.length && !lanes[lanes.length - 1]) lanes.pop();
    widest = Math.max(widest, top.length, lanes.length, col + 1);
    return { col, color, top, bottom: lanes.slice(), into, outs };
  }

  const NS = 'http://www.w3.org/2000/svg', LW = 12, RH = 22;
  /** The graph's part of one row, drawn for that row only. */
  function graph(r) {
    const s = document.createElementNS(NS, 'svg'), w = Math.min(widest, 12) * LW + 4;
    for (const [k, v] of [['width', w], ['height', RH], ['aria-hidden', 'true'], ['class', 'gr']]) s.setAttribute(k, String(v));
    const X = (j) => LW / 2 + j * LW + 2;
    const path = (d, cls) => { const p = document.createElementNS(NS, 'path'); p.setAttribute('d', d); p.setAttribute('class', cls); s.append(p); };
    const line = (x1, y1, x2, y2, c) => path(x1 === x2 ? `M${x1} ${y1}V${y2}` : `M${x1} ${y1}C${x1} ${(y1 + y2) / 2} ${x2} ${(y1 + y2) / 2} ${x2} ${y2}`, 'ln ln' + (c % 6));
    const g = r.c?.g, commitRow = r.c && !r.under;
    if (!g) {
      if (commitRow) path(`M${X(0) - 3} ${RH / 2}a3 3 0 1 0 6 0a3 3 0 1 0-6 0`, 'nd nd0');
      return s;
    }
    if (commitRow) {
      g.top.forEach((l, j) => { if (l) j === g.col || g.into.includes(j) ? line(X(j), 0, X(g.col), RH / 2, l.c) : line(X(j), 0, X(j), RH, l.c); });
      g.outs.forEach((k) => { const l = g.bottom[k]; if (l) line(X(g.col), RH / 2, X(k), RH, l.c); });
      const head = r.c.refs?.some((f) => f.head), rr = head ? 4.5 : 3.5;
      path(`M${X(g.col) - rr} ${RH / 2}a${rr} ${rr} 0 1 0 ${rr * 2} 0a${rr} ${rr} 0 1 0-${rr * 2} 0`, 'nd nd' + (g.color % 6) + (r.c.parents.length > 1 ? ' merge' : '') + (head ? ' head' : ''));
    } else g.bottom.forEach((l, j) => { if (l) line(X(j), 0, X(j), RH, l.c); });
    return s;
  }

  function build() {
    rows = [];
    const under = (c, s) => {
      if (!s || s === 'wait') return rows.push({ c, under: true, wait: true });
      if (s.no) return rows.push({ c, under: true, why: s.no });
      rows.push({ c, under: true, info: s });
      for (const f of s.files) rows.push({ c, under: true, f });
      if (s.cut) rows.push({ c, under: true, why: 'Còn nhiều file nữa, không hiện hết.' });
      if (!s.files.length) rows.push({ c, under: true, why: 'Commit này không đổi file nào.' });
    };
    if (H.compare) {
      for (const f of H.compare.files) rows.push({ f, cmp: true });
      if (!H.compare.files.length) rows.push({ why: 'Hai bản giống nhau.' });
      return;
    }
    if (H.one) { rows.push({ c: H.one }); under(H.one, H.shows.get(H.one.hash)); return; }
    for (const c of H.items) {
      rows.push({ c });
      if (H.open.has(c.hash)) under(c, H.shows.get(c.hash));
    }
    if (H.busy || H.more) rows.push({ tail: true });
    else if (H.error) rows.push({ why: H.error });
    else if (!H.items.length) rows.push({ why: H.q || H.author || H.path ? 'Không có commit nào như vậy.' : 'Chưa có commit nào.' });
  }

  const KIND = { head: 'HEAD', branch: '', remote: '', tag: '' };
  const refChip = (f) => el('span.ref.' + f.kind + (f.head ? '.on' : ''), { title: { branch: 'Nhánh ', remote: 'Nhánh trên server ', tag: 'Tag ', head: '' }[f.kind] + f.name }, KIND[f.kind] || f.name);
  const counts = (f) => f.binary ? el('span.tag', null, 'nhị phân') : el('span.tag', null, el('span.plus', null, '+' + (f.add ?? 0)), ' ', el('span.minus', null, '−' + (f.del ?? 0)));
  const letter = (s) => el('span.st.st' + s, { title: x.states()[s] || s }, s);

  const list = vlist({
    id: 'hist', role: 'tree', label: 'Lịch sử commit',
    count: () => rows.length,
    row(i) {
      const r = rows[i];
      if (r.tail) return el('div', { role: 'treeitem', 'aria-busy': 'true' }, el('span.ghost'));
      if (r.why && !r.c) return el('div.note', { role: 'treeitem' }, el('span.soft', null, r.why));
      if (r.cmp) return fileRow(r, null);
      if (!r.under) {
        const c = r.c, open = H.open.has(c.hash) || H.one === c;
        return el('div.crow' + (open ? '.sel' : ''), { role: 'treeitem', 'aria-level': '1', 'aria-expanded': String(open), title: `${c.subject}\n${c.author} · ${when(c.time)} · ${short(c.hash)}` },
          graph(r), el('span.nm', null, c.subject), (c.refs || []).slice(0, 4).map(refChip), el('span.who', null, c.author), el('span.tag.when', null, ago(c.time)));
      }
      if (r.wait) return el('div', { role: 'treeitem', 'aria-level': '2', 'aria-busy': 'true' }, graph(r), el('span.ghost'));
      if (r.why) return el('div', { role: 'treeitem', 'aria-level': '2' }, graph(r), el('span.soft', null, r.why));
      if (r.info) {
        const s = r.info, more = s.message.includes('\n');
        return el('div.info', { role: 'treeitem', 'aria-level': '2', title: s.message },
          graph(r), el('code', null, short(s.hash)), el('span.soft', null, `${s.author} · ${when(s.time)}`),
          el('button.ib', { type: 'button', title: 'Chép mã commit', 'aria-label': 'Chép mã commit', onclick: (e) => { e.stopPropagation(); copy(s.hash); } }, '⧉'),
          more ? el('span.soft.msg', null, s.message.split('\n').slice(1).join(' ').trim()) : null);
      }
      return fileRow(r, r.c);
    },
    pick(i) {
      const r = rows[i];
      if (!r) return;
      if (r.f) return openFile(r);
      if (r.c && !r.under && H.one !== r.c) expand(r.c);
    },
    key(e, i) {
      const r = rows[i];
      if (!r?.c || r.under) return;
      if (e.key === 'ArrowRight' && !H.open.has(r.c.hash)) { e.preventDefault(); expand(r.c); }
      if (e.key === 'ArrowLeft' && H.open.has(r.c.hash)) { e.preventDefault(); expand(r.c); }
    },
    after(b, n) { if (b >= n - 2 && H.more && !H.busy && !H.compare && !H.one) load(false); },
  });
  function fileRow(r, c) {
    const f = r.f;
    return el('div.file', { role: 'treeitem', 'aria-level': c ? '2' : '1', title: (f.from ? f.from + ' → ' : '') + f.path },
      c ? graph(r) : null, el('span.indent'), letter(f.status), badge(f.path), el('span.nm', null, nameOf(f.path)), el('span.tag.dir', null, f.from ? nameOf(f.from) + ' →' : dirOf(f.path)), counts(f));
  }
  function openFile(r) {
    const f = r.f;
    if (r.cmp) return x.openRev({ path: f.path, from: f.from, rev: H.compare.b, base: H.compare.a, label: `${H.compare.an} ↔ ${H.compare.bn}` });
    x.openRev({ path: f.path, from: f.from, rev: r.c.hash, base: r.c.parents[0] || '' });
  }
  async function copy(text) {
    try { await navigator.clipboard.writeText(text); toast('Đã chép ' + short(text)); } catch { toast('Mã commit: ' + text); }
  }
  function paintList() { build(); list.paint(); }
  function show(c) {
    const s = H.shows;
    if (s.has(c.hash)) return;
    s.set(c.hash, 'wait');
    if (s.size > 200) s.delete(s.keys().next().value);
    desk('desk_commit_show', { hash: c.hash }).then((v) => s.set(c.hash, v)).catch((e) => s.set(c.hash, { no: e.message })).finally(paintList);
  }
  function expand(c) {
    if (H.open.has(c.hash)) H.open.delete(c.hash); else { H.open.add(c.hash); show(c); }
    paintList();
  }

  /** The next page, or the first one again. One question at a time; one overtaken is dropped. */
  async function load(reset) {
    if (!K.repo) return;
    if (reset) { H.items = []; H.more = false; H.error = ''; H.open.clear(); lanes = []; colors = 0; widest = 1; list.cur = 0; list.box.scrollTop = 0; }
    H.busy = true;
    paintList();
    const from = H.items.length, filtered = !!(H.q || H.author || H.path);
    let why = '';
    const v = await lane('log', () => desk('desk_log', { n: 100, from, q: H.q, author: H.author, path: H.path, branch: H.all ? '' : H.branch, all: H.all, follow: !!H.path }))
      .catch((e) => { why = e.stale ? '' : e.message; return undefined; });
    if (v === null) return;
    H.busy = false;
    if (v && from === H.items.length) {
      for (const c of v.items) { c.g = filtered ? null : place(c); H.items.push(c); }
      H.more = !!v.more;
    } else if (!v) H.error = why;
    paintList();
  }


  // ---- the head of the history: words, and behind "Lọc" author, file and branch ----
  const words = el('input', { type: 'search', placeholder: 'Tìm trong lời commit', 'aria-label': 'Tìm trong lời commit', spellcheck: false });
  const author = el('input', { type: 'search', placeholder: 'Người viết', 'aria-label': 'Người viết', spellcheck: false });
  const file = el('input', { type: 'search', placeholder: 'File hoặc thư mục', 'aria-label': 'File hoặc thư mục', spellcheck: false });
  const branch = el('select', { 'aria-label': 'Nhánh' });
  const apply = () => { H.q = words.value.trim(); H.author = author.value.trim(); H.path = file.value.trim().replace(/\\/g, '/').replace(/^\/+/, ''); H.one = null; load(true); drawHead(); };
  for (const i of [words, author, file]) {
    i.addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); apply(); } });
    i.addEventListener('search', () => { if (!i.value) apply(); });
  }
  branch.addEventListener('change', () => { H.all = branch.value === '*'; H.branch = H.all ? '' : branch.value; load(true); });
  const head = el('div.hhead');
  function drawHead() {
    if (H.compare) {
      const c = H.compare;
      return put(head, el('div.hmode', null, el('span.nm', { title: `${c.an} (${short(c.a)}) ↔ ${c.bn} (${short(c.b)})` }, `${c.an} ↔ ${c.bn}`), el('span.soft', null, `${c.files.length} file`),
        ib('close', 'Về lịch sử', () => { H.compare = null; paintList(); drawHead(); })));
    }
    if (H.one) return put(head, el('div.hmode', null, el('span.nm', null, 'Commit ' + short(H.one.hash)), ib('close', 'Về lịch sử', () => { H.one = null; paintList(); drawHead(); })));
    const opts = [['', 'Nhánh đang mở'], ['*', 'Mọi nhánh'], ...(H.branches?.local || []).map((b) => [b, b]), ...(H.branches?.remote || []).map((b) => [b, b])];
    put(branch, opts.map(([v, n]) => el('option', { value: v, selected: v === (H.all ? '*' : H.branch) }, n)));
    const on = H.filters || H.author || H.path;
    put(head, el('div.line', null, words), on ? [el('div.line', null, author), el('div.line', null, file), el('div.line', null, branch)] : null,
      H.q || H.author || H.path ? el('p.soft.hint', null, 'Đang lọc: không vẽ nhánh.') : null);
  }
  const root = el('div.pane.hist', null, head, list.box);

  async function branchesLoad() {
    H.branches = await desk('desk_branches').catch(() => null);
    drawHead();
  }

  /** Two branches, tags or commits, file by file. */
  async function compare() {
    if (!K.repo) return;
    const v = await desk('desk_branches').catch((e) => { toast(e.message); return null; });
    if (!v) return;
    const names = [...v.local, ...v.remote, ...(v.tags || [])];
    const a = el('input', { list: 'git-refs', value: v.current || '', 'aria-label': 'Bản cũ', spellcheck: false });
    const b = el('input', { list: 'git-refs', value: '', 'aria-label': 'Bản mới', spellcheck: false });
    const d = await x.dialog('So sánh hai bản', [
      el('label.field', null, el('span', null, 'Bản cũ: nhánh, tag hoặc mã commit'), a),
      el('label.field', null, el('span', null, 'Bản mới'), b),
      el('datalist', { id: 'git-refs' }, names.slice(0, 800).map((n) => el('option', { value: n }))),
    ], 'So sánh');
    if (!d) return;
    const [an, bn] = [a.value.trim(), b.value.trim()];
    if (!an || !bn) return toast('Bạn điền cả hai bản nhé');
    const r = await desk('desk_compare', { a: an, b: bn }, 60000).catch((e) => { toast(e.message); return null; });
    if (!r) return;
    H.compare = { ...r, an, bn };
    list.cur = 0;
    x.view('history');
    paintList(); drawHead();
  }

  /** One commit, opened from blame: from the list if it is there, else on its own. */
  async function openCommit(hash) {
    x.view('history');
    H.compare = null;
    const at = H.items.find((c) => c.hash === hash);
    if (at) {
      H.one = null;
      if (!H.open.has(hash)) expand(at); else paintList();
      drawHead();
      const i = rows.findIndex((r) => r.c === at && !r.under);
      if (i >= 0) { list.cur = i; list.reveal(i); list.box.focus(); }
      return;
    }
    const v = await desk('desk_commit_show', { hash }).catch((e) => { toast(e.message); return null; });
    if (!v) return;
    H.shows.set(v.hash, v);
    H.one = { hash: v.hash, parents: v.parents, author: v.author, time: v.time, subject: firstLine(v.message), refs: v.refs };
    list.cur = 0;
    paintList(); drawHead();
    list.box.focus();
  }

  function fileHistory(path) {
    H.filters = true; H.compare = null; H.one = null;
    file.value = path;
    x.view('history');
    apply();
  }

  // ================= the timeline of the open file, under the explorer, folded at first =================
  const T = { path: '', items: [], busy: false, more: false, error: '' };
  const tlName = el('span.soft.tlname');
  const tlBody = el('div.tlbody', { role: 'list', 'aria-label': 'Commit của file đang mở' });
  const tl = el('details.timeline', { ontoggle: () => { K.timeline = tl.open; x.keep(); if (tl.open) follow(true); } }, el('summary', null, el('span', null, 'Lịch sử file'), tlName), tlBody);
  function follow(force) {
    const t = x.current(), path = t && ['file', 'rev', 'at'].includes(t.kind) ? t.path : '';
    tlName.textContent = path ? nameOf(path) : '';
    if (!tl.open || (!force && path === T.path)) return;
    Object.assign(T, { path, items: [], more: false, error: '', busy: !!path });
    drawTl();
    if (!path) return;
    lane('timeline', () => desk('desk_log', { path, n: 50, follow: true })).then((v) => {
      if (v === null) return;
      Object.assign(T, { items: v.items || [], more: !!v.more, busy: false });
      drawTl();
    }).catch((e) => { if (e.stale) return; Object.assign(T, { error: e.message, busy: false }); drawTl(); });
  }
  function drawTl() {
    if (!T.path) return put(tlBody, el('p.soft.pad', null, 'Mở một file để xem các commit của nó.'));
    if (T.busy) return put(tlBody, [0, 1, 2].map(() => el('div.tlrow', { 'aria-busy': 'true' }, el('span.ghost'))));
    if (T.error) return put(tlBody, el('p.soft.pad', null, T.error));
    if (!T.items.length) return put(tlBody, el('p.soft.pad', null, 'File này chưa có trong commit nào.'));
    put(tlBody, T.items.map((c) => el('button.tlrow', { type: 'button', role: 'listitem', title: `${c.subject}\n${c.author} · ${when(c.time)}`, onclick: () => x.openRev({ path: T.path, rev: c.hash }) },
      el('i.tldot', { 'aria-hidden': 'true' }), el('span.nm', null, c.subject), el('span.tag', null, `${c.author.split(' ').pop()} · ${ago(c.time)}`))),
    el('button.link.pad', { type: 'button', onclick: () => fileHistory(T.path) }, T.more ? 'Xem thêm trong Lịch sử' : 'Mở trong Lịch sử'));
  }


  // ================= blame: quiet words at the end of the line, a margin on demand, a card on hover =================
  const B = new Map();
  /** A blame is good for one saved version, or for one version of the edits it was asked with. */
  const bkey = (d) => d.dirty ? 'v' + d.model?.getAlternativeVersionId() : 's' + d.stamp;
  function at(e, line) {
    const L = e.lines;
    let lo = 0, hi = L.length - 1;
    while (lo <= hi) {
      const m = (lo + hi) >> 1, [s, n] = L[m];
      if (line < s) hi = m - 1; else if (line >= s + n) lo = m + 1; else return { hash: L[m][2], first: s === line, ...e.commits[L[m][2]] };
    }
    return null;
  }
  const mine = (c) => ZERO.test(c.hash);
  const words_ = (c) => mine(c) ? 'Bạn, chưa commit' : `${c.author}, ${ago(c.time)} · ${firstLine(c.summary).slice(0, 80)}`;
  const docIn = (g) => { const t = x.tabOf(g), d = t?.kind === 'file' ? x.docs.get(t.path) : null; return d?.model && !d.state && !d.large && g.shown === t ? d : null; };

  function cursor(g) {
    clearTimeout(g.bwait);
    if (g === x.focused()) follow(false);
    const d = docIn(g);
    if (!d || !g.ed) { quiet(g); return; }
    const e = B.get(d.path);
    if (e && e.key === bkey(d)) return deco(g, d, e);
    // Lines move with edits: words for an older version would stand on the wrong line.
    if (d.dirty) quiet(g);
    g.bwait = setTimeout(() => fetchBlame(g, d), d.dirty ? 900 : 200);
  }
  function quiet(g) {
    g.bcol?.clear();
    g.bline = null;
    if (g.bmargin) margin(g);
    if (g === x.focused()) x.drawStatus();
  }
  async function fetchBlame(g, d) {
    const key = bkey(d);
    let stash;
    if (d.dirty) {
      stash = d.model.getValue();
      // As on disk, so git compares like with like.
      if (x.eolOf(d) === 'crlf') stash = stash.replace(/\n/g, '\r\n');
      if (d.bom) stash = '\ufeff' + stash;
      if (stash.length > x.big) return;
    }
    const v = await lane('blame', () => desk('desk_blame', stash == null ? { path: d.path } : { path: d.path, stash })).catch(() => undefined);
    if (v === null) return;
    B.set(d.path, { key, none: !v || !!(v.none || v.big || v.secret), commits: v?.commits || {}, lines: (v?.lines || []).slice().sort((a, b) => a[0] - b[0]) });
    if (B.size > 30) B.delete(B.keys().next().value);
    if (docIn(g) === d) cursor(g);
  }
  function deco(g, d, e) {
    const M = x.monaco(), line = g.ed.getPosition()?.lineNumber || 1, c = e.none ? null : at(e, line);
    g.bcol ||= g.ed.createDecorationsCollection();
    if (c) {
      const end = d.model.getLineMaxColumn(line);
      g.bcol.set([{ range: new M.Range(line, end, line, end), options: { description: 'blame', showIfCollapsed: true, after: { content: '\u2003\u2003' + words_(c), inlineClassName: 'blame-after' } } }]);
    } else g.bcol.clear();
    g.bline = c ? { path: d.path, line, c } : null;
    if (K.margin && g.bmargin !== e) margin(g);
    if (g === x.focused()) x.drawStatus();
  }

  /** The margin of names, in place of the line numbers: the first line of each run says who and when. */
  function margin(g) {
    if (!g.ed) return;
    const d = docIn(g), e = d && B.get(d.path), ok = K.margin && e && e.key === bkey(d) && !e.none;
    g.bmargin = ok ? e : null;
    g.ed.updateOptions(ok ? { lineNumbersMinChars: 30, lineNumbers: (n) => label(e, n) } : { lineNumbersMinChars: 5, lineNumbers: 'on' });
  }
  function label(e, n) {
    const c = at(e, n);
    if (!c || !c.first) return String(n);
    const who = (mine(c) ? 'Bạn' : String(c.author || '')).slice(0, 14).padEnd(14);
    return `${who} ${(mine(c) ? 'chưa commit' : ago(c.time).replace(' trước', '')).padStart(11)} ${String(n).padStart(5)}`;
  }
  function flipMargin() {
    K.margin = !K.margin;
    x.keep();
    for (const g of x.groups()) margin(g);
    toast(K.margin ? 'Đang hiện tên người viết từng đoạn' : 'Đã ẩn cột tên người viết');
  }

  // ---- the card of one line's commit: on hover at the end of the line or over the margin, or from the status line ----
  const card = el('div.bcard', { role: 'dialog', 'aria-label': 'Commit của dòng này', hidden: true });
  document.body.append(card);
  let hideAt = 0;
  const hide = () => { clearTimeout(hideAt); card.hidden = true; };
  const hideSoon = () => { clearTimeout(hideAt); hideAt = setTimeout(() => { if (!card.matches(':hover') && !card.contains(document.activeElement)) hide(); }, 300); };
  card.addEventListener('mouseenter', () => clearTimeout(hideAt));
  card.addEventListener('mouseleave', hideSoon);
  card.addEventListener('focusout', () => setTimeout(() => { if (!card.contains(document.activeElement)) hideSoon(); }));
  card.addEventListener('keydown', (e) => { if (e.key === 'Escape') { e.stopPropagation(); hide(); x.focused()?.ed?.focus(); } });
  function cardFor(g, line, px, py, focus) {
    const d = docIn(g), e = d && B.get(d.path), c = e && !e.none && at(e, line);
    if (!c) return;
    put(card,
      el('div.bh', null, el('strong', null, mine(c) ? 'Bạn' : c.author), el('span.soft', { title: mine(c) ? '' : when(c.time) }, mine(c) ? 'chưa commit' : ago(c.time))),
      el('p.bm', null, mine(c) ? 'Dòng này có thay đổi chưa commit.' : c.summary),
      mine(c) ? null : el('div.row', null, el('code', null, short(c.hash)),
        btn('Mở commit', () => { hide(); openCommit(c.hash); }),
        btn('Xem thay đổi', () => { hide(); x.openRev({ path: c.path || d.path, from: c.from && c.from !== (c.path || d.path) ? c.from : '', rev: c.hash, base: c.prev || '' }); })));
    card.hidden = false;
    const w = card.offsetWidth, h = card.offsetHeight;
    card.style.left = Math.max(8, Math.min(px, innerWidth - w - 8)) + 'px';
    card.style.top = (py + 18 + h > innerHeight - 8 ? Math.max(8, py - h - 10) : py + 18) + 'px';
    if (focus) card.querySelector('button')?.focus();
  }
  function attach(g, ed) {
    const MT = x.monaco().editor.MouseTargetType;
    let wait = 0;
    ed.onMouseMove((ev) => {
      clearTimeout(wait);
      const tg = ev.target, p = tg.position, model = ed.getModel();
      if (!p || !model) return hideSoon();
      const end = (tg.type === MT.CONTENT_TEXT || tg.type === MT.CONTENT_EMPTY) && g.bline && p.lineNumber === g.bline.line && p.column >= model.getLineMaxColumn(p.lineNumber);
      const side = K.margin && g.bmargin && tg.type === MT.GUTTER_LINE_NUMBERS;
      if (!end && !side) return hideSoon();
      const { posx, posy } = ev.event;
      wait = setTimeout(() => cardFor(g, p.lineNumber, posx, posy), 350);
    });
    ed.onMouseLeave(() => { clearTimeout(wait); hideSoon(); });
    ed.onDidScrollChange(() => hide());
  }
  /** The card for the line of the cursor, by keyboard. */
  function lineCommit() {
    const g = x.focused(), p = g?.ed?.getPosition();
    if (!p || !g.bline) return toast('Chưa có blame cho dòng này');
    const v = g.ed.getScrolledVisiblePosition(p), r = g.ed.getDomNode().getBoundingClientRect();
    cardFor(g, p.lineNumber, r.left + (v?.left ?? 40), r.top + (v?.top ?? 0) + (v?.height ?? 18) - 14, true);
  }
  function status() {
    const g = x.focused(), b = g?.bline;
    if (!b) return null;
    const c = b.c;
    return { text: mine(c) ? 'Bạn, chưa commit' : `${c.author}, ${ago(c.time)}`, title: mine(c) ? 'Dòng này chưa được commit' : `${c.summary}\n${short(c.hash)} · ${when(c.time)}`,
      open: () => cardFor(g, b.line, innerWidth / 2, innerHeight - 24, true) };
  }

  // ---- what code.js calls ----
  return {
    history: () => root,
    timeline: () => tl,
    tools: () => [ib('filter', 'Lọc theo người viết, file, nhánh', (e) => { H.filters = !H.filters; e.currentTarget.setAttribute('aria-pressed', String(H.filters)); drawHead(); }, { 'aria-pressed': String(!!H.filters) }),
      ib('compare', 'So sánh hai nhánh hay commit…', compare), ib('again', 'Tải lại', () => { H.compare = null; H.one = null; drawHead(); load(true); branchesLoad(); })],
    shown() { drawHead(); if (!H.items.length && !H.busy && !H.compare && !H.one) { load(true); branchesLoad(); } else list.back(); },
    repo() {
      Object.assign(H, { items: [], more: false, busy: false, error: '', q: '', author: '', path: '', branch: '', all: false, filters: false, compare: null, one: null, branches: null });
      H.open.clear(); H.shows.clear(); B.clear();
      words.value = author.value = file.value = '';
      lanes = []; colors = 0; widest = 1;
      tl.open = !!K.timeline;
      T.path = '';
      paintList(); drawHead();
      hide();
    },
    reload() {
      B.clear();
      for (const g of x.groups()) cursor(g);
      if (H.items.length || H.busy) { load(true); branchesLoad(); }
      T.path = '';
      follow(true);
    },
    follow: () => follow(false),
    forget: (path) => B.delete(path),
    cursor, attach, margin, flipMargin, lineCommit, status, compare, fileHistory, openCommit,
  };
}
