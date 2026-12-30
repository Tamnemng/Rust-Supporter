'use strict';
/** Slack in the page. The parts share one object z that slackView makes; this part keeps what is known and asks the computer. */
slackView.data = (z) => {
  const { x, el } = z, keep = x.store;
  const K = z.K = { on: false, busy: false, why: '', seq: null, known: false, me: '', team: '', icon: '', chats: new Map(), people: new Map(), sections: null, status: {}, threadsN: 0,
    talks: {}, threads: {}, typing: {}, mark: {}, pres: {}, emoji: null, custom: {}, groups: null, lack: new Set(), cur: null, last: keep.getItem('dd-sl-last'), recent: [], side: null, jump: null, v: {} };
  const names = {};
  const NO = 'không có lệnh này';
  async function ask(v, limit = 60000) {
    const r = await x.call('slack', v, limit);
    if (r?.no) {
      // An older assistant does not know this question: the part that needs it is hidden from now on.
      if (r.no === NO && !K.lack.has(v.what)) { K.lack.add(v.what); x.draw(); }
      throw Object.assign(new Error(r.no === NO ? 'Trợ lý trên máy là bản cũ, chưa làm được việc này' : r.no), { lack: r.no === NO });
    }
    return r;
  }
  const can = (what) => !K.lack.has(what);
  /** A group chat as Slack names it: the display names of the others, without the owner. From its members when they are
   * known, else from the login names in its own name. */
  function groupName(c) {
    const users = K.v['members:' + c.id]?.items;
    if (Array.isArray(users) && users.length) {
      const names = users.filter((u) => u !== K.me).map((u) => K.people.get(u)?.name).filter(Boolean);
      if (names.length) return names.join(', ');
    }
    const raw = String(c.login || c.name || ''), p = (s) => x.plain(s).trim();
    const out = [];
    for (const part of raw.split(/\s*,\s*/).filter(Boolean)) {
      const q = p(part);
      const who = [...K.people.values()].find((o) => p(o.name) === q) || [...K.people.values()].find((o) => p(o.name + ' ' + (o.real || '')).split(/\s+/).includes(q))
        || [...K.people.values()].find((o) => p(o.name + ' ' + (o.real || '')).includes(q));
      if (who?.id === K.me || (!who && K.people.get(K.me) && p(K.people.get(K.me).name + ' ' + (K.people.get(K.me).real || '')).includes(q))) continue;
      out.push(who?.name || part);
    }
    return out.length ? out.join(', ') : raw;
  }
  const tried = async (work) => { try { return await work(); } catch (e) { x.toast(/^(closed|Failed|The |signal)/.test(e.message) ? 'Mất nối với máy tính' : e.message); return null; } };
  const quiet = (v) => can(v.what) ? ask(v).catch(() => null) : Promise.resolve(null);
  const num = (ts) => Number(ts || 0) * 1000;
  const newer = (a, b) => Number(a || 0) > Number(b || 0);
  const isReply = (m) => m.thread && m.thread !== m.ts;
  const recent = (a, b) => Number(b.last || 0) - Number(a.last || 0);
  /** The ts just after this one, done on the digits: a Number would round the last of them. */
  const after1 = (ts) => { const [a, b = '0'] = String(ts).split('.'); const n = Number(b.padEnd(6, '0')) + 1; return n >= 1e6 ? `${Number(a) + 1}.000000` : `${a}.${String(n).padStart(6, '0')}`; };

  // ---- what is known ----
  let loading = null, once = false, again = 0, pause = 0;
  /** `fresh`: something changed since a look that is still under way, so another one follows it. */
  function load(fresh) {
    if (fresh && loading) return loading.catch(() => {}).then(() => load());
    return loading ||= (async () => {
      try {
        const h = await ask({ what: 'home' });
        Object.assign(K, { on: h.on, busy: !!h.busy, why: h.why, me: h.me, team: h.team, seq: h.seq, known: true, icon: h.icon || '', status: h.me_status || K.status, threadsN: h.unread_threads || 0, threadsNew: !!h.threads_new, sections: h.sections || null });
        K.people = new Map(h.people.map(([id, name, real, bot, gone]) => [id, { id, name, real, bot, gone }]));
        for (const u of early) if (K.people.has(u)) { early.delete(u); wantFace(u); }
        K.chats = new Map(h.chats.map((c) => [c.id, c]));
        for (const c of K.chats.values()) if (c.kind === 'group') { c.login ??= c.name; c.name = groupName(c); }
        if (K.on) extras();
        // The pause of notifications ends by itself, and Slack says nothing then.
        clearTimeout(pause);
        const left = K.status.dnd && K.status.dnd_until ? K.status.dnd_until * 1000 - Date.now() : 0;
        if (left > 0 && left < 2e9) pause = setTimeout(() => load(true).catch(() => {}), left + 1000);
        // It says by itself when it is there; this is for when it turns out that nobody is signed in.
        clearTimeout(again);
        if (K.busy) again = setTimeout(() => load().catch(() => {}), 3000);
      } finally { loading = null; }
      x.draw();
    })();
  }
  function extras() {
    if (!once) {
      once = true;
      ask({ what: 'emoji' }).then((r) => { K.emoji = new Map(r.text.split('\n').map((l) => l.trim().split('\t')).filter((p) => p[1])); x.draw(); }).catch(() => { once = false; });
      quiet({ what: 'custom_emoji' }).then((r) => { if (r) { K.custom = r.items || {}; x.draw(); } });
    }
    present([...K.chats.values()].filter((c) => c.kind === 'dm' && !c.gone).sort(recent).slice(0, 60).map((c) => c.user));
  }
  function present(users) {
    const want = [...new Set(users)].filter((u) => u && !K.pres[u]).slice(0, 60);
    if (!want.length || !can('presence')) return;
    for (const u of want) K.pres[u] = {};
    quiet({ what: 'presence', users: want }).then((r) => { if (r) { for (const [u, p] of Object.entries(r.items || {})) K.pres[u] = p; x.draw(); } });
  }
  const put = (list, m) => {
    const i = list.findIndex((o) => o.ts === m.ts);
    if (i >= 0) list[i] = { ...list[i], ...m };
    else { list.push(m); list.sort((a, b) => Number(a.ts) - Number(b.ts)); }
    return i < 0;
  };
  const lists = (chat) => [K.talks[chat]?.items, ...Object.entries(K.threads).filter(([k]) => k.startsWith(chat + ':')).map((e) => e[1])];
  const each = (chat, ts, f) => { for (const l of lists(chat)) { const m = l?.find((o) => o.ts === ts); if (m) f(m, l); } };
  function marked(m, name, on, mine, who) {
    m.marks = [...(m.marks || [])];
    let r = m.marks.find((o) => o.name === name);
    if (mine && r && r.me === on) return;
    if (on) { if (!r) m.marks.push(r = { name, n: 0, me: false, who: [] }); r.n++; r.who = [...(r.who || []), who]; if (mine) r.me = true; }
    else if (r) { r.n--; r.who = (r.who || []).filter((w) => w !== who); if (mine) r.me = false; if (r.n < 1) m.marks = m.marks.filter((o) => o !== r); }
  }

  /** What happened in Slack since the last look. */
  function take(v) {
    if (!v) return;
    K.seq = v.seq;
    if (v.again) { K.talks = {}; K.threads = {}; load(true).then(() => z.openChat(K.cur), () => {}); return; }
    for (const n of v.news) {
      const c = K.chats.get(n.chat);
      if (n.type === 'on') { K.on = n.on; load(true).catch(() => {}); }
      else if (n.type === 'chats') load(true).catch(() => {});
      else if (n.type === 'presence') K.pres[n.user] = { ...K.pres[n.user], on: !!n.on };
      else if (n.type === 'status') { K.pres[n.user] = { ...K.pres[n.user], text: n.text, emoji: n.emoji }; if (n.user === K.me) K.status = { ...K.status, text: n.text, emoji: n.emoji }; }
      else if (n.type === 'typing') { K.typing[n.chat] = { who: n.who, thread: n.thread, at: Date.now() }; setTimeout(x.draw, 6000); }
      else if (n.type === 'read' && c) { c.read = n.ts; if (!newer(c.last, n.ts)) { c.unread = false; c.n = 0; } }
      else if (n.type === 'gone') each(n.chat, n.ts, (m, l) => l.splice(l.indexOf(m), 1));
      else if (n.type === 'react') each(n.chat, n.ts, (m) => marked(m, n.name, n.on, n.mine, n.who));
      else if (n.type === 'msg') {
        const m = n.m, old = m.old; delete m.old;
        delete K.typing[n.chat];
        if (old) { each(n.chat, m.ts, (o, l) => { const i = l.indexOf(o), w = { ...o }; for (const k of ['files', 'marks', 'more', 'edited', 'blocks']) delete w[k]; l[i] = { ...w, ...m }; }); continue; }
        if (!c) { load().catch(() => {}); continue; }
        if (isReply(m)) {
          const l = K.threads[n.chat + ':' + m.thread];
          if (l) put(l, m);
          each(n.chat, m.thread, (root, l) => { if (root.ts === m.thread && newer(m.ts, root.last)) l[l.indexOf(root)] = { ...root, replies: (root.replies || 0) + 1, last: m.ts, users: [...new Set([...(root.users || []), m.user])] }; });
          if (m.sub !== 'thread_broadcast') { if (!m.mine) heard(c, m); continue; }
        }
        const t = K.talks[n.chat];
        if (t && !t.newer) put(t.items, m);
        c.last = m.ts;
        if (m.mine) { c.unread = false; c.n = 0; c.read = m.ts; }
        else { heard(c, m); c.unread = true; if (c.kind === 'dm' || c.kind === 'group' || m.text.includes('<@' + K.me)) c.n = (c.n || 0) + 1; }
      }
    }
    read();
  }
  const plainText = (s) => String(s || '').replace(/<@(\w+)(?:\|[^>]*)?>/g, (_, id) => '@' + (K.people.get(id)?.name || 'ai đó')).replace(/<#\w+\|([^>]*)>/g, '#$1').replace(/<[^>|]*\|([^>]*)>/g, '$1').replace(/<([^>]*)>/g, '$1')
    .replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&amp;/g, '&');
  /** In the app's own window a message for the owner is told as Slack would. */
  function heard(c, m) {
    const mine = m.text.includes('<@' + K.me), looked = !document.hidden && document.hasFocus() && x.ui.tab === 'slack' && K.cur === c.id;
    if (!window.RSP?.told || c.muted || K.status.dnd || K.quiet > Date.now() || looked || !(mine || ((c.kind === 'dm' || c.kind === 'group') && !isReply(m)))) return;
    window.RSP.told({ slack: true, title: c.kind === 'dm' ? c.name : `${K.people.get(m.user)?.name || m.who || ''} · ${c.name}`, body: plainText(m.text).slice(0, 200) || 'đã gửi một file', to: 'slack/' + encodeURIComponent(c.id) });
  }

  /** The open chat counts as read while the page is looked at. */
  let reading = 0;
  function read() {
    const id = x.ui.tab === 'slack' ? K.cur : null, c = K.chats.get(id), t = K.talks[id], last = t?.items.at(-1)?.ts;
    if (!K.on || document.hidden || x.pane && !document.hasFocus() || !c?.unread || !last || t.newer || K.hold === id || newer(c.last, last)) return;
    c.unread = false; c.n = 0; c.read = last;
    clearTimeout(reading);
    reading = setTimeout(() => ask({ what: 'mark', chat: id, ts: last }).catch(() => {}), 800);
  }
  function markRead(id) {
    const c = K.chats.get(id), last = c?.last || K.talks[id]?.items.at(-1)?.ts;
    if (!c || !last) return;
    c.unread = false; c.n = 0; c.read = last; K.mark[id] = null;
    ask({ what: 'mark', chat: id, ts: last }).catch(() => {});
    x.draw();
  }
  if (x.pane) addEventListener('focus', () => read());
  document.addEventListener('visibilitychange', () => { read(); if (!document.hidden) x.draw(); });

  // ---- messages, fetched as they are needed ----
  const busy = {};
  async function openChat(id) {
    if (!K.on || !K.chats.has(id) || busy[id]) return;
    const t = K.talks[id];
    if (t && Date.now() - t.at < 5000) return read();
    busy[id] = true;
    try {
      const r = await ask({ what: 'chat', chat: id });
      if (r.names) names[id] = r.names;
      const now = K.talks[id];
      if (!now) { const c = K.chats.get(id); K.talks[id] = { items: r.items, more: r.more, newer: false, at: Date.now() }; K.mark[id] = c.unread ? c.read : null; }
      else if (now !== t) { /* a jump put another part there meanwhile; it stays */ }
      else if (!t.newer) {
        // What came in while away is joined to what was there; a gap means starting from the newest again.
        const gap = r.more && r.items.length && !t.items.some((o) => o.ts === r.items[0].ts) && newer(r.items[0].ts, t.items.at(-1)?.ts);
        if (gap) Object.assign(t, { items: r.items, more: r.more }); else for (const m of r.items) put(t.items, m);
        t.at = Date.now();
      } else t.at = Date.now();
      present(r.items.map((m) => m.user));
    } catch (e) { if (!t) x.toast(e.message); } finally { busy[id] = false; }
    read(); x.draw();
  }
  async function older(id) {
    const t = K.talks[id];
    if (!t || t.busy || !t.more) return false;
    t.busy = true;
    const r = await tried(() => ask({ what: 'chat', chat: id, before: t.items[0]?.ts }));
    t.busy = false;
    if (!r) return false;
    for (const m of r.items) put(t.items, m);
    t.more = r.more;
    return true;
  }
  /** Downwards from a message that was jumped to. */
  async function newerPage(id) {
    const t = K.talks[id], c = K.chats.get(id);
    if (!t?.newer || t.busy) return false;
    t.busy = true;
    const r = await tried(() => ask({ what: 'chat', chat: id, after: t.items.at(-1)?.ts }));
    t.busy = false;
    if (!r) return false;
    for (const m of r.items) put(t.items, m);
    t.newer = !!r.items.length && !r.items.some((m) => m.ts === c?.last || !newer(c?.last, m.ts));
    return true;
  }
  /** Shows one message in its chat, loading the part around it if it is not there. */
  async function jumpTo(chat, ts, thread) {
    if (!K.chats.has(chat)) return x.toast('Bạn chưa vào kênh này');
    K.jump = { chat, ts: thread && thread !== ts ? thread : ts };
    x.open('slack', chat);
    if (thread && thread !== ts) openThread(chat, thread);
    const t = K.talks[chat];
    if (t?.items.some((m) => m.ts === K.jump.ts)) return x.draw();
    const r = await tried(() => ask({ what: 'chat', chat, before: after1(K.jump.ts) }));
    if (!r) return;
    const c = K.chats.get(chat);
    K.talks[chat] = { items: r.items, more: r.more, newer: !r.items.some((m) => m.ts === c.last), at: Date.now() };
    x.draw();
  }
  async function openThread(chat, ts) {
    K.side = { chat, th: ts };
    x.draw();
    const r = await tried(() => ask({ what: 'thread', chat, ts }));
    if (!r) return;
    K.threads[chat + ':' + ts] = r.items;
    present(r.items.map((m) => m.user));
    quiet({ what: 'thread_read', chat, ts, last: r.items.at(-1)?.ts });
    x.draw();
  }

  // ---- faces and pictures, fetched once they come into sight ----
  const faces = {}, pics = {}, wantF = new Set(), waitF = new Map(), waitP = new Map(), line = [];
  let facing = 0, pulling = 0;
  const early = new Set(); // in sight before Slack's list of people was here
  const wantFace = (u) => { wantF.add(u); clearTimeout(facing); facing = setTimeout(fetchFaces, 60); };
  const later = (map, k, node) => { if (!map.has(k)) map.set(k, new Set()); map.get(k).add(node); };
  const watch = new IntersectionObserver((all) => {
    for (const e of all) {
      if (!e.isIntersecting) continue;
      watch.unobserve(e.target);
      const f = e.target.dataset.face, u = e.target.dataset.u;
      if (f && faces[f] === undefined) { if (K.people.has(f)) wantFace(f); else early.add(f); }
      if (u && pics[u] === undefined) { pics[u] = null; line.push(u); pull(); }
    }
  }, { rootMargin: '400px' });
  function face(id, name) {
    if (faces[id]) return el('img.face', { src: faces[id], alt: '' });
    const hue = [...String(id || name)].reduce((n, c) => (n * 31 + c.charCodeAt(0)) % 360, 7);
    const f = el('span.face', { 'aria-hidden': 'true' }, (String(name || '?').replace(/^\[[^\]]*\]\s*/, '').trim().split(/\s+/).at(-1) || '?')[0].toUpperCase());
    f.style.background = `hsl(${hue} 42% 40%)`;
    if (id && faces[id] == null) { f.dataset.face = id; later(waitF, id, f); watch.observe(f); }
    return f;
  }
  async function fetchFaces() {
    const users = [...wantF].slice(0, 40);
    users.forEach((u) => { wantF.delete(u); faces[u] = null; });
    const r = await quiet({ what: 'faces', users });
    for (const u of users) {
      const src = r?.items?.[u];
      faces[u] = r ? '' : undefined;
      if (src) { faces[u] = src; for (const n of waitF.get(u) || []) n.replaceWith(el('img.face', { src, alt: '' })); }
      waitF.delete(u);
    }
    if (wantF.size) fetchFaces();
  }
  function pull() {
    while (pulling < 3 && line.length) {
      const url = line.shift();
      pulling++;
      ask({ what: 'file', url }).then((r) => { pics[url] = `data:${r.type};base64,${r.data}`; }, () => { pics[url] = ''; }).finally(() => {
        pulling--;
        for (const i of waitP.get(url) || []) { if (pics[url]) i.src = pics[url]; else i.replaceWith(el('span.lab', null, 'Không tải được ảnh')); }
        waitP.delete(url);
        pull();
      });
    }
  }
  function picture(url, alt, tag = 'img.pic') {
    if (pics[url] === '') return el('span.lab', null, 'Không tải được ảnh');
    const i = el(tag, { alt: alt || '' });
    if (pics[url]) { i.src = pics[url]; return i; }
    later(waitP, url, i);
    if (pics[url] === undefined) { i.dataset.u = url; watch.observe(i); }
    return i;
  }
  async function save(f) {
    x.toast('Đang tải ' + f.name);
    const r = await tried(() => ask({ what: 'file', url: f.url }, 120000));
    if (!r) return;
    const url = URL.createObjectURL(new Blob([Uint8Array.from(atob(r.data), (c) => c.charCodeAt(0))], { type: 'application/octet-stream' }));
    el('a', { href: url, download: f.name }).click();
    setTimeout(() => URL.revokeObjectURL(url), 60000);
  }

  // ---- names that the assistant uses for a chat ----
  const called = (c) => { const p = K.people.get(c.user); return [names[c.id], ...(c.kind === 'dm' ? [p?.name, p?.real] : [c.name, '#' + c.name, c.login])].filter(Boolean); };
  const tasksOf = (c) => x.S.tasks.filter((t) => t.status !== 'closed' && (t.thread?.startsWith(c.id + ':') || called(c).includes(t.channel) || called(c).includes(t.chat) || called(c).includes(t.waits_in)));
  const pending = (c) => x.S.tasks.filter((t) => t.waits_in && called(c).includes(t.waits_in));
  const title = (c) => (c.kind === 'channel' ? '# ' : c.kind === 'private' ? '🔒 ' : '') + c.name;
  /** The chat in view; remembered so that Home opens it again. */
  function at(id) {
    if (K.cur === id) return;
    K.cur = id;
    K.hold = null;
    // Another chat opens with its box set to Slack again.
    z.aiReset?.(id);
    if (!id) return;
    K.last = id; if (!x.extra) keep.setItem('dd-sl-last', id);
    K.recent = [id, ...K.recent.filter((r) => r !== id)].slice(0, 20);
  }

  Object.assign(z, { ask, can, groupName, tried, quiet, num, newer, isReply, recent, after1, names, load, present, put, each, marked, take, plainText, read, markRead, openChat, older, newerPage, jumpTo, openThread, face, picture, save, called, tasksOf, pending, title, at });
};
