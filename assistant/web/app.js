'use strict';
(() => {
  // ---- the key: behind the # of the link, never sent, and taken out of the address bar at once ----
  const here = ['127.0.0.1', 'localhost'].includes(location.hostname);
  // The address outside changes with every start, and may belong to somebody else later. So there it lives as long as the tab.
  const vault = here ? localStorage : sessionStorage;
  const given = location.hash.slice(1);
  if (/^[\w-]{43}$/.test(given)) {
    vault.setItem('dd-key', given);
    history.replaceState(null, '', location.pathname);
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
      el('p.txt', null, 'Lấy link: nhắn "web" cho trợ lý trong app điện thoại, hoặc chạy trên máy tính:'), el('pre', null, 'deskdive-assistant web')));
  }
  if (!secret) return closed('RSP', 'Trang này cần link đầy đủ do trợ lý đưa.');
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
  const ui = { tab: 'tasks', at: { tasks: null, slack: null, claude: null, plan: null, team: null, mind: null }, drafts: {}, tap: {}, steps: {}, edit: null };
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
  const field = (label, input) => el('label.field', null, el('span', null, label), input);

  // ---- screens ----
  const TABS = [['tasks', 'Việc'], ['slack', 'Slack'], ['claude', 'Claude'], ['plan', 'Lịch'], ['team', 'Đội'], ['mind', 'Trí nhớ']];
  const needs = () => S.tasks.filter((t) => waits(t) && t.kind !== 'fyi').sort((a, b) => (b.priority ?? 1) - (a.priority ?? 1));
  const unread = (c) => c.how === 'in' && c.mid > (seen[c.chat] ?? 0);

  function open(tab, at) {
    ui.tab = tab;
    ui.at[tab] = at ?? null;
    ui.edit = null;
    opened = null;
    history.pushState({ tab, at: at ?? null }, '', '#' + tab + (at != null ? '/' + encodeURIComponent(at) : ''));
    look(); draw(true);
  }
  window.addEventListener('popstate', (e) => {
    const s = e.state || { tab: 'tasks', at: null };
    ui.tab = s.tab; ui.at[s.tab] = s.at; ui.edit = null; opened = null;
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
      if (ui.tab === 'slack' && !sl.K.known) return;
      if (ui.tab === 'slack' && sl.K.on) { if (at) await sl.openChat(at); v = { items: [] }; }
      else if (ui.tab === 'slack' && at) v = await call('ask', { what: 'chat', chat: at });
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
    return el('button.flip', { role: 'switch', 'aria-checked': String(!!on), onclick: async () => {
      if (!on && !await sure(`Bật ${name.toLowerCase()}?`, warn, 'Bật')) return;
      if (await tell({ type, on: !on, ...extra })) toast((on ? 'Đang tắt ' : 'Đang bật ') + name.toLowerCase());
    } }, el('span', null, name), el('i'));
  }

  const LISTS = {
    tasks() {
      const need = needs(), busy = S.tasks.filter((t) => t.status === 'fixing' || t.status === 'triaging');
      const told = S.tasks.filter((t) => t.status === 'fixed' || (waits(t) && t.kind === 'fyi')), done = S.tasks.filter((t) => t.status === 'closed');
      const word = inBox('assistant').findLast((v) => v.type === 'text' || v.type === 'me');
      return [el('div.head', null, el('h1', null, 'Việc')),
        item('assistant', 'Trò chuyện với trợ lý', '', word ? flat(calm(word.text)) : 'Giao việc mới ở đây', el('span', null, ago(word?.at))),
        sect('Cần bạn quyết', need.length), need.length ? need.map(row) : el('p.empty', null, 'Không có gì cần bạn quyết.'),
        busy.length + told.length + done.length ? el('details.others', { open: ui.others ?? false, ontoggle: (e) => { ui.others = e.target.open; } },
          el('summary', null, 'Việc khác: ' + [[busy, 'đang làm'], [told, 'chờ bạn xem'], [done, 'đã kết thúc']].filter((x) => x[0].length).map((x) => x[0].length + ' ' + x[1]).join(' · ')),
          busy.length ? [sect('Đang làm', busy.length), busy.map(row)] : null,
          told.length ? [sect('Làm xong, chờ bạn xem', told.length), told.map(row)] : null,
          done.length ? [sect('Đã kết thúc'), done.map(row)] : null) : null];
    },
    slack() {
      if (sl.K.on) return sl.list();
      return [el('div.head', null, el('h1', null, 'Slack')), sl.banner(),
        S.chats.length ? S.chats.map((c) => item(c.chat, c.chat, c.auto ? el('span.hot', null, 'tự trả lời') : '', (c.how === 'in' ? '' : 'Bạn: ') + flat(c.text), unread(c) ? el('span.badge', null, 'mới') : el('span', null, ago(c.at)))) : el('p.empty', null, 'Chưa có tin Slack.')];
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
    mind() {
      const all = S.memory.items, guess = all.filter((n) => n.how === 'guess'), told = all.filter((n) => n.how !== 'guess');
      const one = (n) => item(n.id, n.text, n.used ? `đã dùng ${n.used} lần` : '', '', el('span', null, ago(n.at)));
      return [el('div.head', null, el('h1', null, 'Trí nhớ'), el('button.btn', { onclick: () => open('mind', 'new') }, 'Thêm')),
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
      el('div', null, el('div.kind', null, calm(t.heading) + (t.helper ? ' · ' + t.helper : '')), el('h2', null, t.title || 'Đang xem tin…')),
      list.map(([label, text]) => el('div', null, label ? el('div.lab', null, label) : null, /^(Repo|File|Gửi kèm)/.test(label) ? el('div.txt', null, text) : rich(text))),
      said ? el('div', null, el('div.lab.out', null, said.label), editing ? field('Sửa rồi gửi bằng tên bạn', el('textarea', { rows: 5, value: ui.edit.text, 'data-k': 'edit', oninput: (e) => { ui.edit.text = e.target.value; } })) : el('div.quote.txt', null, said.text)) : null,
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
  const PICKS = { approve: 'Duyệt', send: 'Gửi', push: 'Push', close: 'Kết thúc việc', calendar: 'Thêm vào lịch' };
  function talk(rows, link) {
    const out = [];
    let steps = [];
    const flush = () => {
      if (!steps.length) return;
      const k = 'steps' + steps[0].n, all = steps.flatMap((v) => v.items);
      const show = all.map((s) => el('div.step', null, s.how === 'tool' ? '● ' + s.text.replace('\t', '  ') : calm(s.text)));
      out.push(el('details.steps', { open: ui.steps[k] ?? false, ontoggle: (e) => { ui.steps[k] = e.target.open; } }, el('summary', null, `${all.length} bước · ${flat(calm(all.at(-1).text)).slice(0, 90)}`), show));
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

  function composer(k, hint, send, more = {}) {
    const box = el('textarea', { rows: 1, placeholder: hint, 'aria-label': hint, value: ui.drafts[k] || '', 'data-k': 'say:' + k });
    const fit = () => { box.style.height = 'auto'; box.style.height = Math.min(220, box.scrollHeight) + 'px'; };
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
    if (more.paste) box.addEventListener('paste', (e) => { const f = [...e.clipboardData.files]; if (f.length) { e.preventDefault(); more.paste(f); } });
    box.addEventListener('keydown', (e) => { if (e.key === 'Enter' && !e.shiftKey && !e.isComposing && matchMedia('(pointer:fine)').matches) { e.preventDefault(); go(); } });
    requestAnimationFrame(fit);
    return el('div.composer', null, names, el('div.box', null, more.tools?.(box), box, el('button.btn.go', { onclick: go }, 'Gửi')));
  }
  let mineNow = []; // words that the computer has not repeated yet
  const waiting = (k) => mineNow.filter((m) => m.box === k && !feed.some((v) => v.cid === m.cid)).map((m) => ({ type: 'me', at: m.at, text: m.text, state: 'Đang chuyển…' }));
  const head = (title, sub, ...more) => el('div.head', null, el('div.row', null, el('button.back', { 'aria-label': 'Quay lại', onclick: () => open(ui.tab, null) }, '‹'), el('div', null, el('h1', null, title), sub ? el('p', null, sub) : null)), el('div.row', null, more));
  const pane = (h, kids, foot) => [h, el('div.body', null, el('div.col', null, kids)), foot];

  const MAINS = {
    tasks(at) {
      if (at == null && matchMedia('(min-width:821px)').matches) at = 'assistant';
      if (at === 'assistant') {
        const rows = inBox('assistant');
        // A question that was only put on a card belongs in the conversation too.
        const cards = S.tasks.filter((t) => t.mine && waits(t) && !rows.some((v) => v.task === t.task)).sort((a, b) => a.at - b.at);
        const last = rows.at(-1), busy = last?.type === 'me' && Date.now() - last.at < 600000 && !cards.some((t) => t.at >= last.at);
        return pane(head('Trợ lý', S.settings.status ? 'Trạng thái của bạn: ' + S.settings.status : 'Nhắn việc bạn muốn làm'), [rows.length ? null : el('p.empty', null, 'Ví dụ: "Tìm hiểu giúp tôi nên mua máy in nào", "Nhắc tôi 3h chiều gọi khách", "Sửa lỗi nút Lưu trong repo web".'), talk([...rows, ...waiting('assistant')], true), cards.map((t) => el('div', null, cardOf(t), el('button.link', { onclick: () => open('tasks', t.task) }, 'Mở việc này'))),
          busy ? el('p.empty', null, 'Trợ lý đang xem…') : null],
          composer('assistant', 'Giao việc cho trợ lý', (text, id, bad) => tell({ type: 'text', text, id }, bad)));
      }
      if (typeof at !== 'number') return pane(head('', ''), el('p.empty', null, 'Chọn một việc.'));
      const more = opened?.at === at ? opened.v : null;
      let t = task(at);
      if (!t || t.status === 'closed') t = more?.card || t;
      if (!t) return pane(head('Việc #' + at, ''), el('p.empty', null, more?.gone ? 'Không có việc này.' : 'Đang mở…'));
      const box = 'task:' + at, rows = inBox(box);
      // Before the feed began there is only the log.
      const old = (more?.log || []).filter((l) => LOGGED[l.what] && l.who === 'chủ' && (!rows.length || +new Date(l.at.replace(' ', 'T')) < rows[0].at - 2000))
        .map((l) => l.what === 'dặn' ? { type: 'me', at: +new Date(l.at.replace(' ', 'T')), text: l.text } : { type: 'me', action: true, at: +new Date(l.at.replace(' ', 'T')), text: LOGGED[l.what].slice(4) });
      return pane(head(t.mine ? 'Bạn giao' : t.from, 'Việc #' + at + (t.channel && !t.mine ? ' · ' + t.channel : '')), [cardOf(t), talk([...old, ...rows, ...waiting(box)])],
        t.status === 'closed' && !t.mine ? null : composer(box, waits(t) ? 'Trả lời hoặc dặn cách làm' : 'Nhắn thêm về việc này', (text, id, bad) => tell({ type: 'text', task: at, text, id }, bad)));
    },
    slack(at) {
      if (sl.K.on) return sl.main(at);
      if (!at) return pane(head('Slack', ''), el('p.empty', null, 'Chọn một cuộc trò chuyện.'));
      const c = S.chats.find((x) => x.chat === at), rows = opened?.at === at ? opened.v.items : [];
      const cards = S.tasks.filter((t) => waits(t) && t.chat === at && t.copy);
      const threads = S.threads.filter((t) => t.chat === at);
      const failed = new Map(feed.filter((v) => v.type === 'fail').map((v) => [v.cid, v.error]));
      // Until Slack has it, it stands here as on its way.
      const going = feed.filter((v) => v.type === 'me' && v.chat === at && !v.task && !v.action && !rows.some((m) => m.how !== 'in' && m.text.trim() === v.text.trim() && m.at > v.at - 5000) && Date.now() - v.at < 864e5)
        .map((v) => ({ ...v, state: failed.has(v.cid) ? 'Chưa gửi được: ' + failed.get(v.cid) : 'Chờ máy tính gửi' }));
      return pane(head(at, c?.direct ? 'Chat riêng' : 'Kênh', c?.direct ? el('button.btn', { onclick: async () => {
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
        return pane(head('Phiên mới', 'Claude làm việc trong một thư mục trên máy tính'), el('div.card', null, field('Thư mục', where), el('datalist', { id: 'dirs' }, (folders.length ? folders : S.settings.folders || []).map((f) => el('option', { value: f }))), field('Bạn muốn Claude làm gì?', what),
          el('p.pick', null, 'Claude tự đọc, sửa file và chạy lệnh trong thư mục này, không hỏi bạn từng bước.'),
          el('div.row', null, el('button.btn.go', { onclick: async () => {
            if (!where.value.trim() || !what.value.trim()) return toast('Bạn điền cả thư mục và việc cần làm nhé');
            const sid = uuid();
            if (await tell({ type: 'new_session', sid, cwd: where.value.trim(), text: what.value.trim() })) { ui.drafts.dir = ui.drafts.first = ''; open('claude', sid); setTimeout(look, 4000); }
          } }, 'Chạy'))));
      }
      if (!at) return pane(head('Claude', ''), el('p.empty', null, 'Chọn một phiên để đọc và nhắn tiếp.'));
      const x = sessions?.find((s) => s.sid === at), box = 'session:' + at;
      const log = (opened?.at === at ? opened.v.lines : []).map((l) => ({ ...l, type: l.how === 'me' ? 'me' : 'text' }));
      const news = inBox(box).filter((v) => !log.some((l) => (l.text.trim() === String(v.text).trim() || (l.text.length >= 1500 && String(v.text).trim().startsWith(l.text))) && Math.abs(l.at - v.at) < 432e5));
      const rows = [...log, ...news].sort((a, b) => (a.at || 0) - (b.at || 0));
      return pane(head(x?.name || 'Phiên Claude', x ? x.cwd + (x.busy ? ' · đang chạy' : '') : '', x?.busy ? el('button.btn.bad', { onclick: () => tell({ type: 'stop_session', sid: at }) }, 'Dừng') : null),
        [opened?.at === at ? null : el('p.empty', null, 'Đang mở…'), talk([...rows, ...waiting(box)])], composer(box, 'Nhắn cho Claude', (text, id, bad) => tell({ type: 'prompt', sid: at, text, id }, bad)));
    },
    plan(at) {
      const old = S.agenda.items.find((e) => e.event === at);
      if (at !== 'new' && !old) return pane(head('Lịch', ''), el('p.empty', null, at == null ? 'Chọn một lịch, hoặc bấm Thêm.' : 'Lịch này không còn.'));
      const v = old || { kind: 'event', title: '', start: '', end: '', all_day: false, remind: [15, 0], repeat: '', until: '', place: '', people: '', note: '' };
      const f = ui.edit?.event === at ? ui.edit.v : (ui.edit = { event: at, v: { ...v, rev: old?.rev } }).v;
      const set = (k, p) => ({ 'data-k': k, value: f[k] ?? '', oninput: (e) => { f[k] = e.target.value; }, ...p });
      const time = (k) => ({ 'data-k': k, type: 'datetime-local', value: (f[k] || '').replace(' ', 'T'), oninput: (e) => { f[k] = e.target.value.replace('T', ' '); } });
      const pick = (k, all) => el('select', { 'data-k': k, onchange: (e) => { f[k] = e.target.value; } }, all.map(([a, b]) => el('option', { value: a, selected: (f[k] || '') === a }, b)));
      const today = old?.times.map(day).find((d) => d >= day(Date.now())) || old?.start.slice(0, 10) || day(Date.now());
      const done = old?.done.includes(today) || (old && !old.start && old.done.length > 0);
      return pane(head(old ? 'Sửa lịch' : 'Thêm lịch', ''), el('div.card', null, field('Tên', el('input', set('title', { maxLength: 200 }))),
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
      if (at !== 'new' && !old) return pane(head('Đội trợ lý', ''), el('p.empty', null, 'Mỗi trợ lý lo một loại việc. Chọn một người để xem hoặc sửa phần việc.'));
      const f = ui.edit?.helper === at ? ui.edit.v : (ui.edit = { helper: at, v: { name: old?.name || '', job: old?.job || '', on: old?.on ?? true } }).v;
      return pane(head(old ? old.name : 'Trợ lý mới', old ? `${old.open} việc đang mở, ${old.done} việc đã xong` : ''), el('div.card', null,
        field('Tên', el('input', { 'data-k': 'name', maxLength: 40, value: f.name, oninput: (e) => { f.name = e.target.value; } })),
        field('Lo việc gì, làm theo cách nào', el('textarea', { 'data-k': 'job', rows: 7, maxLength: 1500, value: f.job, oninput: (e) => { f.job = e.target.value; } })),
        el('label.row', null, el('input', { type: 'checkbox', checked: f.on, onchange: (e) => { f.on = e.target.checked; } }), 'Đang bật'),
        el('div.row', null, el('button.btn.go', { onclick: async () => { if (!f.name.trim()) return toast('Trợ lý này chưa có tên'); if (await tell({ type: 'helper_save', n: old ? at : 0, ...f })) { toast('Đã gửi tới máy tính'); open('team', null); } } }, 'Lưu'),
          old && !old.builtin ? el('button.btn.bad', { onclick: async () => { if (await sure('Xoá trợ lý này?', old.name, 'Xoá', true) && await tell({ type: 'helper_drop', n: at })) open('team', null); } }, 'Xoá') : null)));
    },
    mind(at) {
      if (at === 'use') {
        const u = S.memory.use || {}, n = (x) => (x || 0).toLocaleString('vi-VN');
        const line = (name, x) => el('div', null, el('div.lab', null, name), el('div', null, `${n(x?.runs)} lượt chạy, đọc ${n(x?.in)} token (${x?.in ? Math.round(x.cached * 100 / x.in) : 0}% lấy từ bộ nhớ đệm), viết ${n(x?.out)} token`));
        return pane(head('Context và lượt dùng', ''), [el('div.card', null, el('h2', null, 'Gói Claude'), usage?.limits?.length ? usage.limits.map((l) => el('div', null, el('div.row', null, el('span', null, l.name), el('strong', null, l.pct + '%')), (() => { const i = el('i'); i.style.width = Math.min(100, l.pct) + '%'; return el('div.meter' + (l.pct >= 80 ? '.full' : ''), null, i); })()))
          : el('p.empty', null, usage ? usage.note || 'Chưa có số liệu.' : 'Đang hỏi Claude…')),
        el('div.card', null, el('h2', null, 'Trợ lý đã dùng'), line('Hôm nay', u.today), line('7 ngày qua', u.week), (u.kinds || []).length ? el('div', null, el('div.lab', null, 'Trung bình mỗi lượt, 7 ngày qua'), u.kinds.map((k) => el('div', null, `${k.name}: ${n(k.avg)} token, ${n(k.runs)} lượt`))) : null)]);
      }
      const old = S.memory.items.find((x) => x.id === at);
      if (at !== 'new' && !old) return pane(head('Trí nhớ', ''), el('p.empty', null, 'Những điều trợ lý nhớ về bạn và cách bạn làm việc.'));
      const f = ui.edit?.note === at ? ui.edit : (ui.edit = { note: at, text: old?.text || '' });
      return pane(head(old ? (old.how === 'guess' ? 'Trợ lý tự học' : 'Bạn đã dặn') : 'Điều cần nhớ', ''), el('div.card', null, field('Nội dung', el('textarea', { 'data-k': 'note', rows: 5, maxLength: 1000, value: f.text, oninput: (e) => { f.text = e.target.value; } })),
        el('div.row', null, old?.how === 'guess' && f.text === old.text ? el('button.btn.go', { onclick: async () => { if (await tell({ type: 'memory_keep', n: at })) open('mind', null); } }, 'Đúng rồi') : null,
          el('button.btn' + (old?.how === 'guess' ? '' : '.go'), { onclick: async () => { if (!f.text.trim()) return toast('Chưa có chữ nào'); if (await tell({ type: 'memory_save', n: old ? at : 0, text: f.text.trim() })) { toast('Đã gửi tới máy tính'); open('mind', null); } } }, 'Lưu'),
          old ? el('button.btn.bad', { onclick: async () => { if (await sure('Quên điều này?', old.text, 'Quên', true) && await tell({ type: 'memory_drop', n: at })) open('mind', null); } }, 'Quên') : null)));
    },
  };

  const words = (s) => String(s || '').normalize('NFD').replace(/[\u0300-\u036f]/g, '').replace(/đ/gi, 'd').toLowerCase();
  const sl = slackView({ el, S, ui, call, tell, toast, sure, dialog, field, open, waits, cardOf, composer, waiting, talk, head, pane, sect, flip, clock, day, ago, plain: words, look: () => look(), draw: (f) => draw(f),
    sent: (id) => { mineNow = mineNow.filter((m) => m.cid !== id); draw(); toEnd(); }, relist: () => { const [old, now] = [app.querySelector('.list .rows'), sl.list().at(-1)]; old?.replaceWith(now); } });

  // ---- the app's own window, when this page is shown there ----
  const fresh = { update: '' };
  if (window.RSP) {
    window.RSP.go = (to) => { const [tab, at] = to.split('/'); open(tab, tab === 'tasks' ? Number(at) : decodeURIComponent(at)); };
    window.RSP.news = (v) => { fresh.update = v; draw(); };
    window.RSP.ask('hello');
  }

  // ---- drawing. Nothing is drawn anew under a finger, or the click would be lost ----
  let down = 0, due = false, forced = false, stamp = '', settled = false;
  addEventListener('pointerdown', () => { down = Date.now(); }, true);
  for (const e of ['pointerup', 'pointercancel']) addEventListener(e, () => setTimeout(() => { down = 0; if (due) draw(); }, 30), true);
  function draw(force) {
    forced ||= !!force;
    if (down && Date.now() - down < 1500 && !force) { due = true; setTimeout(() => { if (due) draw(); }, 1600); return; }
    due = false;
    if (!ready && !lost) return app.replaceChildren(el('div.lock', null, el('h1', null, 'RSP'), el('p', null, 'Đang nối với máy tính…')));
    const at = ui.at[ui.tab], now = ui.tab + '/' + at, same = now === stamp;
    const n = needs().length, news = sl.K.on ? sl.news() : S.chats.filter(unread).length;
    const [old, body] = [app.querySelector('.list'), app.querySelector('.body')];
    const [listTop, bodyTop] = [stamp.split('/')[0] === ui.tab ? old?.scrollTop ?? 0 : 0, body?.scrollTop ?? 0];
    const chatty = ui.tab === 'slack' || ui.tab === 'claude' || at === 'assistant' || at == null;
    const stick = chatty && (!same || !settled || !body || body.scrollHeight - body.scrollTop - body.clientHeight < 60);
    const typing = document.activeElement?.matches?.('input,textarea,select') ? document.activeElement : null;
    const note = lost ? el('div.note', { role: 'alert' }, lost) : S.settings.locked ? el('div.note', null, 'Máy tính đang khoá: tin Slack và thao tác màn hình chờ tới khi mở khoá.') : null;
    const nav = el('nav.nav', { 'aria-label': 'Các mục' }, el('div.brand', null, 'RSP'), TABS.map(([k, name]) => el('button', { 'aria-current': ui.tab === k ? 'page' : null, 'data-k': 'tab:' + k, onclick: () => open(k, null) }, name, k === 'tasks' && n ? el('span.badge', null, String(n)) : k === 'slack' && news ? el('span.badge', null, String(news)) : null)),
      el('div.foot', null, el('div', null, el('span.dot' + (lost ? '.off' : '')), lost ? 'Mất nối' : 'Đang nối · ' + (S.settings.version || '')),
        fresh.update ? el('button.btn.go', { onclick: () => window.RSP.ask('update') }, fresh.update) : null,
        !window.RSP && 'Notification' in window && Notification.permission === 'default' ? el('button.link', { onclick: async () => { await Notification.requestPermission(); draw(); } }, 'Bật thông báo') : null,
        window.RSP ? null : el('button.link', { onclick: async () => { if (await sure('Quên trình duyệt này?', 'Muốn vào lại thì cần link mới từ trợ lý.', 'Quên', true)) { vault.removeItem('dd-key'); localStorage.removeItem('dd-seen'); location.reload(); } } }, 'Quên trình duyệt này')));
    const list = el('div.list', null, LISTS[ui.tab](), ui.tab === 'tasks' ? [sect('Tự động'), flip('Giao 100%', S.settings.full, 'full', 'Ai nhắn riêng hoặc nhắc tên bạn thì trợ lý tự lo hết bằng tên bạn: trả lời, kiểm tra, sửa code, hỏi BA hoặc SID, push nhánh riêng, tạo PR, ghi Jira. Bạn chỉ duyệt code. Merge, deploy và ghi database vẫn hỏi bạn.'), flip('Tự sửa code', S.settings.autopilot, 'autopilot', 'Ai nhờ sửa lỗi thì trợ lý tự sửa trên nhánh riêng rồi báo kết quả. Đẩy lên server vẫn chờ bạn bấm.'),
      flip('Tự trả lời chat riêng', S.settings.auto_all, 'auto_all', 'Ai nhắn riêng cho bạn cũng được trả lời ngay bằng tên bạn, không hỏi lại.')] : null);
    const kids = MAINS[ui.tab](at).flat(9).filter(Boolean);
    const extra = ui.tab === 'slack' ? sl.side(at) : null, was = app.querySelector('.side');
    const shell = app.querySelector('.shell'), foot = app.querySelector('.composer'), focused = document.activeElement?.dataset?.k;
    if (same && !forced && shell && !!foot === kids.some((k) => k.matches('.composer')) && was?.dataset.of === extra?.key) {
      // The box being typed in stays the very same one: a new one would break off a word that is being composed.
      shell.querySelector('.note')?.remove();
      if (note) shell.prepend(note);
      shell.querySelector('.nav').replaceWith(nav);
      // The same goes for the search box above the list.
      if (typing && old.contains(typing) && list.querySelector('.rows')) old.querySelector('.rows')?.replaceWith(list.querySelector('.rows')); else old.replaceWith(list);
      if (extra) {
        const [h, b] = [was.querySelector('.head'), was.querySelector('.body')], at = b.scrollTop, low = b.scrollHeight - at - b.clientHeight < 60;
        if (!typing || !b.contains(typing)) { h.replaceWith(extra.kids[0]); b.replaceWith(extra.kids[1]); extra.kids[1].scrollTop = low && !extra.key.endsWith(':ai') ? extra.kids[1].scrollHeight : at; }
      }
      if (!typing || !body.contains(typing)) { shell.querySelector('.main>.head').replaceWith(kids[0]); body.replaceWith(kids[1]); }
    } else {
      app.replaceChildren(el('div.shell' + (at != null ? '.open' : ''), null, note, nav, list, el('main.main', null, kids), extra ? el('aside.side', { 'data-of': extra.key }, extra.kids) : null));
      app.querySelector('.shell').classList.toggle('three', !!extra);
    }
    (list.isConnected ? list : app.querySelector('.list')).scrollTop = listTop;
    const b = app.querySelector('.body');
    b.scrollTop = stick ? b.scrollHeight : same ? bodyTop : 0;
    if (focused && same && !(typing && typing.isConnected)) [...app.querySelectorAll('[data-k]')].find((x) => x.dataset.k === focused)?.focus({ preventScroll: true });
    // A conversation is shown from its end once it is there.
    settled = !chatty || !!opened || at === 'assistant' || at == null;
    stamp = now;
    forced = false;
    document.title = (n ? `(${n}) ` : '') + 'RSP';
  }
  const toEnd = () => { const b = app.querySelector('.body'); if (b) b.scrollTop = b.scrollHeight; };

  // ---- a word on the desktop when something needs the owner and the page is not looked at ----
  const rung = new Set();
  function ring(first) {
    for (const t of needs()) {
      const k = t.task + ':' + t.rev;
      if (rung.has(k)) continue;
      rung.add(k);
      if (window.RSP && !first && !t.again && !(document.hasFocus() && !document.hidden)) { window.RSP.told({ title: calm(t.heading), body: t.title, to: 'tasks/' + t.task }); continue; }
      if (window.RSP || first || !document.hidden || t.again || !('Notification' in window) || Notification.permission !== 'granted') continue;
      try {
        const n = new Notification(calm(t.heading), { body: t.title, tag: 'task' + t.task });
        n.onclick = () => { focus(); open('tasks', t.task); n.close(); };
      } catch { /* phones only allow it in another way */ }
    }
  }

  function ended() {
    vault.removeItem('dd-key');
    stopped = true;
    closed('Link này hết hiệu lực', 'Trợ lý đã đổi khoá, tắt bản web, hoặc đã khởi động lại.');
  }

  // ---- news ----
  let stopped = false;
  async function run() {
    let wait = 1000, misses = 0;
    while (!stopped) {
      try {
        const v = await call('state', { have, feed: last, wait: ready && !lost, slack: sl.K.seq }, 45000);
        const first = !ready;
        skew = v.now - Date.now();
        for (const [name, p] of Object.entries(v.parts)) { have[name] = p.sum; S[name] = p.v; }
        if (v.last < last) feed = [];
        const known = new Set(feed.map((x) => x.n));
        feed = [...feed, ...v.feed.filter((x) => !known.has(x.n))].slice(-3000);
        last = v.last;
        mineNow = mineNow.filter((m) => !feed.some((x) => x.cid === m.cid));
        const back = !!lost;
        ready = true; lost = ''; wait = 1000; misses = 0;
        if (first || back) sl.load().then(() => { if (ui.tab === 'slack') look(); }, () => {});
        else sl.take(v.slack);
        if (first || back || v.slack || v.feed.length || Object.keys(v.parts).length) {
          for (const x of v.feed) if (!first && x.type === 'agenda_fail') toast('Chưa lưu được lịch: ' + x.error);
          ring(first);
          const at = ui.at[ui.tab];
          if ((ui.tab === 'slack' && at && v.parts.chats) || (ui.tab === 'tasks' && typeof at === 'number' && task(at)?.status === 'closed' && v.parts.tasks) || (ui.tab === 'claude' && v.feed.some((x) => x.sid)) || first || back) look();
          draw(first);
        }
      } catch (e) {
        // One 404 may also be the tunnel's own, just after a change of network.
        if (e.closed && ++misses >= 3) return ended();
        if (!lost) { lost = 'Mất nối với máy tính, đang thử lại. Những gì bạn thấy có thể đã cũ.'; draw(); }
        await new Promise((go) => setTimeout(go, wait));
        wait = Math.min(wait * 2, 15000);
      }
    }
  }
  // Loading the page again stays where it was.
  const [, tab, place] = location.hash.match(/^#([a-z]+)(?:\/(.+))?$/) || [];
  if (TABS.some(([k]) => k === tab)) {
    let at = null;
    try { at = place == null ? null : decodeURIComponent(place); } catch { /* a broken address opens the list */ }
    ui.tab = tab;
    ui.at[tab] = tab === 'tasks' && /^\d+$/.test(at ?? '') ? Number(at) : at;
  }
  history.replaceState({ tab: ui.tab, at: ui.at[ui.tab] }, '', ui.tab === 'tasks' && ui.at.tasks == null ? location.pathname : location.hash);
  draw();
  run();
})();
