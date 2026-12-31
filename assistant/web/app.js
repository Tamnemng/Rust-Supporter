'use strict';
(() => {
  // The app's own window gives the page window.RSP. Seen once, here: other parts may make an RSP of their own later.
  // One chat in a frame beside the others ("pane"), or a further window: both leave what may only be there once to the first page.
  const pane = window.top !== window && window.name === 'dd-pane', extra = pane || window.RSP?.extra === true || window.name.startsWith('dd-win');
  const further = extra; // under a name that no drawing uses for something else
  if (pane) { let up = null; try { up = parent.RSP?.ask ? parent.RSP : null; } catch { /* not ours */ } window.RSP = up ? { extra: true, ask: (w, v) => up.ask(w, v), told() {} } : { extra: true }; document.documentElement.classList.add('pane'); }
  const inApp = !!window.RSP?.ask;
  // ---- the key: behind the # of the link, never sent, and taken out of the address bar at once ----
  const here = ['127.0.0.1', 'localhost'].includes(location.hostname);
  // The address outside changes with every start, and may belong to somebody else later. So there it lives as long as the tab.
  const vault = here ? localStorage : sessionStorage;
  // The key may be followed by the place to open.
  const given = /^#([\w-]{43})(?:\/([a-z]+(?:\/.+)?))?$/.exec(location.hash);
  if (given) {
    vault.setItem('dd-key', given[1]);
    history.replaceState(null, '', location.pathname + (given[2] ? '#' + given[2] : ''));
  }
  const app = document.getElementById('app');
  const secret = vault.getItem('dd-key');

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
  const two = (n) => String(n).padStart(2, '0');
  const clock = (t) => { const d = new Date(t); return `${two(d.getHours())}:${two(d.getMinutes())}`; };
  const day = (t) => { const d = new Date(t); return `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`; };
  const short = (t) => { const d = new Date(t); return `${two(d.getDate())}/${two(d.getMonth() + 1)}`; };
  const ago = (t) => !t ? '' : day(t) === day(Date.now()) ? clock(t) : short(t);
  const calm = (s) => String(s || '').replace(/^[\p{So}\p{Cn}\uFE0F\u200D\s]+/u, '');
  const flat = (s) => String(s || '').replace(/\*\*|`/g, '').replace(/\s+/g, ' ').trim();
  const uuid = () => crypto.randomUUID();

  /** Code, bold and links. Everything else stays as it was written. */
  function rich(text) {
    const out = [];
    const inline = (s) => {
      const re = /`([^`\n]+)`|\*\*([^*\n]+)\*\*|(https?:\/\/[^\s<>"']+[^\s<>"'.,;:!?)\]}])/g;
      let at = 0, m;
      const got = [];
      while ((m = re.exec(s))) {
        got.push(s.slice(at, m.index));
        got.push(m[1] ? el('code', null, m[1]) : m[2] ? el('strong', null, m[2]) : el('a', { href: m[3], target: '_blank', rel: 'noopener noreferrer' }, m[3]));
        at = m.index + m[0].length;
      }
      got.push(s.slice(at));
      return got;
    };
    String(text || '').split(/^```[^\n]*\n([\s\S]*?)^```[ \t]*$/m).forEach((part, i) => {
      if (i % 2) out.push(el('pre', null, part.replace(/\n$/, '')));
      else if (part.trim()) out.push(el('div.txt', null, inline(part.replace(/^\n+|\n+$/g, ''))));
    });
    return out;
  }

  function toast(words) {
    document.querySelector('.toast')?.remove();
    const t = el('div.toast', { role: 'status' }, words);
    document.body.append(t);
    setTimeout(() => t.remove(), 4000);
  }

  function closed(title, words) {
    app.replaceChildren(el('div.lock', null, el('h1', null, title), el('p', null, words),
      el('p.txt', null, 'Lấy link mới trong app RSP trên máy tính, hoặc chạy trên máy tính:'), el('pre', null, 'deskdive-assistant web')));
  }
  if (!secret) return closed('RSP', 'Trang này cần link đầy đủ từ app RSP trên máy tính.');
  if (!crypto.subtle || !window.DecompressionStream) return closed('RSP', 'Trình duyệt này quá cũ. Bạn dùng Chrome, Edge, Firefox hoặc Safari bản mới nhé.');

  // ---- sealed talk with the computer ----
  const enc = new TextEncoder();
  const b64 = (b) => { let s = ''; for (let i = 0; i < b.length; i += 32768) s += String.fromCharCode(...b.subarray(i, i + 32768)); return btoa(s).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, ''); };
  const raw = (s) => Uint8Array.from(atob(s.replace(/-/g, '+').replace(/_/g, '/')), (c) => c.charCodeAt(0));
  const through = async (b, s) => new Uint8Array(await new Response(new Blob([b]).stream().pipeThrough(s)).arrayBuffer());
  const key = crypto.subtle.importKey('raw', raw(secret), 'AES-GCM', false, ['encrypt', 'decrypt']);

  async function call(what, v, limit = 20000) {
    const iv = crypto.getRandomValues(new Uint8Array(12));
    const z = await through(enc.encode(JSON.stringify(v)), new CompressionStream('deflate-raw'));
    const c = new Uint8Array(await crypto.subtle.encrypt({ name: 'AES-GCM', iv, additionalData: enc.encode('web-up/' + what) }, await key, z));
    const all = new Uint8Array(12 + c.length);
    all.set(iv); all.set(c, 12);
    const r = await fetch(location.pathname + what, { method: 'POST', body: b64(all), signal: AbortSignal.timeout(limit), cache: 'no-store' });
    if (r.status === 404 || r.status === 403) throw Object.assign(new Error('closed'), { closed: true });
    if (!r.ok) throw new Error('máy tính báo lỗi ' + r.status);
    const got = raw(await r.text());
    const plain = await crypto.subtle.decrypt({ name: 'AES-GCM', iv: got.subarray(0, 12), additionalData: enc.encode('web-down/' + what) }, await key, got.subarray(12));
    return JSON.parse(new TextDecoder().decode(await through(plain, new DecompressionStream('deflate-raw'))));
  }

  // ---- what is known ----
  const S = { tasks: [], chats: [], threads: [], agenda: { items: [] }, helpers: { items: [] }, memory: { items: [] }, settings: {} };
  const have = {};
  let last = 0, feed = [], ready = false, lost = '', skew = 0;
  const ui = { tab: 'slack', at: { tasks: null, slack: null, code: null, claude: null, plan: null, team: null, rights: null, mind: null }, drafts: {}, tap: {}, steps: {}, edit: null, code: null, refocus: null };
  const seen = {}; // chat -> newest message that was looked at
  try { Object.assign(seen, JSON.parse(localStorage.getItem('dd-seen') || '{}')); } catch { /* nothing kept */ }
  let sessions = null, folders = [], opened = null, usage = null;

  /** Sends one order. The computer counts every id once, so a second try is safe. */
  async function order(v) {
    const msg = { ...v, id: v.id || uuid(), at: Date.now() + skew };
    for (let n = 0; ; n++) {
      try {
        const r = await call('do', msg);
        if (r.no) throw Object.assign(new Error(r.no), { final: true });
        return msg.id;
      } catch (e) {
        if (n === 2 || e.final || e.closed) throw e;
        await new Promise((go) => setTimeout(go, 800 * (n + 1)));
      }
    }
  }
  const tell = async (v, failed) => { try { return await order(v); } catch (e) { toast('Chưa gửi được: ' + (e.closed ? 'link này hết hiệu lực' : 'mất nối với máy tính')); failed?.(e); return null; } };

  const task = (id) => S.tasks.find((t) => t.task === id);
  const waits = (t) => t.status === 'waiting' || t.status === 'asking';
  const boxOf = (v) => v.task > 0 ? 'task:' + v.task : v.sid ? 'session:' + v.sid : v.chat ? 'chat:' + v.chat : 'assistant';
  // What the owner asked for in the conversation with the assistant is answered there as well as in its task.
  const own = (v) => v.type === 'text' && v.task > 0 && (v.mine || !!task(v.task)?.mine);
  const inBox = (b) => feed.filter((v) => boxOf(v) === b || (b === 'assistant' && own(v)));

  /** What became of the owner's choice on a card. Only a new card, or a word that nothing was done, opens the choices again. */
  function tapped(t) {
    const p = ui.tap[t.task];
    if (!p || p.rev !== t.rev || p.buttons !== JSON.stringify(t.buttons)) return null;
    if (p.failed) return { bad: true, text: 'Lựa chọn chưa tới máy tính. Bấm lại để thử lần nữa.' };
    if (feed.some((v) => v.n > p.last && v.task === t.task && v.type === 'text' && /^(⚠|⏰|⏳|✋)|CHƯA|KHÔNG/.test(v.text))) return null;
    if (Date.now() - p.at > (p.action === 'push' ? 300000 : 60000)) return { bad: true, text: 'Máy tính chưa trả lời. Bấm lại cũng không sao, việc chỉ chạy một lần.' };
    return { text: 'Đã gửi lựa chọn, chờ máy tính làm…', busy: true };
  }

  async function choose(t, action) {
    if (tapped(t)?.busy) return;
    if (action === 'push' && !await sure('Push nhánh này lên server?', 'Người khác trong nhóm sẽ thấy nhánh này.', 'Push')) return;
    if (action === 'close' && t.status === 'fixing' && !await sure('Dừng và kết thúc việc này?', 'Trợ lý đang làm dở. Phần đã làm giữ nguyên trên máy.', 'Dừng và kết thúc', true)) return;
    const p = ui.tap[t.task] = { rev: t.rev, buttons: JSON.stringify(t.buttons), action, at: Date.now(), last };
    draw();
    await tell({ type: 'action', task: t.task, rev: t.rev, action }, () => { p.failed = true; draw(); });
    setTimeout(draw, 61000);
  }

  // ---- questions ----
  function dialog(title, kids, ok, danger, check) {
    return new Promise((done) => {
      // A check that fails keeps the dialog open, with what was filled in.
      const d = el('dialog', null, el('form', { method: 'dialog', onsubmit: (e) => { if (check && e.submitter?.value !== 'no' && !check()) e.preventDefault(); } }, el('h2', null, title), kids,
        el('div.row', null, el('button.btn' + (danger ? '.bad' : '.go'), { value: 'yes' }, ok), el('button.btn', { value: 'no', type: 'button', onclick: () => d.close('no') }, 'Thôi'))));
      d.addEventListener('close', () => { d.remove(); done(d.returnValue === 'yes' ? d : null); });
      document.body.append(d);
      d.showModal();
    });
  }
  const sure = (title, words, ok, danger) => dialog(title, el('p', null, words), ok, danger);
  const field = (label, input) => el('label.field', null, el('span', null, label), input);

  // ---- the gate: the assistant's parts exist only once Claude is connected. Before the first word from the computer: closed ----
  const gate = { state: null, why: '' };
  /** The one question every part of the assistant asks before it is built. */
  const on = () => gate.state === 'ready' || gate.state === 'lost';

  // ---- screens ----
  const TABS = [['slack', 'Slack'], ['tasks', 'Việc'], ['code', 'Code'], ['claude', 'Claude'], ['plan', 'Lịch'], ['team', 'Đội'], ['rights', 'Quyền'], ['mind', 'Trí nhớ']];
  // An older assistant has no rights to show. Closed, there is only Slack. The page "Code" is off unless the owner
  // switched it on in the settings (look.js), on this computer.
  const codeOn = () => localStorage.getItem('dd-code') === '1';
  const tabs = () => TABS.filter(([k]) => k === 'slack' || (on() && (k !== 'rights' || S.rights) && (k !== 'code' || codeOn())));
  const allowed = (tab) => tabs().some(([k]) => k === tab);
  const needs = () => on() ? S.tasks.filter((t) => waits(t) && t.kind !== 'fyi').sort((a, b) => (b.priority ?? 1) - (a.priority ?? 1)) : [];
  const unread = (c) => c.how === 'in' && c.mid > (seen[c.chat] ?? 0);

  function open(tab, at) {
    // A pane keeps to its chat: every other place opens in the page around it.
    if (pane && !(tab === 'slack' && sl.K.chats.has(at)) && !(tab === 'tasks' && at === 'assistant' && ui.tab === 'tasks')) {
      if (tab !== 'slack' || at) sp?.up('open', tab + (at != null ? '/' + encodeURIComponent(at) : ''));
      return;
    }
    if (pane) sp?.up('at', tab + '/' + encodeURIComponent(at));
    // An address of a part that is closed leads Home.
    if (!allowed(tab)) { tab = 'slack'; at = null; }
    ui.tab = tab;
    ui.at[tab] = at ?? null;
    ui.edit = null;
    opened = null;
    if (ui.code && !(tab === 'tasks' && at === ui.code.task)) codeState(null);
    history.pushState({ tab, at: at ?? null }, '', '#' + tab + (at != null ? '/' + encodeURIComponent(at) : ''));
    look(); draw(true);
    if (tab === 'tasks' && typeof at === 'number') autoCode(at);
  }
  window.addEventListener('popstate', (e) => {
    let s = e.state || { tab: 'tasks', at: null };
    if (!allowed(s.tab)) s = { tab: 'slack', at: null };
    ui.tab = s.tab; ui.at[s.tab] = s.at; ui.edit = null; opened = null;
    codeState(s.code && s.tab === 'tasks' ? s.at : null);
    look(); draw(true);
  });

  /** Fetches what only the open screen needs. */
  let looking = 0;
  async function look() {
    const mine = ++looking;
    const at = ui.at[ui.tab];
    try {
      let v = null;
      if (ui.tab === 'tasks' && typeof at === 'number') v = await call('ask', { what: 'task', task: at });
      // A Slack that is signed in draws and fetches its own chats.
      if (ui.tab === 'slack' && (!sl.K.known || sl.K.on)) return;
      if (ui.tab === 'slack' && at && S.chats.some((c) => c.chat === at)) v = await call('ask', { what: 'chat', chat: at });
      if (ui.tab === 'claude') {
        const list = await call('ask', { what: 'sessions' }, 40000);
        if (mine !== looking) return;
        sessions = list.items; folders = list.folders;
        if (at && at !== 'new') { v = await call('ask', { what: 'session', sid: at }); order({ type: 'watch', sid: at }).catch(() => {}); }
      }
      if (ui.tab === 'mind' && !usage) { const u = await call('ask', { what: 'usage' }, 40000); usage = u; }
      if (ui.tab === 'tasks' && typeof at === 'number' && task(at)?.status === 'fixing') order({ type: 'watch', task: at }).catch(() => {});
      if (mine !== looking) return;
      if (v) opened = { tab: ui.tab, at, v };
      if (ui.tab === 'slack' && at && v?.items.length) { seen[at] = Math.max(seen[at] ?? 0, v.items.at(-1).mid); localStorage.setItem('dd-seen', JSON.stringify(seen)); }
      draw();
    } catch (e) { if (e.closed) ended(); else if (ui.tab === 'slack') toast(e.message); }
  }
  setInterval(() => { if (!document.hidden && (ui.tab === 'claude' || (ui.tab === 'tasks' && task(ui.at.tasks)?.status === 'fixing'))) look(); }, 20000);

  const mark = (id) => ({ 'aria-current': String(ui.at[ui.tab] === id) });
  const item = (id, title, tag, sub, side, more = '') => el('button.item' + more, { ...mark(id), 'data-k': String(id), onclick: () => open(ui.tab, id) },
    el('b', null, title), side || el('span'), el('span', null, tag, tag && sub ? ' · ' : '', sub));
  const sect = (name, n) => el('div.sect', null, el('span', null, name), n ? el('span', null, String(n)) : null);

  function row(t) {
    const p = tapped(t);
    const bad = p?.bad || (waits(t) && /^⚠/.test(t.heading));
    return item(t.task, t.title || 'Đang xem tin…', el(bad ? 'span.bad' : waits(t) ? 'span.hot' : 'span', null, p?.busy ? 'Đã gửi lựa chọn' : calm(t.heading)), t.mine ? 'Bạn giao' : t.from, el('span', null, ago(t.at)), t.status === 'closed' ? '.done' : '');
  }
  function flip(name, on, type, warn, extra) {
    // Turns at once; goes back by itself when the computer does not say the same within a minute.
    const k = 'flip:' + type + (extra ? JSON.stringify(extra) : ''), now = want(k, !!on);
    return el('button.flip', { role: 'switch', 'aria-checked': String(now), onclick: async () => {
      if (!now && !await sure(`Bật ${name.toLowerCase()}?`, warn, 'Bật')) return;
      await switched(k, now, { type, on: !now, ...extra });
    } }, el('span', null, name), el('i'));
  }

  const LISTS = {
    tasks() {
      const need = needs(), busy = S.tasks.filter((t) => t.status === 'fixing' || t.status === 'triaging');
      const told = S.tasks.filter((t) => t.status === 'fixed' || (waits(t) && t.kind === 'fyi')), done = S.tasks.filter((t) => t.status === 'closed');
      const word = inBox('assistant').findLast((v) => v.type === 'text' || v.type === 'me');
      return [el('div.head', null, el('h1', null, 'Việc'), addons.twins?.head?.(S.twin) || null, addons.jobs?.button?.() || null),
        item('assistant', 'Trò chuyện với trợ lý', '', word ? flat(calm(word.text)) : 'Giao việc mới ở đây', el('span', null, ago(word?.at))),
        sect('Cần bạn quyết', need.length), need.length ? need.map(row) : el('p.empty', null, 'Không có gì cần bạn quyết.'),
        busy.length + told.length + done.length ? el('details.others', { open: ui.others ?? false, ontoggle: (e) => { ui.others = e.target.open; } },
          el('summary', null, 'Việc khác: ' + [[busy, 'đang làm'], [told, 'chờ bạn xem'], [done, 'đã kết thúc']].filter((x) => x[0].length).map((x) => x[0].length + ' ' + x[1]).join(' · ')),
          busy.length ? [sect('Đang làm', busy.length), busy.map(row)] : null,
          told.length ? [sect('Làm xong, chờ bạn xem', told.length), told.map(row)] : null,
          done.length ? [sect('Đã kết thúc'), done.map(row)] : null) : null];
    },
    slack() {
      return [el('div.head', null, el('h1', null, 'Slack')), sl.banner(),
        !on() ? null : S.chats.length ? S.chats.map((c) => item(c.chat, c.chat, c.auto ? el('span.hot', null, 'tự trả lời') : '', (c.how === 'in' ? '' : 'Bạn: ') + flat(c.text), unread(c) ? el('span.badge', null, 'mới') : el('span', null, ago(c.at)))) : el('p.empty', null, 'Chưa có tin Slack.')];
    },
    claude() {
      const all = sessions || [];
      const one = (x) => item(x.sid, x.name || 'Phiên chưa đặt tên', x.busy ? el('span.hot', null, 'đang chạy') : '', x.cwd.split(/[\\/]/).pop(), el('span', null, x.max ? Math.round(x.used * 100 / x.max) + '%' : ''));
      const live = all.filter((x) => x.live), mine = all.filter((x) => !x.live);
      return [el('div.head', null, el('h1', null, 'Claude'), el('button.btn', { onclick: () => open('claude', 'new') }, 'Phiên mới')),
        sessions ? null : el('p.empty', null, 'Đang xem các phiên trên máy…'),
        live.length ? [sect('Đang mở trên máy tính', live.length), live.map(one)] : null, mine.length ? [sect('Mở qua trợ lý', mine.length), mine.map(one)] : null,
        sessions && !all.length ? el('p.empty', null, 'Chưa có phiên nào.') : null];
    },
    plan() {
      const from = new Date(); from.setHours(0, 0, 0, 0);
      const rows = [], loose = [], late = [];
      for (const e of S.agenda.items) {
        if (!e.start) { if (!e.done.length) loose.push(e); continue; }
        for (const t of e.times) {
          const over = e.done.includes(day(t));
          if (t >= +from && t < +from + 30 * 864e5) rows.push([t, e, over]);
          else if (t < +from && t + e.length * 60000 > +from) rows.push([+from, e, over]);
          else if (e.kind === 'todo' && !e.repeat && !over && t < +from) late.push([t, e, false]);
        }
      }
      rows.sort((a, b) => a[0] - b[0]);
      const one = ([t, e, over]) => item(e.event, e.title, over ? 'đã xong' : '', [e.place, e.people].filter(Boolean).join(' · '), el('span', null, !t ? '' : e.all_day ? 'cả ngày' : clock(t)), over ? '.done' : '');
      const days = [];
      let was = '';
      for (const r of rows) {
        const d = day(r[0]);
        if (d !== was) days.push(sect(d === day(Date.now()) ? 'Hôm nay' : ['Chủ nhật', 'Thứ 2', 'Thứ 3', 'Thứ 4', 'Thứ 5', 'Thứ 6', 'Thứ 7'][new Date(r[0]).getDay()] + ', ' + short(r[0])));
        was = d;
        days.push(one(r));
      }
      return [el('div.head', null, el('h1', null, 'Lịch'), el('button.btn', { onclick: () => open('plan', 'new') }, 'Thêm')),
        late.length ? [sect('Quá hạn', late.length), late.map(one)] : null, days, loose.length ? [sect('Không hẹn giờ', loose.length), loose.map((e) => one([0, e, false]))] : null,
        rows.length + loose.length + late.length ? null : el('p.empty', null, '30 ngày tới chưa có gì.')];
    },
    team() {
      return [el('div.head', null, el('h1', null, 'Đội trợ lý'), el('button.btn', { onclick: () => open('team', 'new') }, 'Thêm')),
        S.helpers.items.map((h) => item(h.id, h.name, h.on ? '' : 'đang tắt', flat(h.job), el('span', null, h.open ? h.open + ' đang mở' : ''), h.on ? '' : '.done'))];
    },
    rights() {
      const r = rt();
      if (!r) return [el('div.head', null, el('h1', null, 'Quyền')), el('p.empty', null, 'Đang mở…')];
      const people = [...r.people].sort((a, b) => String(a.name).localeCompare(String(b.name), 'vi'));
      const screen = want('screen', r.screen);
      return [el('div.head', null, el('h1', null, 'Quyền'), el('button.btn', { onclick: () => open('rights', ':new') }, 'Thêm người')),
        item(':repos', 'Repo', '', `${r.repos.filter((x) => x.on).length}/${r.repos.length} repo đang bật`),
        sect('Người', people.length), people.length ? people.map((p) => item(p.name, p.name, p.how || '', cap(granted(p)))) : el('p.empty', null, 'Chưa có ai. Khi người mới nhắn, trợ lý hỏi bạn cho họ quyền gì.'),
        sect('Màn hình'), sw('DeskDive', 'Cho trợ lý xem và bấm trên màn hình máy này', screen, async () => {
          if (!screen && !await sure('Cho trợ lý dùng màn hình?', 'Trợ lý xem màn hình, bấm chuột và gõ phím trên máy này khi việc cần.', 'Cho phép')) return;
          switched('screen', screen, { type: 'screen', on: !screen });
        }, { 'data-k': 'screen' })];
    },
    mind() {
      const all = S.memory.items, guess = all.filter((n) => n.how === 'guess'), told = all.filter((n) => n.how !== 'guess');
      const one = (n) => item(n.id, n.text, n.used ? `đã dùng ${n.used} lần` : '', '', el('span', null, ago(n.at)));
      return [el('div.head', null, el('h1', null, 'Trí nhớ'), el('button.btn', { onclick: () => open('mind', 'new') }, 'Thêm')),
        addons.skills?.list?.() || null,
        rt() ? [loreList('talk'), loreList('code')] : null,
        item('use', 'Context và lượt dùng', '', 'Đã dùng bao nhiêu, còn bao nhiêu'),
        flip('Tự học thói quen', S.memory.learning, 'learning', 'Trợ lý rút ra thói quen từ cách bạn sửa, duyệt và dặn. Điều tự học luôn được đánh dấu để bạn xem.'),
        guess.length ? [sect('Tự học, chờ bạn xem', guess.length), guess.map(one)] : null, sect('Bạn đã dặn', told.length), told.length ? told.map(one) : el('p.empty', null, 'Chưa có điều nào.')];
    },
  };

  const NAMES = { 'TÓM TẮT': 'Tóm tắt', REPO: 'Repo', 'SẼ GIAO CHO CLAUDE': 'Sẽ giao cho Claude', PLAN: 'Kế hoạch', 'KẾT QUẢ': 'Kết quả', 'CODE ĐÃ SỬA': 'Code đã sửa', 'XEM CODE TRÊN MÁY': 'Xem code trên máy', 'FILE ĐÃ TẠO': 'File đã tạo', 'CÂU HỎI': 'Câu hỏi', 'LỊCH HẸN': 'Lịch hẹn', 'KÈM FILE': 'Gửi kèm file' };
  /** Splits a card. What is not recognised stays in view as it is. */
  function parts(body, copy) {
    const out = [];
    let rest = body, said = null;
    if (copy) {
      const at = body.lastIndexOf('\n' + copy);
      const head = at < 0 ? '' : body.slice(0, at);
      const from = Math.max(head.lastIndexOf('SẼ GỬI '), head.lastIndexOf('TRẢ LỜI GỢI Ý'));
      if (from >= 0 && (from === 0 || head.slice(from - 2, from) === '\n\n')) {
        said = { label: head.slice(from).replace('SẼ GỬI VÀO THREAD Ở', 'Sẽ gửi vào thread ở').replace('SẼ GỬI CHO', 'Sẽ gửi cho').replace('TRẢ LỜI GỢI Ý', 'Gợi ý trả lời'), text: copy };
        rest = head.slice(0, Math.max(0, from - 2)) + body.slice(at + 1 + copy.length);
      } else said = { label: 'Câu trả lời', text: copy };
    }
    const re = new RegExp(`(?:^|\\n\\n)(${Object.keys(NAMES).join('|')}|⚠️ LẦN GỬI TRƯỚC CHƯA ĐƯỢC)\\n`, 'g');
    const hits = [...rest.matchAll(re)];
    const first = rest.slice(0, hits[0]?.index ?? rest.length).trim();
    if (first) out.push(['', first]);
    hits.forEach((m, i) => out.push([NAMES[m[1]] || 'Lần gửi trước chưa được', rest.slice(m.index + m[0].length, hits[i + 1]?.index ?? rest.length).trim()]));
    return [out, said];
  }

  function cardOf(t) {
    const [list, said] = parts(t.body, t.copy);
    const p = tapped(t), can = waits(t) || t.status === 'fixed';
    const main = t.buttons.find((b) => b[0].startsWith('allow:'))?.[0] || ['approve', 'send', 'push', 'calendar'].find((x) => t.buttons.some((b) => b[0] === x));
    const editing = ui.edit?.task === t.task;
    return el('section.card' + (waits(t) ? '.ask' : ''), null,
      el('div.chead', null, el('div', null, el('div.kind', null, calm(t.heading) + (t.helper ? ' · ' + t.helper : '')), el('h2', null, t.title || 'Đang xem tin…')),
        t.has_code && S.rights ? el('button.btn', { 'data-k': 'code:' + t.task, 'aria-expanded': String(ui.code?.task === t.task), onclick: () => codeOpen(t.task) }, 'Xem code') : null),
      t.person?.new && t.person.name && S.rights ? el('div.newp', null, el('span', null, 'Người mới: ', el('b', null, t.person.name)),
        el('button.btn', { onclick: () => askPerson(t.person.name) }, 'Chọn quyền cho ' + t.person.name)) : null,
      list.map(([label, text]) => el('div', null, label ? el('div.lab', null, label) : null, /^(Repo|File|Gửi kèm)/.test(label) ? el('div.txt', null, text) : rich(text))),
      said ? el('div', null, ...(([first, ...more]) => [el('div.lab.out', null, first.trim() + (more.length ? ':' : '')), more.length ? el('div.lab.under', null, more.join(' ').trim()) : null])(String(said.label).split('\n')), editing ? field('Sửa rồi gửi bằng tên bạn', el('textarea', { rows: 5, value: ui.edit.text, 'data-k': 'edit', oninput: (e) => { ui.edit.text = e.target.value; } })) : el('div.quote.txt', null, said.text)) : null,
      p ? el('p.say' + (p.bad ? '.bad' : ''), { role: 'status' }, p.text) : null,
      p?.busy ? null : editing ? el('div.row', null, el('button.btn.go', { onclick: () => sendEdited(t) }, 'Gửi câu đã sửa'), el('button.btn', { onclick: () => { ui.edit = null; draw(true); } }, 'Bỏ sửa'))
        : el('div.row', null, t.buttons.map(([a, name]) => el('button.btn' + (a === main ? '.go' : a === 'close' ? '.bad' : ''), { 'data-k': a, onclick: () => choose(t, a) }, name)),
          said && can && t.buttons.some((b) => b[0] === 'send') ? el('button.btn', { onclick: () => { ui.edit = { task: t.task, text: said.text }; draw(true); } }, 'Sửa câu này') : null));
  }
  async function sendEdited(t) {
    const text = ui.edit.text.trim();
    if (!text) return toast('Câu trả lời đang trống');
    const p = ui.tap[t.task] = { rev: t.rev, buttons: JSON.stringify(t.buttons), action: 'send', at: Date.now(), last };
    const kept = ui.edit;
    ui.edit = null; draw(true);
    await tell({ type: 'send', task: t.task, rev: t.rev, chat: t.chat, text }, () => { p.failed = true; ui.edit = kept; draw(true); });
  }

  const LOGGED = { 'dặn': 1, 'duyệt plan': 'Bạn duyệt kế hoạch', 'duyệt gửi': 'Bạn duyệt gửi', 'duyệt push': 'Bạn duyệt push', 'kết thúc': 'Bạn kết thúc việc', 'cho phép': 'Bạn cho phép', 'không cho phép': 'Bạn không cho phép', 'thêm lịch': 'Bạn thêm vào lịch' };
  const PICKS = { approve: 'Duyệt', send: 'Gửi', push: 'Push', close: 'Kết thúc việc', calendar: 'Thêm vào lịch', repo_on: 'Bật repo', once: 'Cho phép lần này', always: 'Luôn cho phép' };
  function talk(rows, link) {
    const out = [];
    let steps = [];
    const flush = () => {
      if (!steps.length) return;
      const k = 'steps' + steps[0].n, all = steps.flatMap((v) => v.items);
      const show = all.map((s) => el('div.step', null, s.how === 'tool' ? '● ' + s.text.replace('\t', '  ') : calm(s.text)));
      out.push(el('details.steps', { 'data-n': steps[0].n, open: ui.steps[k] ?? false, ontoggle: (e) => { ui.steps[k] = e.target.open; } }, el('summary', null, `${all.length} bước · ${flat(calm(all.at(-1).text)).slice(0, 90)}`), show));
      steps = [];
    };
    for (const v of rows) {
      if (v.type === 'events') { steps.push(v); continue; }
      flush();
      if (v.type === 'me') out.push(v.action ? el('p.pick', null, `${clock(v.at)} · Bạn chọn: ${PICKS[v.text] || (v.text.startsWith('allow:') ? 'Cho phép' : v.text.startsWith('deny:') ? 'Không cho phép' : v.text)}`)
        : el('div.msg.me', null, el('div.txt', null, v.text), el('span.who', null, v.state || clock(v.at))));
      else {
        const text = v.type === 'fail' ? '⚠️ Chưa gửi được: ' + v.error : v.text || v.error;
        out.push(el('div.msg' + (/^⚠/.test(text) ? '.warn' : ''), null, rich(calm(text)), el('span.who', null, ago(v.at), link && v.task > 0 ? [' · ', el('button.link', { onclick: () => open('tasks', v.task) }, 'Trả lời hoặc xem việc #' + v.task)] : null)));
      }
    }
    flush();
    return out;
  }

  /** The height of a box that is typed in follows its words. What stands around it keeps its height meanwhile, or the
   * talk above would be pushed up with every key. */
  function grow(box, most, holder) {
    const s = holder?.parentElement?.querySelector(':scope>:is(.mbody,.abody,.alt,.body)'), low = !!s && s.scrollHeight - s.scrollTop - s.clientHeight < 60;
    if (holder) holder.style.minHeight = holder.offsetHeight + 'px';
    box.style.height = 'auto'; box.style.height = Math.min(most, box.scrollHeight) + 'px';
    if (holder) holder.style.minHeight = '';
    if (low) s.scrollTop = s.scrollHeight;
  }
  /** What runs here, each with a button that stops it. */
  const lastStep = (n) => { for (let i = feed.length - 1; i >= 0; i--) if (feed[i].type === 'events' && feed[i].task === n) return calm(String(feed[i].items?.at(-1)?.text || '').replace('\t', '  ')).slice(0, 140); return ''; };
  const runs = (t) => t.status === 'fixing' || t.status === 'triaging';
  const halt = async (n) => { if (await tell({ type: 'halt', task: n })) toast('Đang dừng…'); };
  const stops = (list) => el('div.stops', { role: 'status' }, list.map((t) => el('div.stopr', null, el('span.spin', { 'aria-hidden': 'true' }),
    el('span.st', null, el('b', null, t.title || 'Đang xem tin…'), el('span.dim', null, lastStep(t.task) || calm(t.heading))),
    el('button.btn.bad', { type: 'button', 'data-k': 'halt:' + t.task, title: 'Dừng lại, phần đã làm giữ nguyên', onclick: () => halt(t.task) }, '■ Dừng'))));
  /** "@" in words for the assistant offers the people of Slack, so that the name it gets is the one Slack knows. */
  function atNames(box, holder) {
    let hits = [], act = 0, from = 0;
    // Who is called that comes before whose name only has it somewhere.
    const rank = (p, q) => { const n = words(p.name).replace(/^(\[[^\]]*\]\s*)+/, ''); return n.startsWith(q) ? 0 : (' ' + n).includes(' ' + q) ? 1 : 2; };
    const shut = () => { hits = []; holder.replaceChildren(); };
    const pick = (p) => { box.setRangeText('@' + p.name + ' ', from, box.selectionStart, 'end'); shut(); box.focus(); box.dispatchEvent(new Event('input', { bubbles: true })); };
    const show = () => holder.replaceChildren(...hits.map((p, i) => el('button', { type: 'button', tabIndex: -1, 'aria-selected': String(i === act), onpointerdown: (e) => { e.preventDefault(); pick(p); } }, el('b', null, p.name), p.real && p.real !== p.name ? el('span', null, p.real) : null)));
    box.addEventListener('input', () => {
      const m = /(^|[\s(])@([^\s@]{0,20}(?: [^\s@]{1,20})?)$/.exec(box.value.slice(0, box.selectionStart));
      if (!m || !sl.K.on) return shut();
      const q = words(m[2]);
      from = box.selectionStart - m[2].length - 1; act = 0;
      hits = [...sl.K.people.values()].filter((p) => !p.gone && !p.bot && words(p.name + ' ' + (p.real || '')).includes(q)).sort((a, b) => rank(a, q) - rank(b, q)).slice(0, 7);
      show();
    });
    box.addEventListener('blur', shut);
    box.addEventListener('keydown', (e) => {
      if (!hits.length || e.isComposing) return;
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') act = (act + (e.key === 'ArrowDown' ? 1 : hits.length - 1)) % hits.length;
      else if (e.key === 'Enter' || e.key === 'Tab') { e.preventDefault(); e.stopImmediatePropagation(); return pick(hits[act]); }
      else if (e.key === 'Escape') { e.stopPropagation(); e.preventDefault(); return shut(); }
      else return;
      e.preventDefault(); show();
    });
  }
  function composer(k, hint, send, more = {}) {
    const box = el('textarea', { rows: 1, placeholder: hint, 'aria-label': hint, value: ui.drafts[k] || '', 'data-k': 'say:' + k });
    const fit = () => grow(box, more.most?.() || 220, box.closest('.composer'));
    const go = async () => {
      const text = box.value.trim();
      if (!text) return;
      ui.drafts[k] = ''; box.value = ''; fit();
      const cid = uuid();
      mineNow.push({ box: k, cid, text, at: Date.now() });
      draw(); toEnd();
      await send(text, cid, () => { mineNow = mineNow.filter((m) => m.cid !== cid); ui.drafts[k] = text; draw(true); });
    };
    const names = el('div.names');
    box.addEventListener('input', () => { ui.drafts[k] = box.value; fit(); more.suggest?.(box, names); });
    box.addEventListener('blur', () => names.replaceChildren());
    if (/^(assistant|task:|ai:|chat:)/.test(k)) atNames(box, names);
    if (more.paste) box.addEventListener('paste', (e) => { const f = [...e.clipboardData.files]; if (f.length) { e.preventDefault(); more.paste(f); } });
    box.addEventListener('keydown', (e) => { if (e.key === 'Enter' && !e.shiftKey && !e.isComposing && matchMedia('(pointer:fine)').matches) { e.preventDefault(); go(); } });
    requestAnimationFrame(fit);
    return el('div.composer', null, names, el('div.box', null, more.tools?.(box), box, el('button.btn.go', { onclick: go }, 'Gửi')));
  }
  let mineNow = []; // words that the computer has not repeated yet
  const waiting = (k) => mineNow.filter((m) => m.box === k && !feed.some((v) => v.cid === m.cid)).map((m) => ({ type: 'me', at: m.at, text: m.text, state: 'Đang chuyển…' }));
  const head = (title, sub, ...more) => el('div.head', null, el('div.row', null, el('button.back', { 'aria-label': 'Quay lại', onclick: () => open(ui.tab, null) }, '‹'), el('div', null, el('h1', null, title), sub ? el('p', null, sub) : null)), el('div.row', null, more));
  const page = (h, kids, foot) => [h, el('div.body', null, el('div.col', null, kids)), foot];

  const MAINS = {
    tasks(at) {
      if (at == null && matchMedia('(min-width:1000px)').matches) at = 'assistant';
      if (at === 'assistant') {
        const rows = inBox('assistant');
        // A question that was only put on a card belongs in the conversation too.
        const cards = S.tasks.filter((t) => t.mine && waits(t) && !rows.some((v) => v.task === t.task)).sort((a, b) => a.at - b.at);
        const last = rows.at(-1), busy = last?.type === 'me' && Date.now() - last.at < 600000 && !cards.some((t) => t.at >= last.at);
        const beside = !pane && matchMedia('(min-width:1000px)').matches;
        // work.js draws the talk, the line of what runs and the box the way Claude Code does, when it is there.
        const w = addons.work, mineRuns = S.tasks.filter((t) => t.mine && runs(t));
        const box = composer('assistant', 'Giao việc cho trợ lý', (text, id, bad) => tell({ type: 'text', text, id }, bad), w ? { most: w.most } : undefined);
        return page(head('Trợ lý', S.settings.status ? 'Trạng thái của bạn: ' + S.settings.status : 'Nhắn việc bạn muốn làm',
          w?.button?.('assistant') || null,
          beside ? el('button.btn', { type: 'button', title: 'Vừa chat Slack vừa nhắn trợ lý', onclick: () => { sp?.beside('tasks/assistant'); open('slack', sl.K.last || null); } }, 'Đặt cạnh Slack') : null,
          pane ? null : el('button.btn', { type: 'button', onclick: () => open('tasks', null) }, 'Danh sách việc')), [rows.length ? null : el('p.empty', null, 'Ví dụ: "Tìm hiểu giúp tôi nên mua máy in nào", "Nhắc tôi 3h chiều gọi khách", "Sửa lỗi nút Lưu trong repo web".'),
          w ? w.stream('assistant', [...rows, ...waiting('assistant')], null, { link: true, runs: mineRuns, busy, cards }) : talk([...rows, ...waiting('assistant')], true), cards.map((t) => el('div', null, cardOf(t), el('button.link', { onclick: () => open('tasks', t.task) }, 'Mở việc này'))),
          w ? null : mineRuns.length ? stops(mineRuns) : busy ? el('p.empty', null, 'Trợ lý đang xem…') : null],
          w ? w.composer('assistant', box) : box);
      }
      if (typeof at !== 'number') return page(head('', ''), el('p.empty', null, 'Chọn một việc.'));
      const more = opened?.at === at ? opened.v : null;
      let t = task(at);
      if (!t || t.status === 'closed') t = more?.card || t;
      if (!t) return page(head('Việc #' + at, ''), el('p.empty', null, more?.gone ? 'Không có việc này.' : 'Đang mở…'));
      const box = 'task:' + at, rows = inBox(box);
      // Before the feed began there is only the log.
      const old = (more?.log || []).filter((l) => LOGGED[l.what] && l.who === 'chủ' && (!rows.length || +new Date(l.at.replace(' ', 'T')) < rows[0].at - 2000))
        .map((l) => l.what === 'dặn' ? { type: 'me', at: +new Date(l.at.replace(' ', 'T')), text: l.text } : { type: 'me', action: true, at: +new Date(l.at.replace(' ', 'T')), text: LOGGED[l.what].slice(4) });
      const w = addons.work;
      const say = t.status === 'closed' && !t.mine ? null : composer(box, waits(t) ? 'Trả lời hoặc dặn cách làm' : 'Nhắn thêm về việc này', (text, id, bad) => tell({ type: 'text', task: at, text, id }, bad), w ? { most: w.most } : undefined);
      return page(head(t.mine ? 'Bạn giao' : t.from, 'Việc #' + at + (t.channel && !t.mine ? ' · ' + t.channel : ''), w?.button?.(at, t) || null),
        [addons.jobs?.line?.(t) || null, w ? w.stream(at, [...old, ...rows, ...waiting(box)], t) : talk([...old, ...rows, ...waiting(box)]), cardOf(t), runs(t) && !w ? stops([t]) : null],
        w && say ? w.composer(at, say, t) : say);
    },
    slack(at) {
      if (!on() || !at || !S.chats.some((x) => x.chat === at)) return page(head('Slack', ''), sl.K.known ? sl.signin() : el('p.empty', null, 'Đang mở…'));
      const c = S.chats.find((x) => x.chat === at), rows = opened?.at === at ? opened.v.items : [];
      const cards = S.tasks.filter((t) => waits(t) && t.chat === at && t.copy);
      const threads = S.threads.filter((t) => t.chat === at);
      const failed = new Map(feed.filter((v) => v.type === 'fail').map((v) => [v.cid, v.error]));
      // Until Slack has it, it stands here as on its way.
      const going = feed.filter((v) => v.type === 'me' && v.chat === at && !v.task && !v.action && !rows.some((m) => m.how !== 'in' && m.text.trim() === v.text.trim() && m.at > v.at - 5000) && Date.now() - v.at < 864e5)
        .map((v) => ({ ...v, state: failed.has(v.cid) ? 'Chưa gửi được: ' + failed.get(v.cid) : 'Chờ máy tính gửi' }));
      return page(head(at, c?.direct ? 'Chat riêng' : 'Kênh', c?.direct ? el('button.btn', { onclick: async () => {
        if (!c.auto && !await sure('Bật tự trả lời?', `Có tin mới từ ${at}, trợ lý trả lời ngay bằng tên bạn, không hỏi lại. Việc cần làm vẫn chờ bạn duyệt.`, 'Bật')) return;
        if (await tell({ type: 'auto', chat: at, on: !c.auto })) toast('Đã gửi tới máy tính');
      } }, c.auto ? 'Tắt tự trả lời' : 'Bật tự trả lời') : null),
      [threads.map((t) => el('div.card', null, el('div.txt', null, t.title), flip('Tự trả lời thread này', t.auto, 'auto_thread', 'Có tin mới trong thread này, trợ lý trả lời ngay bằng tên bạn, không hỏi lại.', { key: t.key }))),
        opened?.at === at ? null : el('p.empty', null, 'Đang mở…'),
        rows.map((m) => el('div.msg' + (m.how === 'in' ? '' : '.me'), null, el('div.txt', null, m.text), el('span.who', null, ({ auto: 'AI trả lời · ', ok: 'AI soạn, bạn duyệt · ', me: 'Bạn viết · ' }[m.by || (m.how === 'auto' ? 'auto' : '')] || '') + ago(m.at)))),
        talk([...going, ...waiting('chat:' + at)]), cards.map((t) => el('div', null, cardOf(t), el('button.link', { onclick: () => open('tasks', t.task) }, 'Mở việc này')))],
      c?.direct ? composer('chat:' + at, 'Nhắn ' + at + ' bằng tên bạn', (text, id, bad) => tell({ type: 'send', chat: at, text, id }, bad)) : null);
    },
    claude(at) {
      if (at === 'new') {
        const where = el('input', { list: 'dirs', placeholder: 'Tên repo hoặc đường dẫn đầy đủ', 'data-k': 'dir', value: ui.drafts.dir || '', oninput: (e) => { ui.drafts.dir = e.target.value; } });
        where.setAttribute('list', 'dirs');
        const what = el('textarea', { rows: 5, 'data-k': 'first', value: ui.drafts.first || '', oninput: (e) => { ui.drafts.first = e.target.value; } });
        return page(head('Phiên mới', 'Claude làm việc trong một thư mục trên máy tính'), el('div.card', null, field('Thư mục', where), el('datalist', { id: 'dirs' }, (folders.length ? folders : S.settings.folders || []).map((f) => el('option', { value: f }))), field('Bạn muốn Claude làm gì?', what),
          el('p.pick', null, 'Claude tự đọc, sửa file và chạy lệnh trong thư mục này, không hỏi bạn từng bước.'),
          el('div.row', null, el('button.btn.go', { onclick: async () => {
            if (!where.value.trim() || !what.value.trim()) return toast('Bạn điền cả thư mục và việc cần làm nhé');
            const sid = uuid();
            if (await tell({ type: 'new_session', sid, cwd: where.value.trim(), text: what.value.trim() })) { ui.drafts.dir = ui.drafts.first = ''; open('claude', sid); setTimeout(look, 4000); }
          } }, 'Chạy'))));
      }
      if (!at) return page(head('Claude', ''), el('p.empty', null, 'Chọn một phiên để đọc và nhắn tiếp.'));
      const x = sessions?.find((s) => s.sid === at), box = 'session:' + at;
      const log = (opened?.at === at ? opened.v.lines : []).map((l) => ({ ...l, type: l.how === 'me' ? 'me' : 'text' }));
      const news = inBox(box).filter((v) => !log.some((l) => (l.text.trim() === String(v.text).trim() || (l.text.length >= 1500 && String(v.text).trim().startsWith(l.text))) && Math.abs(l.at - v.at) < 432e5));
      const rows = [...log, ...news].sort((a, b) => (a.at || 0) - (b.at || 0));
      return page(head(x?.name || 'Phiên Claude', x ? x.cwd + (x.busy ? ' · đang chạy' : '') : '', x?.busy ? el('button.btn.bad', { onclick: () => tell({ type: 'stop_session', sid: at }) }, 'Dừng') : null),
        [opened?.at === at ? null : el('p.empty', null, 'Đang mở…'), talk([...rows, ...waiting(box)])], composer(box, 'Nhắn cho Claude', (text, id, bad) => tell({ type: 'prompt', sid: at, text, id }, bad)));
    },
    plan(at) {
      const old = S.agenda.items.find((e) => e.event === at);
      if (at !== 'new' && !old) return page(head('Lịch', ''), el('p.empty', null, at == null ? 'Chọn một lịch, hoặc bấm Thêm.' : 'Lịch này không còn.'));
      const v = old || { kind: 'event', title: '', start: '', end: '', all_day: false, remind: [15, 0], repeat: '', until: '', place: '', people: '', note: '' };
      const f = ui.edit?.event === at ? ui.edit.v : (ui.edit = { event: at, v: { ...v, rev: old?.rev } }).v;
      const set = (k, p) => ({ 'data-k': k, value: f[k] ?? '', oninput: (e) => { f[k] = e.target.value; }, ...p });
      const time = (k) => ({ 'data-k': k, type: 'datetime-local', value: (f[k] || '').replace(' ', 'T'), oninput: (e) => { f[k] = e.target.value.replace('T', ' '); } });
      const pick = (k, all) => el('select', { 'data-k': k, onchange: (e) => { f[k] = e.target.value; } }, all.map(([a, b]) => el('option', { value: a, selected: (f[k] || '') === a }, b)));
      const today = old?.times.map(day).find((d) => d >= day(Date.now())) || old?.start.slice(0, 10) || day(Date.now());
      const done = old?.done.includes(today) || (old && !old.start && old.done.length > 0);
      return page(head(old ? 'Sửa lịch' : 'Thêm lịch', ''), el('div.card', null, field('Tên', el('input', set('title', { maxLength: 200 }))),
        el('div.two', null, field('Loại', pick('kind', [['event', 'Cuộc hẹn'], ['todo', 'Việc cần làm']])), field('Lặp lại', pick('repeat', [['', 'Không lặp'], ['daily', 'Hằng ngày'], ['weekdays', 'Thứ 2 tới thứ 6'], ['weekly', 'Hằng tuần'], ['monthly', 'Hằng tháng'], ['yearly', 'Hằng năm']]))),
        el('div.two', null, field('Bắt đầu', el('input', time('start'))), field('Kết thúc', el('input', time('end')))),
        el('label.row', null, el('input', { type: 'checkbox', checked: f.all_day, onchange: (e) => { f.all_day = e.target.checked; } }), 'Cả ngày'),
        field('Nhắc trước bao nhiêu phút (cách nhau bằng dấu phẩy, 0 là đúng giờ)', el('input', { 'data-k': 'remind', value: f.remind.join(', '), oninput: (e) => { f.remind = e.target.value.split(/[,\s]+/).filter((x) => /^\d+$/.test(x)).map(Number); } })),
        el('div.two', null, field('Ở đâu', el('input', set('place'))), field('Với ai', el('input', set('people')))), field('Ghi chú', el('textarea', set('note', { rows: 3 }))),
        el('div.row', null, el('button.btn.go', { onclick: async () => {
          if (!f.title.trim()) return toast('Lịch này chưa có tên');
          if (!f.start && f.kind !== 'todo') return toast('Cuộc hẹn cần giờ bắt đầu');
          const { kind, title, place, people, note, start, end, all_day, remind, repeat, until, rev } = f;
          if (await tell({ type: 'event_save', event: old ? at : 0, rev, kind, title, place, people, note, start, end, all_day, remind, repeat, until })) { toast('Đã gửi tới máy tính'); open('plan', null); }
        } }, 'Lưu'),
        old?.kind === 'todo' ? el('button.btn', { onclick: async () => { if (await tell({ type: 'event_done', event: at, day: old.start ? today : '', on: !done })) toast('Đã gửi tới máy tính'); } }, done ? 'Đánh dấu chưa xong' : 'Đã xong') : null,
        old ? el('button.btn.bad', { onclick: async () => { if (await sure('Xoá lịch này?', old.repeat ? 'Xoá hết mọi lần lặp.' : old.title, 'Xoá', true) && await tell({ type: 'event_drop', event: at, day: '' })) open('plan', null); } }, 'Xoá') : null)));
    },
    team(at) {
      const old = S.helpers.items.find((h) => h.id === at);
      if (at !== 'new' && !old) return page(head('Đội trợ lý', ''), el('p.empty', null, 'Mỗi trợ lý lo một loại việc. Chọn một người để xem hoặc sửa phần việc.'));
      const f = ui.edit?.helper === at ? ui.edit.v : (ui.edit = { helper: at, v: { name: old?.name || '', job: old?.job || '', on: old?.on ?? true } }).v;
      return page(head(old ? old.name : 'Trợ lý mới', old ? `${old.open} việc đang mở, ${old.done} việc đã xong` : ''), el('div.card', null,
        field('Tên', el('input', { 'data-k': 'name', maxLength: 40, value: f.name, oninput: (e) => { f.name = e.target.value; } })),
        field('Lo việc gì, làm theo cách nào', el('textarea', { 'data-k': 'job', rows: 7, maxLength: 1500, value: f.job, oninput: (e) => { f.job = e.target.value; } })),
        el('label.row', null, el('input', { type: 'checkbox', checked: f.on, onchange: (e) => { f.on = e.target.checked; } }), 'Đang bật'),
        el('div.row', null, el('button.btn.go', { onclick: async () => { if (!f.name.trim()) return toast('Trợ lý này chưa có tên'); if (await tell({ type: 'helper_save', n: old ? at : 0, ...f })) { toast('Đã gửi tới máy tính'); open('team', null); } } }, 'Lưu'),
          old && !old.builtin ? el('button.btn.bad', { onclick: async () => { if (await sure('Xoá trợ lý này?', old.name, 'Xoá', true) && await tell({ type: 'helper_drop', n: at })) open('team', null); } }, 'Xoá') : null)));
    },
    rights(at) {
      const r = rt();
      if (at == null && matchMedia('(min-width:1000px)').matches) at = ':repos';
      if (!r) return page(head('Quyền', ''), el('p.empty', null, 'Đang mở…'));
      if (at === ':repos') return repoPage(r);
      const old = at === ':new' ? null : personOf(at);
      if (at !== ':new' && !old) return page(head('Quyền', ''), el('p.empty', null, at == null ? 'Chọn repo hoặc một người.' : 'Không còn người này.'));
      const f = ui.edit?.person === at ? ui.edit.v : (ui.edit = { person: at, v: old ? copyOf(old) : blank('') }).v;
      return page(head(old ? old.name : 'Người mới', old?.how || ''), el('div.card', null, personForm(f, !old),
        el('div.row', null, el('button.btn.go', { onclick: async () => { if (checkPerson(f, !old) && await savePerson(f)) { toast('Đã gửi tới máy tính'); open('rights', null); } } }, 'Lưu'),
          old ? el('button.btn.bad', { onclick: async () => { if (await sure('Xoá ' + old.name + '?', 'Trợ lý quên các quyền đã cho người này. Lần sau họ nhắn thì hỏi lại bạn như người mới.', 'Xoá', true) && await tell({ type: 'person_drop', name: old.name })) open('rights', null); } }, 'Xoá') : null)));
    },
    mind(at) {
      if (typeof at === 'string' && at.startsWith('lore:')) return lorePage(at);
      if (typeof at === 'string' && at.startsWith('skill:') && addons.skills?.page) return addons.skills.page(at, pane, head);
      if (at === 'use') {
        const u = S.memory.use || {}, n = (x) => (x || 0).toLocaleString('vi-VN');
        const line = (name, x) => el('div', null, el('div.lab', null, name), el('div', null, `${n(x?.runs)} lượt chạy, đọc ${n(x?.in)} token (${x?.in ? Math.round(x.cached * 100 / x.in) : 0}% lấy từ bộ nhớ đệm), viết ${n(x?.out)} token`));
        return page(head('Context và lượt dùng', ''), [el('div.card', null, el('h2', null, 'Gói Claude'), usage?.limits?.length ? usage.limits.map((l) => el('div', null, el('div.row', null, el('span', null, l.name), el('strong', null, l.pct + '%')), (() => { const i = el('i'); i.style.width = Math.min(100, l.pct) + '%'; return el('div.meter' + (l.pct >= 80 ? '.full' : ''), null, i); })()))
          : el('p.empty', null, usage ? usage.note || 'Chưa có số liệu.' : 'Đang hỏi Claude…')),
        el('div.card', null, el('h2', null, 'Trợ lý đã dùng'), line('Hôm nay', u.today), line('7 ngày qua', u.week), (u.kinds || []).length ? el('div', null, el('div.lab', null, 'Trung bình mỗi lượt, 7 ngày qua'), u.kinds.map((k) => el('div', null, `${k.name}: ${n(k.avg)} token, ${n(k.runs)} lượt`))) : null)]);
      }
      const old = S.memory.items.find((x) => x.id === at);
      if (at !== 'new' && !old) return page(head('Trí nhớ', ''), el('p.empty', null, 'Những điều trợ lý nhớ về bạn và cách bạn làm việc.'));
      const f = ui.edit?.note === at ? ui.edit : (ui.edit = { note: at, text: old?.text || '' });
      return page(head(old ? (old.how === 'guess' ? 'Trợ lý tự học' : 'Bạn đã dặn') : 'Điều cần nhớ', ''), el('div.card', null, field('Nội dung', el('textarea', { 'data-k': 'note', rows: 5, maxLength: 1000, value: f.text, oninput: (e) => { f.text = e.target.value; } })),
        el('div.row', null, old?.how === 'guess' && f.text === old.text ? el('button.btn.go', { onclick: async () => { if (await tell({ type: 'memory_keep', n: at })) open('mind', null); } }, 'Đúng rồi') : null,
          el('button.btn' + (old?.how === 'guess' ? '' : '.go'), { onclick: async () => { if (!f.text.trim()) return toast('Chưa có chữ nào'); if (await tell({ type: 'memory_save', n: old ? at : 0, text: f.text.trim() })) { toast('Đã gửi tới máy tính'); open('mind', null); } } }, 'Lưu'),
          old ? el('button.btn.bad', { onclick: async () => { if (await sure('Quên điều này?', old.text, 'Quên', true) && await tell({ type: 'memory_drop', n: at })) open('mind', null); } }, 'Quên') : null)));
    },
  };

  const words = (s) => String(s || '').normalize('NFD').replace(/[\u0300-\u036f]/g, '').replace(/đ/gi, 'd').toLowerCase();

  // ---- rights: who may ask the assistant for what, in which repositories ----
  const listOf = (v) => (Array.isArray(v) ? v : String(v || '').split('\n')).map((s) => String(s ?? '').trim()).filter(Boolean);
  const rt = () => S.rights && { repos: S.rights.repos || [], people: S.rights.people || [], lore: S.rights.lore || [], screen: !!S.rights.screen };
  const cap = (s) => s.charAt(0).toUpperCase() + s.slice(1);
  /** A switch shows what the owner chose until the computer says so, for a minute at most. */
  const wants = {};
  function want(k, real) {
    const w = wants[k];
    if (w && w.on !== !!real && Date.now() - w.at < 60000) return w.on;
    delete wants[k];
    return !!real;
  }
  async function switched(k, now, v) {
    wants[k] = { on: !now, at: Date.now() };
    draw();
    if (!await tell(v)) { delete wants[k]; draw(); }
  }
  const sw = (name, sub, on, act, props) => el('button.flip', { type: 'button', role: 'switch', 'aria-checked': String(!!on), onclick: act, ...props },
    el('span', null, sub ? [el('b', null, name), el('small', null, sub)] : name), el('i'));

  const SWITCHES = [
    ['talk', 'Tự trả lời', 'Chuyện thường, tiến độ, lịch hẹn. Tắt thì mọi câu trả lời chờ bạn.'],
    ['code', 'Hỏi code, logic', 'Trợ lý đọc code rồi trả lời.'],
    ['data', 'Tra data', 'Trợ lý soạn sẵn câu truy vấn chỉ đọc, bạn bấm một lần mới chạy.'],
    ['bug', 'Báo bug việc làm chung', 'Bug trong việc bạn đang làm với người này: tự tìm, sửa ở nhánh riêng, gửi PR cho bạn duyệt.'],
    ['work', 'Nhờ việc mới', 'Việc ngoài phần làm chung: cũng tự làm và gửi PR. Tắt thì hỏi bạn trước.'],
    ['full', 'Toàn quyền như bạn', 'Merge, deploy, database vẫn hỏi bạn.'],
  ];
  const SAID = [['talk', 'tự trả lời'], ['code', 'hỏi code'], ['data', 'tra data'], ['bug', 'báo bug'], ['work', 'nhờ việc mới']];
  const granted = (p) => p.full ? 'toàn quyền như bạn' : SAID.filter(([k]) => p[k]).map((x) => x[1]).join(', ') || 'chưa cho quyền nào';
  const personOf = (name) => name ? rt()?.people.find((p) => words(p.name) === words(name)) || null : null;
  const blank = (name) => ({ name, how: '', call_me: '', call_them: '', about: '', talk: true, code: true, data: false, bug: true, work: false, full: false, repos: [], pick: false });
  function copyOf(p) {
    const f = blank(String(p.name || ''));
    for (const k of ['how', 'call_me', 'call_them', 'about']) f[k] = String(p[k] || '');
    for (const [k] of SWITCHES) f[k] = !!p[k];
    f.repos = listOf(p.repos);
    f.pick = f.repos.length > 0;
    return f;
  }

  /** "All" or a chosen few. An empty choice means all. */
  function repoPick(f, key, legend, all, choices) {
    const box = el('fieldset.pickrepo'), group = 'g' + uuid();
    const paint = (again) => {
      const chosen = f.pick || f[key].length > 0, names = [...new Set([...choices, ...f[key]])];
      const one = (on, label, pick, i) => el('label.tick', null, el('input', { type: 'radio', name: group, checked: on, 'data-i': String(i), onchange: () => { pick(); paint(i); } }), label);
      box.replaceChildren(el('legend', null, legend),
        one(!chosen, all, () => { f.pick = false; f[key] = []; }, 0),
        one(chosen, 'Chỉ những repo chọn', () => { f.pick = true; }, 1),
        chosen ? names.length ? el('div.ticks', null, names.map((n) => el('label.tick', null,
          el('input', { type: 'checkbox', checked: f[key].includes(n), onchange: (e) => { f[key] = e.target.checked ? [...f[key], n] : f[key].filter((x) => x !== n); } }),
          el('span', null, n, choices.includes(n) ? '' : ' (đang tắt)')))) : el('p.pick', null, 'Chưa có repo nào để chọn.') : null);
      if (again != null) box.querySelector(`input[data-i="${again}"]`)?.focus();
    };
    paint();
    return box;
  }

  function personForm(f, fresh) {
    const set = (k, p) => ({ 'data-k': 'p:' + k, value: f[k] ?? '', oninput: (e) => { f[k] = e.target.value; }, ...p });
    const box = el('div.sws', { role: 'group', 'aria-label': 'Trợ lý được làm gì' });
    const paint = (again) => {
      box.replaceChildren(...SWITCHES.map(([k, name, sub]) => sw(name, sub, f[k] || (f.full && k !== 'full'), async () => {
        if (k === 'full' && !f.full && !await sure(`Cho trợ lý toàn quyền với ${f.name.trim() || 'người này'}?`, 'Người này nhờ gì, trợ lý cũng tự làm bằng tên bạn như chính bạn làm. Merge, deploy, database vẫn hỏi bạn.', 'Cho toàn quyền')) return;
        f[k] = !f[k];
        paint(k);
      }, { 'data-k': 'p:' + k, disabled: f.full && k !== 'full' })));
      if (again) box.querySelector(`[data-k="p:${again}"]`)?.focus();
    };
    paint();
    return [fresh ? field('Tên', el('input', set('name', { maxLength: 80, autocomplete: 'off' }))) : null,
      field('Quan hệ', el('input', set('how', { list: 'hows', maxLength: 60, autocomplete: 'off' }))),
      el('datalist', { id: 'hows' }, ['anh em', 'đồng nghiệp', 'sếp', 'khách'].map((v) => el('option', { value: v }))),
      el('div.two', null, field('Tôi xưng', el('input', set('call_me', { maxLength: 30, placeholder: 'em' }))), field('Gọi họ là', el('input', set('call_them', { maxLength: 30, placeholder: 'anh' })))),
      field('Ghi chú', el('textarea', set('about', { rows: 3, maxLength: 1000 }))),
      box,
      repoPick(f, 'repos', 'Được hỏi repo nào', 'Tất cả repo đang bật', rt()?.repos.filter((x) => x.on).map((x) => x.name) || []),
      el('p.pick', null, 'Tắt quyền nào thì việc đó không mất, chỉ chờ bạn bấm.')];
  }
  function personWrong(f, fresh) {
    const name = f.name.trim();
    if (!name) return 'Người này chưa có tên.';
    if (fresh && personOf(name)) return `Đã có ${name} trong danh sách.`;
    if (f.pick && !f.repos.length) return 'Bạn chọn ít nhất một repo, hoặc chọn "Tất cả repo đang bật".';
    return '';
  }
  function checkPerson(f, fresh) {
    const no = personWrong(f, fresh);
    if (no) toast(no);
    return !no;
  }
  const savePerson = async (f) => !!await tell({ type: 'person_save', name: f.name.trim(), how: f.how.trim(), call_me: f.call_me.trim(), call_them: f.call_them.trim(), about: f.about.trim(),
    talk: f.talk, code: f.code, data: f.data, bug: f.bug, work: f.work, full: f.full, repos: f.pick ? f.repos : [] });
  /** The same form, over the card of somebody new. A toast would stand behind the dialog, so the word goes in it. */
  async function askPerson(name) {
    const old = personOf(name), f = old ? copyOf(old) : blank(name), why = el('p.say.bad', { role: 'alert' });
    const ok = await dialog('Quyền cho ' + name, [personForm(f, false), why], 'Lưu', false, () => { why.textContent = personWrong(f, false); return !why.textContent; });
    if (ok && await savePerson(f)) toast('Đã gửi tới máy tính');
  }
  /** One line under a private chat: what this person may ask for. */
  function personLine(names) {
    const p = on() && rt() && names.filter(Boolean).map(personOf).find(Boolean);
    return p ? el('div.pline', null, el('span', null, cap(granted(p))), el('button.btn', { 'aria-label': 'Quyền của ' + p.name, onclick: () => open('rights', p.name) }, 'Quyền')) : null;
  }

  function repoPage(r) {
    const rows = el('div.repos');
    const fill = () => {
      const q = words(ui.rq).trim();
      const all = r.repos.filter((x) => !q || words(x.name).includes(q)).sort((a, b) => !!b.on - !!a.on || String(a.name).localeCompare(String(b.name), 'vi'));
      rows.replaceChildren(...(all.length ? all.map((x) => {
        const on = want('repo:' + x.name, x.on);
        return el('div.rrow', null, sw(x.name, '', on, () => switched('repo:' + x.name, on, { type: 'repo', name: x.name, on: !on }), { 'data-k': 'repo:' + x.name }),
          el('button.btn', { 'data-k': 'drop:' + x.name, 'aria-label': 'Bỏ repo ' + x.name, onclick: () => dropRepo(x.name) }, 'Bỏ'));
      }) : [el('p.empty', null, r.repos.length ? 'Không thấy repo nào.' : 'Chưa có repo nào. Bấm "Thêm repo" để thêm.')]));
    };
    fill();
    const find = el('input.find', { type: 'search', placeholder: 'Tìm repo', 'aria-label': 'Tìm repo', value: ui.rq || '', 'data-k': 'rq', oninput: (e) => { ui.rq = e.target.value; fill(); } });
    return page(head('Repo', 'Trợ lý chỉ đọc và sửa repo đang bật.', el('button.btn', { onclick: addRepo }, 'Thêm repo')), [find, rows]);
  }
  async function addRepo() {
    // With the skills part: Explorer, several folders at once, and what each holds before it is added.
    if (addons.skills?.addRepo) return addons.skills.addRepo();
    const path = el('input', { placeholder: 'Ví dụ: D:\\code\\shop-web', autocomplete: 'off' }), why = el('p.say.bad', { role: 'alert' });
    if (!await dialog('Thêm repo', [field('Đường dẫn thư mục trên máy tính', path), why], 'Thêm', false, () => { why.textContent = path.value.trim() ? '' : 'Bạn điền đường dẫn thư mục nhé.'; return !why.textContent; })) return;
    if (await tell({ type: 'repo_add', path: path.value.trim() })) toast('Đã gửi tới máy tính');
  }
  async function dropRepo(name) {
    if (await sure(`Bỏ repo ${name}?`, 'Repo này ra khỏi danh sách của trợ lý. Thư mục trên máy vẫn giữ nguyên.', 'Bỏ', true) && await tell({ type: 'repo_drop', name })) toast('Đã gửi tới máy tính');
  }

  // ---- what the assistant knows about talking and about code ----
  const KINDS = { talk: 'Cách nói chuyện', code: 'Cách nghĩ về code' }, LORE_MAX = 20000;
  function loreList(kind) {
    const all = rt().lore.filter((l) => l.kind === kind);
    return [el('div.sect', null, el('span', null, KINDS[kind]), el('button.link', { 'aria-label': 'Thêm vào ' + KINDS[kind].toLowerCase(), 'data-k': 'lore:new:' + kind, onclick: () => open('mind', 'lore:new:' + kind) }, 'Thêm')),
      all.length ? all.map((l) => {
        const k = 'lore:' + l.n, on = want(k, l.on), name = l.title || 'Chưa đặt tên';
        return el('div.lore' + (on ? '' : '.off') + (ui.at.mind === k ? '.cur' : ''), null, el('b', null, name),
          el('button.sw', { type: 'button', role: 'switch', 'aria-checked': String(on), 'aria-label': 'Dùng: ' + name, title: on ? 'Đang dùng' : 'Đang tắt', 'data-k': k + ':on', onclick: () => switched(k, on, { type: 'lore_on', n: l.n, on: !on }) }, el('i')),
          el('span', null, String(l.text || '').split('\n').filter((s) => s.trim()).slice(0, 2).join('\n')),
          el('div.row', null, el('button.link', { 'data-k': k, 'aria-label': 'Sửa: ' + name, onclick: () => open('mind', k) }, 'Sửa'), el('button.link.bad', { 'aria-label': 'Xoá: ' + name, onclick: () => dropLore(l) }, 'Xoá')));
      }) : el('p.empty', null, kind === 'talk' ? 'Chưa có gì. Ví dụ: với khách thì xưng em, câu ngắn, không dùng emoji.' : 'Chưa có gì. Ví dụ: sửa ít nhất có thể, luôn thêm test.')];
  }
  function lorePage(at) {
    const r = rt();
    if (!r) return page(head('Trí nhớ', ''), el('p.empty', null, 'Đang mở…'));
    const fresh = at.startsWith('lore:new:'), old = fresh ? null : r.lore.find((l) => 'lore:' + l.n === at), kind = old?.kind || at.slice(9);
    if (!KINDS[kind] || (!fresh && !old)) return page(head('Trí nhớ', ''), el('p.empty', null, 'Không còn mục này.'));
    const f = ui.edit?.lore === at ? ui.edit.v : (ui.edit = { lore: at, v: { title: old?.title || '', text: old?.text || '', scope: listOf(old?.scope) } }).v;
    f.pick ??= f.scope.length > 0;
    const id = 'n' + uuid(), count = el('span', { id });
    const counted = () => { count.textContent = `${f.text.length.toLocaleString('vi-VN')} / ${LORE_MAX.toLocaleString('vi-VN')} ký tự`; };
    counted();
    return page(head((old ? 'Sửa: ' : 'Thêm: ') + KINDS[kind].toLowerCase(), ''), el('div.card', null,
      field('Tên', el('input', { 'data-k': 'lore-title', maxLength: 120, value: f.title, oninput: (e) => { f.title = e.target.value; } })),
      el('div.field', null, el('div.split', null, el('label', { htmlFor: id + 't' }, 'Nội dung'), count),
        el('textarea', { id: id + 't', 'data-k': 'lore-text', rows: 14, maxLength: LORE_MAX, 'aria-describedby': id, value: f.text, oninput: (e) => { f.text = e.target.value; counted(); } })),
      kind === 'code' ? repoPick(f, 'scope', 'Áp dụng cho', 'Tất cả repo', r.repos.map((x) => x.name)) : null,
      el('div.row', null, el('button.btn.go', { onclick: async () => {
        if (!f.title.trim()) return toast('Mục này chưa có tên');
        if (!f.text.trim()) return toast('Chưa có chữ nào');
        if (kind === 'code' && f.pick && !f.scope.length) return toast('Bạn chọn ít nhất một repo, hoặc chọn "Tất cả repo"');
        if (await tell({ type: 'lore_save', n: old ? old.n : 0, title: f.title.trim(), text: f.text.trim(), kind, scope: kind === 'code' && f.pick ? f.scope : [] })) { toast('Đã gửi tới máy tính'); open('mind', null); }
      } }, 'Lưu'), old ? el('button.btn.bad', { onclick: () => dropLore(old) }, 'Xoá') : null)));
  }
  async function dropLore(l) {
    if (!await sure(`Xoá "${l.title || 'mục này'}"?`, 'Trợ lý không dùng điều này nữa.', 'Xoá', true) || !await tell({ type: 'lore_drop', n: l.n })) return;
    if (ui.tab === 'mind' && ui.at.mind === 'lore:' + l.n) open('mind', null);
  }

  // ---- the changed code of a task, in a column on the right ----
  const autoSeen = new Set();
  const codeSig = (n) => JSON.stringify(task(n) || null);
  /** Opens or closes the column without touching the history. */
  function codeState(n) {
    if ((ui.code?.task ?? null) === (n ?? null)) return;
    ui.code = n == null ? null : { task: n, top: 0, folds: {}, sig: '', v: null, err: '', busy: false, again: false, node: null };
    if (n != null) codeLoad();
  }
  function codeOpen(n) {
    if (!S.rights) return;
    if (ui.code?.task === n && ui.tab === 'tasks' && ui.at.tasks === n) { ui.refocus = ['code-shut', 'code-back']; return draw(true); }
    if (!(ui.tab === 'tasks' && ui.at.tasks === n)) { open('tasks', n); if (ui.code?.task === n) return; }
    codeState(n);
    // On a phone it is a page of its own, so Back closes it.
    history.pushState({ tab: 'tasks', at: n, code: true }, '', '#tasks/' + n);
    ui.refocus = ['code-shut', 'code-back'];
    draw(true);
  }
  function codeShut() {
    if (!ui.code) return;
    ui.refocus = ['code:' + ui.code.task];
    if (history.state?.code) return history.back();
    codeState(null);
    draw(true);
  }
  /** A task that waits for the owner to approve code shows it at once, the first time it is opened. */
  function autoCode(n) {
    const t = task(n);
    if (!S.rights || !t?.has_code || !waits(t) || !t.buttons?.some((b) => b[0] === 'approve') || autoSeen.has(n) || ui.code?.task === n || !matchMedia('(min-width:1000px)').matches) return;
    autoSeen.add(n);
    codeOpen(n);
  }
  async function codeLoad() {
    const c = ui.code;
    if (!c) return;
    if (c.busy) { c.again = true; return; }
    c.busy = true; c.again = false; c.sig = codeSig(c.task);
    let v = null, err = '';
    try {
      v = await call('ask', { what: 'code', task: c.task }, 40000);
      if (v?.no) { err = String(v.no); v = null; }
    } catch (e) { err = /^máy tính/.test(e.message) ? e.message : 'mất nối với máy tính'; }
    c.busy = false;
    if (ui.code !== c) return;
    if (v) { c.v = v; c.err = ''; c.node = null; } else c.err = err;
    if (c.again) return codeLoad();
    draw();
  }
  function codeSide() {
    const c = ui.code;
    if (!c || ui.tab !== 'tasks' || ui.at.tasks !== c.task) return null;
    const v = c.v, where = v ? [v.repo, v.branch].filter(Boolean).join(' · ') : '';
    const h = el('div.head', null, el('div.row', null, el('button.back', { 'aria-label': 'Quay lại việc', 'data-k': 'code-back', onclick: codeShut }, '‹'), el('div', null, el('h1', null, 'Code đã sửa'), el('p', null, where || 'Việc #' + c.task))),
      el('button.btn.shut', { 'aria-label': 'Đóng code', title: 'Đóng code', 'data-k': 'code-shut', onclick: codeShut }, '✕'));
    const inner = v ? (c.node ||= codeView(c)) : el('div.col', null, c.err ? [el('p.say.bad', { role: 'alert' }, 'Chưa tải được code: ' + c.err), el('div.row', null, el('button.btn', { onclick: () => { c.err = ''; codeLoad(); draw(); } }, 'Thử lại'))]
      : el('p.empty', { role: 'status' }, 'Đang tải code…'));
    // The view is kept between drawings, so folds, and how far it was read, stay as they were.
    const was = app.querySelector('.side>.body');
    if (v && !c.err && was?.firstChild === c.node && was.childNodes.length === 1) return { key: 'code:' + c.task, code: true, kids: [h, was] };
    const b = el('div.body', { onscroll: () => { if (c.node && c.node.parentNode === b) c.top = b.scrollTop; } }, v && c.err ? el('p.say.bad', { role: 'alert' }, 'Chưa tải lại được: ' + c.err) : null, inner);
    return { key: 'code:' + c.task, code: true, kids: [h, b] };
  }
  function codeView(c) {
    const v = c.v, files = (Array.isArray(v.files) ? v.files : []).filter((f) => f && f.path), n = (x) => Number(x) || 0;
    const cut = v.cut ? el('p.say', null, 'Diff dài quá, phần còn lại xem trong PR.') : null;
    if (!files.length) return el('div.col', null, el('p.empty', null, 'Chưa có thay đổi code.'), cut);
    const count = (a, d) => [el('span.plus', null, '+' + a), ' ', el('span.minus', null, '−' + d)];
    // A long file is drawn only once it is opened.
    const blocks = files.map((f) => {
      const big = n(f.add) + n(f.del) > 400;
      const fill = () => { if (!d.dataset.drawn) { d.dataset.drawn = '1'; d.append(diffOf(f)); } };
      const d = el('details.fd', { open: c.folds[f.path] ?? !big, ontoggle: () => { c.folds[f.path] = d.open; if (d.open) fill(); } },
        el('summary', null, el('span.fp', null, f.path), ' ', el('span.cnt', null, count(n(f.add), n(f.del)), big ? ' · dài' : '')));
      if (d.open) fill();
      return { d, fill, f };
    });
    const go = ({ d, fill }) => { d.open = true; fill(); d.scrollIntoView({ block: 'start' }); d.querySelector('summary').focus({ preventScroll: true }); };
    return el('div.col.cview', null,
      el('p', null, `${files.length} file · `, count(files.reduce((s, f) => s + n(f.add), 0), files.reduce((s, f) => s + n(f.del), 0))),
      el('nav.files', { 'aria-label': 'Các file đã sửa' }, blocks.map((x) => el('button.fl', { type: 'button', onclick: () => go(x) }, el('span.fp', null, x.f.path), el('span.cnt', null, count(n(x.f.add), n(x.f.del)))))),
      blocks.map((x) => x.d), cut);
  }
  /** A unified diff, as a table: old and new line numbers, the sign, the line. */
  function diffOf(f) {
    const text = String(f.diff || '').replace(/\r/g, '').replace(/\n$/, ''), rows = [];
    const line = (cls, x, y, sign, s) => el('tr' + cls, null, el('td.ln', null, String(x)), el('td.ln', null, String(y)), el('td.sg', null, sign), el('td.tx', null, s));
    let a = 0, b = 0, began = false;
    for (const l of text ? text.split('\n') : []) {
      const h = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(l);
      if (h) { a = +h[1]; b = +h[2]; began = true; rows.push(el('tr.hunk', null, el('td', { colSpan: 4 }, l))); continue; }
      if (!began) continue; // diff --git, index, --- and +++
      if (l[0] === '+') rows.push(line('.add', '', b++, '+', l.slice(1)));
      else if (l[0] === '-') rows.push(line('.del', a++, '', '−', l.slice(1)));
      else if (l[0] === '\\') rows.push(el('tr.hunk', null, el('td', { colSpan: 4 }, l)));
      else rows.push(line('', a++, b++, '', l.slice(1)));
    }
    if (!rows.length) return text ? el('pre', null, text) : el('p.empty', null, 'Không có dòng nào để xem: file nhị phân, hoặc chỉ đổi tên.');
    return el('div.diff', { tabIndex: 0, role: 'region', 'aria-label': 'Diff của ' + f.path }, el('table.dt', null, el('tbody', null, rows)));
  }
  // Parts made below, used by Slack's drawing once they are there.
  const addons = {};
  let hd = null, lk = null, nw = null, bv = null, sp = null, newsBanner = null, placed = '';
  const sl = slackView({ el, S, ui, call, tell, toast, sure, dialog, field, open, waits, cardOf, composer, atNames, waiting, talk, flip, clock, day, ago, rich, plain: words, draw: (f) => draw(f), who: personLine, store: vault,
    feed: () => feed, huddle: (chat) => hd?.button(chat), parts: () => Object.values(addons), part: (k) => addons[k], look: () => lk, news: () => nw,
    on, claude: () => claudeKit, extra, pane, grow, beside: (id) => sp?.beside('slack/' + encodeURIComponent(id)), windowed: (id) => sp?.win(id ? 'slack/' + encodeURIComponent(id) : 'slack'),
    tabs: () => tabs().map(([k]) => k), status: () => ({ needs: needs().length, update: fresh.update, lost, ready, version: S.settings.version || '' }),
    forget: inApp ? null : async () => { if (await sure('Quên trình duyệt này?', 'Muốn vào lại thì cần link mới từ app RSP trên máy tính.', 'Quên', true)) { vault.removeItem('dd-key'); localStorage.removeItem('dd-seen'); location.reload(); } } });

  // ---- the app's own window, when this page is shown there ----
  const fresh = { update: '' };
  if (inApp) {
    window.RSP.go = (to) => { const [tab, at] = to.split('/'); open(tab, at == null ? null : tab === 'tasks' ? Number(at) : decodeURIComponent(at)); };
    window.RSP.news = (v) => { fresh.update = v; draw(); };
    window.RSP.ask('hello');
  }

  // ---- calls: huddle.js is in this same script, before this file ----
  const bubbleOnly = window.RSP?.bubble === true && typeof window.bubbleView === 'function';
  if (!bubbleOnly && !extra && typeof window.huddleView === 'function') {
    hd = window.huddleView({ el, call, toast, sure, panel: false, draw: () => draw(), me: () => sl.K.me, name: (id) => sl.K.people.get(id)?.name || 'Ai đó', chat: (id) => sl.K.chats.get(id), go: (chat) => open('slack', chat) });
    // Outside #app, so no redraw ever cuts the sound or the shared screen.
    document.body.append(hd.bar(), hd.incoming());
  }

  // ---- the parts of others: the bubble, the look, the news. Each is called as L-CONTRACT.txt says ----
  let codePlace = { repo: '', file: '' };
  function place() {
    const tab = ui.tab, at = ui.at[tab], K = sl.K;
    const chat = tab === 'slack' && K.on && K.chats.has(K.cur) ? K.cur : null, c = chat ? K.chats.get(chat) : null;
    const title = c ? (c.kind === 'dm' || c.kind === 'group' ? c.name : '#' + c.name)
      : tab === 'tasks' && typeof at === 'number' ? task(at)?.title || 'Việc #' + at : tab === 'code' ? codePlace.file || codePlace.repo || 'Code' : TABS.find((t) => t[0] === tab)?.[1] || '';
    return { tab, title, chat, repo: tab === 'code' ? codePlace.repo || null : null, file: tab === 'code' ? codePlace.file || null : null };
  }
  const placeWords = (p) => `(Tôi đang ở ${TABS.find((t) => t[0] === p.tab)?.[1] || p.tab}${p.title ? ': ' + p.title : ''}${p.repo ? ' · repo ' + p.repo : ''}${p.file ? ' · file ' + p.file : ''}.)`;
  const taskOf = (n) => n && typeof n === 'object' ? n : task(Number(n)) || null;
  const forOthers = {
    el, call, toast, sure,
    // What an element takes: lists laid flat, nothing for null.
    kids: (...a) => a.flat(9).filter((k) => k != null && k !== false && k !== ''),
    ask: (what, v) => window.RSP?.ask?.(what, v),
    state: () => ({ ...S, feed, ready, lost }),
    send: (text, where) => {
      const said = String(text || '').trim();
      if (!said) return Promise.resolve(null);
      const at = where == null ? '' : typeof where === 'string' ? `(Tôi đang ở: ${where})` : placeWords(where);
      return tell({ type: 'text', text: at ? said + '\n' + at : said, id: uuid() });
    },
    act: (n, action, text) => {
      const t = taskOf(n);
      if (!t) return;
      if (action === 'send' && text != null) { ui.edit = { task: t.task, text: String(text) }; return sendEdited(t); }
      return choose(t, action);
    },
    card: (n) => { const t = taskOf(n); return t ? cardOf(t) : null; },
    place,
    go: (tab, at) => open(tab, at),
    halt, lastStep, on, tell, dialog, field, rich, composer, choose, draw: (f) => draw(f), slack: () => sl, part: (k) => addons[k], day, ago, clock,
    talk, where: () => ({ tab: ui.tab, at: ui.at[ui.tab] }),
    /** Opens a file of a repository in the page "Code", by the name that page knows the repository by. Nothing while that page is off. */
    openCode: (repo, path) => {
      if (!codeOn()) return;
      open('code', null);
      const f = codeFrame, go = () => f?.contentWindow?.postMessage({ rsp: 'open', repo, path }, location.origin);
      if (f?.dataset.loaded) go(); else f?.addEventListener('load', go, { once: true });
    },
    codeOn,
    /** Whether VS Code can open a file here: only the page on this computer asks, and the computer says once. */
    vscode: () => {
      if (!here) return false;
      if (vsc.known == null && !vsc.asking) {
        vsc.asking = true;
        call('ask', { what: 'open_with' }).then((v) => { vsc.known = !!v?.vscode; }, () => { vsc.known = false; }).finally(() => { vsc.asking = false; draw(); });
      }
      return !!vsc.known;
    },
    /** Opens a file of a repository the assistant knows in VS Code on this computer. */
    openFile: async (repo, path, line) => {
      try {
        const v = await call('ask', { what: 'open_file', repo, path, line: line || 1 });
        if (v?.no) toast(v.no);
      } catch (e) { toast(e.message || 'Chưa mở được file.'); }
    },
  };
  const vsc = { known: null, asking: false };
  // Switched in another tab of this browser: the rail and the pages follow.
  addEventListener('storage', (e) => { if (e.key === 'dd-code') draw(true); });
  /** The bubble is made the first time the assistant is open, so nothing of it is there before. */
  function startBubble() {
    if (bv || extra || !on() || typeof window.bubbleView !== 'function') return;
    bv = window.bubbleView(forOthers);
    if (bubbleOnly) { app.replaceChildren(); bv.talk.classList.add('rsp-whole'); document.body.append(bv.talk); app.hidden = true; } else document.body.append(bv.root);
    placed = '';
  }
  /** Made once, just before the first drawing, when everything they may call is in place. */
  function startParts() {
    if (!bubbleOnly) sp = splitView(forOthers, { pane, extra, link: (to) => location.pathname + '#' + secret + '/' + to });
    if (typeof window.lookView === 'function') lk = window.lookView(forOthers);
    for (const [k, f] of Object.entries({ skills: window.skillsView, brains: window.brainsView, suggest: window.suggestView, jobs: window.jobsView, work: window.workView, aide: window.aideView, devices: window.devicesView, twins: window.twinsView })) if (f) addons[k] = f(forOthers) || {};
    if (!extra && typeof window.newsView === 'function') {
      nw = window.newsView(forOthers);
      const pill = nw?.pill?.();
      if (pill) sl.addPill(pill);
      newsBanner = nw?.banner?.() || null;
    }
    lk?.start?.();
  }

  // ---- connecting Claude: the questions of the page, and what changes when the state does ----
  const GATE_WORDS = { missing: 'Chưa thấy Claude Code trên máy', out: 'Claude Code chưa đăng nhập' };
  /** Takes in {state, why} from the computer. Opening shows the parts at once; the first time, a word of welcome. */
  function setGate(c) {
    if (!c || typeof c.state !== 'string') return;
    const was = gate.state, wasOn = on(), wasWhy = gate.why;
    gate.state = c.state; gate.why = String(c.why || '');
    if (was === gate.state) { if (wasWhy !== gate.why) claudeKit.paint(); return; }
    if (wasOn !== on()) {
      if (!on() && !allowed(ui.tab)) { ui.tab = 'slack'; ui.at.slack = null; history.replaceState({ tab: 'slack', at: null }, '', '#slack'); }
      sl.gateChanged();
      startBubble();
      stamp = ''; placed = '';
    }
    claudeKit.paint();
    if (was && was !== 'ready' && was !== 'lost' && gate.state === 'ready' && localStorage.getItem('dd-claude-hi') !== '1') welcome();
    if (ready) draw(true);
  }
  function welcome() {
    localStorage.setItem('dd-claude-hi', '1');
    const h = el('h2', { id: 'wh' + uuid() }, 'Trợ lý đã sẵn sàng');
    const d = el('dialog.welcome', { 'aria-labelledby': h.id }, h,
      el('ul.hints', null,
        el('li', null, 'Bấm 🤖 trong ô soạn tin, hoặc Ctrl+J, để dặn trợ lý về chat đang mở.'),
        el('li', null, 'Rê chuột vào một tin rồi bấm "🤖 Giao việc".'),
        el('li', null, 'Việc cần bạn quyết nằm ở mục Việc bên trái.')),
      el('div.row', null, el('button.btn.go', { type: 'button', onclick: () => d.close() }, 'Bắt đầu')));
    d.addEventListener('close', () => d.remove());
    document.body.append(d);
    d.showModal();
  }
  /** What the settings section "Trợ lý" and the banner use. `say` is the last word to show there. */
  const claudeKit = {
    state: () => ({ ...gate }),
    say: '',
    painters: new Set(),
    paint() { for (const f of [...this.painters]) f(); if (gate.state === 'lost' && ready) draw(); },
    async ask(what, v = {}) {
      try { return await call('ask', { what, ...v }, 40000); } catch (e) { return { no: e.closed ? 'link này hết hiệu lực' : 'mất nối với máy tính' }; }
    },
    async look() {
      claudeKit.say = 'Đang kiểm tra…'; claudeKit.paint();
      const r = await claudeKit.ask('claude_look');
      claudeKit.say = r?.no ? 'Chưa kiểm tra được: ' + r.no : r?.state === 'ready' ? 'Đã kết nối Claude.' : r?.why || '';
      setGate(r?.no ? null : r); claudeKit.paint();
    },
    async signin() {
      claudeKit.say = 'Đang mở…'; claudeKit.paint();
      const r = await claudeKit.ask('claude_signin');
      const missing = !!r?.no && (r.no.includes(GATE_WORDS.missing) || /không tìm thấy|not found|chưa thấy/i.test(r.no) || gate.why === GATE_WORDS.missing);
      if (r?.no) {
        // In the app's own window, a Claude Code that is not there can be put on the computer from here.
        if (missing && inApp) { window.RSP.ask('get', 'claude'); claudeKit.say = 'Đang cài Claude Code trên máy. Xong rồi bấm "Kết nối Claude" lần nữa.'; }
        else claudeKit.say = missing ? 'Chưa thấy Claude Code trên máy. Cài Claude Code rồi bấm "Kiểm tra lại".' : 'Chưa mở được: ' + r.no;
      } else {
        claudeKit.say = 'Đã mở cửa sổ đăng nhập Claude trên máy tính. Đăng nhập bằng tài khoản Claude của bạn, xong là trợ lý tự mở.';
        setGate(r);
      }
      claudeKit.paint();
    },
    async use(want) {
      if (!want && !await sure('Tắt trợ lý?', 'Trợ lý ngừng đọc tin và ngừng làm việc. Không mất gì: việc, trí nhớ và cài đặt vẫn giữ nguyên, bật lại là dùng tiếp.', 'Tắt trợ lý')) return claudeKit.paint();
      const r = await claudeKit.ask('claude_use', { on: !!want });
      claudeKit.say = r?.no ? 'Chưa đổi được: ' + r.no : '';
      if (!r?.no) setGate(r);
      claudeKit.paint();
    },
  };
  /** After each change of place the bubble hears of it. */
  function moved() {
    if (!bv) return;
    const p = place(), k = JSON.stringify(p);
    if (k === placed) return;
    placed = k;
    try { bv.moved(); } catch (e) { console.error(e); }
  }
  // The code page in its frame says where it is. Only that frame, from this origin, is heard.
  addEventListener('message', (e) => {
    if (e.origin !== location.origin || !codeFrame || e.source !== codeFrame.contentWindow) return;
    const d = e.data;
    if (!d || d.rsp !== 'place') return;
    codePlace = { repo: typeof d.repo === 'string' ? d.repo.slice(0, 200) : '', file: typeof d.file === 'string' ? d.file.slice(0, 1000) : '' };
    moved();
  });

  // ---- drawing. Nothing is drawn anew under a finger, or the click would be lost ----
  let down = 0, due = false, forced = false, stamp = '', settled = false, codeFrame = null;
  addEventListener('pointerdown', () => { down = Date.now(); }, true);
  for (const e of ['pointerup', 'pointercancel']) addEventListener(e, () => setTimeout(() => { down = 0; if (due) draw(); }, 30), true);
  /** With the bubble alone in the window nothing else is drawn; else the page, and then the bubble hears where the owner is. */
  function draw(force) {
    if (!bubbleOnly) paint(force);
    else if (!bv && ready) app.replaceChildren(el('div.lock', null, el('h1', null, 'RSP'), el('p', null, 'Trợ lý chưa bật trên máy này.')));
    moved();
  }
  /** Puts what is new into the body that is there. The talk that did not change stays as it is, so a scroll under way goes on.
   * Everything else is taken anew, since its buttons belong to one state of a task. */
  function renew(body, next) {
    const [a, b] = [body.firstElementChild, next.firstElementChild];
    if (body.className !== next.className || body.children.length !== 1 || next.children.length !== 1 || !a.matches('.col') || !b.matches('.col')) return false;
    // A part that keeps itself up to date (work.js) stands in the new drawing as an empty holder with the same name.
    const kept = (n) => n.matches?.('.msg,.steps,.pick,[data-keep]');
    const same = (o, n) => n.dataset.keep ? o.dataset.keep === n.dataset.keep : o.isEqualNode(n);
    const old = [...a.childNodes].filter(kept);
    let i = 0;
    const want = [...b.childNodes].map((n) => {
      if (!kept(n)) return n;
      for (let j = i; j < Math.min(old.length, i + 20); j++) if (same(old[j], n)) { i = j + 1; return old[j]; }
      return n;
    });
    const keep = new Set(want);
    for (const n of [...a.childNodes]) if (!keep.has(n)) n.remove();
    want.forEach((n, k) => { const c = a.childNodes[k]; if (c !== n) a.insertBefore(n, c || null); });
    return true;
  }
  // ---- where the owner was reading ----
  // A pane that leaves the page, or is hidden, loses its place: the browser puts it back at the top. So each place is
  // noted while it can be seen, and given back as soon as the pane is there again.
  const PANES = '.mbody,.abody,.alt,.rows', spots = new WeakMap(), tops = new Map();
  const seenAt = (n) => ({ top: n.scrollTop, low: n.scrollHeight - n.scrollTop - n.clientHeight < 60 });
  app.addEventListener('scroll', (e) => {
    const n = e.target;
    if (!n.isConnected || !n.clientHeight || spots.get(n)?.gone) return;
    if (n.matches(PANES)) spots.set(n, seenAt(n));
    // The parts of the assistant are made anew each time, so their places go by name.
    else if (n.matches('.shell>.list')) tops.set(stamp.split('/')[0], seenAt(n));
    else if (n.matches('.main>.body')) tops.set(stamp, seenAt(n));
  }, true);
  const inside = (n) => n.nodeType !== 1 ? [] : [...(n.matches(PANES) ? [n] : []), ...n.querySelectorAll(PANES)];
  new MutationObserver((all) => {
    let any = false;
    for (const m of all) for (const n of m.type === 'attributes' ? [m.target] : m.removedNodes) for (const p of inside(n)) { const at = spots.get(p); if (at) at.gone = any = true; }
    if (!any && !all.some((m) => m.addedNodes?.length)) return;
    for (const p of app.querySelectorAll(PANES)) {
      const at = spots.get(p);
      if (!at?.gone || !p.clientHeight) continue;
      at.gone = false;
      // Whoever opened it at a place of its own is right.
      if (p.scrollTop < 1 && at.top > 0) p.scrollTop = at.low ? p.scrollHeight : at.top;
    }
  }).observe(app, { childList: true, subtree: true, attributes: true, attributeFilter: ['hidden'] });
  function paint(force) {
    forced ||= !!force;
    if (down && Date.now() - down < 1500 && !force) { due = true; setTimeout(() => { if (due) draw(); }, 1600); return; }
    due = false;
    if (!ready && !lost) return app.replaceChildren(el('div.lock', null, el('h1', null, 'RSP'), el('p', null, 'Đang nối với máy tính…')));
    if (ui.tab === 'rights' && !S.rights) ui.tab = 'tasks';
    if (!allowed(ui.tab)) { ui.tab = 'slack'; ui.at.slack = null; history.replaceState({ tab: 'slack', at: null }, '', '#slack'); }
    // Closed, the title counts only what is unread in Slack.
    const at = ui.at[ui.tab], now = ui.tab + '/' + at, n = on() ? needs().length : sl.news();
    // One frame: the top bar and the rail stay, the rest is Slack, the code page, or a part of the assistant.
    let shell = app.querySelector('.shell');
    if (!shell) { shell = el('div.shell'); app.replaceChildren(shell); }
    if (!shell.contains(sl.rail)) shell.append(sl.top, sl.rail);
    // The words at the top: the lost line, and the news part's banner, in one place of the grid.
    let notes = shell.querySelector(':scope>.notes');
    if (!notes) { notes = el('div.notes'); shell.prepend(notes); }
    notes.querySelector(':scope>.note')?.remove();
    notes.querySelector(':scope>.cgone')?.remove();
    const note = lost ? el('div.note', { role: 'alert' }, lost) : S.settings.locked ? el('div.note', null, 'Máy tính đang khoá: tin Slack và thao tác màn hình chờ tới khi mở khoá.') : null;
    if (note) notes.prepend(note);
    // Claude went away: everything stays, and one line says so with a way back.
    if (gate.state === 'lost') notes.append(el('div.cgone', { role: 'status' }, el('span', null, 'Claude mất kết nối, trợ lý đang nghỉ.'),
      el('button.btn.go', { type: 'button', onclick: () => claudeKit.signin() }, 'Kết nối lại'), claudeKit.say ? el('span.dim', null, claudeKit.say) : null));
    if (newsBanner && newsBanner.parentNode !== notes) notes.append(newsBanner);
    const mode = ui.tab === 'slack' && sl.K.on ? 'slack' : ui.tab === 'code' ? 'code' : 'aide';
    // Switched off: the page and all it loaded go away at once.
    if (codeFrame && !codeOn()) { codeFrame.remove(); codeFrame = null; }
    if (shell.dataset.mode !== mode) {
      for (const c of [...shell.children]) if (c !== sl.top && c !== sl.rail && c !== notes && c !== codeFrame) c.remove();
      shell.dataset.mode = mode; stamp = '';
    }
    if (codeFrame) codeFrame.hidden = mode !== 'code';
    shell.classList.toggle('sl', mode === 'slack');
    document.title = further ? (ui.tab === 'slack' && sl.K.chats.get(at)?.name || (at === 'assistant' ? 'Trợ lý' : TABS.find((t) => t[0] === ui.tab)?.[1]) || 'Slack') + ' · RSP' : (n ? `(${n}) ` : '') + 'RSP';
    shell.classList.toggle('solo', ui.tab === 'tasks' && at === 'assistant');
    if (mode === 'slack') {
      if (!shell.contains(sl.bar)) shell.append(sl.bar, sl.mid, sl.aside);
      const r = sl.paint(at);
      shell.classList.toggle('open', r.open); shell.classList.toggle('three', r.side); shell.classList.remove('code');
      stamp = now; forced = false;
      return;
    }
    sl.railPaint();
    if (mode === 'code') {
      // Made when first opened and kept, so what was open in it stays.
      codeFrame ||= el('iframe.code-frame', { src: 'code#' + secret, title: 'Code', onload: (e) => { e.target.dataset.loaded = '1'; } });
      if (!shell.contains(codeFrame)) shell.append(codeFrame);
      codeFrame.hidden = false;
      shell.classList.add('open'); shell.classList.remove('three', 'code');
      stamp = now; forced = false;
      return;
    }
    const same = now === stamp;
    let kept = false;
    if (ui.code && !ui.code.busy && ui.code.sig !== codeSig(ui.code.task)) codeLoad();
    const [old, body] = [shell.querySelector(':scope>.list'), shell.querySelector('.main .body')];
    const [listTop, bodyTop] = [stamp.split('/')[0] === ui.tab && old ? old.scrollTop : tops.get(ui.tab)?.top ?? 0, body?.scrollTop ?? 0], left = same ? null : tops.get(now);
    // A task that was talked about reads like a chat: from its end, where its card and the box are.
    const chatty = ui.tab === 'slack' || ui.tab === 'claude' || at === 'assistant' || at == null || ui.tab === 'tasks' && typeof at === 'number' && inBox('task:' + at).length > 0;
    const stick = chatty && !(left && !left.low) && (!same || !settled || !body || body.scrollHeight - body.scrollTop - body.clientHeight < 60);
    const typing = document.activeElement?.matches?.('input,textarea,select') ? document.activeElement : null;
    const list = el('div.list', null, LISTS[ui.tab](), ui.tab === 'tasks' ? [sect('Tự động'), flip('Giao 100%', S.settings.full, 'full', 'Ai nhắn riêng hoặc nhắc tên bạn thì trợ lý tự lo hết bằng tên bạn: trả lời, kiểm tra, sửa code, hỏi BA hoặc SID, push nhánh riêng, tạo PR, ghi Jira. Bạn chỉ duyệt code. Merge, deploy và ghi database vẫn hỏi bạn.'),
      flip('Tự trả lời chat riêng', S.settings.auto_all, 'auto_all', 'Ai nhắn riêng cho bạn cũng được trả lời ngay bằng tên bạn, không hỏi lại.')] : null);
    const kids = MAINS[ui.tab](at).flat(9).filter(Boolean);
    const extra = ui.tab === 'tasks' ? codeSide() || addons.work?.side?.(at) || null : null, was = shell.querySelector(':scope>.side');
    const foot = shell.querySelector('.main .composer'), focused = document.activeElement?.dataset?.k;
    if (same && !forced && old && body && !!foot === kids.some((k) => k.matches('.composer')) && was?.dataset.of === extra?.key) {
      // The box being typed in stays the very same one: a new one would break off a word that is being composed.
      // The same goes for the search box above the list.
      if (typing && old.contains(typing) && list.querySelector('.rows')) old.querySelector('.rows')?.replaceWith(list.querySelector('.rows')); else old.replaceWith(list);
      if (extra) {
        const [h, b] = [was.querySelector('.head'), was.querySelector('.body')], at = b.scrollTop, low = b.scrollHeight - at - b.clientHeight < 60;
        if (!typing || !b.contains(typing)) { h.replaceWith(extra.kids[0]); if (b !== extra.kids[1]) { b.replaceWith(extra.kids[1]); extra.kids[1].scrollTop = low && !extra.code ? extra.kids[1].scrollHeight : at; } }
      }
      if (!typing || !body.contains(typing)) { shell.querySelector('.main>.head').replaceWith(kids[0]); if (!(kept = renew(body, kids[1]))) body.replaceWith(kids[1]); }
    } else {
      for (const c of shell.querySelectorAll(':scope>:is(.list,.main,.side)')) c.remove();
      shell.append(list, el('main.main', null, kids));
      if (extra) shell.append(el('aside.side', { 'data-of': extra.key }, extra.kids));
    }
    shell.classList.toggle('open', at != null);
    shell.classList.toggle('three', !!extra);
    shell.classList.toggle('code', !!extra?.code);
    (list.isConnected ? list : shell.querySelector(':scope>.list')).scrollTop = listTop;
    const b = shell.querySelector('.main .body');
    if (b && (stick || !kept)) b.scrollTop = stick ? b.scrollHeight : same ? bodyTop : left?.top ?? 0;
    if (focused && same && !(typing && typing.isConnected)) [...app.querySelectorAll('[data-k]')].find((x) => x.dataset.k === focused)?.focus({ preventScroll: true });
    if (extra?.code) { const cb = app.querySelector('.side>.body'); if (cb) cb.scrollTop = ui.code.top; }
    if (ui.refocus) {
      // The first of these that can be seen: a phone shows "back" where a wide screen shows "close".
      const all = [...app.querySelectorAll('[data-k]')], k = ui.refocus.map((r) => all.find((x) => x.dataset.k === r && x.getClientRects().length)).find(Boolean);
      ui.refocus = null;
      k?.focus({ preventScroll: true });
    }
    // A conversation is shown from its end once it is there.
    settled = !chatty || !!opened || at === 'assistant' || at == null;
    stamp = now;
    forced = false;
  }
  const toEnd = () => { const b = app.querySelector('.body'); if (b) b.scrollTop = b.scrollHeight; };

  // ---- a word on the desktop when something needs the owner and the page is not looked at ----
  const rung = new Set();
  function ring(first) {
    if (extra) return;
    for (const t of needs()) {
      const k = t.task + ':' + t.rev;
      if (rung.has(k)) continue;
      rung.add(k);
      // Paused in Slack is paused for the assistant's words too; the number on the icon stays.
      if (sl.K.status.dnd) continue;
      if (inApp && !first && !t.again && !(document.hasFocus() && !document.hidden)) { window.RSP.told?.({ title: calm(t.heading), body: t.title, to: 'tasks/' + t.task }); continue; }
      if (inApp || first || !document.hidden || t.again || !('Notification' in window) || Notification.permission !== 'granted') continue;
      try {
        const n = new Notification(calm(t.heading), { body: t.title, tag: 'task' + t.task });
        n.onclick = () => { focus(); open('tasks', t.task); n.close(); };
      } catch { /* phones only allow it in another way */ }
    }
  }

  function ended() {
    vault.removeItem('dd-key');
    stopped = true;
    closed('Link này hết hiệu lực', 'Máy tính đã đổi khoá, tắt bản web, hoặc đã khởi động lại.');
  }

  // ---- news ----
  let stopped = false;
  // A browser opens only six connections to one place, and each page here would hold one while it waits. So only the
  // first page waits; it rings, and the panes and further windows then ask. Without its ring they wait for themselves.
  const bell = 'BroadcastChannel' in window ? new BroadcastChannel('dd-news') : null;
  let rings = 0, heard = 0, woken = null;
  if (bell && extra) bell.onmessage = (e) => { heard = Date.now(); if (e.data) { rings++; woken?.(); } };
  async function rung1(seen) {
    while (rings === seen && Date.now() - heard < 60000 && !stopped) await new Promise((go) => { woken = go; setTimeout(go, 5000); });
    woken = null;
  }
  async function run() {
    let wait = 1000, misses = 0, seen = 0;
    while (!stopped) {
      try {
        const alone = !extra || Date.now() - heard > 60000;
        if (!alone && ready && !lost) await rung1(seen);
        seen = rings;
        const v = await call('state', { have, feed: last, wait: ready && !lost && alone, slack: sl.K.seq }, 45000);
        if (!extra && !bubbleOnly) bell?.postMessage(!!(v.slack || v.feed.length || Object.keys(v.parts).length));
        const first = !ready;
        skew = v.now - Date.now();
        for (const [name, p] of Object.entries(v.parts)) { have[name] = p.sum; S[name] = p.v; }
        if (v.last < last) feed = [];
        const known = new Set(feed.map((x) => x.n));
        feed = [...feed, ...v.feed.filter((x) => !known.has(x.n))].slice(-3000);
        last = v.last;
        mineNow = mineNow.filter((m) => !feed.some((x) => x.cid === m.cid));
        if (v.feed.length) addons.work?.heard?.(v.feed);
        // Whether Claude is connected comes with every answer. It is taken in before anything is drawn.
        setGate(v.claude || S.settings?.claude);
        S.twin = v.twin || null;
        const back = !!lost;
        ready = true; lost = ''; wait = 1000; misses = 0;
        if (bubbleOnly) { /* the bubble alone needs no Slack of its own */ }
        else if (first || back) {
          // Without a place to go on from, the next wait would not hear that Slack is there.
          sl.K.seq ??= v.seq ?? null;
          sl.load().then(() => { sp?.ready(); draw(); hd?.load([...sl.K.chats.keys()]); if (ui.tab === 'slack') look(); }, () => {});
        }
        else { hd?.take(v.slack); sl.take(v.slack); }
        if (first || back || v.slack || v.feed.length || Object.keys(v.parts).length) {
          for (const x of v.feed) if (!first && x.type === 'agenda_fail') toast('Chưa lưu được lịch: ' + x.error);
          ring(first);
          const at = ui.at[ui.tab];
          if ((ui.tab === 'slack' && at && v.parts.chats) || (ui.tab === 'tasks' && typeof at === 'number' && task(at)?.status === 'closed' && v.parts.tasks) || (ui.tab === 'claude' && v.feed.some((x) => x.sid)) || first || back) look();
          draw(first);
          if (first && ui.tab === 'tasks' && typeof ui.at.tasks === 'number') autoCode(ui.at.tasks);
        }
        if (bv) try { bv.take(); } catch (e) { console.error(e); }
      } catch (e) {
        if (e instanceof TypeError || e instanceof ReferenceError) console.error(e);
        // One 404 may also be the tunnel's own, just after a change of network.
        if (e.closed && ++misses >= 3) return ended();
        if (!lost) { lost = 'Mất nối với máy tính, đang thử lại. Những gì bạn thấy có thể đã cũ.'; draw(); }
        await new Promise((go) => setTimeout(go, wait));
        wait = Math.min(wait * 2, 15000);
      }
    }
  }
  // Loading the page again stays where it was.
  const [, tab, spot0] = location.hash.match(/^#([a-z]+)(?:\/(.+))?$/) || [];
  if (TABS.some(([k]) => k === tab)) {
    let at = null;
    try { at = spot0 == null ? null : decodeURIComponent(spot0); } catch { /* a broken address opens the list */ }
    ui.tab = tab;
    ui.at[tab] = tab === 'tasks' && /^\d+$/.test(at ?? '') ? Number(at) : at;
  }
  history.replaceState({ tab: ui.tab, at: ui.at[ui.tab] }, '', ui.tab === 'tasks' && ui.at.tasks == null ? location.pathname : location.hash);
  startParts();
  draw();
  run();
})();
