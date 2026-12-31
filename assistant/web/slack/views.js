'use strict';
/** Views in the middle: threads, DMs, activity, files, saved, drafts, search. */
slackView.views = (z) => {
  const { x, el, K, glyph } = z;
  const vs = {}, busy = new Set(), failed = {};
  /** Asks once for what a view shows; null means not asked yet, false that it failed. */
  function want(key, v, then = (r) => r) {
    if (K.v[key] == null && !z.can(v.what)) { K.v[key] = false; failed[key] = 'bản trợ lý trên máy chưa có phần này'; }
    if (K.v[key] == null && !busy.has(key)) {
      busy.add(key);
      z.ask(v).then((r) => { K.v[key] = then(r); delete failed[key]; }, (e) => { K.v[key] = false; failed[key] = e.message; }).finally(() => { busy.delete(key); x.draw(); });
    }
    return K.v[key];
  }
  const state = (key, has, empty) => K.v[key] === false ? el('p.empty', null, 'Chưa tải được: ' + (failed[key] || '')) : has == null ? el('p.empty', null, 'Đang mở…') : empty;
  /** A view is drawn again only when what it shows changed; the scroll and the focus stay. */
  function frame(name, sig, title, sub, tabs, body) {
    const v = vs[name] ||= (() => { const o = { head: el('header.vh'), body: el('div.vbody') }; o.node = el('section.view', { 'aria-label': title }, o.head, o.body); return o; })();
    if (v.sig === sig) return v.node;
    v.sig = sig;
    const had = v.node.contains(document.activeElement) ? document.activeElement.dataset.k : null, top = v.body.scrollTop;
    z.fillIn(v.head, el('button.back', { type: 'button', 'aria-label': 'Quay lại', onclick: () => x.open('slack', null) }, glyph('back', 20)), el('div.vt', null, el('h1', null, title), sub ? el('p.dim', null, sub) : null), tabs ? el('div.tabs', { role: 'tablist' }, tabs) : null);
    z.fillIn(v.body, body());
    v.body.scrollTop = top;
    if (had) [...v.node.querySelectorAll('[data-k]')].find((n) => n.dataset.k === had)?.focus();
    return v.node;
  }
  const tabsOf = (list, cur, set) => list.map(([k, w]) => el('button', { type: 'button', role: 'tab', 'data-k': 'vt:' + k, 'aria-selected': String(cur === k), tabIndex: cur === k ? 0 : -1, onclick: () => { set(k); x.draw(); },
    onkeydown: (e) => { if (e.key === 'ArrowRight' || e.key === 'ArrowLeft') { const b = [...e.target.parentNode.children], n = b[(b.indexOf(e.target) + (e.key === 'ArrowRight' ? 1 : b.length - 1)) % b.length]; n.focus(); n.click(); } } }, w));
  /** The chat's name with Slack's own sign in front of it. */
  const chatTag = (id) => { const c = K.chats.get(id); return c?.kind === 'private' ? el('span.tag', null, glyph('lock', 12), c.name) : c ? z.title(c) : 'kênh khác'; };
  const chatName = (id) => { const c = K.chats.get(id); return c ? z.title(c) : 'kênh khác'; };
  const when = (ts) => { const t = z.num(ts); return x.day(t) === x.day(Date.now()) ? x.clock(t) : new Date(t).toLocaleDateString('vi-VN', { day: 'numeric', month: 'numeric' }) + ' ' + x.clock(t); };
  const sigOf = (v) => (z.on() ? 'a' : 'p') + JSON.stringify(v ?? null).length + ':' + JSON.stringify(v ?? null).slice(0, 4000);
  const card = (chat, m, kids) => el('div.vcard', null, el('div.lab', null, chatTag(chat), ' · ', when(m.ts)), z.message(chat, m, false, true), kids);
  const openIn = (chat, ts, thread) => () => z.jumpTo(chat, ts, thread || '');

  const V = {
    threads() {
      const r = want('threads', { what: 'threads' }), items = r?.items;
      return frame('threads', sigOf(items) + K.lack.size, 'Threads', 'Những thread bạn có tham gia, mới nhất ở trên', null, () => items?.length ? items.map((t) => card(t.chat, t.root, [
        t.last && t.last.ts !== t.root.ts ? el('div.vlast', null, z.message(t.chat, t.last, false, true)) : null,
        el('div.row', null, t.unread ? el('span.badge.red', null, t.unread + ' mới') : null, el('button.link', { type: 'button', onclick: () => { x.open('slack', t.chat); z.openThread(t.chat, t.root.ts); } }, 'Mở thread'))])) : state('threads', items, el('p.empty', null, 'Chưa có thread nào.')));
    },
    dms() {
      const all = [...K.chats.values()].filter((c) => (c.kind === 'dm' || c.kind === 'group') && c.name && !c.gone).sort(z.recent).slice(0, 200);
      return frame('dms', all.map((c) => [c.id, c.last, c.unread, K.pres[c.user]?.on].join()).join(';'), 'Tin nhắn riêng', '', null, () => el('div.vlist', null, all.map((c) => el('button.vrow' + (c.unread && !c.muted ? '.un' : ''), { type: 'button', 'data-k': 'dm:' + c.id, onclick: () => x.open('slack', c.id) },
        c.kind === 'dm' ? el('span.pf', null, z.face(c.user, c.name), c.bot ? null : el('i.pd' + (K.pres[c.user]?.on ? '.on' : ''))) : el('span.sg', null, '👥'), el('span.nm', null, c.name), el('span.dim', null, c.last ? when(c.last) : ''), c.n && !c.muted ? el('span.badge.red', null, String(c.n)) : null))));
    },
    activity() {
      const items = want('activity', { what: 'activity' }, (r) => r.items || []), tab = K.v.actTab || 'all';
      const KIND = { mention: 'Nhắc tên bạn', reply: 'Trả lời trong thread', react: 'Thả emoji vào tin của bạn', app: 'Từ app' };
      const list = (items || []).filter((a) => tab === 'all' || a.kind === tab);
      return frame('activity', sigOf(list) + tab, 'Activity', '', tabsOf([['all', 'Tất cả'], ['mention', 'Nhắc tên'], ['reply', 'Thread'], ['react', 'Reactions']], tab, (k) => { K.v.actTab = k; }),
        () => list.length ? el('div.vlist', null, list.map((a, i) => el('button.act' + (a.unread ? '.un' : ''), { type: 'button', 'data-k': 'a:' + i, onclick: () => { a.unread = false; openIn(a.chat, a.m.ts, a.m.thread)(); } },
          el('span.ak', null, a.kind === 'react' ? z.icon(String(a.emoji || 'heart').replace(/:/g, '')) : a.kind === 'reply' ? glyph('thread', 16) : '@'),
          el('span.ab', null, el('span.lab', null, (a.kind === 'react' && a.who ? a.who + ' · ' : '') + (KIND[a.kind] || '') + ' · ', chatTag(a.chat), ' · ' + when(a.at || a.m.ts)),
            el('b', null, a.m.who || ''), el('span.ax', null, z.flat(a.m.text).slice(0, 220)))))) : state('activity', items, el('p.empty', null, 'Chưa có gì mới.')));
    },
    files() {
      const r = want('files', { what: 'files', chat: '', cursor: '' });
      return frame('files', sigOf(r?.items), 'Files', 'File trong các kênh và chat của bạn', null, () => r?.items?.length ? [fileList(r.items), more('files', r, { what: 'files', chat: '' })] : state('files', r, el('p.empty', null, 'Chưa có file nào.')));
    },
    saved() {
      const items = want('saved', { what: 'saved' }, (r) => r.items || []), tab = K.v.saveTab || 'open';
      const list = (items || []).filter((s) => !!s.done === (tab === 'done'));
      const mark = (s, what, on) => async () => { if (await z.tried(() => z.ask({ what, chat: s.chat, ts: s.m.ts, on }))) { K.v.saved = null; x.draw(); } };
      return frame('saved', sigOf(list) + tab, 'Lưu lại', '', tabsOf([['open', 'Đang làm'], ['done', 'Đã xong']], tab, (k) => { K.v.saveTab = k; }),
        () => list.length ? list.map((s) => card(s.chat, s.m, el('div.row', null, s.due ? el('span.dim', null, 'Hạn ' + when(s.due)) : null,
          z.can('save_done') ? el('button.btn', { type: 'button', onclick: mark(s, 'save_done', !s.done) }, s.done ? 'Chưa xong' : 'Xong') : null,
          el('button.btn', { type: 'button', onclick: mark(s, 'save', false) }, 'Bỏ lưu'), el('button.link', { type: 'button', onclick: openIn(s.chat, s.m.ts, s.m.thread) }, 'Mở')))) : state('saved', items, el('p.empty', null, tab === 'done' ? 'Chưa có tin nào đã xong.' : 'Bấm 🔖 trên một tin để lưu lại ở đây.')));
    },
    drafts() {
      const d = Object.entries(z.drafts()).filter(([, v]) => v?.text?.trim()).sort((a, b) => b[1].at - a[1].at), r = want('scheduled', { what: 'scheduled' }, (o) => o.items || []);
      const chatOf = (k) => k.split(':')[1];
      return frame('drafts', sigOf([d, r]), 'Drafts & đã hẹn giờ', '', null, () => [
        el('div.sect', null, el('span', null, 'Bản nháp'), el('span', null, String(d.length))),
        d.length ? d.map(([k, v]) => el('div.vcard', null, el('div.lab', null, chatTag(chatOf(k)), k.startsWith('th:') ? ' · trong thread' : '', ' · ', new Date(v.at).toLocaleString('vi-VN')), el('div.txt', null, v.text.slice(0, 400)),
          el('div.row', null, el('button.link', { type: 'button', onclick: () => { x.open('slack', chatOf(k)); if (k.startsWith('th:')) z.openThread(chatOf(k), k.split(':')[2]); } }, 'Viết tiếp'), el('button.link.bad', { type: 'button', onclick: () => z.dropDraft(k) }, 'Xoá nháp')))) : el('p.empty', null, 'Không có bản nháp nào.'),
        z.can('scheduled') ? [el('div.sect', null, el('span', null, 'Đã hẹn giờ'), el('span', null, String(r?.length || ''))), r?.length ? r.map((s) => el('div.vcard', null, el('div.lab', null, chatTag(s.chat), ' · gửi lúc ', new Date(z.num(s.at)).toLocaleString('vi-VN')), el('div.txt', null, s.text),
          el('div.row', null, el('button.link.bad', { type: 'button', onclick: async () => { if (await x.sure('Thôi hẹn tin này?', s.text.slice(0, 200), 'Thôi hẹn', true) && await z.tried(() => z.ask({ what: 'unschedule', chat: s.chat, id: s.id }))) { K.v.scheduled = null; x.draw(); } } }, 'Thôi hẹn'))))
          : state('scheduled', r, el('p.empty', null, 'Không có tin nào đang hẹn giờ.'))] : null]);
    },
    search() {
      const q = K.v.q || '', tab = K.v.stab || 'msgs', sort = K.v.sort || 'timestamp', page = K.v.page || 1;
      const words = x.plain(q.replace(/\b(from|in|before|after|on|during|has|is):\S*/g, '').trim());
      const msgs = tab === 'msgs' ? want('hits', { what: 'search', text: q, sort, page }) : null, files = tab === 'files' ? want('fhits', { what: 'find_files', text: q, page }) : null;
      const people = tab === 'people' && words ? [...K.people.values()].filter((p) => !p.gone && x.plain(p.name + ' ' + p.real).includes(words)).slice(0, 60) : [];
      const chats = tab === 'chats' && words ? [...K.chats.values()].filter((c) => c.name && (c.kind === 'channel' || c.kind === 'private') && x.plain(c.name + ' ' + (c.topic || '')).includes(words)).slice(0, 60) : [];
      const set = (k, v) => () => { K.v[k] = v; K.v.page = k === 'page' ? v : 1; K.v.hits = null; K.v.fhits = null; x.draw(); };
      const pages = (r) => r?.pages > 1 ? el('div.row.pages', null, page > 1 ? el('button.btn', { type: 'button', onclick: set('page', page - 1) }, '‹ Trang trước') : null, el('span.dim', null, `Trang ${page}/${r.pages}`), page < r.pages ? el('button.btn', { type: 'button', onclick: set('page', page + 1) }, 'Trang sau ›') : null) : null;
      const tabs = tabsOf([['msgs', 'Tin nhắn'], z.can('find_files') ? ['files', 'Files'] : null, ['people', 'Người'], ['chats', 'Kênh']].filter(Boolean), tab, (k) => { K.v.stab = k; });
      return frame('search', sigOf([q, tab, sort, page, msgs?.items, files?.items, people.length, chats.length]), 'Tìm: ' + q, 'Viết được from:@tên, in:#kênh, before:2026-12-01, after:…', tabs, () => {
        if (tab === 'msgs') return [el('div.row', null, el('span.dim', null, msgs?.total != null ? msgs.total + ' kết quả' : ''), el('span.grow'), el('button.link', { type: 'button', onclick: set('sort', sort === 'timestamp' ? 'score' : 'timestamp') }, sort === 'timestamp' ? 'Đang xếp: mới nhất' : 'Đang xếp: hợp nhất')),
          msgs?.items?.length ? msgs.items.map((m) => card(m.chat, m, K.chats.has(m.chat) ? el('button.link', { type: 'button', onclick: openIn(m.chat, m.ts, m.thread) }, 'Mở trong chat') : null)) : state('hits', msgs, el('p.empty', null, 'Không thấy tin nào.')), pages(msgs)];
        if (tab === 'files') return files?.items?.length ? [fileList(files.items), pages(files)] : state('fhits', files, el('p.empty', null, 'Không thấy file nào.'));
        if (tab === 'people') return people.length ? el('div.vlist', null, people.map((p) => el('button.vrow', { type: 'button', onclick: () => z.person(p.id) }, z.face(p.id, p.name), el('span.nm', null, p.name), el('span.dim', null, p.real !== p.name ? p.real : '')))) : el('p.empty', null, 'Không thấy ai.');
        return chats.length ? el('div.vlist', null, chats.map((c) => el('button.vrow', { type: 'button', onclick: () => x.open('slack', c.id) }, el('span.sg', null, c.kind === 'private' ? glyph('lock', 14) : '#'), el('span.nm', null, c.name), el('span.dim', null, z.flat(c.topic || '').slice(0, 80))))) : el('p.empty', null, 'Không thấy kênh nào. Kênh bạn chưa vào: bấm + rồi "Tìm kênh để vào".');
      });
    },
  };
  function fileList(items) {
    return el('div.vlist', null, items.map((f) => el('button.vrow.frow', { type: 'button', onclick: () => /^image\//.test(f.kind || f.type || '') && (f.thumb || f.url) ? z.viewer(f.chat, { ...f, type: f.kind || f.type, thumb: f.thumb || f.url })
      : z.canDoc(f) ? z.doc(f.chat, f, items) : z.save(f) },
      f.thumb ? z.picture(f.thumb, '', 'img.ft') : el('span.fi', null, (f.name.split('.').pop() || 'file').slice(0, 4).toUpperCase()),
      el('span.ab', null, el('b', null, f.name), el('span.dim', null, [K.people.get(f.user)?.name, f.chat ? chatTag(f.chat) : '', f.ts ? when(f.ts) : '', f.size ? z.size(f.size) : ''].filter(Boolean).flatMap((n, i) => i ? [' · ', n] : [n]))))));
  }
  function more(key, r, v) {
    if (!r?.next) return null;
    return el('button.btn', { type: 'button', onclick: async () => { const n = await z.tried(() => z.ask({ ...v, cursor: r.next })); if (n) { K.v[key] = { items: [...r.items, ...(n.items || [])], next: n.next }; x.draw(); } } }, 'Xem thêm');
  }
  /** A new search, with the words kept as they were typed. */
  function search(text) {
    Object.assign(K.v, { q: text, page: 1, hits: null, fhits: null, stab: 'msgs' });
    x.open('slack', 'search');
  }
  let seen = '';
  function paintView(at, mid) {
    // Entering a view again asks again for what it shows.
    if (seen !== at) { seen = at; for (const k of { threads: ['threads'], activity: ['activity'], files: ['files'], saved: ['saved'], drafts: ['scheduled'] }[at] || []) K.v[k] = null; }
    const node = V[at]();
    if (mid.firstChild !== node) {
      const o = mid.firstChild?.pane;
      if (o?.body.clientHeight) { o.end = o.body.scrollHeight - o.body.scrollTop - o.body.clientHeight < 60; o.at = o.body.scrollTop; o.held = z.takePlace(o.body); }
      mid.replaceChildren(node);
    }
  }
  const isView = (at) => !!V[at];

  Object.assign(z, { want, state, tabsOf, fileList, more, search, paintView, isView, chatName, when, sigOf, card });
};


/** The right side (details, the assistant for one chat), the tabs of a chat, the dialogs, and the sign-in screen. */
slackView.more = (z) => {
  const { x, el, K, glyph, ib } = z;
  const kept = {};
  /** A pane on the right with its own close; drawn again only when what it shows changed. */
  function side(name, sig, title, sub, tabs, body, foot) {
    const v = kept[name] ||= (() => { const o = { head: el('div.ah'), body: el('div.abody') }; o.node = el('section.aside-in', { 'aria-label': title }, o.head, o.body, foot || null); return o; })();
    if (v.sig === sig) return v.node;
    if (v.body.contains(document.activeElement) && document.activeElement.matches('input,textarea')) return v.node;
    v.sig = sig;
    const top = v.body.scrollTop, had = v.node.contains(document.activeElement) ? document.activeElement.dataset.k : null;
    z.fillIn(v.head, el('div', null, el('h2', null, title), sub ? el('p.dim', null, sub) : null), ib('close', 'Đóng', () => { K.side = null; x.draw(); }), tabs ? el('div.tabs', { role: 'tablist' }, tabs) : null);
    z.fillIn(v.body, body());
    v.body.scrollTop = top;
    if (had) [...v.node.querySelectorAll('[data-k]')].find((n) => n.dataset.k === had)?.focus();
    return v.node;
  }

  // ---- details: about, members, pins ----
  function details(c, which) {
    const tabs = z.tabsOf([['about', 'Giới thiệu'], c.kind !== 'dm' && z.can('members') ? ['members', 'Thành viên'] : null, z.can('pins') ? ['pins', 'Pins'] : null].filter(Boolean), which, (k) => { K.side = { chat: c.id, info: k }; });
    if (which === 'members') {
      const r = z.want('members:' + c.id, { what: 'members', chat: c.id, cursor: '' });
      z.present(r?.items || []);
      // Once its members are known, a group is named by them.
      if (c.kind === 'group' && r?.items?.length) { const n = z.groupName(c); if (n !== c.name) { c.name = n; setTimeout(() => x.draw(), 0); } }
      return side('info:' + c.id, z.sigOf([which, r?.items, (r?.items || []).map((u) => K.pres[u]?.on)]), z.title(c), (c.members || r?.items?.length || '') + ' thành viên', tabs, () => [
        z.can('invite') && c.kind !== 'dm' ? el('button.btn', { type: 'button', onclick: () => invite(c) }, '+ Thêm người') : null,
        r?.items?.length ? el('div.vlist', null, r.items.map((u) => { const p = K.people.get(u); return el('button.vrow', { type: 'button', onclick: () => z.person(u) }, el('span.pf', null, z.face(u, p?.name), el('i.pd' + (K.pres[u]?.on ? '.on' : ''))), el('span.nm', null, p?.name || u), el('span.dim', null, p?.real !== p?.name ? p?.real || '' : '')); }), z.more('members:' + c.id, r, { what: 'members', chat: c.id }))
          : z.state('members:' + c.id, r, el('p.empty', null, 'Chưa thấy ai.'))]);
    }
    if (which === 'pins') {
      const r = z.want('pins:' + c.id, { what: 'pins', chat: c.id });
      return side('info:' + c.id, z.sigOf([which, r?.items]), z.title(c), 'Tin đã ghim', tabs, () => r?.items?.length ? r.items.map((m) => z.card(c.id, m, el('button.link', { type: 'button', onclick: () => z.jumpTo(c.id, m.ts, m.thread) }, 'Tới tin này'))) : z.state('pins:' + c.id, r, el('p.empty', null, 'Chưa ghim tin nào.')));
    }
    const r = c.kind === 'dm' ? null : z.want('info:' + c.id, { what: 'info', chat: c.id }), p = K.people.get(c.user), pr = K.pres[c.user] || {};
    const row = (label, v) => v ? el('div.drow', null, el('div.lab', null, label), el('div.txt', null, v)) : null;
    const act = (w, f, bad) => el('button.btn' + (bad ? '.bad' : ''), { type: 'button', onclick: f }, w);
    return side('info:' + c.id, z.sigOf([which, r, c.topic, c.star, c.muted, pr]), z.title(c), c.kind === 'dm' ? p?.real || '' : r?.private ? 'Kênh riêng' : 'Kênh', tabs, () => [
      c.kind === 'dm' ? [el('div.prof', null, z.face(c.user, c.name), el('div', null, el('b', null, p?.real || c.name), el('p.dim', null, pr.on ? '● Đang hoạt động' : '○ Vắng mặt'))), pr.text ? row('Trạng thái', pr.text) : null, act('Xem hồ sơ', () => z.person(c.user)), z.who?.(z.called(c))]
        : [row('Chủ đề', r?.topic ? z.inline(r.topic) : c.topic ? z.inline(c.topic) : 'Chưa có'), row('Mô tả', r?.purpose ? z.inline(r.purpose) : c.purpose ? z.inline(c.purpose) : ''),
          row('Người tạo', r?.creator ? (K.people.get(r.creator)?.name || r.creator) + (r.created ? ', ngày ' + new Date(r.created * 1000).toLocaleDateString('vi-VN') : '') : ''), r?.archived ? row('Tình trạng', 'Đã lưu trữ') : null],
      el('div.row', null, z.can('star') ? act(c.star ? 'Bỏ gắn sao' : 'Gắn sao', () => z.star(c)) : null, z.can('mute') ? act(c.muted ? 'Bật lại thông báo' : 'Tắt thông báo', () => z.mute(c)) : null,
        z.can('link') ? act('Chép link', () => z.copyLink(c.id)) : null,
        c.kind !== 'dm' && z.can('topic') ? act('Đổi chủ đề', () => edit(c, 'topic', 'Chủ đề', r?.topic || c.topic || '')) : null,
        c.kind !== 'dm' && c.kind !== 'group' && z.can('rename') ? act('Đổi tên', () => edit(c, 'rename', 'Tên kênh', c.name)) : null,
        (c.kind === 'channel' || c.kind === 'private') && z.can('leave_chat') ? act('Rời kênh', () => z.leave(c), true) : null,
        (c.kind === 'channel' || c.kind === 'private') && z.can('archive') ? act('Lưu trữ kênh', () => archive(c), true) : null)]);
  }
  async function edit(c, what, label, now) {
    const box = el('input', { value: z.plain(now), maxLength: what === 'rename' ? 80 : 250 });
    if (!await x.dialog(label, x.field(label, box), 'Lưu')) return;
    const text = box.value.trim();
    if (await z.tried(() => z.ask({ what, chat: c.id, text, name: text }))) { if (what === 'topic') c.topic = text; else c.name = text; delete K.v['info:' + c.id]; x.draw(); }
  }
  async function archive(c) {
    if (!await x.sure('Lưu trữ ' + z.title(c) + '?', 'Không ai nhắn thêm được vào kênh này. Muốn mở lại thì phải vào Slack.', 'Lưu trữ', true)) return;
    if (await z.tried(() => z.ask({ what: 'archive', chat: c.id }))) { K.side = null; x.open('slack', null); z.load(); }
  }
  async function invite(c) {
    const pick = await people('Thêm người vào ' + z.title(c), 'Thêm');
    if (pick?.length && await z.tried(() => z.ask({ what: 'invite', chat: c.id, users: pick.map((p) => p.id) }))) { delete K.v['members:' + c.id]; x.toast('Đã thêm ' + pick.length + ' người'); x.draw(); }
  }
  /** Picks people by name; returns them, or null. */
  async function people(title, ok, chans) {
    const chosen = [], chips = el('div.chips'), list = el('div.vlist.pick'), why = el('p.say.bad', { role: 'alert' });
    const box = el('input', { placeholder: chans ? 'Tên người hoặc #kênh' : 'Tên người', autocomplete: 'off' });
    const paint = () => {
      chips.replaceChildren(...chosen.map((p, i) => el('button.chip', { type: 'button', 'aria-label': 'Bỏ ' + p.name, onclick: () => { chosen.splice(i, 1); paint(); box.focus(); } }, p.name + ' ×')));
      const q = x.plain(box.value.trim().replace(/^[@#]/, ''));
      const ps = q ? [...K.people.values()].filter((p) => !p.gone && p.id !== K.me && !chosen.includes(p) && x.plain(p.name + ' ' + p.real).includes(q)).slice(0, 8) : [];
      const cs = chans && q && !chosen.length ? [...K.chats.values()].filter((c) => (c.kind === 'channel' || c.kind === 'private') && x.plain(c.name).includes(q)).slice(0, 5) : [];
      list.replaceChildren(...ps.map((p) => el('button.vrow', { type: 'button', onclick: () => { chosen.push(p); box.value = ''; paint(); box.focus(); } }, z.face(p.id, p.name), el('span.nm', null, p.name), el('span.dim', null, p.real !== p.name ? p.real : ''))),
        ...cs.map((c) => el('button.vrow', { type: 'button', onclick: () => { box.closest('dialog').close('no'); x.open('slack', c.id); } }, el('span.sg', null, '#'), el('span.nm', null, c.name))));
    };
    box.addEventListener('input', paint);
    const d = await x.dialog(title, [x.field('Tới', box), chips, list, why], ok, false, () => { why.textContent = chosen.length ? '' : 'Chọn ít nhất một người.'; return !why.textContent; });
    return d ? chosen : null;
  }
  async function compose() {
    const pick = await people('Tin nhắn mới', 'Mở chat', true);
    if (!pick?.length) return;
    if (pick.length === 1) return z.dmWith(pick[0].id);
    const r = await z.tried(() => z.ask({ what: 'group', users: pick.map((p) => p.id) }));
    if (r) { if (!K.chats.has(r.chat)) await z.load(); x.open('slack', r.chat); }
  }
  async function createChannel() {
    const name = el('input', { maxLength: 80, placeholder: 'vd: du-an-moi', autocomplete: 'off' }), priv = el('input', { type: 'checkbox' }), why = el('p.say.bad', { role: 'alert' });
    const clean = () => name.value.trim().toLowerCase().replace(/\s+/g, '-');
    if (!await x.dialog('Tạo kênh', [x.field('Tên kênh', name), el('label.tick', null, priv, 'Kênh riêng: chỉ người được mời mới thấy'), why], 'Tạo', false, () => { why.textContent = /^[a-z0-9][a-z0-9._-]{0,79}$/.test(clean()) ? '' : 'Tên chỉ có chữ thường không dấu, số và dấu gạch.'; return !why.textContent; })) return;
    const r = await z.tried(() => z.ask({ what: 'create', name: clean(), private: priv.checked }));
    if (r) { await z.load(); x.open('slack', r.chat); }
  }
  async function browse() {
    const box = el('input', { type: 'search', placeholder: 'Tìm kênh theo tên', 'aria-label': 'Tìm kênh', autocomplete: 'off' }), list = el('div.vlist.pick', { 'aria-live': 'polite' });
    let wait = 0;
    const shut = () => box.closest('dialog')?.close('no');
    const fill = async () => {
      const r = await z.quiet({ what: 'browse', q: box.value.trim(), cursor: '' });
      if (!r?.items?.length) return list.replaceChildren(el('p.empty', null, r ? 'Không thấy kênh nào.' : 'Chưa tìm được.'));
      list.replaceChildren(...r.items.map((c) => el('div.vrow', null, el('span.sg', null, '#'), el('span.ab', null, el('b', null, c.name), el('span.dim', null, `${c.members || 0} thành viên`, c.topic ? ' · ' + z.flat(c.topic).slice(0, 80) : '')),
        c.in ? el('button.btn', { type: 'button', onclick: () => { shut(); x.open('slack', c.id); } }, 'Mở')
          : el('button.btn.go', { type: 'button', onclick: async () => { if (await z.tried(() => z.ask({ what: 'join', chat: c.id }))) { shut(); await z.load(); x.open('slack', c.id); } } }, 'Vào kênh'))));
    };
    box.addEventListener('input', () => { clearTimeout(wait); wait = setTimeout(fill, 300); });
    fill();
    await x.dialog('Tìm kênh để vào', [box, list], 'Xong');
  }
  async function setStatus() {
    let emoji = K.status.emoji || '';
    const face = el('button.btn', { type: 'button', 'aria-label': 'Chọn emoji', onclick: () => z.emojis((n) => { emoji = ':' + n + ':'; face.replaceChildren(z.icon(n)); }) }, emoji ? z.icon(emoji.replace(/:/g, '')) : '🙂');
    const text = el('input', { value: K.status.text || '', maxLength: 100, placeholder: 'Bạn đang làm gì?' });
    const until = el('select', null, [['0', 'Không tự xoá'], ['30', '30 phút'], ['60', '1 giờ'], ['240', '4 giờ'], ['today', 'Hết hôm nay'], ['week', 'Hết tuần này']].map(([v, w]) => el('option', { value: v }, w)));
    const preset = (e, n, w, u) => el('button.btn', { type: 'button', onclick: () => { emoji = ':' + n + ':'; face.replaceChildren(z.icon(n)); text.value = w; until.value = u; } }, e + ' ' + w);
    const d = await x.dialog('Đặt trạng thái', [el('div.row', null, face, text), el('div.row', null, preset('📅', 'calendar', 'Đang họp', '60'), preset('🚌', 'bus', 'Đang di chuyển', '30'), preset('🤒', 'face_with_thermometer', 'Nghỉ ốm', 'today'), preset('🌴', 'palm_tree', 'Nghỉ phép', 'week')),
      x.field('Tự xoá sau', until), el('button.link.bad', { type: 'button', onclick: () => { emoji = ''; text.value = ''; until.value = '0'; } }, 'Xoá trạng thái')], 'Lưu');
    if (!d) return;
    const end = new Date(), u = until.value;
    if (u === 'today') end.setHours(23, 59, 0, 0); else if (u === 'week') { end.setDate(end.getDate() + (7 - end.getDay()) % 7); end.setHours(23, 59, 0, 0); } else end.setTime(Date.now() + Number(u) * 60000);
    const v = { text: text.value.trim(), emoji: text.value.trim() || emoji ? emoji : '', until: u === '0' ? 0 : Math.round(+end / 1000) };
    if (await z.tried(() => z.ask({ what: 'status', ...v }))) { Object.assign(K.status, { text: v.text, emoji: v.emoji }); x.draw(); }
  }
  // ---- the assistant in the settings: the one place that tells of it while it is closed ----
  const MISSING = 'Chưa thấy Claude Code trên máy', SIGNED_OUT = 'Claude Code chưa đăng nhập';
  function aidePanel() {
    const k = x.claude?.();
    if (!k) return null;
    const hid = 'ap' + Math.random().toString(36).slice(2);
    const box = el('section.aide', { 'aria-labelledby': hid });
    const btn = (w, f, go) => el('button.btn' + (go ? '.go' : ''), { type: 'button', onclick: f }, w);
    const step = (done, w, now) => el('li' + (done ? '.done' : ''), null, el('span.stm', { 'aria-hidden': 'true' }, done ? '✓' : '○'), el('span', null, w, el('span.dim', null, ' · ' + now)));
    function paint() {
      // Forgotten once it has been on the page and is gone from it.
      if (box.isConnected) box.dataset.was = '1'; else if (box.dataset.was) { k.painters.delete(paint); return; }
      const g = k.state(), st = g.state, had = box.contains(document.activeElement) ? [...box.querySelectorAll('button')].indexOf(document.activeElement) : -1;
      const use = st === 'ready' || st === 'off' || st === 'lost'
        ? el('button.flip', { type: 'button', role: 'switch', 'aria-checked': String(st !== 'off'), onclick: () => k.use(st === 'off') }, el('span', null, 'Dùng trợ lý'), el('i')) : null;
      const missing = g.why === MISSING, out = g.why === SIGNED_OUT;
      z.fillIn(box, el('h3', { id: hid }, 'Trợ lý'),
        st === 'ready' ? el('p', null, 'Đã kết nối Claude bằng tài khoản của bạn.')
          : st === 'off' ? el('p', null, 'Trợ lý đang tắt. Bật lại thì mọi thứ còn nguyên.')
          : st === 'lost' ? el('p', null, 'Claude mất kết nối, trợ lý đang nghỉ. Việc và tin mới vẫn được giữ lại.')
          : [el('p', null, 'Kết nối Claude để có trợ lý: đọc Slack giúp bạn, soạn sẵn câu trả lời, làm việc trên máy tính khi bạn giao. Không kết nối thì RSP chỉ là Slack.'),
            el('ol.steps', null,
              step(!missing && !!st, 'Claude Code trên máy này', missing || !st ? 'chưa có' : 'đã có'),
              step(false, 'Đăng nhập bằng tài khoản Claude của bạn', out ? 'chưa đăng nhập' : missing ? 'sau bước 1' : 'chưa xong')),
            g.why && !missing && !out ? el('p.dim', null, g.why) : null],
        use,
        st === 'ready' || st === 'off' ? null : el('div.row', null, btn(st === 'lost' ? 'Kết nối lại' : 'Kết nối Claude', () => k.signin(), true), btn('Kiểm tra lại', () => k.look()), el('button.link', { type: 'button', onclick: () => document.querySelector('.pnav [id$="bbrains"]')?.click() }, 'Dùng AI khác…')),
        el('p.say', { role: 'status' }, k.say || ''));
      if (had >= 0) box.querySelectorAll('button')[had]?.focus();
    }
    k.painters.add(paint);
    paint();
    return box;
  }
  async function settings(focus) {
    const now = z.theme(), group = 'th' + Math.random().toString(36).slice(2);
    const opt = (v, w) => el('label.tick', null, el('input', { type: 'radio', name: group, value: v, checked: now === v }), w);
    const fmt = el('input', { type: 'checkbox', checked: localStorage.getItem('dd-fmt') !== '0' });
    // The look part, when it is there, has its own section "Giao diện"; the news part a button for what changed.
    const k = x.claude?.();
    if (k) k.say = '';
    const look = x.look?.()?.panel?.() || null, past = x.news?.()?.history?.() || null, aide = aidePanel();
    fmt.addEventListener('change', () => { if (fmt.checked !== (localStorage.getItem('dd-fmt') !== '0')) z.toggleFmt(); });
    // What is kept on this computer so chats and pictures open at once, and a way to let it go.
    const kept = el('span', null, 'Bộ nhớ đệm: …');
    const showKept = () => z.quiet({ what: 'cache_info' }).then((r) => { kept.textContent = 'Bộ nhớ đệm: ' + (r ? Math.round(r.bytes / 1048576) + ' MB' : 'không rõ'); });
    const cache = z.can('cache_info') ? el('fieldset.pickrepo', null, el('legend', null, 'Bộ nhớ đệm'),
      el('div.row', null, kept, el('button.btn', { type: 'button', onclick: async () => { if (await z.tried(() => z.ask({ what: 'cache_clear' }))) { z.dropPics(); x.toast('Đã xoá bộ nhớ đệm'); showKept(); } } }, 'Xoá')),
      el('p.dim', null, 'Tin, ảnh và file đã xem được giữ trên máy này để mở nhanh. Thôi nối Slack thì chúng bị xoá.')) : null;
    if (cache) showKept();
    const ask = !window.RSP?.ask && 'Notification' in window && Notification.permission === 'default' ? el('button.btn', { type: 'button', onclick: () => Notification.requestPermission() }, 'Bật thông báo của trình duyệt') : null;
    const forget = x.forget ? el('button.link.bad', { type: 'button', onclick: () => x.forget() }, 'Quên trình duyệt này') : null;
    // Each part has its own page; what is chosen counts at once.
    const parts = [
      ['look', 'Giao diện', [look || el('fieldset.pickrepo', { onchange: (e) => z.setTheme(e.target.value) }, el('legend', null, 'Giao diện'), opt('dark', 'Tối'), opt('light', 'Sáng'), opt('system', 'Theo máy'))]],
      ['rail', 'Thanh mục', [z.railPanel()]],
      ['write', 'Tin nhắn', [el('fieldset.pickrepo', null, el('legend', null, 'Ô soạn tin'), el('label.tick', null, fmt, 'Hiện thanh định dạng trong ô soạn tin')), cache]],
      aide ? ['aide', z.on() ? 'Trợ lý' : 'Kết nối trợ lý', [aide]] : null,
      ...(x.parts?.() || []).filter((p) => p.panel && (p.always || z.on())).map((p) => [p.id, p.name, [p.panel()]]),
      ask || past || forget ? ['app', 'Ứng dụng', [ask, past, forget]] : null,
    ].filter(Boolean);
    const pages = parts.map(([k, , kids]) => el('div.ppage', { role: 'tabpanel', id: group + k, 'aria-labelledby': group + 'b' + k }, kids));
    const pick = (k) => parts.forEach(([p], i) => { const on = p === k; pages[i].hidden = !on; tabs[i].setAttribute('aria-selected', String(on)); tabs[i].tabIndex = on ? 0 : -1; });
    const tabs = parts.map(([k, w]) => el('button', { type: 'button', role: 'tab', id: group + 'b' + k, 'aria-controls': group + k, onclick: () => pick(k),
      onkeydown: (e) => { const d = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[e.key]; if (!d) return; e.preventDefault(); const n = (tabs.indexOf(e.currentTarget) + d + tabs.length) % tabs.length; pick(parts[n][0]); tabs[n].focus(); } }, w));
    pick(parts.some((p) => p[0] === focus) ? focus : 'look');
    const shown = x.dialog('Cài đặt', [el('div.prefs', null, el('div.pnav', { role: 'tablist', 'aria-orientation': 'vertical', 'aria-label': 'Các phần cài đặt' }, tabs), pages.length ? el('div.ppages', null, pages) : null)], 'Xong');
    if (focus !== 'aide') requestAnimationFrame(() => tabs.find((t) => t.tabIndex === 0)?.focus());
    if (focus === 'aide' && aide) requestAnimationFrame(() => (aide.querySelector('.btn.go,.flip') || aide.querySelector('button'))?.focus());
    await shown;
  }
  async function signOut() {
    if (await x.sure('Thôi nối với Slack?', z.on() ? 'Trợ lý quên phiên đăng nhập này, rồi quay lại đọc thông báo Windows và gõ phím như trước.' : 'RSP quên phiên đăng nhập Slack này trên máy.', 'Thôi nối', true) && await z.tried(() => z.ask({ what: 'leave' }))) { window.RSP?.ask?.('unlink_slack'); z.load(); }
  }

  // ---- the tabs Files & links and Pins of a chat ----
  function chatTab(tab, c, box) {
    const key = tab + ':' + c.id, r = tab === 'files' ? z.want(key, { what: 'files', chat: c.id, cursor: '' }) : z.want(key, { what: 'pins', chat: c.id }), sig = z.sigOf(r);
    if (box.sig === sig) return;
    box.sig = sig;
    z.fillIn(box, tab === 'files' ? (r?.items?.length ? [z.fileList(r.items), z.more(key, r, { what: 'files', chat: c.id })] : z.state(key, r, el('p.empty', null, 'Chưa có file hay link nào.')))
      : r?.items?.length ? r.items.map((m) => z.card(c.id, m, el('button.link', { type: 'button', onclick: () => z.jumpTo(c.id, m.ts, m.thread) }, 'Tới tin này'))) : z.state(key, r, el('p.empty', null, 'Chưa ghim tin nào.')));
  }

  // ---- the assistant beside one chat: its switches, its tasks, a word to it ----
  const aides = {};
  function aide(c) {
    const at = c.id, tasks = () => z.tasksOf(c).sort((a, b) => x.waits(b) - x.waits(a) || b.at - a.at);
    const foot = aides[at] ||= x.composer('ai:' + at, 'Nhắn trợ lý về chat này', (text, id, bad) => { const first = tasks()[0]; return x.tell(first ? { type: 'text', task: first.task, text, id } : { type: 'text', text: `${text}\n(Tôi đang xem cuộc trò chuyện "${c.name}" trên Slack.)`, id }, bad); });
    const list = tasks(), d = z.direct(c), all = z.fullOn(c), wait = x.waiting('ai:' + at);
    const sig = JSON.stringify([list.map((t) => [t.task, t.rev, t.status, t.full, x.ui.tap[t.task]?.at, x.ui.tap[t.task]?.failed, x.ui.edit?.task === t.task]), d?.auto, !!d, all, wait.length, z.pending(c).map((t) => t.task), x.S.rights ? 1 : 0]);
    return side('ai:' + at, sig, '🤖 Trợ lý', z.title(c), null, () => [
      z.held(c), c.kind === 'dm' ? z.who?.(z.called(c)) : null,
      d ? x.flip('Tự trả lời ' + c.name, d.auto, 'auto', `Có tin mới từ ${c.name}, trợ lý trả lời ngay bằng tên bạn, không hỏi lại. Việc cần làm vẫn chờ bạn duyệt.`, { chat: d.chat }) : null,
      el('button.flip', { type: 'button', role: 'switch', 'aria-checked': String(all), onclick: () => z.full(c) }, el('span', null, 'Giao 100% việc mới từ đây'), el('i')),
      list.length ? list.map((t) => el('div', null, x.cardOf(t), t.full ? el('p.lab', null, '🤝 Đang giao 100% · ', el('button.link', { type: 'button', onclick: () => x.tell({ type: 'text', task: t.task, text: 'bỏ giao 100%', id: crypto.randomUUID() }) }, 'Thôi giao')) : null,
        el('button.link', { type: 'button', onclick: () => x.open('tasks', t.task) }, 'Mở việc này'))) : el('p.empty', null, 'Chưa có việc nào từ đây. Rê chuột vào một tin (trên điện thoại thì chạm vào tin) rồi bấm 🤖 Giao việc.'),
      x.talk(wait)], foot);
  }
  function paintAside(box) {
    const s = K.side, c = s && K.chats.get(s.chat);
    if (!c || !K.on || s.chat !== K.cur) { if (s && s.chat !== K.cur) K.side = null; if (box.firstChild) box.replaceChildren(); return false; }
    const of = s.th ? 'th:' + s.th : s.ai ? 'ai' : 'info';
    // The assistant's column exists only while the assistant is open.
    if (s.ai && !z.on()) { K.side = null; if (box.firstChild) box.replaceChildren(); return false; }
    const node = s.th ? z.threadSide(s.chat, s.th, box.firstChild?.dataset.of !== of) : s.ai ? aide(c) : details(c, s.info || 'about');
    node.dataset.of = of;
    if (box.firstChild !== node) box.replaceChildren(node);
    return true;
  }

  // ---- not signed in to Slack ----
  const connect = () => x.toast('Mở RSP trên máy tính rồi bấm Đăng nhập Slack ở đó nhé');
  const login = () => window.RSP?.ask ? window.RSP.ask('link_slack') : connect();
  const signin = () => K.busy ? el('div.signin', { role: 'status' }, el('div.sin', null, el('h1', null, 'Slack'), el('p', null, 'Đang nối với Slack…'))) : el('div.signin', null, el('div.sin', null, el('h1', null, 'Slack'), el('p', null, K.why ? 'Chưa nối được: ' + K.why + '.' : 'Đăng nhập để xem kênh, thread, ảnh và nhắn ngay trong app.'),
    el('button.btn.go', { type: 'button', onclick: login }, 'Đăng nhập Slack'),
    el('p.dim', null, 'App dùng phiên đăng nhập của chính bạn, giống trình duyệt. Quản trị Slack của công ty có thể thấy phiên này.' + (z.on() ? ' Không nối thì trợ lý vẫn đọc tin qua thông báo Windows.' : ''))));
  const banner = () => K.known && !K.on && K.busy ? el('p.empty', { role: 'status' }, 'Đang nối với Slack…') : K.known && !K.on ? el('div.card.join', null, el('b', null, 'Nối thẳng với Slack'), el('p', null, K.why ? 'Đang chưa nối được: ' + K.why + '.' : z.on() ? 'Thấy đủ kênh, thread, ảnh, và gửi thẳng không cần gõ phím trên máy.' : 'Thấy đủ kênh, thread và ảnh ngay trong app.'), el('div.row', null, el('button.btn.go', { type: 'button', onclick: login }, 'Đăng nhập Slack'))) : null;

  Object.assign(z, { details, compose, createChannel, browse, setStatus, settings, signOut, chatTab, aide, paintAside, signin, banner });
};
