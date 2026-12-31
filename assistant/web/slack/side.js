'use strict';
/** The frame around Slack: menus, the top bar, the rail on the far left and the side bar. */
slackView.side = (z) => {
  const { x, el, K } = z;
  const ICONS = {
    aide: 'M12 3v3|M5 8a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2z|M9.5 11v2|M14.5 11v2|M2.5 11v3|M21.5 11v3|M9 21h6', home: 'M4 11l8-7 8 7|M6 10v10h12V10|M10 20v-6h4v6', dms: 'M4 5h16v11H9l-5 4z', activity: 'M6 16v-5a6 6 0 0 1 12 0v5l2 2H4z|M10 21h4',
    files: 'M6 3h8l4 4v14H6z|M14 3v4h4', saved: 'M6 3h12v18l-6-4-6 4z',
    tasks: 'M10 6h10|M10 12h10|M10 18h10|M4 6l1.5 1.5L8 5|M4 12l1.5 1.5L8 11|M4 18l1.5 1.5L8 17', code: 'M8 7l-5 5 5 5|M16 7l5 5-5 5|M14 4l-4 16', claude: 'M5 7l5 5-5 5|M13 17h6',
    plan: 'M5 5h14a1 1 0 0 1 1 1v13a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1z|M4 10h16|M8 3v4|M16 3v4', team: 'M9 11a3 3 0 1 0 0-6 3 3 0 0 0 0 6z|M3 20a6 6 0 0 1 12 0|M16 5a3 3 0 0 1 0 6|M18 14a5 5 0 0 1 3 6',
    rights: 'M12 3l7 3v5c0 4.6-3 8.4-7 10-4-1.6-7-5.4-7-10V6l7-3z|M9 12l2 2 4-4', mind: 'M9 18h6|M10 21h4|M12 3a6 6 0 0 0-4 10.5c.8.8 1 1.5 1 2.5h6c0-1 .2-1.7 1-2.5A6 6 0 0 0 12 3z',
    update: 'M12 4v11|M7 10l5 5 5-5|M5 20h14', plus: 'M12 5v14|M5 12h14', moon: 'M20 14A8 8 0 1 1 10 4a6 6 0 0 0 10 10z', back: 'M15 6l-6 6 6 6', fwd: 'M9 6l6 6-6 6',
    clock: 'M12 7v5l3 2|M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18z', search: 'M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14z|M20 20l-4-4',
    help: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18z|M9.5 9.5a2.5 2.5 0 1 1 3.5 2.3c-.6.3-1 .8-1 1.5v.7|M12 17h.01', filter: 'M4 6h16|M7 12h10|M10 18h4',
    split: 'M4 5h16v14H4z|M12 5v14', compose: 'M4 20h4L19 9l-4-4L4 16z|M14 6l4 4', star: 'M12 3l2.7 5.6 6.1.9-4.4 4.3 1 6.1L12 17l-5.4 2.9 1-6.1-4.4-4.3 6.1-.9z', dots: 'M5 12h.01|M12 12h.01|M19 12h.01',
    lock: 'M7 11h10v9H7z|M9 11V8a3 3 0 0 1 6 0v3', forward: 'M14 5l6 6-6 6|M20 11H9a5 5 0 0 0-5 5v3', emoji: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18z|M8.5 14a4 4 0 0 0 7 0|M9 9.5h.01|M15 9.5h.01',
    thread: 'M4 5h16v11h-7l-5 4v-4H4z', close: 'M6 6l12 12|M18 6L6 18', caret: 'M8 10l4 4 4-4',
    eye: 'M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12z|M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6z', eyeoff: 'M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12z|M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6z|M3 3l18 18',
  };
  function glyph(name, size = 20) {
    const ns = 'http://www.w3.org/2000/svg', s = document.createElementNS(ns, 'svg');
    for (const [k, v] of [['viewBox', '0 0 24 24'], ['width', size], ['height', size], ['fill', 'none'], ['stroke', 'currentColor'], ['stroke-width', '2'], ['stroke-linecap', 'round'], ['stroke-linejoin', 'round'], ['aria-hidden', 'true'], ['focusable', 'false']]) s.setAttribute(k, String(v));
    for (const p of (ICONS[name] || '').split('|')) { const e = document.createElementNS(ns, 'path'); e.setAttribute('d', p); s.append(e); }
    return s;
  }
  const ib = (name, label, onclick, props) => el('button.ib', { type: 'button', title: label, 'aria-label': label, onclick, ...props }, glyph(name, 18));
  const wide = () => matchMedia('(min-width:1000px)').matches;

  // ---- menus: arrows move, Esc closes and gives the focus back ----
  let open = null;
  function shut() { if (!open) return; const o = open; open = null; o.m.remove(); o.back?.focus?.({ preventScroll: true }); }
  function menu(at, items, label) {
    if (open) { open.m.remove(); open = null; }
    const back = document.activeElement;
    const m = el('div.menu', { role: 'menu', 'aria-label': label || 'Menu' }, items.filter(Boolean).map((it) => it === '-' ? el('hr', { role: 'separator' })
      : typeof it === 'string' ? el('div.mh', null, it)
        : el('button' + (it[2]?.bad ? '.bad' : ''), { type: 'button', role: it[2]?.check != null ? 'menuitemcheckbox' : 'menuitem', 'aria-checked': it[2]?.check != null ? String(!!it[2].check) : null, tabIndex: -1,
          onclick: () => { shut(); it[1](); } }, it[0], it[2]?.key ? el('kbd', null, it[2].key) : null)));
    document.body.append(m);
    const r = at.getBoundingClientRect ? at.getBoundingClientRect() : { left: at.clientX, right: at.clientX, top: at.clientY, bottom: at.clientY };
    const w = m.offsetWidth, h = m.offsetHeight;
    m.style.left = Math.max(8, Math.min(r.left, innerWidth - w - 8)) + 'px';
    m.style.top = (r.bottom + h + 8 < innerHeight ? r.bottom + 4 : Math.max(8, r.top - h - 4)) + 'px';
    open = { m, back };
    const all = () => [...m.querySelectorAll('button')];
    m.addEventListener('keydown', (e) => {
      const b = all(), i = b.indexOf(document.activeElement);
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); b[(i + (e.key === 'ArrowDown' ? 1 : b.length - 1)) % b.length]?.focus(); }
      else if (e.key === 'Home' || e.key === 'End') { e.preventDefault(); b[e.key === 'Home' ? 0 : b.length - 1]?.focus(); }
      else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); shut(); }
      else if (e.key === 'Tab') { e.preventDefault(); shut(); }
    });
    all()[0]?.focus();
  }
  addEventListener('pointerdown', (e) => { if (open && !open.m.contains(e.target)) { const o = open; open = null; o.m.remove(); } }, true);

  // ---- what can be done with a chat, from its row, its header or the keys ----
  async function star(c) {
    const on = !c.star; c.star = on; x.draw();
    if (!await z.tried(() => z.ask({ what: 'star', chat: c.id, on }))) { c.star = !on; x.draw(); }
  }
  async function mute(c) {
    const on = !c.muted; c.muted = on; x.draw();
    if (!await z.tried(() => z.ask({ what: 'mute', chat: c.id, on }))) { c.muted = !on; x.draw(); }
  }
  async function copyLink(chat, ts) {
    const r = await z.tried(() => z.ask({ what: 'link', chat, ts: ts || '' }));
    if (r?.url) navigator.clipboard?.writeText(r.url).then(() => x.toast('Đã chép link'), () => x.toast(r.url));
  }
  async function leave(c) {
    if (!await x.sure('Rời ' + z.title(c) + '?', 'Bạn sẽ không thấy tin mới ở đây nữa. Muốn quay lại thì tìm kênh rồi vào lại.', 'Rời kênh', true)) return;
    if (await z.tried(() => z.ask({ what: 'leave_chat', chat: c.id }))) { if (K.cur === c.id) x.open('slack', null); z.load(); }
  }
  const direct = (c) => x.S.chats.find((o) => o.direct && z.called(c).includes(o.chat));
  const fullOn = (c) => z.called(c).some((n) => x.S.settings.full_chats?.includes(n));
  async function auto(c) {
    const d = direct(c);
    if (!d) return x.toast('Trợ lý chưa thấy tin nào từ ' + c.name);
    if (!d.auto && !await x.sure('Bật tự trả lời ' + c.name + '?', `Có tin mới từ ${c.name}, trợ lý trả lời ngay bằng tên bạn, không hỏi lại. Việc cần làm vẫn chờ bạn duyệt.`, 'Bật')) return;
    if (await x.tell({ type: 'auto', chat: d.chat, on: !d.auto })) x.toast(d.auto ? 'Đang tắt tự trả lời' : 'Đang bật tự trả lời');
  }
  async function full(c) {
    const all = fullOn(c);
    if (!all && !await x.sure('Giao 100% việc từ ' + c.name + '?', (c.kind === 'dm' ? 'Việc mới' : 'Việc mới có nhắc tên bạn') + ' ở đây thì trợ lý tự lo bằng tên bạn: trả lời, hỏi lại tới khi rõ, sửa code, tạo PR. Bạn chỉ duyệt code. Merge, deploy, ghi database vẫn hỏi bạn.', 'Giao 100%')) return;
    await z.tried(() => z.ask({ what: 'full', chat: c.id, on: !all }));
  }
  const rightsOf = (c) => { const p = K.people.get(c.user); x.open('rights', p?.name || c.name); };
  function chatMenu(c, at) {
    const d = direct(c), can = z.can;
    menu(at, [
      ['Mở bên cạnh', () => x.beside(c.id), { key: 'Ctrl+bấm' }], ['Mở cửa sổ riêng', () => x.windowed(c.id)], '-',
      ['Đánh dấu đã đọc', () => z.markRead(c.id)],
      can('star') ? [c.star ? 'Bỏ gắn sao' : 'Gắn sao', () => star(c)] : null,
      can('mute') ? [c.muted ? 'Bật lại thông báo' : 'Tắt thông báo', () => mute(c)] : null,
      can('link') ? ['Chép link', () => copyLink(c.id)] : null,
      ['Chi tiết', () => { x.open('slack', c.id); K.side = { chat: c.id, info: 'about' }; x.draw(); }],
      c.kind === 'channel' || c.kind === 'private' ? can('leave_chat') ? ['Rời kênh', () => leave(c), { bad: true }] : null : null,
      ...(z.on() ? ['-', 'Trợ lý',
        d ? ['Tự trả lời', () => auto(c), { check: d.auto }] : null,
        ['Giao 100%', () => full(c), { check: fullOn(c) }],
        c.kind === 'dm' && x.S.rights ? ['Quyền', () => rightsOf(c)] : null] : []),
    ], 'Thêm cho ' + c.name);
  }

  // ---- the rail: Slack's places, then the assistant's ----
  const PLACES = [['home', 'Home'], ['threads', 'Threads'], ['dms', 'DMs'], ['activity', 'Activity'], ['files', 'Files'], ['saved', 'Lưu lại'], ['drafts', 'Drafts']];
  const AIDE = [['aide', 'Trợ lý'], ['tasks', 'Việc'], ['code', 'Code'], ['claude', 'Claude'], ['plan', 'Lịch'], ['team', 'Đội'], ['mind', 'Trí nhớ'], ['rights', 'Quyền']];
  const VIEWS = new Set(['threads', 'dms', 'activity', 'files', 'saved', 'drafts']);
  const PIC = { threads: 'thread', drafts: 'compose' };
  // What the owner wants to see, here and at the top of the side bar, kept on this computer. What is hidden stays in "Thêm".
  const AWAY = ['dms', 'saved', 'drafts'];
  let R = { show: {}, order: [] };
  try { const v = JSON.parse(localStorage.getItem('dd-rail') || '{}'); R = { show: v.show && typeof v.show === 'object' ? v.show : {}, order: Array.isArray(v.order) ? v.order : [] }; } catch { /* as it comes */ }
  const shows = (k) => k === 'home' || (R.show[k] ?? !AWAY.includes(k));
  const inOrder = (list) => { const at = (k) => { const i = R.order.indexOf(k); return i < 0 ? 100 + list.findIndex((p) => p[0] === k) : i; }; return [...list].sort((a, b) => at(a[0]) - at(b[0])); };
  const go = (k) => {
    if (k === 'home') return x.open('slack', wide() && K.last && K.chats.has(K.last) ? K.last : null);
    // Always in sight, so people find it: the talk with the assistant, or first the way to connect it.
    if (k === 'aide') return z.on() ? x.open('tasks', 'assistant') : z.settings('aide');
    if (VIEWS.has(k)) return x.open('slack', k);
    x.open(k, null);
  };
  const rb = {};
  const one = (k, word) => (rb[k] = el('button.ri', { type: 'button', 'data-k': 'tab:' + k, onclick: () => go(k) }, el('span.ic', null, glyph(PIC[k] || k, 20), el('span.badge.red', { hidden: true })), el('span.w', null, word)));
  const ws = el('button.ws', { type: 'button', onclick: (e) => wsMenu(e.currentTarget) });
  const me = el('button.mepic', { type: 'button', onclick: (e) => meMenu(e.currentTarget) });
  const fresh = el('button.ri.fresh', { type: 'button', hidden: true, onclick: () => window.RSP?.ask?.('update') }, el('span.ic', null, glyph('update', 20)), el('span.w', null, 'Cập nhật'));
  const state = el('span.state', { role: 'img' }, el('span.dot'));
  // What does not fit in a low window goes into "Thêm", as in Slack; the foot always stays in sight.
  const more = el('button.ri.rmore', { type: 'button', hidden: true, 'aria-haspopup': 'menu', onclick: (e) => moreMenu(e.currentTarget) },
    el('span.ic', null, glyph('dots', 20), el('span.badge.red', { hidden: true })), el('span.w', null, 'Thêm'));
  const sep = el('hr');
  const rmid = el('div.rmid', null, PLACES.map(([k, w]) => one(k, w)), sep, AIDE.map(([k, w]) => one(k, w)), more);
  // Closed until the first word says otherwise, so nothing of the assistant flashes up.
  for (const [k] of AIDE) if (k !== 'aide') { rb[k].hidden = true; rb[k].dataset.off = '1'; }
  const arrange = () => rmid.append(...inOrder(PLACES).map(([k]) => rb[k]), sep, ...inOrder(AIDE).map(([k]) => rb[k]), more);
  arrange();
  const moon = el('button.ri.sm', { type: 'button', 'data-k': 'dnd', onclick: (e) => moonClick(e.currentTarget) }, el('span.ic', null, glyph('moon', 20)));
  const pills = el('div.rpill');
  const rail = el('nav.rail', { 'aria-label': 'Các mục' }, ws, rmid,
    el('div.rfoot', null, pills, fresh, el('button.ri.sm', { type: 'button', title: 'Mới', 'aria-label': 'Tin nhắn hoặc kênh mới', onclick: (e) => plusMenu(e.currentTarget) }, el('span.ic', null, glyph('plus', 20))),
      moon, me, state));
  /** The theme button: the look's own next theme when that part is there, else the pause of notifications as before. */
  const looks = () => typeof window.lookView?.next === 'function';
  function moonClick(at) { if (looks()) window.lookView.next(); else dndMenu(at); }
  /** Something of another part that lives in the rail, such as the word that a new version is there. */
  const addPill = (node) => { if (node && !pills.contains(node)) pills.append(node); };
  let over = [], counts = {}, cur0 = '';
  const nameOf = (k) => PLACES.concat(AIDE).find((p) => p[0] === k)?.[1] || k;
  function fitRail() {
    const every = inOrder(PLACES).concat(inOrder(AIDE)).map((p) => p[0]).filter((k) => !rb[k].dataset.off), all = every.filter(shows);
    over = every.filter((k) => !shows(k));
    for (const k of every) rb[k].hidden = !shows(k);
    more.hidden = false;
    crowd(all);
    // The menu lists them in the rail's own order.
    over.sort((a, b) => every.indexOf(a) - every.indexOf(b));
    sep.hidden = AIDE.every(([k]) => rb[k].hidden) || PLACES.every(([k]) => rb[k].hidden);
    const n = over.reduce((s, k) => s + (counts[k] || 0), 0), badge = more.querySelector('.badge');
    badge.hidden = !n; badge.textContent = n > 99 ? '99+' : String(n);
    more.setAttribute('aria-label', 'Thêm mục' + (n ? `: ${n}` : ''));
    more.setAttribute('aria-current', String(over.includes(cur0)));
  }
  /** Moves what does not fit in a low window into "Thêm". */
  function crowd(all) {
    if (!wide() || !rail.isConnected) return;
    const fits = () => rmid.scrollHeight <= rmid.clientHeight + 1;
    if (fits()) return;
    // Kept first: Home, DMs, Activity; then Việc, Code; then the place that is open; then the rest. Dropped from the end.
    const keep = [...new Set(['home', 'threads', 'activity', 'aide', 'tasks', 'code', cur0, ...all])].filter((k) => all.includes(k));
    const firm = new Set(['home', 'threads', 'activity', 'aide']);
    for (const k of keep.reverse()) {
      if (fits() || firm.has(k)) break;
      rb[k].hidden = true; over.push(k);
    }
  }
  function moreMenu(at) {
    z.menu(at, ['Thêm', ...over.map((k) => [nameOf(k) + (counts[k] ? ` (${counts[k]})` : ''), () => go(k), { check: k === cur0 ? true : null }]), over.length ? '-' : null, ['Chọn mục hiện / ẩn…', () => z.settings('rail')]], 'Thêm mục');
  }
  rail.addEventListener('contextmenu', (e) => {
    e.preventDefault();
    const k = e.target.closest('.ri[data-k^="tab:"]')?.dataset.k.slice(4);
    z.menu(e, [k && k !== 'home' ? ['Ẩn "' + nameOf(k) + '"', () => choose(k, false)] : null, ['Chọn mục hiện / ẩn…', () => z.settings('rail')]], 'Thanh mục');
  });
  const keepRail = () => { localStorage.setItem('dd-rail', JSON.stringify(R)); arrange(); railPaint(); z.paintBar(); };
  function choose(k, on) { R.show[k] = on; keepRail(); }
  /** The settings page of the rail: a switch and two arrows for every place. */
  function railPanel() {
    const box = el('section.railset');
    const paint = (at) => {
      const tabs = x.tabs(), group = (title, list) => {
        const l = inOrder(list), ks = l.map((p) => p[0]);
        const step = (k, d) => { const i = ks.indexOf(k), j = i + d; [ks[i], ks[j]] = [ks[j], ks[i]]; R.order = [...R.order.filter((o) => !ks.includes(o)), ...ks]; keepRail(); paint(k + d); };
        return el('fieldset.pickrepo', null, el('legend', null, title), l.map(([k, w], i) => el('div.lrow', null,
          el('label.tick', null, el('input', { type: 'checkbox', checked: shows(k), disabled: k === 'home', onchange: (e) => choose(k, e.target.checked) }), glyph(PIC[k] || k, 18), w),
          el('span.rmove', null, [[-1, '↑', 'lên', i === 0], [1, '↓', 'xuống', i === l.length - 1]].map(([d, s, name, off]) =>
            el('button.btn', { type: 'button', disabled: off, 'data-m': k + d, 'aria-label': `Đưa ${w} ${name}`, onclick: () => step(k, d) }, s))))));
      };
      const aide = AIDE.filter(([k]) => k === 'aide' || tabs.includes(k));
      const top = (k, w) => el('label.tick', null, el('input', { type: 'checkbox', checked: R.show[k] !== false, onchange: (e) => choose(k, e.target.checked) }), w);
      box.replaceChildren(group('Thanh mục bên trái', PLACES), aide.length ? group('Trợ lý', aide) : '',
        el('fieldset.pickrepo', null, el('legend', null, 'Đầu danh sách trò chuyện'), top('bar-threads', 'Threads'), top('bar-drafts', 'Drafts & đã hẹn giờ')),
        el('p.dim', null, 'Mục bị ẩn vẫn mở được từ nút "Thêm".'));
      if (at) (box.querySelector(`[data-m="${at}"]:not(:disabled)`) || box.querySelector(`[data-m^="${at.replace(/-?1$/, '')}"]:not(:disabled)`))?.focus();
    };
    paint();
    return box;
  }
  if (window.ResizeObserver) new ResizeObserver(() => fitRail()).observe(rail);
  function railPaint() {
    const s = x.status(), here = x.ui.tab, at = x.ui.at.slack, tabs = x.tabs();
    const cur = here === 'slack' ? (VIEWS.has(at) ? at : 'home') : here === 'tasks' && x.ui.at.tasks === 'assistant' ? 'aide' : here;
    const count = {
      tasks: s.needs, threads: K.threadsN || 0, drafts: 0,
      dms: [...K.chats.values()].filter((c) => (c.kind === 'dm' || c.kind === 'group') && c.unread && !c.muted).length,
      activity: K.v.activity ? K.v.activity.filter((a) => a.unread).length : [...K.chats.values()].reduce((n, c) => n + (c.kind !== 'dm' && c.kind !== 'group' && !c.muted ? c.n || 0 : 0), 0),
    };
    for (const [k, b] of Object.entries(rb)) {
      const off = k !== 'aide' && AIDE.some((a) => a[0] === k) && !tabs.includes(k);
      b.dataset.off = off ? '1' : '';
      b.hidden = off;
      b.setAttribute('aria-current', String(cur === k));
      const n = count[k] || 0, badge = b.querySelector('.badge');
      badge.hidden = !n; badge.textContent = n > 99 ? '99+' : String(n);
      b.setAttribute('aria-label', nameOf(k) + (n ? `: ${n}` : ''));
    }
    counts = count; cur0 = cur;
    // The news part has its own pill for a new version; then this old button stays away.
    fresh.hidden = !s.update || !!x.news?.(); fresh.title = s.update || '';
    const word = s.lost ? 'Mất nối với máy tính' : !s.ready ? 'Đang nối với máy tính…' : 'Đang nối' + (s.version ? ' · ' + s.version : '');
    state.title = word; state.setAttribute('aria-label', word); state.firstChild.className = 'dot' + (s.lost ? ' off' : '');
    const wsig = K.icon + '|' + K.team;
    if (ws.dataset.sig !== wsig) {
      ws.dataset.sig = wsig;
      ws.replaceChildren(K.icon ? el('img', { src: K.icon, alt: '' }) : el('span', null, (K.team || 'S')[0].toUpperCase()));
      ws.title = K.team || 'Slack'; ws.setAttribute('aria-label', 'Workspace ' + (K.team || ''));
    }
    const p = K.people.get(K.me), pr = K.pres[K.me];
    const msig = [K.me, p?.name, K.status.away, K.status.dnd].join('|');
    if (me.dataset.sig !== msig) { me.dataset.sig = msig; me.replaceChildren(K.me ? z.face(K.me, p?.name || '') : el('span.face', null, '?'), el('i.pd' + (K.status.away ? '' : '.on') + (K.status.dnd ? '.dnd' : ''))); }
    me.setAttribute('aria-label', 'Bạn: ' + (p?.name || '') + (K.status.away ? ', đang vắng' : ', đang hoạt động') + (K.status.dnd ? ', tạm dừng thông báo' : '') + (K.status.text || pr?.text ? ', ' + (K.status.text || pr.text) : ''));
    const lk = looks(), moonWord = lk ? 'Đổi giao diện' : 'Tạm dừng thông báo';
    moon.title = moonWord; moon.setAttribute('aria-label', moonWord);
    if (lk) moon.removeAttribute('aria-pressed'); else moon.setAttribute('aria-pressed', String(!!K.status.dnd));
    // Last, once the foot has its size.
    fitRail();
  }
  function wsMenu(at) {
    menu(at, [K.team || 'Slack',
      ['Lọc: chỉ chưa đọc', () => { K.only = !K.only; x.draw(); }, { check: !!K.only }],
      z.can('create') ? ['Tạo kênh', () => z.createChannel()] : null, z.can('browse') ? ['Tìm kênh để vào', () => z.browse()] : null,
      ['Mở cửa sổ mới', () => x.windowed(''), { key: 'Ctrl+Shift+N' }],
      ['Cài đặt', () => z.settings()], '-', ['Thôi nối Slack', () => z.signOut(), { bad: true }]], 'Workspace');
  }
  const plusMenu = (at) => menu(at, [['Tin nhắn mới', () => z.compose()], z.can('create') ? ['Tạo kênh', () => z.createChannel()] : null, z.can('browse') ? ['Tìm kênh để vào', () => z.browse()] : null], 'Mới');
  function dndMenu(at) {
    if (!z.can('dnd')) return x.toast('Trợ lý trên máy là bản cũ, chưa làm được việc này');
    const set = (minutes) => async () => { const was = K.status.dnd; K.status.dnd = minutes > 0; x.draw(); if (!await z.tried(() => z.ask({ what: 'dnd', minutes }))) { K.status.dnd = was; x.draw(); } };
    const morning = () => { const d = new Date(); d.setDate(d.getDate() + 1); d.setHours(9, 0, 0, 0); return Math.round((d - Date.now()) / 60000); };
    menu(at, ['Tạm dừng thông báo', ['30 phút', set(30)], ['1 giờ', set(60)], ['2 giờ', set(120)], ['Tới 9 giờ sáng mai', set(morning())], K.status.dnd ? ['Bật lại thông báo', set(0)] : null], 'Tạm dừng thông báo');
  }
  function meMenu(at) {
    const p = K.people.get(K.me);
    menu(at, [p?.name || 'Bạn', z.can('status') ? ['Đặt trạng thái…', () => z.setStatus()] : null,
      z.can('away') ? [K.status.away ? 'Đặt là đang hoạt động' : 'Đặt là vắng mặt', async () => { const on = !K.status.away; K.status.away = on; x.draw(); if (!await z.tried(() => z.ask({ what: 'away', on }))) { K.status.away = !on; x.draw(); } }] : null,
      ['Tạm dừng thông báo…', () => dndMenu(me)], ['Cài đặt', () => z.settings()],
      // The one quiet way to the assistant while it is closed.
      [z.on() ? 'Trợ lý…' : 'Kết nối trợ lý…', () => z.settings('aide')], '-', ['Thôi nối Slack', () => z.signOut(), { bad: true }]], 'Bạn');
  }

  Object.assign(z, { glyph, ib, wide, menu, shut, menuOpen: () => !!open, star, mute, copyLink, leave, auto, full, fullOn, direct, chatMenu, rail, railPaint, fitRail, addPill, go, wsMenu, railPanel, atTop: (k) => R.show[k] !== false });
};


/** The top bar, the side bar of chats, the handles that size them, and the keys. */
slackView.bar = (z) => {
  const { x, el, K, glyph, ib } = z;
  const byName = (a, b) => a.name.localeCompare(b.name, 'vi');

  // ---- the top bar: back, forward, history, search, help ----
  let mode = 'all', hits = [], act = -1;
  const box = el('input', { type: 'search', role: 'combobox', 'aria-expanded': 'false', 'aria-controls': 'sl-sug', 'aria-autocomplete': 'list', autocomplete: 'off', spellcheck: false,
    placeholder: 'Tìm người, kênh, tin nhắn', 'aria-label': 'Tìm trong Slack', oninput: () => { act = -1; suggest(); }, onfocus: () => suggest(), onblur: () => setTimeout(close, 150), onkeydown: keys });
  const sug = el('div.sug', { id: 'sl-sug', role: 'listbox', 'aria-label': 'Gợi ý', hidden: true });
  const top = el('header.top', null,
    el('div.tl', null, ib('back', 'Lùi lại', () => history.back()), ib('fwd', 'Đi tới', () => history.forward()), ib('clock', 'Đã xem gần đây', (e) => histMenu(e.currentTarget))),
    el('div.sbox', { role: 'search' }, glyph('search', 16), box, sug),
    el('div.tr', null, ib('help', 'Trợ giúp và phím tắt (Ctrl+/)', () => keysHelp())));
  const chatHit = (c) => ({ icon: c.kind === 'dm' ? z.face(c.user, c.name) : el('span.sg', null, c.kind === 'private' ? glyph('lock', 14) : '#'), label: c.name, sub: c.kind === 'dm' ? K.people.get(c.user)?.real : c.topic, go: () => x.open('slack', c.id) });
  function suggest() {
    const said = box.value.trim(), q = x.plain(said), out = [];
    if (said && mode !== 'jump') out.push({ icon: glyph('search', 16), label: 'Tìm "' + said + '" trong tin nhắn', go: () => z.search(said), keep: true });
    if (!q) {
      // Ctrl+K: unread first, then what was looked at lately.
      const un = mode === 'jump' ? [...K.chats.values()].filter((c) => c.name && !c.gone && ((c.unread && !c.muted) || c.n)).sort(z.recent).slice(0, 6).map((c) => c.id) : [];
      for (const id of [...new Set([...un, ...K.recent])].slice(0, 10)) { const c = K.chats.get(id); if (c) out.push(chatHit(c)); }
    }
    else if (!/\b(from|in|before|after|on|during|has|is):/.test(said)) {
      // Letters in their order are enough, without accents: "tmng" finds "Tâm Nguyễn".
      const loose = (s) => { let i = 0; for (const ch of s) if (ch === q[i]) i++; return i >= q.length; };
      const score = (c) => { const ns = z.called(c).map((n) => x.plain(n)); return ns.some((n) => n.startsWith(q)) ? 0 : ns.some((n) => n.includes(q)) ? 1 : mode === 'jump' && ns.some(loose) ? 2 : 9; };
      const all = [...K.chats.values()].filter((c) => c.name && !c.gone).map((c) => [c, score(c)]).filter((e) => e[1] < 9);
      all.sort((a, b) => a[1] - b[1] || ((b[0].unread && !b[0].muted) - (a[0].unread && !a[0].muted)) || z.recent(a[0], b[0]));
      out.push(...all.slice(0, 8).map((e) => chatHit(e[0])));
      const dm = new Set(all.filter((e) => e[0].kind === 'dm').map((e) => e[0].user));
      out.push(...[...K.people.values()].filter((p) => !p.gone && !p.bot && !dm.has(p.id) && p.id !== K.me && x.plain(p.name + ' ' + p.real).includes(q)).slice(0, 5)
        .map((p) => ({ icon: z.face(p.id, p.name), label: p.name, sub: p.real !== p.name ? p.real : '', go: () => z.dmWith(p.id) })));
    }
    hits = out;
    sug.replaceChildren(...out.map((h, i) => el('div.opt', { id: 'sl-o' + i, role: 'option', 'aria-selected': String(i === act), onpointerdown: (e) => { e.preventDefault(); pick(i); } }, h.icon, el('span.nm', null, h.label), h.sub ? el('span.dim', null, h.sub) : null)));
    sug.hidden = !out.length || document.activeElement !== box;
    box.setAttribute('aria-expanded', String(!sug.hidden));
    if (act >= 0) box.setAttribute('aria-activedescendant', 'sl-o' + act); else box.removeAttribute('aria-activedescendant');
  }
  function close() { sug.hidden = true; box.setAttribute('aria-expanded', 'false'); }
  function pick(i) { const h = hits[i]; if (!h) return; if (!h.keep) box.value = ''; close(); box.blur(); h.go(); }
  function keys(e) {
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); const n = hits.length; act = !n ? -1 : e.key === 'ArrowDown' ? (act + 1) % n : act <= 0 ? n - 1 : act - 1; suggest(); }
    else if (e.key === 'Enter' && !e.isComposing) { e.preventDefault(); if (act >= 0) pick(act); else if (mode !== 'jump' && box.value.trim()) pick(0); else if (hits.length) pick(0); }
    else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); box.value = ''; close(); box.blur(); }
  }
  function find(m, words) {
    mode = m;
    box.placeholder = m === 'jump' ? 'Tới người hoặc kênh…' : 'Tìm tin nhắn, người, kênh';
    if (words != null) box.value = words;
    if (!z.wide()) { x.open('slack', null); requestAnimationFrame(() => filt.focus()); return; }
    box.focus();
    if (words == null) box.select();
    suggest();
  }
  const histMenu = (at) => z.menu(at, ['Đã xem gần đây', ...K.recent.map((id) => K.chats.get(id)).filter(Boolean).map((c) => [z.title(c), () => x.open('slack', c.id)])], 'Đã xem gần đây');

  // ---- the side bar ----
  const filt = el('input.find', { type: 'search', placeholder: 'Tìm cuộc trò chuyện', 'aria-label': 'Tìm cuộc trò chuyện', autocomplete: 'off', oninput: () => { K.find = filt.value.trim(); paintBar(); },
    onkeydown: (e) => {
      if (e.key === 'Enter' && !e.isComposing) rowsBox.querySelector('.ch')?.click();
      else if (e.key === 'ArrowDown') { e.preventDefault(); rowsBox.querySelector('.ch,.sh')?.focus(); }
      else if (e.key === 'Escape' && filt.value) { e.stopPropagation(); filt.value = ''; K.find = ''; paintBar(); }
    } });
  const wsName = el('button.wsn', { type: 'button', onclick: (e) => z.wsMenu(e.currentTarget) });
  const onlyB = ib('filter', 'Chỉ hiện chưa đọc', () => { K.only = !K.only; x.draw(); });
  const fixTh = el('button.ch.fix', { type: 'button', tabIndex: -1, onclick: () => x.open('slack', 'threads') });
  const fixDr = el('button.ch.fix', { type: 'button', tabIndex: -1, onclick: () => x.open('slack', 'drafts') });
  const rowsBox = el('div.rows', { onscroll: () => pills(), onkeydown: rowKeys, onfocusin: (e) => rove(e.target) });
  const up = el('button.pill.up', { type: 'button', hidden: true, onclick: () => toMention(-1) }, '↑ Nhắc tên chưa đọc');
  const down = el('button.pill.down', { type: 'button', hidden: true, onclick: () => toMention(1) }, '↓ Nhắc tên chưa đọc');
  const bar = el('nav.bar', { 'aria-label': 'Các cuộc trò chuyện' }, el('div.bhead', null, wsName, onlyB, ib('compose', 'Tin nhắn mới', () => z.compose())), filt, rowsBox, up, down);

  let F = {};
  try { F = JSON.parse(localStorage.getItem('dd-fold') || '{}'); } catch { /* all open */ }
  const folded = (g) => g.id in F ? F[g.id] : g.open === false;
  const kindName = (l) => l.every((c) => c.kind === 'dm' && c.bot) ? 'Apps' : l.every((c) => c.kind === 'dm' || c.kind === 'group') ? 'Tin nhắn riêng' : 'Kênh';
  function sections() {
    const all = [...K.chats.values()].filter((c) => c.name && !c.gone && !c.archived), list = K.sections || [], ids = new Set(list.map((s) => s.id));
    const inS = (c) => c.section && ids.has(c.section), out = [];
    const star = all.filter((c) => c.star && !inS(c));
    if (star.length) out.push({ id: ':star', name: 'Đã gắn sao', items: star.sort(byName) });
    // Slack's own sections for channels, messages and apps come in the list with these names. Chats in no section join
    // them, so each of these is in the side bar once.
    const OWN = { ch: ['Kênh', 'Channels'], dm: ['Tin nhắn riêng', 'Direct messages'], app: ['Ứng dụng', 'Apps'] }, own = {};
    for (const s of list) {
      const items = all.filter((c) => c.section === s.id);
      const kind = !s.emoji && Object.keys(OWN).find((k) => !own[k] && OWN[k].includes(String(s.name || '')));
      const g = { id: s.id, name: (s.emoji ? z.emojiText(String(s.emoji).replace(/:/g, '')) + ' ' : '') + (s.name || kindName(items)), open: s.open, items: items.every((c) => c.kind === 'dm' || c.kind === 'group') ? items.sort(z.recent) : items.sort(byName) };
      if (kind) { own[kind] = g; if (kind === 'ch') g.add = true; }
      if (items.length || kind) out.push(g);
    }
    const rest = all.filter((c) => !inS(c) && !c.star);
    const join = (kind, g) => { if (own[kind]) { own[kind].items = [...own[kind].items, ...g.items].sort(kind === 'ch' ? byName : z.recent); } else out.push(g); };
    join('ch', { id: ':ch', name: 'Kênh', items: rest.filter((c) => c.kind === 'channel' || c.kind === 'private').sort(byName), add: true });
    join('app', { id: ':app', name: 'Apps', items: rest.filter((c) => c.kind === 'dm' && c.bot && (c.last || K.cur === c.id)).sort(z.recent).slice(0, 20) });
    join('dm', { id: ':dm', name: 'Tin nhắn riêng', items: rest.filter((c) => (c.kind === 'dm' && !c.bot) || c.kind === 'group').sort(z.recent).filter((c, i) => i < 40 || c.unread || K.cur === c.id || z.hasDraft(c.id)) });
    return out.filter((g) => g.items.length || g.add);
  }
  /** How many of the assistant's tasks wait in each chat, counted once per drawing. */
  function aiIndex() {
    if (!z.on()) return () => 0;
    const by = new Map();
    for (const t of x.S.tasks) if (t.status !== 'closed' && x.waits(t)) for (const k of [t.thread?.split(':')[0], t.channel, t.chat, t.waits_in]) if (k) by.set(k, (by.get(k) || new Set()).add(t.task));
    return (c) => { if (!by.size) return 0; const s = new Set(); for (const k of [c.id, ...z.called(c)]) for (const t of by.get(k) || []) s.add(t); return s.size; };
  }
  const sign = (c, p) => c.kind === 'dm' ? el('span.pf', null, z.face(c.user, c.name), c.bot ? null : el('i.pd' + (p?.on ? '.on' : '') + (p?.dnd ? '.dnd' : '')))
    : el('span.sg', null, c.kind === 'private' ? glyph('lock', 15) : c.kind === 'group' ? '👥' : '#');
  const rows = new Map(), secs = new Map();
  function rowOf(c, ai) {
    const p = c.kind === 'dm' ? K.pres[c.user] : null, n = ai(c), draft = z.hasDraft(c.id), cur = x.ui.tab === 'slack' && K.cur === c.id;
    const un = c.unread && !c.muted, men = c.muted ? 0 : c.n || 0;
    const sig = [c.name, un, men, c.muted, draft, n, cur, p?.on, p?.dnd, p?.emoji, c.kind, c.star].join('|');
    let r = rows.get(c.id);
    if (r && r.sig === sig) return r.node;
    const had = r?.node.contains(document.activeElement), tab = r?.node.querySelector('.ch')?.tabIndex ?? -1;
    const label = z.title(c) + (un ? ', chưa đọc' : '') + (men ? `, ${men} nhắc tên` : '') + (c.muted ? ', đã tắt thông báo' : '') + (draft ? ', có bản nháp' : '') + (n ? `, ${n} việc của trợ lý chờ bạn` : '');
    const kids = [el('button.ch' + (un ? '.un' : '') + (men ? '.men' : '') + (c.muted ? '.mu' : ''), { type: 'button', tabIndex: tab, 'aria-label': label, 'aria-current': cur ? 'page' : null, 'data-c': c.id,
      draggable: true, onclick: (e) => e.ctrlKey || e.metaKey ? x.beside(c.id) : x.open('slack', c.id), onauxclick: (e) => { if (e.button === 1) { e.preventDefault(); x.beside(c.id); } },
      // A moment under the mouse and its messages are fetched, so the click draws them at once.
      onpointerenter: (e) => { if (e.pointerType === 'mouse') z.warmSoon(c.id); }, onpointerleave: () => z.warmSoon(null),
      oncontextmenu: (e) => { e.preventDefault(); z.chatMenu(c, e); } },
      sign(c, p), el('span.nm', null, c.name), p?.emoji ? el('span.se', null, z.icon(String(p.emoji).replace(/:/g, ''))) : null, draft && !cur ? el('span.dr', null, glyph('compose', 14)) : null,
      n ? el('span.ai', { title: n + ' việc của trợ lý chờ bạn' }, '🤖' + n) : null, men ? el('span.badge.red', null, String(men)) : null),
      el('button.dots', { type: 'button', tabIndex: -1, title: 'Thêm', 'aria-label': 'Thêm cho ' + c.name, onclick: (e) => z.chatMenu(c, e.currentTarget) }, glyph('dots', 16))];
    if (!r) rows.set(c.id, r = { node: el('div.chw') });
    r.node.replaceChildren(...kids); r.sig = sig;
    r.node.classList.toggle('cur', cur);
    if (had) kids[0].focus({ preventScroll: true });
    return r.node;
  }
  function sectionOf(g) {
    let s = secs.get(g.id);
    if (s) return s;
    const head = el('button.sh', { type: 'button', tabIndex: -1, onclick: () => { F[g.id] = !folded(s.g); localStorage.setItem('dd-fold', JSON.stringify(F)); paintBar(); },
      oncontextmenu: (e) => { e.preventDefault(); if (g.add) z.menu(e, [['Thêm kênh', () => z.browse()]]); } });
    const add = g.add ? el('button.ch.add', { type: 'button', tabIndex: -1, onclick: (e) => z.menu(e.currentTarget, [z.can('browse') ? ['Tìm kênh để vào', () => z.browse()] : null, z.can('create') ? ['Tạo kênh mới', () => z.createChannel()] : null, ['Tin nhắn mới', () => z.compose()]], 'Thêm kênh') }, el('span.sg', null, '+'), el('span.nm', null, 'Thêm kênh')) : null;
    s = { g, head, add, list: el('div.sl', { role: 'group' }), sig: null };
    s.node = el('div.sec', null, head, s.list);
    secs.set(g.id, s);
    return s;
  }
  const same = (now, want) => now.length === want.length && want.every((n, i) => now[i] === n);
  // Slack is still coming: what is shown was kept on this computer. Quiet, and nothing waits for it.
  const coming = el('p.coming', { role: 'status', hidden: true }, 'Đang nối Slack…');
  const fixed = {};
  /** Draws a part again only when what it shows changed. */
  const once = (k, sig, f) => { if (fixed[k] !== sig) { fixed[k] = sig; f(); } };
  function paintBar() {
    once('ws', K.team, () => wsName.replaceChildren(el('span', null, K.team || 'Slack'), glyph('caret', 16)));
    onlyB.setAttribute('aria-pressed', String(!!K.only));
    if (coming.hidden === !!K.stale) coming.hidden = !K.stale;
    if (!coming.isConnected) bar.querySelector('.bhead')?.after(coming);
    const ai = aiIndex(), q = x.plain(K.find || '');
    const groups = q ? [{ id: ':find', name: 'Kết quả', items: [...K.chats.values()].filter((c) => c.name && !c.gone && z.called(c).some((n) => x.plain(n).includes(q))).sort(z.recent).slice(0, 40) }] : sections();
    const nTh = K.threadsN || 0, nDr = z.draftCount();
    once('th', [nTh, !!K.threadsNew, x.ui.at.slack === 'threads'].join(), () => {
      z.fillIn(fixTh, el('span.sg', null, glyph('thread', 16)), el('span.nm', null, 'Threads'), nTh ? el('span.badge.red', null, String(nTh)) : null);
      fixTh.classList.toggle('un', !!nTh || !!K.threadsNew); fixTh.setAttribute('aria-current', x.ui.at.slack === 'threads' ? 'page' : 'false');
    });
    once('dr', [nDr, x.ui.at.slack === 'drafts'].join(), () => {
      z.fillIn(fixDr, el('span.sg', null, glyph('compose', 16)), el('span.nm', null, 'Drafts & đã hẹn giờ'), nDr ? el('span.cnt', null, String(nDr)) : null);
      fixDr.setAttribute('aria-current', x.ui.at.slack === 'drafts' ? 'page' : 'false');
    });
    const nodes = q ? [] : [z.atTop('bar-threads') ? fixTh : null, z.atTop('bar-drafts') ? fixDr : null].filter(Boolean), order = [];
    for (const g of groups) {
      const s = sectionOf(g), shut = !q && folded(g);
      s.g = g;
      let items = g.items;
      if (K.only) items = items.filter((c) => (c.unread && !c.muted) || c.n || K.cur === c.id);
      if (shut) items = items.filter((c) => K.cur === c.id || (c.unread && !c.muted));
      if (K.only && !items.length) continue;
      const hsig = g.name + ':' + shut;
      if (s.hsig !== hsig) {
        s.hsig = hsig;
        s.head.replaceChildren(el('span.car' + (shut ? '.shut' : ''), null, glyph('caret', 14)), el('span.nm', null, g.name));
        s.head.setAttribute('aria-expanded', String(!shut));
      }
      const kids = items.map((c) => rowOf(c, ai)), want = [...kids, shut || K.only ? null : s.add].filter(Boolean);
      if (!same([...s.list.children], want)) s.list.replaceChildren(...want);
      order.push(...items.map((c) => c.id));
      nodes.push(q ? s.list : s.node);
    }
    if (q) nodes.push(el('button.ch', { type: 'button', tabIndex: -1, onclick: () => z.search(K.find) }, el('span.sg', null, glyph('search', 15)), el('span.nm', null, 'Tìm "' + K.find + '" trong tin nhắn')));
    if (!same([...rowsBox.children], nodes)) rowsBox.replaceChildren(...nodes);
    z.order = order;
    if (!rowsBox.querySelector('[tabindex="0"]')) (rowsBox.querySelector('.ch[aria-current=page]') || rowsBox.querySelector('.ch,.sh'))?.setAttribute('tabindex', '0');
    pills();
  }
  // One stop for Tab in the whole list; the arrows move inside it.
  function rove(t) {
    if (!t.matches?.('.ch,.sh')) return;
    for (const o of rowsBox.querySelectorAll('[tabindex="0"]')) if (o !== t) o.tabIndex = -1;
    t.tabIndex = 0;
  }
  function rowKeys(e) {
    const all = [...rowsBox.querySelectorAll('.ch,.sh')], i = all.indexOf(document.activeElement);
    if (i < 0) return;
    const to = (j) => { e.preventDefault(); all[Math.max(0, Math.min(all.length - 1, j))]?.focus(); };
    if (e.key === 'ArrowDown') to(i + 1);
    else if (e.key === 'ArrowUp') { if (i === 0) { e.preventDefault(); filt.focus(); } else to(i - 1); }
    else if (e.key === 'Home') to(0);
    else if (e.key === 'End') to(all.length - 1);
    else if ((e.key === 'ArrowLeft' || e.key === 'ArrowRight') && all[i].matches('.sh') && (all[i].getAttribute('aria-expanded') === 'true') === (e.key === 'ArrowLeft')) { e.preventDefault(); all[i].click(); }
    else if ((e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10')) && all[i].dataset.c) { e.preventDefault(); z.chatMenu(K.chats.get(all[i].dataset.c), all[i]); }
  }
  let pilling = 0;
  function pills() {
    cancelAnimationFrame(pilling);
    pilling = requestAnimationFrame(() => {
      const men = [...rowsBox.querySelectorAll('.ch.men')], t = rowsBox.scrollTop, b = t + rowsBox.clientHeight;
      up.hidden = !men.some((m) => m.offsetTop + m.offsetHeight < t + 4);
      down.hidden = !men.some((m) => m.offsetTop > b - 4);
    });
  }
  function toMention(dir) {
    const men = [...rowsBox.querySelectorAll('.ch.men')], t = rowsBox.scrollTop, b = t + rowsBox.clientHeight;
    const m = dir < 0 ? men.filter((n) => n.offsetTop + n.offsetHeight < t + 4).at(-1) : men.find((n) => n.offsetTop > b - 4);
    m?.scrollIntoView({ block: 'center' });
    m?.focus({ preventScroll: true });
  }

  /** A handle that sizes a column, by mouse or by the arrow keys. */
  function grip(name, min, max, def, dir, label) {
    const key = 'dd-w-' + name, root = document.documentElement;
    const g = el('div.grip', { role: 'separator', tabIndex: 0, 'aria-orientation': 'vertical', 'aria-label': label, 'aria-valuemin': String(min), 'aria-valuemax': String(max) });
    const now = () => parseInt(getComputedStyle(root).getPropertyValue('--' + name), 10) || def;
    const set = (w) => { w = Math.max(min, Math.min(max, Math.round(w))); root.style.setProperty('--' + name, w + 'px'); localStorage.setItem(key, String(w)); g.setAttribute('aria-valuenow', String(w)); };
    g.addEventListener('pointerdown', (e) => {
      e.preventDefault(); g.setPointerCapture(e.pointerId);
      const x0 = e.clientX, w0 = now();
      g.onpointermove = (m) => set(w0 + dir * (m.clientX - x0));
      g.onpointerup = () => { g.onpointermove = null; };
    });
    g.addEventListener('keydown', (e) => { if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') { e.preventDefault(); set(now() + (e.key === 'ArrowRight' ? 16 : -16) * dir); } });
    set(Number(localStorage.getItem(key)) || def);
    return g;
  }
  bar.append(grip('bar', 220, 480, 336, 1, 'Độ rộng thanh bên'));

  // ---- keys, as in Slack ----
  const KEYS = [['Ctrl+K', 'Tới người hoặc kênh'], ['Ctrl+F', 'Tìm tin nhắn'], ['Alt+↑ / Alt+↓', 'Chat trước, chat sau'], ['Alt+← / Alt+→', 'Lùi lại, đi tới'], ['Alt+Shift+↑ / ↓', 'Chat chưa đọc trước, sau'], ['Esc', 'Đánh dấu đã đọc, hoặc đóng cột bên phải'],
    ['Ctrl+Shift+M', 'Activity'], ['Ctrl+Shift+T', 'Threads'], ['Ctrl+J', 'Ô soạn: nhắn Slack hoặc dặn trợ lý', 'ai'], ['Ctrl+Shift+J', 'Mở trợ lý', 'ai'], ['↑ trong ô soạn trống', 'Sửa tin vừa gửi'], ['Enter / Shift+Enter', 'Gửi / xuống dòng'], ['Ctrl+B, Ctrl+I, Ctrl+Shift+X', 'Đậm, nghiêng, gạch'], ['Ctrl+/', 'Danh sách phím tắt']];
  function keysHelp() {
    const d = el('dialog', { 'aria-label': 'Phím tắt' }, el('h2', null, 'Phím tắt'), el('dl.keys', null, KEYS.filter((r) => !r[2] || z.on()).map(([k, w]) => [el('dt', null, el('kbd', null, k)), el('dd', null, w)])),
      el('div.row', null, el('button.btn', { type: 'button', onclick: () => d.close() }, 'Đóng')));
    d.addEventListener('close', () => d.remove());
    document.body.append(d);
    d.showModal();
  }
  function step(dir, unread) {
    const all = z.order || [], i = all.indexOf(K.cur);
    for (let j = 1; j <= all.length; j++) {
      const id = all[(i + dir * j + all.length * 2) % all.length], c = K.chats.get(id);
      if (!unread || (c?.unread && !c.muted) || c?.n) return x.open('slack', id);
    }
  }
  addEventListener('keydown', (e) => {
    if (document.querySelector('dialog[open]') || e.defaultPrevented) return;
    const mod = e.ctrlKey || e.metaKey, k = e.key.toLowerCase();
    if (mod && !e.shiftKey && !e.altKey && k === 'k') { e.preventDefault(); find('jump'); }
    else if (mod && !e.shiftKey && !e.altKey && k === 'f' && K.on) { e.preventDefault(); find('all'); }
    else if (mod && e.shiftKey && k === 'm') { e.preventDefault(); x.open('slack', 'activity'); }
    else if (mod && e.shiftKey && k === 't') { e.preventDefault(); x.open('slack', 'threads'); }
    else if (mod && (e.key === '/' || e.code === 'Slash')) { e.preventDefault(); keysHelp(); }
    else if (mod && !e.shiftKey && !e.altKey && k === 'j' && z.on() && x.ui.tab === 'slack' && K.on && K.chats.has(K.cur)) {
      e.preventDefault();
      const th = K.side?.chat === K.cur && K.side.th && document.querySelector('.aside')?.contains(document.activeElement) ? K.side.th : '';
      z.aiToggle(K.cur, th);
    }
    else if (e.altKey && !mod && (e.key === 'ArrowUp' || e.key === 'ArrowDown') && K.on) { e.preventDefault(); step(e.key === 'ArrowDown' ? 1 : -1, e.shiftKey); }
    // Back and forward through the chats that were open, as in Slack. Not inside a box, where the keys move the text.
    else if (e.altKey && !mod && !e.shiftKey && (e.key === 'ArrowLeft' || e.key === 'ArrowRight') && x.ui.tab === 'slack' && !e.target.closest?.('input,textarea,select,[contenteditable]')) {
      e.preventDefault();
      if (e.key === 'ArrowLeft') history.back(); else history.forward();
    }
    else if (e.key === 'Escape' && x.ui.tab === 'slack' && K.on) {
      if (K.side) { K.side = null; x.draw(); document.querySelector('.mid .ta')?.focus(); }
      else if (K.chats.has(K.cur)) z.markRead(K.cur);
    }
  });

  Object.assign(z, { top, bar, paintBar, find, grip, keysHelp, searchBox: box });
};
