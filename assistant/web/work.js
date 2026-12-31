'use strict';
/** The page of a job and of the assistant, the way Claude Code shows its work in VS Code: the steps of the session in
 * the talk, a line of what runs now above the box, a box with the place, the context and the model, and a side bar
 * with the changed code and the session. workView is the only name it adds.
 * Gives app.js: stream(at, rows, t, o) for the talk, composer(at, node, t) for the box, side(at) for the side bar,
 * button(at, t) for the head, heard(feed) for news, and most() for the height of the box. */
function workView(x) {
  const el = x.el;
  const MOST = 400; // steps drawn at once; "Xem trước đó" shows more
  const SHORT = 12; // lines of a change shown in the talk before "Xem hết"
  const USAGE = 300000; // the plan's usage is asked for at most this often
  const wide = () => matchMedia('(min-width:1000px)').matches;
  const clampW = (n) => Math.max(280, Math.min(900, Math.round(n) || 380));
  const prefs = (() => {
    try { const v = JSON.parse(localStorage.getItem('dd-work-side') || '{}'); return { w: clampW(Number(v.w)), shut: !!v.shut, split: !!v.split }; } catch { return { w: 380, shut: false, split: false }; }
  })();
  const keepPrefs = () => localStorage.setItem('dd-work-side', JSON.stringify(prefs));
  document.documentElement.style.setProperty('--wk-side', prefs.w + 'px');

  /** What is known of the steps of each session, by "task:12". */
  const T = new Map();
  /** The code each task changed, by task. */
  const C = new Map();
  /** What the owner opened or closed, so that a step drawn anew keeps it. */
  const folds = new Map();
  /** What belongs to the page of each key: the talk, the line above the box, its foot, the side bar. */
  const V = new Map();
  let cur = null, pageOpen = null, usage = null, usageAt = 0, usageAsk = null;

  // ---- words ----
  function took(ms) {
    const s = Math.max(0, Math.round((ms || 0) / 1000));
    if (s < 60) return s + ' giây';
    const m = Math.floor(s / 60);
    if (m < 60) return m + ' phút' + (s % 60 ? ' ' + s % 60 : '');
    return Math.floor(m / 60) + ' giờ' + (m % 60 ? ' ' + m % 60 + ' phút' : '');
  }
  const nameOf = (p) => String(p || '').split('/').pop();
  const firstLine = (s) => String(s || '').split('\n').find((l) => l.trim()) || '';
  const tok = (n) => (Number(n) || 0) >= 1000 ? Math.round(n / 1000).toLocaleString('vi-VN') + 'k' : String(Number(n) || 0);
  const STATES = { run: 'đang chạy', ok: 'xong', bad: 'lỗi', back: 'đang chạy nền', cut: 'đã dừng giữa chừng' };
  const model = (m) => {
    const g = /claude-([a-z]+)-(\d+)(?:-(\d{1,2}))?(?:-|$)/i.exec(String(m || ''));
    return g ? g[1][0].toUpperCase() + g[1].slice(1) + ' ' + g[2] + (g[3] ? '.' + g[3] : '') : String(m || '');
  };
  const keyOf = (at) => typeof at === 'number' ? 'task:' + at : 'assistant';
  const taskOf = (n) => (x.state().tasks || []).find((t) => t.task === n) || null;
  const runs = (t) => !!t && (t.status === 'fixing' || t.status === 'triaging');
  const waits = (t) => !!t && (t.status === 'waiting' || t.status === 'asking');
  const sr = (words) => el('span.wk-sr', null, words);
  const plusMinus = (a, d) => el('span.wk-n', null, el('span.plus', null, '+' + (a || 0)), ' ', el('span.minus', null, '−' + (d || 0)));

  function view(key) {
    let v = V.get(key);
    if (!v) {
      v = { key, node: el('div.wk-stream', { role: 'log', 'aria-label': 'Các bước' }), status: el('div.wk-status', { hidden: true }), foot: el('div.wk-foot'), send: null, area: null, go: null,
        rows: [], t: null, o: {}, spot: null, sbody: null, tab: null, panels: {}, sigs: {}, tops: {} };
      v.send = el('button.wk-send', { type: 'button', onclick: () => sendOrStop(v) });
      V.set(key, v);
    }
    return v;
  }

  // ---- the steps of a session, asked from where the page read last ----
  function stOf(key) {
    let st = T.get(key);
    if (!st) {
      st = { key, task: Number(key.slice(5)), items: [], byId: new Map(), late: new Map(), cursor: '', first: '', more: false, files: [], now: null, busy: false, since: 0,
        context: null, folder: '', branch: '', sid: '', asking: null, again: false, at: 0, loaded: false, limit: MOST, timer: 0, seen: '' };
      T.set(key, st);
    }
    return st;
  }
  function pull(st, back) {
    if (st.asking) {
      // Older steps are asked for once the look that runs is done.
      if (back) return st.asking.then(() => pull(st, true));
      st.again = true;
      return st.asking;
    }
    const v = { what: 'trace', task: st.task };
    if (back) v.before = st.first; else if (st.cursor) v.after = st.cursor;
    st.asking = x.call('ask', v, 40000).then((r) => take(st, r, back), () => {}).finally(() => {
      st.asking = null; st.at = Date.now();
      if (st.again) { st.again = false; pull(st); }
    });
    return st.asking;
  }
  const soon = (st, ms = 300) => { clearTimeout(st.timer); st.timer = setTimeout(() => pull(st), ms); };

  function take(st, r, back) {
    if (!r || r.no || r.gone) { st.loaded = true; return paint(st.key); }
    if (back) {
      const older = (r.items || []).filter((it) => !it.upd && !st.byId.has(it.id));
      for (const it of older) {
        st.byId.set(it.id, it);
        // What came for it later was read before it was.
        const u = st.late.get(it.id) || (it.shell && st.late.get('shell:' + it.shell));
        if (u) Object.assign(it, u);
      }
      st.items = [...older, ...st.items];
      st.first = r.first || st.first; st.more = !!r.more;
      st.limit += older.length;
    } else {
      if (r.fresh) { st.items = []; st.byId = new Map(); st.late = new Map(); st.first = r.first || ''; st.more = !!r.more; }
      for (const it of r.items || []) put(st, it);
      if (r.cursor) st.cursor = r.cursor;
    }
    Object.assign(st, { files: r.files || st.files, now: r.now || null, busy: !!r.busy, since: r.since || 0, context: r.context || st.context, folder: r.folder || st.folder, branch: r.branch || st.branch, sid: r.sid || st.sid, loaded: true });
    paint(st.key, back);
  }
  function put(st, it) {
    if (it.upd) {
      const { id, upd, ...rest } = it;
      const t = st.byId.get(id) || (it.shell ? st.items.find((y) => y.shell === it.shell) : null);
      if (t) { touched(st, t, rest); Object.assign(t, rest); } else st.late.set(id, rest);
      return;
    }
    const old = st.byId.get(it.id);
    if (old) { touched(st, old, it); Object.assign(old, it); return; }
    st.byId.set(it.id, it);
    st.items.push(it);
    touched(st, null, it);
  }
  /** An edit, or a commit, changes what the side bar shows: it is read again a moment later. */
  function touched(st, old, it) {
    const k = it.k || old?.k, done = it.state === 'ok' && old?.state !== 'ok';
    if ((k === 'edit' && (done || !old)) || (k === 'run' && done && /\bgit\b[^\n]*\bcommit\b/.test(it.cmd || old?.cmd || ''))) changesSoon(st.task);
  }

  // ---- the talk: steps of the session and the conversation, in the order they came ----
  /** For app.js: an empty holder, which keeps its place in the page while the talk inside it changes by itself. */
  function stream(at, rows, t, o = {}) {
    const key = keyOf(at), v = view(key);
    enter(key);
    Object.assign(v, { rows: rows || [], t: t || null, o });
    if (typeof at === 'number') {
      const st = stOf(key), sig = t ? `${t.rev}|${t.status}` : '';
      // A new state of the job, or a page that has not looked for a while.
      if (!st.loaded || st.seen !== sig || (!st.asking && Date.now() - st.at > 20000)) { st.seen = sig; soon(st, st.loaded ? 300 : 0); }
    }
    render(key);
    settle(key);
    return el('div.wk-hold', { 'data-keep': key });
  }
  function enter(key) {
    if (cur === key) return;
    cur = key;
    if (pageOpen && pageOpen !== key) pageOpen = null;
  }
  /** Puts the talk into the holder that is on the page, when it is a new one, and gives back where the owner was. */
  function settle(key) {
    queueMicrotask(() => {
      const v = V.get(key), hold = [...document.querySelectorAll('[data-keep]')].find((h) => h.dataset.keep === key);
      if (!v || !hold || hold.contains(v.node)) return;
      const b = hold.closest('.body');
      hold.append(v.node);
      if (b) b.scrollTop = !v.spot || v.spot.low ? b.scrollHeight : v.spot.top;
    });
  }
  document.addEventListener('scroll', (e) => {
    const b = e.target;
    if (!cur || !b.matches?.('.main>.body') || !b.contains(V.get(cur)?.node)) return;
    V.get(cur).spot = { top: b.scrollTop, low: b.scrollHeight - b.scrollTop - b.clientHeight < 60 };
  }, true);

  /** Everything the talk shows, oldest first, each with a name of its own and what it looks like now. */
  function entries(v) {
    const st = v.key === 'assistant' ? null : T.get(v.key);
    const trace = st?.items || [];
    const said = new Set(v.rows.filter((r) => r.type === 'me' && !r.action).map((r) => String(r.text || '').trim()));
    const all = [];
    for (const it of trace) {
      // What the owner said is in the conversation already.
      if (it.k === 'ask' && it.who === 'owner' && said.has(String(it.text || '').trim())) continue;
      all.push({ at: it.at || 0, it });
    }
    // The one-line steps of before are the same steps, shown once.
    const steps = !trace.length;
    let events = null;
    for (const r of v.rows) {
      if (r.type === 'events') {
        if (!steps) continue;
        if (events) { events.rows.push(r); continue; }
        all.push(events = { at: r.at || 0, rows: [r] });
        continue;
      }
      events = null;
      all.push({ at: r.at || 0, rows: [r] });
    }
    all.sort((a, b) => a.at - b.at);
    // Reads one after another are one line.
    const out = [];
    for (const e of all) {
      const last = out.at(-1);
      if (e.it?.k === 'read' && last?.reads) last.reads.push(e.it);
      else if (e.it?.k === 'read' && last?.it?.k === 'read') out[out.length - 1] = { at: last.at, reads: [last.it, e.it] };
      else out.push(e);
    }
    return out;
  }
  function render(key) {
    const v = V.get(key);
    if (!v) return;
    const st = key === 'assistant' ? null : T.get(key);
    const all = entries(v), limit = st?.limit || MOST, hidden = Math.max(0, all.length - limit);
    const want = [];
    if (hidden || st?.more) want.push({ key: 'older', sig: `${hidden}|${!!st?.asking}`, make: () => el('div.wk-older', null, el('button.btn', { type: 'button', 'data-f': 'older', onclick: () => older(key) }, 'Xem trước đó')) });
    if (st && !st.loaded && !all.length) want.push({ key: 'wait', sig: '', make: () => el('p.wk-dim', { role: 'status' }, 'Đang đọc các bước của phiên…') });
    for (const e of all.slice(hidden)) {
      if (e.it) {
        // A step that never ended while the session no longer runs was cut off.
        const it = st?.loaded && !st.busy && e.it.state === 'run' ? { ...e.it, state: 'cut' } : e.it, k = 'i:' + it.id;
        want.push({ key: k, sig: JSON.stringify(it) + (folds.get(k + '|all') ? '|all' : ''), make: () => step(st, it, k) });
      }
      else if (e.reads) { const k = 'g:' + e.reads[0].id; want.push({ key: k, sig: JSON.stringify(e.reads), make: () => reads(e.reads, k) }); }
      else {
        const r = e.rows[0], k = 'f:' + (r.n ?? r.cid ?? r.at) + (e.rows.length > 1 ? '+' : '');
        want.push({ key: k, sig: JSON.stringify(e.rows), make: () => x.talk(e.rows, !!v.o.link)[0] || el('span') });
      }
    }
    const b = v.node.closest('.body'), low = b && b.scrollHeight - b.scrollTop - b.clientHeight < 60;
    reconcile(v.node, want);
    // The end stays in sight only for an owner who is at the end.
    if (b && low) b.scrollTop = b.scrollHeight;
  }
  /** Only what changed is drawn anew; the rest stays as it is, with what is selected, open and focused in it. */
  function reconcile(box, want) {
    const had = new Map([...box.children].map((n) => [n.dataset.key, n]));
    const focus = document.activeElement && box.contains(document.activeElement) ? document.activeElement.dataset?.f : null;
    let at = box.firstElementChild;
    for (const w of want) {
      let n = had.get(w.key);
      had.delete(w.key);
      if (!n || n.dataset.sig !== w.sig) {
        const m = w.make();
        m.dataset.key = w.key; m.dataset.sig = w.sig;
        if (n) {
          const lost = n.contains(document.activeElement);
          n.replaceWith(m);
          if (at === n) at = m;
          if (lost && focus) m.querySelector(`[data-f="${focus}"]`)?.focus({ preventScroll: true });
        }
        n = m;
      }
      if (n === at) at = n.nextElementSibling; else box.insertBefore(n, at);
    }
    for (const n of had.values()) n.remove();
  }
  /** Older steps: those the page has, then those before them, without moving what the owner reads. */
  async function older(key) {
    const v = V.get(key), st = T.get(key), b = v?.node.closest('.body');
    const h = b?.scrollHeight || 0, top = b?.scrollTop || 0;
    const all = entries(v).length;
    if (st && all <= st.limit && st.more) await pull(st, true);
    else if (st) st.limit += MOST;
    render(key);
    if (b) b.scrollTop = top + (b.scrollHeight - h);
  }

  // ---- one step ----
  const fold = (k, open, summary, ...kids) => {
    const d = el('details', { open: folds.get(k) ?? open, ontoggle: () => folds.set(k, d.open) }, summary, kids);
    return d;
  };
  const ln = (verb, what, ...more) => el('div.wk-ln', null, el('span.wk-v', null, verb), what != null && what !== '' ? el('span.wk-w', null, what) : null, more);
  function when(it) {
    if (it.state === 'run' || (it.state === 'back' && !it.end)) return el('span.wk-t', { 'data-since': String(it.at || 0), 'aria-hidden': 'true' }, took(Date.now() - (it.at || 0)));
    return it.ms ? el('span.wk-t', null, took(it.ms)) : null;
  }
  const wrap = (it, kids) => el('div.wk-it.wk-' + it.k, { 'data-state': it.state || '' }, kids, it.state ? sr(', ' + (STATES[it.state] || it.state)) : null);
  function step(st, it, k) {
    switch (it.k) {
      case 'say': return el('div.wk-it.wk-say', null, x.rich(it.text));
      case 'ask': return ask(it, k);
      case 'run': return run(it, k);
      case 'edit': return edit(st, it, k);
      case 'read': return wrap(it, readLine(it));
      case 'web': return wrap(it, ln(it.tool === 'WebSearch' ? 'Tra web' : 'Mở trang', it.what, when(it)));
      case 'agent': return wrap(it, ln('Nhờ trợ lý phụ', it.note, when(it)));
      case 'skill': return wrap(it, ln('Dùng skill', it.name));
      case 'todo': return todo(it);
      case 'screen': return wrap(it, ln('Máy tính', it.text, when(it)));
      default: return wrap(it, ln('Dùng ' + (it.name || 'công cụ'), it.what, when(it)));
    }
  }
  function ask(it, k) {
    if (it.who === 'owner') return el('div.wk-it.wk-ask', null, el('div.msg.me', null, el('div.txt', null, it.text), el('span.who', null, x.clock(it.at))));
    return el('div.wk-it.wk-ask.wk-given', null, fold(k + '|plan', false, el('summary', { 'data-f': 'plan' }, el('b', null, it.text || 'Trợ lý giao việc'), it.said ? el('span.wk-w', null, it.said) : null),
      it.plan ? el('div.wk-plan', null, el('div.lab', null, 'Kế hoạch'), x.rich(it.plan)) : el('p.wk-dim', null, 'Lời giao việc dài của trợ lý không hiện ở đây.')));
  }
  function run(it, k) {
    const out = String(it.out || ''), lines = out ? out.split('\n').length : 0, cmd = String(it.cmd || '');
    const verb = it.state === 'back' || it.back ? 'Chạy nền' : 'Chạy lệnh';
    const head = it.state === 'run' ? 'Đang chạy…' : !out ? 'Không in gì' : (it.state === 'bad' ? 'Lỗi · ' : 'Kết quả · ') + lines + ' dòng';
    return wrap(it, [ln(verb, it.note || firstLine(cmd), when(it)),
      el('code.wk-cmd', { title: cmd }, cmd.split('\n').slice(0, 3).join('\n') + (cmd.split('\n').length > 3 ? '\n…' : '')),
      fold(k + '|io', false, el('summary', { 'data-f': 'io' }, head),
        el('div.wk-io', null, el('div.wk-lab', null, 'IN'), el('pre', null, cmd), el('div.wk-lab', null, 'OUT'), el('pre', null, out || '(trống)')))]);
  }
  function edit(st, it, k) {
    const shown = it.rel || it.path, open = () => showFile(st?.task, it.repo || '', it.rel || it.path);
    const name = st ? el('button.wk-file', { type: 'button', 'data-f': 'p', title: 'Xem trong thanh bên: ' + shown, onclick: open }, it.path) : el('span', null, it.path);
    return wrap(it, [ln(it.tool === 'Write' ? 'Viết' : 'Sửa', name, plusMinus(it.add, it.del), when(it)),
      it.secret ? el('p.wk-dim', null, 'File mật, không hiện') : small(it, k)]);
  }
  /** The first lines of a change, right there; the rest on asking. */
  function small(it, k) {
    const rows = rowsOf(it.hunks);
    if (!rows.length) return null;
    const all = folds.get(k + '|all') === true, show = all ? rows : rows.slice(0, SHORT);
    const box = el('div.wk-mini', { role: 'region', 'aria-label': 'Thay đổi của ' + it.path, tabIndex: 0 }, show.map((r) => r.k === 'gap' ? el('div.wk-dl.gap', null, '⋯')
      : el('div.wk-dl' + (r.k === '+' ? '.add' : r.k === '-' ? '.del' : ''), null, el('span.wk-dn', null, String(r.n)), el('span.wk-ds', null, r.k === ' ' ? '' : r.k === '-' ? '−' : '+'), el('span.wk-dt', null, r.t))));
    const more = rows.length > SHORT ? el('button.link', { type: 'button', 'data-f': 'all', onclick: () => { folds.set(k + '|all', !all); render(cur); } }, all ? 'Thu gọn' : `Xem hết (${rows.length} dòng)`) : null;
    return [box, it.cut ? el('p.wk-dim', null, 'Thay đổi dài, chỉ hiện 400 dòng đầu mỗi phần.') : null, more];
  }
  /** Lines of each change: what both sides share, what went, what came. */
  function rowsOf(hunks) {
    const out = [];
    for (const h of hunks || []) {
      const a = h.old ? String(h.old).split('\n') : [], b = h.new ? String(h.new).split('\n') : [];
      let s = 0;
      while (s < a.length && s < b.length && a[s] === b[s]) s++;
      let e = 0;
      while (e < a.length - s && e < b.length - s && a[a.length - 1 - e] === b[b.length - 1 - e]) e++;
      let n = Number(h.at) || 0;
      const num = () => n ? n++ : '';
      if (out.length) out.push({ k: 'gap' });
      for (let i = 0; i < s; i++) out.push({ k: ' ', t: a[i], n: num() });
      for (let i = s; i < a.length - e; i++) out.push({ k: '-', t: a[i], n: '' });
      for (let i = s; i < b.length - e; i++) out.push({ k: '+', t: b[i], n: num() });
      for (let i = a.length - e; i < a.length; i++) out.push({ k: ' ', t: a[i], n: num() });
    }
    return out;
  }
  function readLine(it) {
    const verb = { Read: 'Đọc', NotebookRead: 'Đọc', LS: 'Xem thư mục', Grep: 'Tìm', Glob: 'Tìm file' }[it.tool] || 'Đọc';
    return ln(verb, it.tool === 'Read' ? nameOf(it.what) : it.what, it.tool === 'Read' && it.what.includes('/') ? el('span.wk-dim', null, it.what.slice(0, it.what.lastIndexOf('/'))) : null);
  }
  function reads(list, k) {
    const n = list.filter((r) => r.tool === 'Read' || r.tool === 'NotebookRead').length, f = list.length - n;
    const words = [n ? `Đọc ${n} file` : '', f ? `tìm ${f} lần` : ''].filter(Boolean).join(', ');
    const bad = list.some((r) => r.state === 'bad'), going = list.some((r) => r.state === 'run');
    return el('div.wk-it.wk-read.wk-reads', { 'data-state': going ? 'run' : bad ? 'bad' : 'ok' },
      fold(k, false, el('summary', { 'data-f': 'g' }, words.charAt(0).toUpperCase() + words.slice(1)), el('div.wk-list', null, list.map((r) => el('div', { 'data-state': r.state || '' }, readLine(r))))));
  }
  function todo(it) {
    const all = it.items || [], done = all.filter((i) => i.state === 'completed').length;
    return el('div.wk-it.wk-todo', null, ln('Việc cần làm', all.length > 1 ? `${done}/${all.length}` : ''),
      el('ul.wk-todos', null, all.map((i) => el('li', { 'data-s': i.state }, el('span.wk-tick', { 'aria-hidden': 'true' }, i.state === 'completed' ? '✓' : i.state === 'in_progress' ? '◐' : ''),
        el('span', null, i.text), sr(i.state === 'completed' ? ', xong' : i.state === 'in_progress' ? ', đang làm' : ', chưa làm')))));
  }

  // ---- the line above the box: what runs now, or that the owner is waited for ----
  function nowWords(n) {
    if (!n) return '';
    if (n.k === 'think') return 'Claude đang nghĩ';
    if (n.k === 'run') return n.note || firstLine(n.cmd);
    if (n.k === 'edit') return 'Sửa ' + nameOf(n.path);
    if (n.k === 'read') return 'Đọc ' + nameOf(n.what);
    if (n.k === 'agent') return 'Trợ lý phụ: ' + (n.note || '');
    if (n.k === 'web') return 'Tra web: ' + (n.what || '');
    if (n.k === 'screen') return 'Máy tính: ' + (n.text || '');
    return n.name || 'Đang làm';
  }
  const spinner = () => el('span.spin', { 'aria-hidden': 'true' });
  const ticking = (since) => since ? el('span.wk-t', { 'data-since': String(since), 'aria-hidden': 'true' }, took(Date.now() - since)) : null;
  const toCard = () => {
    const c = document.querySelector('.main .card.ask') || document.querySelector('.main .card');
    if (!c) return;
    c.scrollIntoView({ block: 'center', behavior: matchMedia('(prefers-reduced-motion:reduce)').matches ? 'auto' : 'smooth' });
    c.querySelector('.btn')?.focus({ preventScroll: true });
  };
  function paintStatus(key) {
    const v = V.get(key);
    if (!v) return;
    const rows = [], said = [];
    if (key === 'assistant') {
      const o = v.o || {};
      if (o.cards?.length) {
        said.push('wait');
        rows.push(el('div.wk-sl.wait', null, el('span.wk-sw', { role: 'status' }, 'Đang chờ bạn trả lời'), el('button.btn', { type: 'button', onclick: toCard }, 'Xem')));
      }
      for (const t of (o.runs || []).slice(0, 3)) {
        const step = x.lastStep(t.task) || '';
        said.push([t.task, t.title, step]);
        rows.push(el('div.wk-sl', null, spinner(), el('span.wk-sw', { role: 'status' }, el('b', null, t.title || 'Việc #' + t.task), ' ', el('span.wk-dim', null, step)),
          el('button.btn.bad', { type: 'button', title: 'Dừng lại, phần đã làm giữ nguyên', onclick: () => x.halt(t.task) }, 'Dừng')));
      }
      if (!rows.length && o.busy) {
        said.push('busy');
        rows.push(el('div.wk-sl', null, spinner(), el('span.wk-sw', { role: 'status' }, 'Trợ lý đang xem…')));
      }
    } else {
      const t = v.t, st = T.get(key);
      if (waits(t)) {
        const allow = (t.buttons || []).some((b) => String(b[0]).startsWith('allow:'));
        said.push('wait', allow);
        rows.push(el('div.wk-sl.wait', null, el('span.wk-sw', { role: 'status' }, allow ? 'Đang chờ bạn cho phép' : 'Đang chờ bạn trả lời'), el('button.btn', { type: 'button', onclick: toCard }, allow ? 'Xem lệnh' : 'Xem')));
      } else if (runs(t) || st?.busy) {
        const n = st?.now, words = nowWords(n) || x.lastStep(t?.task) || 'Đang làm', since = n?.since || st?.since;
        said.push('run', words, since, t?.task);
        rows.push(el('div.wk-sl', null, spinner(), el('span.wk-sw', { role: 'status' }, 'Đang chạy: ', el('b', null, words)), ticking(since),
          t ? el('button.btn.bad', { type: 'button', title: 'Dừng lại, phần đã làm giữ nguyên', onclick: () => x.halt(t.task) }, '■ Dừng') : null));
      }
    }
    // Drawn again only when it says something else, so that a screen reader hears each change once.
    const sig = JSON.stringify(said);
    if (v.statusSig === sig && v.status.isConnected) return;
    v.statusSig = sig;
    v.status.hidden = !rows.length;
    v.status.replaceChildren(...rows);
  }

  // ---- the box ----
  /** For app.js: the same box. The line above it and its foot go into whichever box stands on the page once the
   * drawing is done: on a redraw of the same page app.js keeps the box that is there, and drops the new one. */
  function composer(at, c, t) {
    if (!c) return c;
    const v = view(keyOf(at));
    if (t) v.t = t;
    c.classList.add('wk-composer');
    queueMicrotask(() => adopt(v));
    return c;
  }
  function adopt(v) {
    const c = document.querySelector('#app .main>.composer');
    if (!c || !shows(v.key)) return;
    const box = c.querySelector(':scope>.box'), area = box?.querySelector('textarea'), go = box?.querySelector(':scope>.btn.go');
    if (!box || !area || !go) return;
    if (c.dataset.wk !== v.key) {
      c.dataset.wk = v.key;
      c.classList.add('wk-composer');
      box.classList.add('wk-box');
      go.hidden = true;
      area.addEventListener('input', () => paintFoot(v));
    }
    if (v.status.parentNode !== c) c.prepend(v.status);
    if (v.foot.parentNode !== box) box.append(v.foot);
    Object.assign(v, { area, go });
    paintStatus(v.key);
    paintFoot(v);
  }
  const busyOf = (v) => v.key === 'assistant' ? (v.o?.runs || []).length > 0 : runs(v.t) || !!T.get(v.key)?.busy;
  async function sendOrStop(v) {
    if (v.area?.value.trim()) return v.go?.click();
    if (!busyOf(v)) return v.area?.focus();
    if (v.key !== 'assistant') return x.halt(v.t.task);
    const all = v.o.runs || [];
    if (all.length > 1 && !await x.sure(`Dừng cả ${all.length} việc đang chạy?`, 'Phần đã làm giữ nguyên trên máy.', 'Dừng', true)) return;
    for (const t of all) await x.halt(t.task);
  }
  function ring(c) {
    const ns = 'http://www.w3.org/2000/svg', pct = c?.max ? Math.min(100, Math.round(c.used * 100 / c.max)) : null;
    const svg = document.createElementNS(ns, 'svg');
    svg.setAttribute('viewBox', '0 0 20 20'); svg.setAttribute('width', '16'); svg.setAttribute('height', '16'); svg.setAttribute('aria-hidden', 'true');
    for (const [cls, len] of [['bg', 100], ['fg', pct ?? 0]]) {
      const o = document.createElementNS(ns, 'circle');
      for (const [a, b] of [['cx', 10], ['cy', 10], ['r', 8], ['pathLength', 100], ['class', cls], ['stroke-dasharray', `${len} 100`], ['transform', 'rotate(-90 10 10)']]) o.setAttribute(a, String(b));
      svg.append(o);
    }
    const words = c ? (c.max ? `Context: đã dùng ${tok(c.used)} trên ${tok(c.max)} token` : `Context: đã dùng ${tok(c.used)} token`) : '';
    return c ? el('span.wk-ring' + (pct >= 80 ? '.full' : ''), { title: words, role: 'img', 'aria-label': words }, svg, pct != null ? pct + '%' : tok(c.used)) : null;
  }
  function paintFoot(v) {
    const st = v.key === 'assistant' ? null : T.get(v.key);
    const place = [st?.folder, st?.branch].filter(Boolean);
    const text = !!v.area?.value.trim(), stop = !text && busyOf(v);
    v.send.className = 'wk-send' + (stop ? ' stop' : '');
    v.send.textContent = stop ? '■' : '↑';
    v.send.title = stop ? 'Dừng' : 'Gửi (Enter)';
    v.send.setAttribute('aria-label', stop ? 'Dừng việc đang chạy' : 'Gửi');
    v.send.disabled = !text && !stop;
    v.foot.replaceChildren(...x.kids(
      place.length ? el('span.wk-chip', { title: 'Thư mục và nhánh của phiên' }, el('span', { 'aria-hidden': 'true' }, '⎇ '), place.join(' · ')) : null,
      ring(st?.context), st?.context?.model ? el('span.wk-model', { title: st.context.model }, model(st.context.model)) : null,
      el('span.grow'), v.send));
  }
  /** The box may grow to 40% of the page. */
  const most = () => Math.max(120, Math.round(innerHeight * 0.4));

  // ---- the side bar: what changed, and the session ----
  function button(at, t) {
    const key = keyOf(at);
    if (!hasSide(key, t)) return null;
    if (wide() && !prefs.shut) return null;
    const n = filesOf(key);
    return el('button.btn', { type: 'button', 'data-k': 'wk-open', 'aria-label': key === 'assistant' ? 'Mở thanh Phiên' : 'Mở thanh Thay đổi và Phiên', onclick: () => openSide(key) },
      key === 'assistant' ? 'Phiên' : 'Thay đổi' + (n ? ` (${n})` : ''));
  }
  /** A job has a side bar once it has a session or code; the assistant always. */
  const hasSide = (key, t) => { if (key === 'assistant') return true; const st = T.get(key); return !!(st?.sid || st?.files.length || t?.has_code); };
  function filesOf(key) {
    if (key === 'assistant') return 0;
    const c = C.get(Number(key.slice(5)));
    return c?.v ? c.v.repos.reduce((s, r) => s + r.files.length, 0) : T.get(key)?.files.length || 0;
  }
  function openSide(key) {
    if (wide()) { prefs.shut = false; keepPrefs(); }
    else { pageOpen = key; history.pushState({ ...(history.state || {}), work: true }, '', location.hash || location.pathname); }
    x.draw(true);
    requestAnimationFrame(() => V.get(key)?.sbody?.querySelector('[role=tab][aria-selected=true]')?.focus());
  }
  function shutSide() {
    if (wide()) { prefs.shut = true; keepPrefs(); x.draw(true); requestAnimationFrame(() => document.querySelector('[data-k="wk-open"]')?.focus()); return; }
    if (history.state?.work) return history.back();
    pageOpen = null;
    x.draw(true);
  }
  addEventListener('popstate', (e) => { if (pageOpen && !e.state?.work) { pageOpen = null; x.draw(true); } });

  /** For app.js: the side bar of the page that is drawn, or nothing. */
  function side(at) {
    const key = keyOf(at);
    if (key !== cur) return null;
    const v = view(key);
    if (!hasSide(key, v.t)) return null;
    if (wide() ? prefs.shut : pageOpen !== key) return null;
    v.sbody ||= sideBody(v);
    paintSide(key);
    const h = el('div.head', null, el('div.row', null, el('button.back', { 'aria-label': 'Quay lại', 'data-k': 'wk-back', onclick: shutSide }, '‹'),
      el('div', null, el('h1', null, key === 'assistant' ? 'Trợ lý' : 'Việc #' + at), el('p', null, v.t?.title || 'Phiên và việc đang chạy'))),
      el('button.btn.shut', { 'aria-label': 'Đóng thanh bên', title: 'Đóng thanh bên', 'data-k': 'wk-shut', onclick: shutSide }, '✕'));
    queueMicrotask(() => { const p = v.panels[v.tab]; if (p && v.tops[v.tab] != null && p.parentNode && !p.scrollTop) p.scrollTop = v.tops[v.tab]; });
    return { key: 'work:' + key, kids: [h, v.sbody] };
  }
  function sideBody(v) {
    const grip = el('div.wk-grip', { role: 'separator', 'aria-orientation': 'vertical', 'aria-label': 'Độ rộng thanh bên', tabIndex: 0, 'aria-valuemin': '280', 'aria-valuemax': '900', 'aria-valuenow': String(prefs.w) });
    const set = (n) => { prefs.w = clampW(n); document.documentElement.style.setProperty('--wk-side', prefs.w + 'px'); grip.setAttribute('aria-valuenow', String(prefs.w)); };
    grip.addEventListener('pointerdown', (e) => {
      e.preventDefault();
      grip.setPointerCapture(e.pointerId);
      grip.classList.add('on');
      const start = e.clientX, from = prefs.w;
      const move = (ev) => set(from + start - ev.clientX);
      const up = () => { grip.classList.remove('on'); grip.removeEventListener('pointermove', move); grip.removeEventListener('pointerup', up); grip.removeEventListener('pointercancel', up); keepPrefs(); paintSide(v.key); };
      grip.addEventListener('pointermove', move);
      grip.addEventListener('pointerup', up);
      grip.addEventListener('pointercancel', up);
    });
    grip.addEventListener('keydown', (e) => {
      const by = { ArrowLeft: 20, ArrowRight: -20 }[e.key] * (e.shiftKey ? 5 : 1);
      if (!by) return;
      e.preventDefault(); set(prefs.w + by); keepPrefs(); paintSide(v.key);
    });
    grip.addEventListener('dblclick', () => { set(380); keepPrefs(); paintSide(v.key); });
    v.tablist = el('div.wk-tabs', { role: 'tablist', 'aria-label': 'Thanh bên' });
    v.place = el('div.wk-panels');
    return el('div.body.wk-sb', null, grip, v.tablist, v.place);
  }
  /** The tab chosen for each job while the page lives; else "Thay đổi" when there are changed files. */
  const chosen = new Map();
  function tabsOf(key) {
    if (key === 'assistant') return [['ses', 'Phiên']];
    const n = filesOf(key), t = V.get(key)?.t;
    return n || t?.has_code ? [['chg', `Thay đổi${n ? ` (${n})` : ''}`], ['ses', 'Phiên']] : [['ses', 'Phiên']];
  }
  function paintSide(key, again) {
    const v = V.get(key);
    if (!v?.sbody) return;
    const list = tabsOf(key), ks = list.map((x) => x[0]);
    let tab = chosen.get(key);
    if (!ks.includes(tab)) tab = ks[0];
    if (v.tab && v.tab !== tab && v.panels[v.tab]) v.tops[v.tab] = v.panels[v.tab].scrollTop;
    v.tab = tab;
    const pick = (k) => { if (k === v.tab) return; chosen.set(key, k); paintSide(key); v.tablist.querySelector(`[data-t="${k}"]`)?.focus(); };
    v.tablist.replaceChildren(...list.map(([k, w]) => el('button.wk-tab', { type: 'button', role: 'tab', 'data-t': k, id: `wk-${key}-${k}`, 'aria-selected': String(k === tab), 'aria-controls': `wk-${key}-${k}-p`, tabIndex: k === tab ? 0 : -1,
      onclick: () => pick(k), onkeydown: (e) => { const i = ks.indexOf(k), d = { ArrowRight: 1, ArrowLeft: -1 }[e.key]; if (d) { e.preventDefault(); pick(ks[(i + d + ks.length) % ks.length]); } } }, w)));
    const p = v.panels[tab] ||= el('div.wk-panel', { role: 'tabpanel', id: `wk-${key}-${tab}-p`, 'aria-labelledby': `wk-${key}-${tab}`, tabIndex: 0, onscroll: () => { v.tops[tab] = p.scrollTop; } });
    if (tab === 'chg') paintChanges(v, p, again); else paintSession(v, p);
    if (v.place.firstChild !== p) { v.place.replaceChildren(p); if (v.tops[tab]) p.scrollTop = v.tops[tab]; }
  }

  // ---- "Thay đổi" ----
  const chOf = (n) => { let c = C.get(n); if (!c) C.set(n, c = { v: null, err: '', busy: false, again: false, file: '', timer: 0, at: 0 }); return c; };
  async function loadChanges(n) {
    const c = chOf(n);
    if (c.busy) { c.again = true; return; }
    c.busy = true; c.again = false;
    try {
      const r = await x.call('ask', { what: 'changes', task: n }, 40000);
      if (r?.no) c.err = String(r.no); else if (r?.gone) c.err = 'Không còn việc này.'; else if (Array.isArray(r?.repos)) { c.v = r; c.err = ''; }
    } catch (e) { c.err = e?.closed ? 'link này hết hiệu lực' : 'mất nối với máy tính'; }
    c.busy = false; c.at = Date.now();
    if (c.again) return loadChanges(n);
    if (cur === 'task:' + n) { paintSide(cur); const v = V.get(cur); if (v?.go) paintFoot(v); }
  }
  function changesSoon(n) {
    const c = C.get(n);
    if (!c?.v) return;
    clearTimeout(c.timer);
    c.timer = setTimeout(() => loadChanges(n), 2000);
  }
  function showFile(n, repo, path) {
    if (!n) return;
    const key = 'task:' + n, c = chOf(n);
    c.file = repo + '\n' + path;
    c.jump = true;
    chosen.set(key, 'chg');
    const shown = wide() ? !prefs.shut : pageOpen === key;
    if (!shown) return openSide(key);
    paintSide(key);
  }
  const LETTERS = { M: 'Đã sửa', A: 'Mới', D: 'Đã xoá' };
  function paintChanges(v, p, again) {
    const n = Number(v.key.slice(5)), c = chOf(n);
    if (!c.v && !c.busy && !c.err) loadChanges(n);
    const width = p.clientWidth || (wide() ? prefs.w : innerWidth), split = prefs.split && width >= 640;
    const sig = JSON.stringify([c.v?.repos, c.err, c.busy && !c.v, c.file, split, width >= 640]);
    if (!again && v.sigs.chg === sig) {
      if (c.jump) { c.jump = false; requestAnimationFrame(() => p.querySelector('.wk-dv')?.scrollIntoView({ block: 'start' })); }
      return;
    }
    v.sigs.chg = sig;
    if (!c.v) return p.replaceChildren(c.err ? el('div.wk-pad', null, el('p.say.bad', { role: 'alert' }, 'Chưa tải được: ' + c.err), el('button.btn', { type: 'button', onclick: () => { c.err = ''; loadChanges(n); paintSide(v.key); } }, 'Thử lại'))
      : el('p.wk-dim.wk-pad', { role: 'status' }, 'Đang xem code đã sửa…'));
    const repos = c.v.repos.filter((r) => r.files.length || r.commits.length);
    if (!repos.length) return p.replaceChildren(el('p.wk-dim.wk-pad', null, 'Chưa có thay đổi code.'));
    const all = repos.flatMap((r) => r.files.map((f) => ({ r, f, k: r.name + '\n' + f.path })));
    const low = (s) => String(s).toLowerCase();
    let pick = all.find((x) => low(x.k) === low(c.file)) || all.find((x) => x.f.mine) || all[0];
    if (pick) c.file = pick.k;
    const row = (it) => el('button.wk-fr', { type: 'button', 'aria-pressed': String(it === pick), title: it.f.path, onclick: () => { c.file = it.k; c.jump = true; paintSide(v.key); } },
      el('span.wk-st.s' + (it.f.status || 'M'), { title: LETTERS[it.f.status] || '' }, it.f.status || 'M'), el('span.wk-fp', null, el('span', null, nameOf(it.f.path)), it.f.path.includes('/') ? el('span.wk-dim', null, ' ' + it.f.path.slice(0, it.f.path.lastIndexOf('/'))) : null),
      it.f.committed === false ? el('span.wk-dirty', { title: 'Chưa commit' }, '●') : null, it.f.binary ? el('span.wk-dim', null, 'nhị phân') : plusMinus(it.f.add, it.f.del), sr(LETTERS[it.f.status] ? ', ' + LETTERS[it.f.status].toLowerCase() : ''));
    const parts = repos.map((r, i) => {
      const mine = all.filter((x) => x.r === r && x.f.mine), rest = all.filter((x) => x.r === r && !x.f.mine);
      return el('section.wk-repo', null,
        el('h3.wk-rh', null, el('b', null, r.name), r.branch ? el('span', null, ' · ⎇ ' + r.branch) : null, ' · ', plusMinus(r.add, r.del)),
        r.commits.length ? fold(`c${n}|${i}|commits`, false, el('summary', null, `${r.commits.length}${r.more_commits ? '+' : ''} commit trên nhánh` + (r.base ? ` từ ${r.base}` : '')),
          el('ul.wk-commits', null, r.commits.map((m) => el('li', null, el('code', null, m.hash.slice(0, 7)), ' ', m.subject, el('span.wk-dim', null, ' · ' + x.ago(m.at)))))) : null,
        mine.length ? el('div.wk-files', { role: 'group', 'aria-label': 'File phiên này sửa' }, mine.map(row)) : null,
        rest.length ? fold(`c${n}|${i}|rest`, !mine.length, el('summary', null, `Khác trên nhánh (${rest.length})`), el('div.wk-files', { role: 'group', 'aria-label': 'File khác trên nhánh' }, rest.map(row))) : null,
        r.cut ? el('p.wk-dim', null, 'Diff dài quá, một số file không hiện nội dung.') : null);
    });
    const diffBox = pick ? fileView(pick, split, width >= 640, v) : null;
    p.replaceChildren(el('div.wk-chg', null, parts, diffBox));
    if (c.jump && diffBox) { c.jump = false; requestAnimationFrame(() => diffBox.scrollIntoView({ block: 'start' })); }
  }
  function fileView(pick, split, can, v) {
    const { r, f } = pick, rows = parse(f.diff);
    const marks = [];
    rows.forEach((x, i) => { if ((x.k === 'add' || x.k === 'del') && !(rows[i - 1]?.k === 'add' || rows[i - 1]?.k === 'del')) marks.push(i); });
    let at = -1;
    const go = (d) => {
      if (!marks.length) return;
      at = (at + d + marks.length) % marks.length;
      const n = box.querySelector(`[data-r="${marks[at]}"]`);
      n?.scrollIntoView({ block: 'center' });
      box.querySelectorAll('.wk-now').forEach((e) => e.classList.remove('wk-now'));
      n?.classList.add('wk-now');
    };
    const body = f.secret ? el('p.wk-dim.wk-pad', null, 'File mật, không hiện')
      : f.binary ? el('p.wk-dim.wk-pad', null, 'File nhị phân, không có dòng để xem.')
      : !rows.length ? el('p.wk-dim.wk-pad', null, 'Không có dòng nào để xem (chỉ đổi tên, hoặc diff dài quá).')
      : split ? sideBySide(rows) : unified(rows);
    const box = el('section.wk-dv', { 'aria-label': 'Diff của ' + f.path },
      el('div.wk-dh', null, el('b.wk-fp', { title: f.path }, f.path),
        marks.length ? [el('button.ib', { type: 'button', title: 'Chỗ đổi trước', 'aria-label': 'Chỗ đổi trước', onclick: () => go(-1) }, '↑'), el('button.ib', { type: 'button', title: 'Chỗ đổi sau', 'aria-label': 'Chỗ đổi sau', onclick: () => go(1) }, '↓')] : null,
        can && rows.length ? el('button.btn', { type: 'button', 'aria-pressed': String(split), onclick: () => { prefs.split = !split; keepPrefs(); paintSide(v.key); } }, split ? 'Một cột' : 'Hai bên') : null,
        r.code && f.status !== 'D' && x.codeOn?.() ? el('button.btn', { type: 'button', onclick: () => x.openCode(r.code, f.path) }, 'Mở trong Code') : null,
        // VS Code on this computer, from the page on this computer only; at the first line that changed.
        r.code && f.status !== 'D' && x.vscode?.() ? el('button.btn', { type: 'button', onclick: () => x.openFile(r.code, f.path, rows.find((y) => y.k === 'add')?.b || rows.find((y) => y.b)?.b || 1) }, 'Mở bằng VS Code') : null),
      body);
    return box;
  }
  /** A unified diff as rows: hunk heads, lines kept, gone and come, with their numbers in the old and the new file. */
  function parse(text) {
    const rows = [];
    let a = 0, b = 0, began = false;
    for (const l of String(text || '').replace(/\r/g, '').split('\n')) {
      const h = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(l);
      if (h) { a = +h[1]; b = +h[2]; began = true; rows.push({ k: 'hunk', t: l }); continue; }
      if (!began || l.startsWith('\\')) continue;
      if (l[0] === '+') rows.push({ k: 'add', b: b++, t: l.slice(1) });
      else if (l[0] === '-') rows.push({ k: 'del', a: a++, t: l.slice(1) });
      else rows.push({ k: 'ctx', a: a++, b: b++, t: l.slice(1) });
    }
    return rows;
  }
  const cell = (cls, t) => el('td.' + cls, null, t);
  function unified(rows) {
    return el('div.diff', { tabIndex: 0, role: 'region', 'aria-label': 'Diff một cột' }, el('table.dt', null, el('tbody', null, rows.map((r, i) => r.k === 'hunk' ? el('tr.hunk', { 'data-r': String(i) }, el('td', { colSpan: 4 }, r.t))
      : el('tr' + (r.k === 'add' ? '.add' : r.k === 'del' ? '.del' : ''), { 'data-r': String(i) }, cell('ln', r.a ?? ''), cell('ln', r.b ?? ''), cell('sg', r.k === 'add' ? '+' : r.k === 'del' ? '−' : ''), cell('tx', r.t))))));
  }
  function sideBySide(rows) {
    const out = [];
    for (let i = 0; i < rows.length;) {
      const r = rows[i];
      if (r.k === 'hunk') { out.push(el('tr.hunk', { 'data-r': String(i) }, el('td', { colSpan: 4 }, r.t))); i++; continue; }
      if (r.k === 'ctx') { out.push(el('tr', { 'data-r': String(i) }, cell('ln', r.a), cell('tx', r.t), cell('ln', r.b), cell('tx', r.t))); i++; continue; }
      // A run of lines gone, then those that came instead, side by side.
      const from = i, gone = [], came = [];
      while (rows[i]?.k === 'del') gone.push(rows[i++]);
      while (rows[i]?.k === 'add') came.push(rows[i++]);
      for (let j = 0; j < Math.max(gone.length, came.length); j++) {
        const g = gone[j], c = came[j];
        out.push(el('tr', { 'data-r': String(j === 0 ? from : -1) }, cell('ln' + (g ? ' del' : ''), g?.a ?? ''), cell('tx' + (g ? ' del' : ' none'), g?.t ?? ''), cell('ln' + (c ? ' add' : ''), c?.b ?? ''), cell('tx' + (c ? ' add' : ' none'), c?.t ?? '')));
      }
    }
    return el('div.diff', { tabIndex: 0, role: 'region', 'aria-label': 'Diff hai bên' }, el('table.dt.wk-two', null, el('tbody', null, out)));
  }

  // ---- "Phiên" ----
  function askUsage() {
    if (usageAsk || Date.now() - usageAt < USAGE) return;
    usageAsk = x.call('ask', { what: 'usage' }, 40000).then((u) => { usage = u; }, () => {}).finally(() => { usageAsk = null; usageAt = Date.now(); if (cur) paintSide(cur); });
  }
  const meter = (pct) => { const i = el('i'); i.style.width = Math.min(100, pct) + '%'; return el('div.meter' + (pct >= 80 ? '.full' : ''), { role: 'img', 'aria-label': pct + '%' }, i); };
  const resets = (ms) => !ms ? '' : 'đặt lại ' + (x.day(ms) === x.day(Date.now()) ? 'lúc ' + x.clock(ms) : x.ago(ms) + ' ' + x.clock(ms));
  function paintSession(v, p) {
    askUsage();
    const st = v.key === 'assistant' ? null : T.get(v.key), t = v.t, c = st?.context;
    const items = st?.items || [];
    const count = (k) => items.filter((i) => i.k === k).length;
    const times = t ? x.part('jobs')?.timesOf?.(t.task) || '' : '';
    const running = v.key === 'assistant' ? (x.state().tasks || []).filter(runs) : [];
    const sig = JSON.stringify([c, usage?.at, usage?.limits, st?.folder, st?.branch, st?.since, st?.busy, items.length, count('run'), st?.files.length, times, running.map((r) => [r.task, r.title, x.lastStep(r.task)])]);
    if (v.sigs.ses === sig) return;
    v.sigs.ses = sig;
    const pair = (k, val) => val || val === 0 ? [el('dt', null, k), el('dd', null, val)] : null;
    p.replaceChildren(el('div.wk-ses', null,
      c ? el('section', null, el('h3', null, 'Context của cuộc trò chuyện'), c.max ? meter(Math.round(c.used * 100 / c.max)) : null,
        el('p', null, c.max ? `${tok(c.used)} / ${tok(c.max)} token (${Math.round(c.used * 100 / c.max)}%)` : `${tok(c.used)} token`, c.model ? ' · ' + model(c.model) : '')) : null,
      el('section', null, el('h3', null, 'Gói Claude'), usage?.limits?.length
        ? usage.limits.filter((l) => /^(5 giờ|Tuần)/.test(l.name)).map((l) => el('div.wk-lim', null, el('div.row', null, el('span', null, l.name), el('strong', null, l.pct + '%'), el('span.wk-dim', null, resets(l.resets))), meter(l.pct)))
        : el('p.wk-dim', null, usage ? usage.note || 'Chưa có số liệu.' : 'Đang hỏi Claude…')),
      running.length ? el('section', null, el('h3', null, `Đang chạy (${running.length})`), el('div.wk-runs', null, running.map((r) => el('button.wk-run', { type: 'button', onclick: () => x.go('tasks', r.task) },
        el('b', null, r.title || 'Việc #' + r.task), el('span.wk-dim', null, x.lastStep(r.task) || 'Đang làm…'))))) : v.key === 'assistant' ? el('section', null, el('h3', null, 'Đang chạy'), el('p.wk-dim', null, 'Không có việc nào đang chạy.')) : null,
      st ? el('dl.wk-facts', null, pair('Thư mục', st.folder), pair('Nhánh', st.branch), pair('Đang chạy từ', st.busy && st.since ? x.clock(st.since) + ' · ' + took(Date.now() - st.since) : ''),
        pair('Thời gian', times), pair('Số bước', items.length), pair('Lệnh đã chạy', count('run')), pair('File đã sửa', st.files.length)) : null));
  }

  // ---- news, and the clock ----
  /** For app.js: what came from the computer. The steps are asked for again when they belong to the open job. */
  function heard(feed) {
    if (!cur || cur === 'assistant') return;
    const st = T.get(cur);
    if (st && feed.some((r) => r.task === st.task && (r.type === 'events' || r.type === 'text'))) soon(st);
  }
  /** Whether the page shows this key now. */
  function shows(key) {
    const w = x.where();
    return w.tab === 'tasks' && keyOf(w.at == null && wide() ? 'assistant' : w.at) === key;
  }
  function paint(key, back) {
    if (!shows(key)) return;
    if (!back) render(key);
    paintStatus(key);
    const v = V.get(key);
    if (v?.go) paintFoot(v);
    // The side bar may come or go with what is known now.
    const sideNow = !!document.querySelector(`.side[data-of="work:${key}"]`), want = hasSide(key, v?.t) && (wide() ? !prefs.shut : pageOpen === key);
    if (sideNow !== want || (!sideNow && !document.querySelector('[data-k="wk-open"]') && hasSide(key, v?.t))) x.draw();
    else if (sideNow) paintSide(key);
  }
  // While the job runs and is seen, its steps are asked for every few seconds.
  setInterval(() => {
    if (document.hidden || !cur || !shows(cur)) return;
    if (cur === 'assistant') { paintStatus(cur); if (V.get(cur)?.sbody) paintSide(cur); return; }
    const st = T.get(cur), t = taskOf(st?.task);
    if (st && (st.busy || runs(t)) && !st.asking && Date.now() - st.at >= 2500) pull(st);
  }, 3000);
  setInterval(() => {
    if (document.hidden) return;
    for (const n of document.querySelectorAll('#app [data-since]')) {
      const s = Number(n.dataset.since);
      if (s > 0) n.textContent = took(Date.now() - s);
    }
  }, 1000);
  let sized = 0;
  addEventListener('resize', () => { clearTimeout(sized); sized = setTimeout(() => { if (cur && V.get(cur)?.sbody) paintSide(cur); }, 200); });

  return { stream, composer, side, button, heard, most };
}
