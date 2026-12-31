'use strict';
/** Slack in the page. The parts share one object z that slackView makes; this part keeps what is known and asks the computer. */
slackView.data = (z) => {
  const { x, el } = z, keep = x.store;
  const K = z.K = { on: false, busy: false, why: '', seq: null, known: false, me: '', team: '', icon: '', chats: new Map(), people: new Map(), sections: null, status: {}, threadsN: 0,
    talks: {}, threads: {}, typing: {}, mark: {}, pres: {}, emoji: null, custom: {}, groups: null, lack: new Set(), cur: null, last: keep.getItem('dd-sl-last'), recent: [], side: null, jump: null, v: {},
    // Changes with every change of a message anywhere: a list whose number is the same needs no drawing.
    ver: 0, stale: false };
  const names = {};
  const NO = 'không có lệnh này';
  async function ask(v, limit = 60000) {
    const r = await x.call('slack', v, limit);
    if (r?.no) {
      // An older assistant does not know this question: the part that needs it is hidden from now on.
      if (r.no === NO && !K.lack.has(v.what)) { K.lack.add(v.what); x.draw(); }
      // "maybe": it may have reached Slack, so it is never sent again by itself.
      throw Object.assign(new Error(r.no === NO ? 'Trợ lý trên máy là bản cũ, chưa làm được việc này' : r.no), { lack: r.no === NO, maybe: !!r.maybe });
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
  // A message being sent has a time of the page's own: "local-<ms>-<n>". It stands after all of Slack's.
  const isLocal = (ts) => String(ts || '').startsWith('local-');
  const num = (ts) => isLocal(ts) ? Number(String(ts).split('-')[1]) : Number(ts || 0) * 1000;
  const newer = (a, b) => Number(a || 0) > Number(b || 0);
  const order = (a, b) => { const d = (isLocal(a.ts) ? Infinity : Number(a.ts)) - (isLocal(b.ts) ? Infinity : Number(b.ts)); return Number.isNaN(d) ? 0 : d; };
  const isReply = (m) => m.thread && m.thread !== m.ts;
  const recent = (a, b) => Number(b.last || 0) - Number(a.last || 0);
  /** The ts just after this one, done on the digits: a Number would round the last of them. */
  const after1 = (ts) => { const [a, b = '0'] = String(ts).split('.'); const n = Number(b.padEnd(6, '0')) + 1; return n >= 1e6 ? `${Number(a) + 1}.000000` : `${a}.${String(n).padStart(6, '0')}`; };

  // ---- what is known ----
  let loading = null, once = false, again = 0, pause = 0, warmed = false;
  /** `fresh`: something changed since a look that is still under way, so another one follows it. */
  function load(fresh) {
    if (fresh && loading) return loading.catch(() => {}).then(() => load());
    return loading ||= (async () => {
      try {
        const h = await ask({ what: 'home' });
        const was = K.stale;
        Object.assign(K, { on: h.on, busy: !!h.busy, why: h.why, me: h.me, team: h.team, seq: h.seq, known: true, icon: h.icon || '', status: h.me_status || K.status, threadsN: h.unread_threads || 0, threadsNew: !!h.threads_new, sections: h.sections || null,
          stale: !!h.cached });
        K.people = new Map(h.people.map(([id, name, real, bot, gone]) => [id, { id, name, real, bot, gone }]));
        K.ver++;
        for (const u of early) if (K.people.has(u)) { early.delete(u); wantFace(u); }
        // What the page knew of each chat stays until Slack says otherwise: a kept side bar is older than it.
        const before = K.chats;
        K.chats = new Map(h.chats.map((c) => [c.id, c]));
        if (h.cached) for (const [id, c] of before) if (K.chats.has(id)) Object.assign(K.chats.get(id), { last: c.last, read: c.read, unread: c.unread, n: c.n });
        for (const c of K.chats.values()) if (c.kind === 'group') { c.login ??= c.name; c.name = groupName(c); }
        if (K.on) extras();
        // Slack is there now: what was shown from the disk is asked again.
        if (was && !K.stale) { for (const t of Object.values(K.talks)) t.cached = true; if (K.cur) setTimeout(() => z.openChat(K.cur), 0); }
        if (K.on && !K.stale && !warmed) { warmed = true; setTimeout(warmUp, 800); }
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
    if (!want.length || !can('presence') || K.stale) return;
    for (const u of want) K.pres[u] = {};
    quiet({ what: 'presence', users: want }).then((r) => { if (r) { for (const [u, p] of Object.entries(r.items || {})) K.pres[u] = p; x.draw(); } });
  }
  const put = (list, m) => {
    K.ver++;
    const i = list.findIndex((o) => o.ts === m.ts);
    if (i >= 0) list[i] = { ...list[i], ...m };
    else { list.push(m); list.sort(order); }
    return i < 0;
  };
  /** A message as Slack has it now, in place of what was kept: what it no longer says goes too. */
  const replace = (list, m) => {
    const i = list.findIndex((o) => o.ts === m.ts);
    if (i < 0) return put(list, m);
    K.ver++;
    const early = list[i].files?.some((f) => f.early) ? list[i].files : null;
    list[i] = early ? withEarly(m, early) : m;
    return false;
  };
  const lists = (chat) => [K.talks[chat]?.items, ...Object.entries(K.threads).filter(([k]) => k.startsWith(chat + ':')).map((e) => e[1])];
  const each = (chat, ts, f) => { for (const l of lists(chat)) { const m = l?.find((o) => o.ts === ts); if (m) { K.ver++; f(m, l); } } };
  function marked(m, name, on, mine, who) {
    K.ver++;
    m.marks = [...(m.marks || [])];
    let r = m.marks.find((o) => o.name === name);
    if (mine && r && r.me === on) return;
    if (on) { if (!r) m.marks.push(r = { name, n: 0, me: false, who: [] }); r.n++; r.who = [...(r.who || []), who]; if (mine) r.me = true; }
    else if (r) { r.n--; r.who = (r.who || []).filter((w) => w !== who); if (mine) r.me = false; if (r.n < 1) m.marks = m.marks.filter((o) => o !== r); }
  }

  // ---- what the owner sends: shown at once, the same message when Slack has it ----
  /** The pictures the owner chose stay in sight until Slack's own are there. */
  const withEarly = (m, from) => ({ ...m, files: (m.files || []).map((f) => { const o = from.find((p) => p.early && p.name === f.name); return o ? { ...f, early: o.early, w: o.w || f.w, h: o.h || f.h } : f; }) });
  /** By Slack's own ids once they are known; before that by their names. Never by size: Slack writes pictures anew. */
  const sameFiles = (a, b) => {
    if (!a.files?.length || !b.files?.length) return false;
    if (a.ids) return b.files.some((f) => a.ids.includes(f.id));
    const k = (l) => l.map((f) => f.name).sort().join('|');
    return k(a.files) === k(b.files);
  };
  /** Slack's message for one being sent from here: by its mark, or by its files when it came from the owner within five minutes. */
  function adopt(chat, list, m) {
    if (!list || !m.mine) return false;
    const i = list.findIndex((o) => o.local && o.thread === (m.thread && m.thread !== m.ts ? m.thread : '') && ((m.mark && o.mark === m.mark) || (sameFiles(o, m) && Math.abs(num(m.ts) - o.at) < 300000)));
    if (i < 0) return false;
    const o = list[i];
    z.rekey?.(chat, o.ts, m.ts);
    list.splice(i, 1);
    put(list, o.files?.length ? withEarly(m, o.files) : m);
    for (const f of o.files || []) if (f.early) setTimeout(() => { if (![...document.images].some((im) => im.src === f.early)) URL.revokeObjectURL(f.early); }, 120000);
    return true;
  }
  const listOf = (chat, thread) => thread ? K.threads[chat + ':' + thread] : K.talks[chat]?.items;
  let seq = 0;
  /** A message the owner sends, in its list at once. */
  function local(chat, thread, text, raw, also, sizes = []) {
    const at = Date.now(), p = K.people.get(K.me);
    const m = { ts: `local-${at}-${++seq}`, local: true, at, state: raw.length ? 'files' : 'sending', mark: crypto.randomUUID(), chat, thread: thread || '', also,
      user: K.me, who: p?.name || 'Bạn', mine: true, by: 'me', text: text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;'), said: text, raw,
      files: raw.map((f, i) => ({ ...sizes[i], name: f.name || 'anh.png', size: f.size, type: f.type || '', local: true, early: f.type?.startsWith('image/') ? URL.createObjectURL(f) : '' })) };
    let list = listOf(chat, thread);
    if (!list && !thread) list = (K.talks[chat] = { items: [], more: true, newer: false, at: 0, cached: true }).items;
    if (list) put(list, m);
    return m;
  }
  /** The size of each picture the owner chose, read before it is shown, so that its box is right from the start. */
  const sizesOf = (raw) => Promise.all(raw.map((f) => !f.type?.startsWith('image/') ? {} : new Promise((ok) => {
    const i = new Image(), url = URL.createObjectURL(f), end = (v) => { URL.revokeObjectURL(url); ok(v); };
    i.onload = () => end({ w: i.naturalWidth, h: i.naturalHeight }); i.onerror = () => end({});
    i.src = url;
  })));
  function setState(m, state, why) { K.ver++; Object.assign(m, { state, why: why || '' }); x.draw(); }
  const b64 = (f) => new Promise((ok, no) => { const r = new FileReader(); r.onload = () => ok(String(r.result).split(',')[1] || ''); r.onerror = () => no(new Error('Không đọc được file')); r.readAsDataURL(f); });
  /** Sends it once. Only the owner's click sends it again, with a new mark. */
  async function send(m) {
    const { chat, thread } = m;
    performance.mark('sl:post');
    const slow = setTimeout(() => { if (m.state === 'sending') setState(m, 'slow'); }, 1000);
    try {
      if (m.raw.length) await sendFiles(m);
      else {
        const r = await ask({ what: 'post', id: m.mark, chat, thread: thread || '', text: m.said, also: !!m.also });
        const list = listOf(chat, thread);
        if (list && !adopt(chat, list, { ...r.m, mine: true }) && list.some((o) => o.ts === r.m.ts)) put(list, r.m);
        if (!thread || m.also) { const o = K.chats.get(chat); if (o) Object.assign(o, { last: r.m.ts, read: r.m.ts, unread: false, n: 0 }); }
      }
      try { performance.measure('sl:post', 'sl:post'); } catch { /* no mark */ }
    } catch (e) {
      setState(m, e.maybe ? 'maybe' : 'failed', /^(signal|Failed|closed)/.test(e.message) ? 'mất nối với máy tính' : e.message);
    } finally { clearTimeout(slow); }
    x.draw();
  }
  async function sendFiles(m) {
    const { chat, thread } = m, total = m.raw.reduce((n, f) => n + f.size, 0);
    let files = await Promise.all(m.raw.map(async (f) => ({ name: f.name || 'anh.png', data: await b64(f) })));
    // Too much for one question: each is put on Slack first, two at a time, then all are shown together.
    if (files.length > 1 && total > 9e6) {
      const out = [];
      for (let i = 0; i < files.length; i += 2) out.push(...await Promise.all(files.slice(i, i + 2).map(async (p) => ({ name: p.name, id: (await ask({ what: 'stage', name: p.name, data: p.data }, 180000)).id }))));
      files = out;
    }
    const r = await ask({ what: 'upload', id: m.mark, chat, thread: thread || '', text: m.said, files }, 180000), list = listOf(chat, thread);
    if (!list?.includes(m)) return; // Slack was faster than its answer
    // By its ids from now on. The message may be here already under another name than the one it was sent with.
    if (r.ids?.length && r.ids.every(Boolean)) {
      const there = list.find((o) => !o.local && o.mine && o.files?.some((f) => r.ids.includes(f.id)));
      if (there) { m.ids = r.ids; adopt(chat, list, there); return; }
    }
    setState(m, 'sent');
    // Slack tells of it by itself; when it does not, the chat is read again once.
    setTimeout(() => { if (listOf(chat, thread)?.includes(m)) thread ? null : refresh(chat); }, 8000);
  }
  function retry(m) { m.mark = crypto.randomUUID(); setState(m, m.raw.length ? 'files' : 'sending'); send(m); }
  function drop(m) {
    const l = listOf(m.chat, m.thread);
    if (l?.includes(m)) { l.splice(l.indexOf(m), 1); K.ver++; }
    for (const f of m.files || []) if (f.early) URL.revokeObjectURL(f.early);
    x.draw();
  }
  /** The chat as Slack has it now; a message that may have gone is found by its mark, or else it did not go. */
  async function refresh(chat) {
    const t = K.talks[chat];
    if (t) t.cached = true;
    await openChat(chat, true);
    for (const m of K.talks[chat]?.items || []) if (m.local && m.state === 'maybe') setState(m, 'failed', 'Slack chưa có tin này');
  }

  /** What happened in Slack since the last look. */
  function take(v) {
    if (!v) return;
    K.seq = v.seq;
    if (v.again) { for (const t of Object.values(K.talks)) t.cached = true; K.threads = {}; load(true).then(() => z.openChat(K.cur), () => {}); return; }
    for (const n of v.news) {
      const c = K.chats.get(n.chat);
      if (n.type === 'on') { K.on = n.on; load(true).catch(() => {}); }
      else if (n.type === 'chats') load(true).catch(() => {});
      else if (n.type === 'presence') K.pres[n.user] = { ...K.pres[n.user], on: !!n.on };
      else if (n.type === 'status') { K.ver++; K.pres[n.user] = { ...K.pres[n.user], text: n.text, emoji: n.emoji }; if (n.user === K.me) K.status = { ...K.status, text: n.text, emoji: n.emoji }; }
      else if (n.type === 'typing') { K.typing[n.chat] = { who: n.who, thread: n.thread, at: Date.now() }; setTimeout(x.draw, 6000); }
      else if (n.type === 'read' && c) { c.read = n.ts; if (!newer(c.last, n.ts)) { c.unread = false; c.n = 0; } }
      else if (n.type === 'gone') each(n.chat, n.ts, (m, l) => l.splice(l.indexOf(m), 1));
      else if (n.type === 'react') each(n.chat, n.ts, (m) => marked(m, n.name, n.on, n.mine, n.who));
      else if (n.type === 'msg') {
        const m = n.m, old = m.old; delete m.old;
        delete K.typing[n.chat];
        if (old) { each(n.chat, m.ts, (o, l) => { const i = l.indexOf(o), w = { ...o }; for (const k of ['files', 'marks', 'more', 'edited', 'blocks']) delete w[k]; l[i] = o.files?.some((f) => f.early) ? withEarly({ ...w, ...m }, o.files) : { ...w, ...m }; }); continue; }
        if (!c) { load().catch(() => {}); continue; }
        if (isReply(m)) {
          const l = K.threads[n.chat + ':' + m.thread];
          if (l && !adopt(n.chat, l, m)) put(l, m);
          each(n.chat, m.thread, (root, l) => { if (root.ts === m.thread && newer(m.ts, root.last)) l[l.indexOf(root)] = { ...root, replies: (root.replies || 0) + 1, last: m.ts, users: [...new Set([...(root.users || []), m.user])] }; });
          if (m.sub !== 'thread_broadcast') { if (!m.mine) heard(c, m); continue; }
        }
        const t = K.talks[n.chat];
        if (t && !t.newer && !adopt(n.chat, t.items, m)) put(t.items, m);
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

  /** The open chat counts as read while the page is looked at; never from what was only kept on the disk. */
  let reading = 0;
  const lastReal = (items) => items?.findLast((m) => !m.local)?.ts;
  function read() {
    const id = x.ui.tab === 'slack' ? K.cur : null, c = K.chats.get(id), t = K.talks[id], last = lastReal(t?.items);
    if (!K.on || K.stale || t?.cached || document.hidden || x.pane && !document.hasFocus() || !c?.unread || !last || t.newer || K.hold === id || newer(c.last, last)) return;
    c.unread = false; c.n = 0; c.read = last;
    clearTimeout(reading);
    reading = setTimeout(() => ask({ what: 'mark', chat: id, ts: last }).catch(() => {}), 800);
  }
  function markRead(id) {
    const c = K.chats.get(id), last = c?.last || lastReal(K.talks[id]?.items);
    if (!c || !last) return;
    c.unread = false; c.n = 0; c.read = last; K.mark[id] = null;
    ask({ what: 'mark', chat: id, ts: last }).catch(() => {});
    x.draw();
  }
  if (x.pane) addEventListener('focus', () => read());
  document.addEventListener('visibilitychange', () => { read(); if (!document.hidden) x.draw(); });

  // ---- messages, fetched as they are needed ----
  const busy = {};
  /** What Slack said, joined to what was there. Within the newest part, what it no longer has was deleted. */
  function join(id, t, r) {
    if (r.names) names[id] = r.names;
    const now = K.talks[id];
    K.ver++;
    if (!now) { const c = K.chats.get(id); K.talks[id] = { items: r.items, more: r.more, newer: false, at: Date.now(), cached: !!r.cached }; K.mark[id] ??= c?.unread ? c.read : null; return; }
    if (now !== t || t.newer) { if (now === t) t.at = Date.now(); return; }
    const first = r.items[0]?.ts, last = lastReal(t.items);
    // What came in while away is joined to what was there; a gap means starting from the newest again.
    const gap = r.more && r.items.length && !t.items.some((o) => o.ts === first) && newer(first, last);
    const mine = t.items.filter((m) => m.local);
    if (gap) t.items = [...r.items, ...mine];
    else {
      if (first && !r.cached) { const have = new Set(r.items.map((m) => m.ts)); t.items = t.items.filter((m) => m.local || have.has(m.ts) || newer(first, m.ts)); }
      for (const m of r.items) if (!adopt(id, t.items, m)) replace(t.items, m);
      if (!r.more && first) t.more = t.items.some((m) => !m.local && newer(first, m.ts)) ? t.more : false;
    }
    if (gap) t.more = r.more;
    t.at = Date.now();
    t.cached = !!r.cached;
  }
  /** Draws what is known at once; what was only kept on the disk is then asked of Slack. */
  async function openChat(id, fresh, quietly) {
    if (!K.on || !K.chats.has(id) || busy[id]) return;
    const t = K.talks[id];
    if (t && !t.cached && !fresh && Date.now() - t.at < 5000) return read();
    // Before Slack is there, what was kept is all there is.
    if (t && K.stale) return read();
    busy[id] = true;
    try {
      const r = await ask({ what: 'chat', chat: id, fresh: t || fresh ? true : undefined });
      join(id, t, r);
      if (r.cached && !K.stale) {
        if (!quietly && id === K.cur) x.draw();
        join(id, K.talks[id], await ask({ what: 'chat', chat: id, fresh: true }));
      }
      present((K.talks[id]?.items || []).map((m) => m.user));
    } catch (e) { if (!t && !quietly) x.toast(e.message); } finally { busy[id] = false; }
    if (quietly && id !== K.cur) return;
    read(); x.draw();
  }
  /** The newest of a few chats, in quiet moments, so that opening them draws at once: unread first, then recent. */
  function warmUp() {
    const ids = [...K.chats.values()].filter((c) => c.name && !c.gone && !c.archived && !K.talks[c.id]).sort((a, b) => (b.unread && !b.muted) - (a.unread && !a.muted) || recent(a, b)).slice(0, 10).map((c) => c.id);
    const idle = window.requestIdleCallback || ((f) => setTimeout(f, 300));
    const next = () => {
      if (!ids.length || !K.on || K.stale) return;
      // Not while the owner opens a chat.
      if (K.cur && busy[K.cur]) return setTimeout(next, 300);
      idle(() => warm(ids.shift()).finally(next), { timeout: 4000 });
    };
    next();
  }
  let hovering = 0;
  const warm = (id) => K.talks[id] || busy[id] ? Promise.resolve() : openChat(id, false, true);
  /** A chat under the mouse for a moment is fetched before it is clicked. */
  const warmSoon = (id) => { clearTimeout(hovering); if (id) hovering = setTimeout(() => warm(id), 120); };
  /** Far ends of long chats are let go: more than 400 messages are not kept in the page. Says whether it did. */
  function trimTalk(id, low, top) {
    const t = K.talks[id], over = (t?.items.length || 0) - 400;
    if (over <= 0 || t.busy) return false;
    if (low) { t.items.splice(0, over); t.more = true; }
    else if (top && !t.items.slice(-over).some((m) => m.local)) { t.items.splice(t.items.length - over, over); t.newer = true; }
    else return false;
    K.ver++;
    return true;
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
    const r = await tried(() => ask({ what: 'chat', chat: id, after: lastReal(t.items) }));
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
    K.ver++;
    x.draw();
  }
  async function openThread(chat, ts) {
    K.side = { chat, th: ts };
    x.draw();
    const key = chat + ':' + ts, had = K.threads[key];
    const take = (r) => {
      // What is being sent from here stays until Slack has it.
      const mine = (K.threads[key] || []).filter((m) => m.local && !r.items.some((o) => o.mine && o.mark && o.mark === m.mark));
      K.threads[key] = [...r.items, ...mine];
      K.ver++;
      present(r.items.map((m) => m.user));
    };
    const r = await tried(() => ask({ what: 'thread', chat, ts, fresh: had && !K.stale ? true : undefined }));
    if (!r) return;
    take(r);
    x.draw();
    if (r.cached) {
      if (K.stale) return;
      const f = await tried(() => ask({ what: 'thread', chat, ts, fresh: true }));
      if (!f) return;
      take(f);
    }
    quiet({ what: 'thread_read', chat, ts, last: lastReal(K.threads[key]) });
    x.draw();
  }

  // ---- faces and pictures, fetched once they come into sight ----
  const faces = {}, wantF = new Set(), waitF = new Map(), waitP = new Map(), line = [];
  let facing = 0, pulling = 0;
  const early = new Set(); // in sight before Slack's list of people was here
  const wantFace = (u) => { wantF.add(u); clearTimeout(facing); facing = setTimeout(fetchFaces, 60); };
  const later = (map, k, node) => { if (!map.has(k)) map.set(k, new Set()); map.get(k).add(node); };
  const watch = new IntersectionObserver((all) => {
    for (const e of all) {
      if (!e.isIntersecting) continue;
      watch.unobserve(e.target);
      const f = e.target.dataset.face;
      if (f && faces[f] === undefined) { if (K.people.has(f)) wantFace(f); else early.add(f); }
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

  // Pictures are blobs, at most 150 MB of them; the least used go first, never one that is in sight in the page.
  // Six at a time, what is in sight first. One that scrolled away before its turn is asked again when it comes back.
  const pics = new Map(), tries = new Map(), going = new Set(), MOST = 150e6;
  let held = 0;
  const bytesOf = (s) => { const b = atob(s), out = new Uint8Array(b.length); for (let i = 0; i < b.length; i++) out[i] = b.charCodeAt(i); return out; };
  function keepPic(url, r) {
    const blob = new Blob([bytesOf(r.data)], { type: r.type || 'application/octet-stream' });
    pics.set(url, { src: URL.createObjectURL(blob), bytes: blob.size, used: Date.now() });
    held += blob.size;
    if (held <= MOST) return;
    const shown = new Set([...document.images].map((i) => i.src));
    for (const [u, p] of [...pics].filter((e) => e[1].src).sort((a, b) => a[1].used - b[1].used)) {
      if (held <= MOST * 0.85) break;
      if (shown.has(p.src)) continue;
      URL.revokeObjectURL(p.src); pics.delete(u); held -= p.bytes;
    }
  }
  const sight = new IntersectionObserver((all) => {
    for (const e of all) {
      const url = e.target.dataset.src;
      if (!url || pics.get(url)?.src) { sight.unobserve(e.target); continue; }
      if (e.isIntersecting) {
        if (going.has(url) || line.includes(url)) continue;
        const r = e.boundingClientRect, near = r.bottom > 0 && r.top < innerHeight;
        if (near) line.unshift(url); else line.push(url);
        pull();
      } else if ([...waitP.get(url) || []].every((n) => n === e.target || !n.isConnected)) {
        const i = line.indexOf(url);
        if (i >= 0) line.splice(i, 1);
      }
    }
  }, { rootMargin: '400px' });
  /** The size a picture takes before it is there, from Slack's own numbers or else 4:3 in 240 px. */
  function boxOf(n, w, h, most = 360) {
    const [a, b] = w > 0 && h > 0 ? [w, h] : [240, 180], k = Math.min(1, most / a, most / b);
    n.style.width = Math.max(40, Math.round(a * k)) + 'px';
    n.style.aspectRatio = `${a} / ${b}`;
    n.classList.add('sized');
    return n;
  }
  function failed(url, alt, tag, o) {
    const n = el('span.pic.bad', { role: 'img', 'aria-label': (alt || 'Ảnh') + ': không tải được' }, el('span', null, 'Không tải được ảnh · '),
      el('button.link', { type: 'button', onclick: (e) => { e.stopPropagation(); pics.delete(url); tries.delete(url); n.replaceWith(picture(url, alt, tag, o)); } }, 'Thử lại'));
    return tag === 'img.pic' ? boxOf(n, o.w, o.h) : n;
  }
  function deliver(url) {
    const p = pics.get(url);
    if (!p) return;
    for (const i of waitP.get(url) || []) {
      sight.unobserve(i);
      if (p.src) { i.src = p.src; i.classList.remove('wait'); } else if (p.dead) i.replaceWith(failed(url, i.alt, i.dataset.tag || 'img.pic', i.o || {}));
    }
    waitP.delete(url);
  }
  function pull() {
    while (pulling < 6 && line.length) {
      const url = line.shift();
      if (pics.get(url)?.src || going.has(url)) continue;
      going.add(url); pulling++;
      ask({ what: 'file', url }).then((r) => { if (!/^text\/html/i.test(r.type || '')) keepPic(url, r); else pics.set(url, { dead: true }); }, () => {
        const n = (tries.get(url) || 0) + 1;
        tries.set(url, n);
        // Once more by itself after a moment; then the owner may ask.
        if (n < 2) setTimeout(() => { if ([...waitP.get(url) || []].some((i) => i.isConnected)) { line.push(url); pull(); } }, 3000);
        else pics.set(url, { dead: true });
      }).finally(() => { pulling--; going.delete(url); deliver(url); pull(); });
    }
  }
  /** A picture: `o` has its size (w, h) and what to show until it is there (early). */
  function picture(url, alt, tag = 'img.pic', o = {}) {
    const p = pics.get(url);
    if (p?.dead) return failed(url, alt, tag, o);
    const i = el(tag, { alt: alt || '', decoding: 'async' });
    if (tag === 'img.pic') boxOf(i, o.w, o.h, o.most);
    i.dataset.src = url; i.dataset.tag = tag; i.o = o;
    if (p?.src) { p.used = Date.now(); i.decoding = 'sync'; i.src = p.src; return i; } // known already: no empty frame when its message is drawn anew
    if (o.early) { i.src = o.early; i.dataset.early = '1'; } else i.classList.add('wait');
    later(waitP, url, i);
    sight.observe(i);
    return i;
  }
  /** Pictures of a list that comes back into the page: those let go meanwhile are asked again. */
  function revive(root) {
    for (const i of root.querySelectorAll('img[data-src]')) {
      const p = pics.get(i.dataset.src);
      if (p?.src) { if (i.src !== p.src) i.src = p.src; p.used = Date.now(); continue; }
      if (p?.dead) continue;
      if (!i.dataset.early) i.removeAttribute('src');
      later(waitP, i.dataset.src, i);
      sight.observe(i);
    }
  }
  const dropPics = () => { for (const p of pics.values()) if (p.src) URL.revokeObjectURL(p.src); pics.clear(); held = 0; };
  async function save(f) {
    x.toast('Đang tải ' + f.name);
    const r = await tried(() => ask({ what: 'file', url: f.url }, 120000));
    if (!r) return;
    const url = URL.createObjectURL(new Blob([bytesOf(r.data)], { type: 'application/octet-stream' }));
    el('a', { href: url, download: f.name }).click();
    setTimeout(() => URL.revokeObjectURL(url), 60000);
  }
  /** A video or a sound, fetched only when the owner presses play. */
  const media = new Map();
  async function play(f) {
    const had = media.get(f.media || f.url);
    if (had) return had;
    const r = await ask({ what: 'file', url: f.media || f.url }, 180000);
    const src = URL.createObjectURL(new Blob([bytesOf(r.data)], { type: r.type || f.type || '' }));
    media.set(f.media || f.url, src);
    if (media.size > 4) { const [k, v] = media.entries().next().value; URL.revokeObjectURL(v); media.delete(k); }
    return src;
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

  Object.assign(z, { ask, can, groupName, tried, quiet, num, newer, isReply, recent, after1, names, load, present, put, each, marked, take, plainText, read, markRead, openChat, older, newerPage, jumpTo, openThread, face, picture, save, called, tasksOf, pending, title, at,
    isLocal, local, sizesOf, send, retry, drop, refresh, warm, warmSoon, trimTalk, revive, dropPics, play, boxOf, bytesOf, lastReal });
};
