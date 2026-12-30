'use strict';
/** Bảng nhiều việc, việc đang ngủ chờ người. jobsView is the only name it adds.
 * Gives app.js: button() for the head of the list "Việc", line(t) for the head of one task, open() for the board. */
function jobsView(x) {
  const el = x.el;
  const COLS = [['run', 'Đang làm'], ['sleep', 'Đang ngủ'], ['you', 'Chờ bạn'], ['queue', 'Xếp hàng'], ['done', 'Xong hôm nay']];
  const RANKS = [[3, 'Gấp'], [2, 'Cao'], [1, 'Thường'], [0, 'Thấp']];
  const H = 104; // height of a card in the board, so long columns are drawn only where they are seen
  const known = { jobs: [], at: 0, most: 3, running: 0, queued: 0, tokens: {}, tokAt: 0, asking: null };
  const byId = () => new Map(known.jobs.map((j) => [j.task, j]));
  const uuid = () => crypto.randomUUID();

  async function ask(what, v = {}) {
    try { return await x.call('ask', { what, ...v }); } catch (e) { return { no: e?.closed ? 'link này hết hiệu lực' : 'mất nối với máy tính' }; }
  }
  /** The board's numbers, at most every few seconds however many ask. */
  function load(force) {
    if (!x.on()) return Promise.resolve(null);
    if (known.asking) return known.asking;
    if (!force && Date.now() - known.at < 2500) return Promise.resolve(known);
    const tokens = Date.now() - known.tokAt > 30000;
    known.asking = ask('job_board', { tokens }).then((r) => {
      known.asking = null;
      if (!r || r.no || !Array.isArray(r.jobs)) return null;
      Object.assign(known, { jobs: r.jobs, at: Date.now(), most: r.most || 3, running: r.running || 0, queued: r.queued || 0 });
      if (tokens) { known.tokAt = Date.now(); for (const j of r.jobs) if (j.tokens != null) known.tokens[j.task] = j.tokens; }
      return known;
    });
    return known.asking;
  }

  // ---- words ----
  const when = (ms) => !ms ? '' : x.day(ms) === x.day(Date.now()) ? x.clock(ms) : x.ago(ms) + ' ' + x.clock(ms);
  function dur(ms) {
    const m = Math.max(0, Math.round(ms / 60000));
    if (m < 1) return 'vừa xong';
    return m < 60 ? m + ' phút' : Math.floor(m / 60) + ' giờ' + (m % 60 ? ' ' + m % 60 + ' phút' : '');
  }
  const tok = (n) => n == null ? '' : n >= 1000 ? Math.round(n / 1000) + 'k token' : n + ' token';
  /** Seconds as "2 phút 32", "45 giây", "1 giờ 5 phút". */
  function took(s) {
    s = Math.max(0, Math.round(s || 0));
    if (s < 60) return s + ' giây';
    const m = Math.floor(s / 60);
    if (m < 60) return m + ' phút' + (s % 60 ? ' ' + s % 60 : '');
    return Math.floor(m / 60) + ' giờ' + (m % 60 ? ' ' + m % 60 + ' phút' : '');
  }
  /** "làm 2 phút 32 · chờ bạn 23 phút": the last session run, where the time went. */
  function times(j) {
    const t = j.times;
    if (!t) return '';
    const out = ['làm ' + took(t.work)];
    if (t.owner > 0) out.push('chờ bạn ' + took(t.owner).replace(/ \d+$/, ''));
    if (t.queue > 0) out.push('xếp hàng ' + took(t.queue).replace(/ \d+$/, ''));
    return out.join(' · ');
  }
  /** "😴 Đang ngủ · chờ Lan (SID) từ 14:20 · đã nhắc 1 lần" */
  function sleepWords(j) {
    const s = j.sleep || {}, w = s.wake || {}, why = [];
    if (s.who?.length) why.push('chờ ' + s.who.join(', ') + (s.all && s.who.length > 1 ? ' (cần đủ cả ' + s.who.length + ')' : ''));
    if (w.at) why.push('tới ' + when(w.at));
    if (w.job) why.push('việc #' + w.job + ' xong');
    if (w.pr) why.push({ merged: 'PR được merge', checks: 'kiểm tra PR chạy xong' }[w.want] || 'PR được duyệt');
    const parts = ['😴 Đang ngủ', (why.join(' hoặc ') || 'chờ') + (s.since ? ' từ ' + when(s.since) : '')];
    if (s.who?.length) parts.push(s.nudged ? 'đã nhắc ' + s.nudged + ' lần' : 'chưa nhắc');
    if (s.heard?.length) parts.push('đã trả lời: ' + s.heard.join(', '));
    return parts.join(' · ');
  }
  /** The tools of a step in the owner's words, as the page of a job says them. */
  const VERBS = { Bash: 'Chạy lệnh', PowerShell: 'Chạy lệnh', Edit: 'Sửa', MultiEdit: 'Sửa', Write: 'Viết', NotebookEdit: 'Sửa', Read: 'Đọc', Grep: 'Tìm', Glob: 'Tìm file',
    WebFetch: 'Mở trang', WebSearch: 'Tra web', Task: 'Nhờ trợ lý phụ', Agent: 'Nhờ trợ lý phụ', Skill: 'Dùng skill', TodoWrite: 'Việc cần làm' };
  const stepWords = (s) => {
    if (s.how !== 'tool') return String(s.text);
    const [tool, ...rest] = String(s.text).split('\t');
    return (VERBS[tool] || tool) + (rest.length ? ': ' + rest.join(' ') : '');
  };
  /** The newest step of every job, with when it came, read once from what the computer said. */
  function steps() {
    const out = new Map();
    for (const v of x.state().feed || []) {
      if (!(v.task > 0)) continue;
      if (v.type === 'events' && v.items?.length) out.set(v.task, { text: stepWords(v.items.at(-1)), at: v.at || 0 });
      else if (v.type === 'text' && v.text) out.set(v.task, { text: String(v.text), at: v.at || 0 });
    }
    return out;
  }
  const flatLine = (s) => String(s || '').replace(/\s+/g, ' ').trim().slice(0, 160);

  // ---- what can be done to a job that sleeps ----
  async function wake(j) {
    const r = await ask('job_wake', { task: j.task });
    if (r.no) return x.toast(r.no);
    if (await x.tell({ type: 'text', task: j.task, text: 'Đánh thức: làm tiếp việc này ngay, không chờ câu trả lời nữa.', id: uuid() })) x.toast('Đã đánh thức việc #' + j.task);
    load(true).then(paint);
  }
  async function answerFor(j) {
    const who = j.sleep?.who?.join(', ') || 'người được hỏi';
    const box = el('textarea', { rows: 5, maxLength: 4000, 'aria-label': 'Câu trả lời' });
    const why = el('p.say.bad', { role: 'alert' });
    const ok = await x.dialog('Trả lời thay ' + who, [j.sleep?.asks ? el('div.jasked', null, el('div.lab', null, 'Câu đã hỏi'), el('p', null, j.sleep.asks)) : null, x.field('Bạn trả lời', box), why], 'Gửi cho trợ lý', false,
      () => { why.textContent = box.value.trim() ? '' : 'Bạn chưa ghi gì.'; return !why.textContent; });
    if (ok && await x.tell({ type: 'text', task: j.task, text: `Tôi trả lời thay ${who}: ${box.value.trim()}`, id: uuid() })) x.toast('Đã gửi, trợ lý làm tiếp');
  }
  async function nudge(j) {
    const r = await ask('job_nudge', { task: j.task });
    if (r.no) return x.toast(r.no);
    if (await x.tell({ type: 'action', task: j.task, rev: r.rev, action: 'order' })) x.toast('Đang nhắc ' + (j.sleep?.who?.join(', ') || ''));
    load(true).then(paint);
  }
  async function waitFor(j) {
    const others = known.jobs.filter((o) => o.task !== j.task && o.col !== 'done').slice(0, 300);
    const job = el('select', { 'aria-label': 'Việc cần xong trước' }, el('option', { value: '0' }, 'Không đợi việc nào'),
      others.map((o) => el('option', { value: String(o.task), selected: j.sleep?.wake?.job === o.task }, '#' + o.task + ' ' + o.title.slice(0, 70))));
    const d = new Date(), at = el('select', { 'aria-label': 'Đợi tới giờ' });
    const tomorrow9 = new Date(d.getFullYear(), d.getMonth(), d.getDate() + 1, 9, 0);
    const lunch = new Date(d.getFullYear(), d.getMonth(), d.getDate() + (d.getHours() * 60 + d.getMinutes() >= 13 * 60 + 30 ? 1 : 0), 13, 30);
    const had = j.sleep?.wake?.at || 0;
    for (const [v, w] of [...(had ? [[String(had), 'Giữ giờ đã hẹn (' + when(had) + ')']] : []), ['', 'Không hẹn giờ'], [String(+lunch), 'Sau trưa (13:30' + (lunch.getDate() !== d.getDate() ? ' mai' : '') + ')'], [String(+tomorrow9), '9h sáng mai'], ['pick', 'Giờ khác…']]) at.append(...x.kids(el('option', { value: v }, w)));
    const pick = el('input', { type: 'datetime-local', hidden: true, 'aria-label': 'Giờ khác' });
    at.addEventListener('change', () => { pick.hidden = at.value !== 'pick'; if (!pick.hidden) pick.focus(); });
    const hours = (v, most) => el('input', { type: 'number', min: '0', max: String(most), step: '1', value: v ?? '', placeholder: 'mặc định' });
    const nudgeH = hours(j.sleep?.nudge_h, 72), maxH = hours(j.sleep?.max_h, 336);
    const ok = await x.dialog('Đợi gì nữa cho việc #' + j.task, [x.field('Đợi việc khác xong', job), x.field('Hoặc đợi tới giờ', at), pick,
      el('div.two', null, x.field('Nhắc sau (giờ, 0 là không nhắc)', nudgeH), x.field('Đợi tối đa (giờ)', maxH)),
      el('p.pick', null, 'Điều nào tới trước thì việc thức dậy. Người được hỏi trả lời thì việc cũng thức.')], 'Lưu');
    if (!ok) return;
    const time = at.value === 'pick' ? (pick.value ? +new Date(pick.value) : 0) : Number(at.value || 0);
    const r = await ask('job_wait', { task: j.task, job: Number(job.value), at: Math.round(time / 1000) });
    if (r.no) return x.toast(r.no);
    const num = (i) => i.value === '' ? null : Math.round(Number(i.value));
    await ask('job_times', { task: j.task, nudge_h: num(nudgeH), max_h: num(maxH) });
    x.toast(r.words ? 'Việc #' + j.task + ' đợi ' + r.words : 'Đã lưu');
    load(true).then(paint);
  }
  const sleepTools = (j) => el('div.row.jtools', null,
    el('button.btn', { type: 'button', onclick: () => wake(j) }, 'Đánh thức'),
    j.sleep?.who?.length ? el('button.btn', { type: 'button', onclick: () => answerFor(j) }, 'Trả lời thay') : null,
    j.sleep?.who?.length && j.full ? el('button.btn', { type: 'button', onclick: () => nudge(j) }, 'Nhắc ngay') : null,
    el('button.btn', { type: 'button', onclick: () => waitFor(j) }, 'Đợi việc khác'));

  /** Under the head of one task: what it sleeps on, and what the owner can do about it. */
  function line(t) {
    if (!x.on() || !t || t.status !== 'fixed' || !(t.full || t.waits_in)) return null;
    const j = byId().get(t.task);
    if (!j || Date.now() - known.at > 15000) load().then((k) => { if (k && byId().get(t.task)?.col !== j?.col) x.draw(); });
    if (j?.col !== 'sleep') return null;
    return el('div.jline', { role: 'status' }, el('p', null, sleepWords(j)), sleepTools(j));
  }


  // ---- the board ----
  const ui = { d: null, cols: {}, chosen: new Set(), side: [], focus: { c: 0, i: 0 }, timer: 0, busy: false, bar: null, sideBox: null, step: new Map() };

  function card(j, c, i) {
    const live = ui.step.get(j.task), on = ui.chosen.has(j.task);
    const where = [j.repo, j.branch].filter(Boolean).join(' · ');
    const meta = [];
    if (j.col === 'run') meta.push(dur(Date.now() - (j.started || j.at)));
    if (j.col === 'run' && j.lane?.rest) meta.push(j.lane.why);
    if (j.col === 'queue' && j.lane) meta.push('Thứ ' + j.lane.pos + ' · ' + j.lane.why);
    if (j.col === 'sleep') meta.push(sleepWords(j).replace(/^😴 Đang ngủ · /, ''));
    if (j.col === 'you') meta.push({ waiting: 'Chờ bạn duyệt', asking: 'Chờ bạn trả lời', fixed: 'Xong, chờ bạn xem' }[j.status] || '');
    if (j.col === 'done') meta.push('Xong ' + x.clock(j.at));
    const t = known.tokens[j.task];
    if (t != null && (j.col === 'run' || j.col === 'sleep')) meta.push(tok(t));
    if (j.held) meta.push('đã tạm dừng');
    if (j.col !== 'run' && j.col !== 'queue' && times(j)) meta.push(times(j));
    const box = el('input', { type: 'checkbox', checked: on, tabIndex: -1, 'aria-label': 'Chọn việc #' + j.task, onclick: (e) => { e.stopPropagation(); choose(j.task, e.target.checked); } });
    const isCur = ui.focus.c === c && ui.focus.i === i;
    // A job at work shows what it does now and since when, in one line; the others what they last said.
    const now = live && j.col === 'run' ? el('span.jnow', null, el('span.jdot', { 'aria-hidden': 'true' }), el('span.jtx', null, flatLine(live.text)), live.at ? el('span.jago', null, ' · ' + dur(Date.now() - live.at)) : null) : null;
    return el('div.jcard' + (on ? '.on' : '') + (j.rank >= 3 ? '.hot' : ''), { role: 'option', tabIndex: isCur ? 0 : -1, 'aria-selected': String(on), 'data-c': String(c), 'data-i': String(i),
      onclick: () => { ui.focus = { c, i }; show(j.task); }, onfocus: () => { ui.focus = { c, i }; } },
    el('div.jtop', null, box, el('b', null, j.title || 'Đang xem tin…'), el('span.jid', null, '#' + j.task)),
    el('div.jstep', null, now || (live ? flatLine(live.text) : where || (j.from ? 'Từ ' + j.from : ''))),
    el('div.jmeta', null, [where && live ? where : '', ...meta].filter(Boolean).join(' · ')));
  }

  /** One column, drawn only where it is seen. */
  function fill(c) {
    const col = ui.cols[COLS[c][0]];
    if (!col) return;
    const list = col.items, top = col.list.scrollTop, seen = col.list.clientHeight || 600;
    const from = Math.max(0, Math.floor(top / H) - 4), to = Math.min(list.length, Math.ceil((top + seen) / H) + 4);
    col.pad.style.height = list.length * H + 'px';
    col.win.style.transform = `translateY(${from * H}px)`;
    const had = col.win.contains(document.activeElement) ? document.activeElement.dataset.i : null;
    col.win.replaceChildren(...x.kids(...list.slice(from, to).map((j, n) => card(j, c, from + n))));
    if (had != null) col.win.querySelector(`[data-i="${had}"]`)?.focus({ preventScroll: true });
    col.count.textContent = String(list.length);
    col.empty.hidden = list.length > 0;
  }
  function paint() {
    if (!ui.d?.open) return;
    ui.step = steps();
    const rank = (a, b) => b.rank - a.rank || a.at - b.at;
    for (const [k] of COLS) {
      const items = known.jobs.filter((j) => j.col === k);
      if (k === 'queue') items.sort((a, b) => (a.lane?.pos ?? 99) - (b.lane?.pos ?? 99));
      else if (k === 'done') items.sort((a, b) => b.at - a.at);
      else items.sort(rank);
      ui.cols[k].items = items;
    }
    for (const j of [...ui.chosen]) if (!known.jobs.some((o) => o.task === j)) ui.chosen.delete(j);
    COLS.forEach((_, c) => fill(c));
    ui.bar.words.textContent = `${known.running}/${known.most} đang chạy · ${known.queued} xếp hàng · ${known.jobs.filter((j) => j.col === 'sleep').length} đang ngủ`;
    ui.bar.most.value = String(known.most);
    paintChosen();
    paintSide();
  }
  function choose(id, on) {
    if (on) ui.chosen.add(id); else ui.chosen.delete(id);
    COLS.forEach((_, c) => fill(c));
    paintChosen();
  }
  function paintChosen() {
    const n = ui.chosen.size;
    ui.bar.chosen.hidden = !n;
    ui.bar.n.textContent = n ? `Đã chọn ${n}` : '';
  }

  // ---- what is done to the chosen ones ----
  const chosen = () => [...ui.chosen].map((id) => byId().get(id)).filter(Boolean);
  async function hold(on) {
    const r = await ask('job_hold', { tasks: chosen().map((j) => j.task), on });
    x.toast(r.no || (on ? 'Đã tạm dừng. Việc đang chạy làm nốt bước này; việc xếp hàng chưa chạy.' : 'Đã cho chạy tiếp'));
    load(true).then(paint);
  }
  async function stop() {
    const all = chosen().filter((j) => j.col !== 'done');
    if (!all.length || !await x.sure(`Dừng và kết thúc ${all.length} việc?`, 'Việc đang làm dở thì phần đã làm giữ nguyên trên máy.', 'Dừng', true)) return;
    for (const j of all) await x.tell({ type: 'action', task: j.task, rev: j.rev, action: 'close' });
    ui.chosen.clear();
    x.toast('Đã gửi tới máy tính');
    load(true).then(paint);
  }
  async function prio(rank) {
    const r = await ask('job_priority', { tasks: chosen().map((j) => j.task), rank });
    x.toast(r.no || 'Đã đổi ưu tiên');
    load(true).then(paint);
  }
  async function setMost(n) {
    const r = await ask('job_most', { n });
    x.toast(r.no || `Chạy cùng lúc tối đa ${n} việc`);
    load(true).then(paint);
  }
  async function fresh() {
    const dir = el('input', { list: 'jdirs', placeholder: 'Tên repo hoặc đường dẫn đầy đủ', autocomplete: 'off' });
    const ais = (x.part('brains')?.choices?.() || []).filter((a) => a && a.id && a.name);
    const ai = el('select', null, [{ id: 'claude', name: 'Claude' }, ...ais.filter((a) => a.id !== 'claude')].map((a) => el('option', { value: a.id }, a.name)));
    const what = el('textarea', { rows: 5, maxLength: 8000 });
    const why = el('p.say.bad', { role: 'alert' });
    const ok = await x.dialog('Việc mới', [x.field('Thư mục', dir), el('datalist', { id: 'jdirs' }, (x.state().settings?.folders || []).map((f) => el('option', { value: f }))),
      x.field('AI làm việc này', ai), x.field('Cần làm gì?', what), why], 'Giao việc', false,
      () => { why.textContent = !dir.value.trim() ? 'Bạn chọn thư mục nhé.' : !what.value.trim() ? 'Bạn ghi việc cần làm nhé.' : ''; return !why.textContent; });
    if (!ok) return;
    const name = ai.selectedOptions[0]?.textContent || 'Claude';
    const text = `${what.value.trim()}\n\nLàm trong thư mục: ${dir.value.trim()}${ai.value !== 'claude' ? `\nDùng AI: ${name}` : ''}`;
    if (await x.tell({ type: 'text', text, id: uuid() })) { x.toast('Đã giao. Việc mới hiện ở cột Đang làm hoặc Chờ bạn.'); setTimeout(() => load(true).then(paint), 3000); }
  }

  // ---- jobs side by side ----
  function show(id) {
    if (ui.side.includes(id)) ui.side = ui.side.filter((s) => s !== id);
    else ui.side = [...ui.side, id].slice(-4);
    paintSide();
  }
  function sideOf(id) {
    const j = byId().get(id);
    const lines = [];
    for (const v of x.state().feed || []) {
      if (v.task !== id) continue;
      if (v.type === 'events') for (const s of v.items || []) lines.push([s.how === 'tool' ? 'tool' : 'ai', String(s.how === 'tool' ? String(s.text).replace('\t', ': ') : s.text)]);
      else if (v.type === 'text' && v.text) lines.push(['ai', String(v.text)]);
      else if (v.type === 'me' && v.text) lines.push(['me', String(v.text)]);
    }
    const box = el('textarea', { rows: 2, maxLength: 4000, placeholder: 'Nhắn việc này', 'aria-label': 'Nhắn việc #' + id });
    const send = async () => {
      const text = box.value.trim();
      if (!text) return;
      if (await x.tell({ type: 'text', task: id, text, id: uuid() })) { box.value = ''; x.toast('Đã gửi cho việc #' + id); }
    };
    box.addEventListener('keydown', (e) => { if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) { e.preventDefault(); send(); } });
    const log = el('ol.jsteps', { 'aria-label': 'Các bước' }, lines.slice(-40).map(([k, s]) => el('li.' + k, null, k === 'me' ? 'Bạn: ' : '', s.slice(0, 600))));
    return el('section.jpane', { 'aria-label': 'Việc #' + id },
      el('div.jph', null, el('b', null, '#' + id + ' ' + (j?.title || '')), el('button.ib', { type: 'button', 'aria-label': 'Đóng việc #' + id, onclick: () => show(id) }, '✕')),
      el('p.jmeta', null, j ? (j.col === 'sleep' ? sleepWords(j) : COLS.find((c) => c[0] === j.col)?.[1] || '') : 'Không còn trên bảng'),
      j?.col === 'sleep' ? sleepTools(j) : null,
      lines.length ? log : el('p.empty', null, 'Chưa có bước nào.'),
      el('div.row.jsay', null, box, el('button.btn.go', { type: 'button', onclick: send }, 'Gửi')),
      el('button.link', { type: 'button', onclick: () => { close(); x.go('tasks', id); } }, 'Mở việc này'));
  }
  function paintSide() {
    if (!ui.sideBox) return;
    const keep = ui.sideBox.contains(document.activeElement) && document.activeElement.localName === 'textarea' ? document.activeElement : null;
    if (keep) return; // nothing is drawn anew under the owner's typing
    ui.sideBox.hidden = !ui.side.length;
    ui.sideBox.className = 'jside n' + ui.side.length;
    ui.sideBox.replaceChildren(...x.kids(...ui.side.map(sideOf)));
  }

  // ---- keys: arrows between cards, Space chooses, Enter opens beside, Esc closes ----
  function keys(e) {
    const cur = e.target.closest?.('.jcard');
    if (!cur) return;
    let { c, i } = { c: Number(cur.dataset.c), i: Number(cur.dataset.i) };
    const len = (k) => ui.cols[COLS[k][0]].items.length;
    if (e.key === 'ArrowDown') i++; else if (e.key === 'ArrowUp') i--;
    else if (e.key === 'ArrowRight' || e.key === 'ArrowLeft') {
      const d = e.key === 'ArrowRight' ? 1 : -1;
      for (let k = c + d; k >= 0 && k < COLS.length; k += d) if (len(k)) { c = k; break; }
    } else if (e.key === 'Enter') { e.preventDefault(); return show(ui.cols[COLS[c][0]].items[i].task); }
    else if (e.key === ' ') { e.preventDefault(); const id = ui.cols[COLS[c][0]].items[i].task; return choose(id, !ui.chosen.has(id)); }
    else if (e.key === 'Home') i = 0; else if (e.key === 'End') i = len(c) - 1;
    else return;
    e.preventDefault();
    i = Math.max(0, Math.min(len(c) - 1, i));
    ui.focus = { c, i };
    const col = ui.cols[COLS[c][0]];
    if (i * H < col.list.scrollTop) col.list.scrollTop = i * H;
    else if ((i + 1) * H > col.list.scrollTop + col.list.clientHeight) col.list.scrollTop = (i + 1) * H - col.list.clientHeight;
    COLS.forEach((_, k) => fill(k));
    col.win.querySelector(`[data-i="${i}"]`)?.focus();
  }

  function build() {
    const most = el('select', { 'aria-label': 'Số việc chạy cùng lúc', onchange: (e) => setMost(Number(e.target.value)) }, [1, 2, 3, 4, 5, 6].map((n) => el('option', { value: String(n) }, String(n))));
    const pr = el('select', { 'aria-label': 'Đổi ưu tiên', onchange: (e) => { if (e.target.value !== '') prio(Number(e.target.value)); e.target.value = ''; } },
      el('option', { value: '' }, 'Ưu tiên…'), RANKS.map(([v, w]) => el('option', { value: String(v) }, w)));
    const n = el('span.jn');
    const chosenBar = el('div.row.jchosen', { hidden: true }, n,
      el('button.btn', { type: 'button', onclick: () => hold(true) }, 'Tạm dừng'), el('button.btn', { type: 'button', onclick: () => hold(false) }, 'Chạy tiếp'),
      el('button.btn.bad', { type: 'button', onclick: stop }, 'Dừng'), pr, el('button.link', { type: 'button', onclick: () => { ui.chosen.clear(); paint(); } }, 'Bỏ chọn'));
    const words = el('span.jwords');
    ui.bar = { most, chosen: chosenBar, n, words };
    const cols = el('div.jcols', { role: 'group', 'aria-label': 'Các cột việc', onkeydown: keys });
    COLS.forEach(([k, name], c) => {
      const count = el('span.jcount'), pad = el('div.jpad'), win = el('div.jwin'), empty = el('p.empty', null, 'Không có việc nào.');
      const list = el('div.jlist', { role: 'listbox', 'aria-label': name, 'aria-multiselectable': 'true', onscroll: () => fill(c) }, pad);
      pad.append(win);
      ui.cols[k] = { list, pad, win, count, empty, items: [] };
      cols.append(...x.kids(el('section.jcol', null, el('h3', null, el('span', null, name), count), empty, list)));
    });
    ui.sideBox = el('div.jside', { hidden: true });
    const shut = el('button.ib', { type: 'button', 'aria-label': 'Đóng bảng', onclick: () => close() }, '✕');
    const d = el('dialog.jboard', { 'aria-label': 'Bảng việc' },
      el('div.jhead', null, el('h2', null, 'Bảng việc'), words, el('label.jmost', null, el('span', null, 'Chạy cùng lúc'), most),
        el('button.btn.go', { type: 'button', onclick: fresh }, 'Việc mới'), shut),
      chosenBar, el('div.jmain', null, cols, ui.sideBox));
    // Esc closes what is beside first, then the board.
    d.addEventListener('cancel', (e) => { if (ui.side.length) { e.preventDefault(); ui.side = []; paintSide(); } });
    d.addEventListener('close', () => { clearInterval(ui.timer); ui.timer = 0; });
    document.body.append(d);
    return d;
  }
  function close() { ui.d?.close(); }

  async function open() {
    if (!x.on()) return;
    ui.d ||= build();
    if (!ui.d.open) ui.d.showModal();
    await load(true);
    paint();
    requestAnimationFrame(() => (ui.d.querySelector('.jcard[tabindex="0"]') || ui.d.querySelector('.jcard') || ui.d.querySelector('.btn.go'))?.focus());
    clearInterval(ui.timer);
    ui.timer = setInterval(() => { if (!document.hidden && ui.d.open) load().then(paint); }, 3000);
  }

  /** For the head of the list "Việc". */
  const button = () => x.on() ? el('button.btn', { type: 'button', onclick: open, title: 'Mọi việc trên một bảng' }, 'Bảng') : null;

  /** For the side bar of a job: where the time of its last run went, once the board has its numbers. */
  function timesOf(id) {
    if (Date.now() - known.at > 30000) load().then(() => {});
    const j = byId().get(id);
    return j ? times(j) : '';
  }

  return { button, line, open, timesOf };
}
