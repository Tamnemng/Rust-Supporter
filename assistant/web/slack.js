'use strict';
/** Slack in the page: chats, threads, files and reactions as Slack has them, with the assistant beside every message. */
const slackView = (x) => {
  const { el, S, ui } = x;
  const K = { on: false, why: '', seq: null, known: false, chats: new Map(), people: new Map(), talks: {}, threads: {}, typing: {}, find: '', hits: null, inbox: null, side: null, mark: {}, act: null, emoji: null };
  const faces = {}, wanted = new Set(), pictures = {}, names = {};
  const ask = async (v, limit = 60000) => {
    const r = await x.call('slack', v, limit);
    if (r.no) throw new Error(r.no);
    return r;
  };
  const tried = async (work) => { try { return await work(); } catch (e) { x.toast(/^(closed|Failed|The |signal)/.test(e.message) ? 'Mất nối với máy tính' : e.message); return null; } };
  const num = (ts) => Number(ts || 0) * 1000;
  const newer = (a, b) => Number(a || 0) > Number(b || 0);
  const isReply = (m) => m.thread && m.thread !== m.ts;

  // ---- what is known ----
  let loading = null;
  function load() {
    return loading ||= (async () => {
      try {
        const h = await ask({ what: 'home' });
        Object.assign(K, { on: h.on, why: h.why, me: h.me, team: h.team, seq: h.seq, known: true });
        K.people = new Map(h.people.map(([id, name, real, bot, gone]) => [id, { id, name, real, bot, gone }]));
        K.chats = new Map(h.chats.map((c) => [c.id, c]));
        if (K.on && !K.emoji) ask({ what: 'emoji' }).then((r) => { K.emoji = new Map(r.text.split('\n').map((l) => l.trim().split('\t')).filter((p) => p[1])); x.draw(); }).catch(() => {});
      } finally { loading = null; }
      x.draw();
    })();
  }
  const put = (list, m) => {
    const i = list.findIndex((o) => o.ts === m.ts);
    if (i >= 0) list[i] = { ...list[i], ...m };
    else { list.push(m); list.sort((a, b) => Number(a.ts) - Number(b.ts)); }
    return i < 0;
  };
  const each = (chat, ts, f) => { for (const l of [K.talks[chat]?.items, ...Object.entries(K.threads).filter(([k]) => k.startsWith(chat + ':')).map((e) => e[1])]) { const m = l?.find((o) => o.ts === ts); if (m) f(m, l); } };

  /** What happened in Slack since the last look. */
  function take(v) {
    if (!v) return;
    K.seq = v.seq;
    if (v.again) { K.talks = {}; K.threads = {}; load().then(x.look, () => {}); return; }
    for (const n of v.news) {
      const c = K.chats.get(n.chat);
      if (n.type === 'on') { K.on = n.on; load().then(x.look, () => {}); }
      else if (n.type === 'chats') load().catch(() => {});
      else if (n.type === 'typing') { K.typing[n.chat] = { who: n.who, thread: n.thread, at: Date.now() }; setTimeout(x.draw, 6000); }
      else if (n.type === 'read' && c) { c.read = n.ts; if (!newer(c.last, n.ts)) { c.unread = false; c.n = 0; } }
      else if (n.type === 'gone') each(n.chat, n.ts, (m, l) => l.splice(l.indexOf(m), 1));
      else if (n.type === 'react') each(n.chat, n.ts, (m) => marked(m, n.name, n.on, n.mine, n.who));
      else if (n.type === 'msg') {
        const m = n.m, old = m.old; delete m.old;
        delete K.typing[n.chat];
        if (old) { each(n.chat, m.ts, (o) => { for (const k of ['files', 'marks', 'more', 'edited']) delete o[k]; Object.assign(o, m); }); continue; }
        if (!c) { load().catch(() => {}); continue; }
        if (isReply(m)) {
          const l = K.threads[n.chat + ':' + m.thread];
          if (l) put(l, m);
          const root = K.talks[n.chat]?.items.find((o) => o.ts === m.thread);
          if (root && !(newer(root.last, m.ts) || root.last === m.ts)) { root.replies = (root.replies || 0) + 1; root.last = m.ts; }
          if (m.sub !== 'thread_broadcast') { if (!m.mine) heard(c, m); continue; }
        }
        if (K.talks[n.chat]) put(K.talks[n.chat].items, m);
        c.last = m.ts;
        if (m.mine) { c.unread = false; c.n = 0; c.read = m.ts; }
        else { heard(c, m); c.unread = true; if (c.kind === 'dm' || c.kind === 'group' || m.text.includes('<@' + K.me)) c.n = (c.n || 0) + 1; }
      }
    }
    read();
  }
  /** In the app's own window a message for the owner is told as Slack would. The app stays quiet while Slack itself runs. */
  function heard(c, m) {
    const mine = m.text.includes('<@' + K.me), looked = !document.hidden && document.hasFocus() && ui.tab === 'slack' && ui.at.slack === c.id;
    if (!window.RSP || c.muted || looked || !(mine || ((c.kind === 'dm' || c.kind === 'group') && !isReply(m)))) return;
    const words = m.text.replace(/<@(\w+)(?:\|[^>]*)?>/g, (_, id) => '@' + (K.people.get(id)?.name || 'ai đó')).replace(/<[^>|]*\|([^>]*)>/g, '$1').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&amp;/g, '&').slice(0, 200);
    window.RSP.told({ slack: true, title: c.kind === 'dm' ? c.name : `${K.people.get(m.user)?.name || m.who || ''} · ${c.name}`, body: words || 'đã gửi một file', to: 'slack/' + encodeURIComponent(c.id) });
  }
  function marked(m, name, on, mine, who) {
    m.marks ||= [];
    let r = m.marks.find((o) => o.name === name);
    if (mine && r && r.me === on) return;
    if (on) { if (!r) m.marks.push(r = { name, n: 0, me: false, who: [] }); r.n++; r.who = [...(r.who || []), who]; if (mine) r.me = true; }
    else if (r) { r.n--; r.who = (r.who || []).filter((w) => w !== who); if (mine) r.me = false; if (r.n < 1) m.marks = m.marks.filter((o) => o !== r); }
  }

  /** The open chat counts as read while the page is looked at. */
  let reading = 0;
  function read() {
    const id = ui.tab === 'slack' ? ui.at.slack : null, c = K.chats.get(id), last = K.talks[id]?.items.at(-1)?.ts;
    if (!K.on || document.hidden || !c?.unread || !last || newer(c.last, last)) return;
    c.unread = false; c.n = 0; c.read = last;
    clearTimeout(reading);
    reading = setTimeout(() => ask({ what: 'mark', chat: id, ts: last }).catch(() => {}), 800);
  }
  document.addEventListener('visibilitychange', () => { read(); if (!document.hidden) x.draw(); });

  async function openChat(id) {
    if (id === 'threads') { K.inbox = (await ask({ what: 'threads' })).items; return; }
    if (id === 'search') return;
    if (!K.chats.has(id)) return;
    if (!K.talks[id]) {
      const r = await ask({ what: 'chat', chat: id });
      K.talks[id] = { items: r.items, more: r.more };
      if (r.names) names[id] = r.names;
      const c = K.chats.get(id);
      K.mark[id] = c.unread ? c.read : null;
    }
    read();
  }
  async function older(id) {
    const t = K.talks[id], b = document.querySelector('.main .body');
    if (!t || t.busy) return;
    t.busy = true;
    const r = await tried(() => ask({ what: 'chat', chat: id, before: t.items[0]?.ts }));
    t.busy = false;
    if (!r) return;
    for (const m of r.items) put(t.items, m);
    t.more = r.more;
    const was = b.scrollHeight - b.scrollTop;
    x.draw();
    const now = document.querySelector('.main .body');
    now.scrollTop = now.scrollHeight - was;
  }
  async function openThread(chat, ts) {
    K.side = { chat, th: ts };
    x.draw(true);
    const r = await tried(() => ask({ what: 'thread', chat, ts }));
    if (!r) return;
    const k = chat + ':' + ts;
    K.threads[k] = r.items;
    x.draw();
    const b = document.querySelector('.side .body');
    if (b) b.scrollTop = b.scrollHeight;
  }
  const go = (chat, thread) => { K.side = null; x.open('slack', chat); if (thread) openThread(chat, thread); };

  // ---- faces and pictures, fetched when they are first shown ----
  let facing = 0;
  function face(id, name) {
    const src = faces[id];
    if (src) return el('img.face', { src, alt: '' });
    if (src === undefined && id && K.people.has(id)) { wanted.add(id); clearTimeout(facing); facing = setTimeout(fetchFaces, 120); }
    const hue = [...String(id || name)].reduce((n, c) => (n * 31 + c.charCodeAt(0)) % 360, 7);
    const f = el('span.face', { 'aria-hidden': 'true' }, (String(name).replace(/^\[[^\]]*\]\s*/, '').trim().split(/\s+/).at(-1) || '?')[0].toUpperCase());
    f.style.background = `hsl(${hue} 42% 40%)`;
    return f;
  }
  async function fetchFaces() {
    const users = [...wanted].slice(0, 40);
    users.forEach((u) => { wanted.delete(u); faces[u] = ''; });
    try { Object.assign(faces, (await ask({ what: 'faces', users })).items); x.draw(); } catch { /* letters do as well */ }
    if (wanted.size) fetchFaces();
  }
  const line = []; let pulling = 0;
  function pull() {
    while (pulling < 3 && line.length) {
      const url = line.shift();
      pulling++;
      ask({ what: 'file', url }).then((r) => { pictures[url] = `data:${r.type};base64,${r.data}`; }, () => { pictures[url] = ''; }).finally(() => {
        pulling--;
        for (const i of document.querySelectorAll('img[data-u]')) if (i.dataset.u === url) { if (pictures[url]) i.src = pictures[url]; else i.replaceWith(el('span.lab', null, 'Không tải được ảnh')); }
        pull();
      });
    }
  }
  function picture(url, alt, props) {
    const i = el('img.pic', { alt, 'data-u': url, ...props });
    if (pictures[url]) i.src = pictures[url];
    else if (pictures[url] === undefined) { pictures[url] = null; line.push(url); pull(); }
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
  function show(f) {
    const d = el('dialog.big', { onclick: () => d.close() }, picture(f.url, f.name), el('div.row', null, el('button.btn', { onclick: () => save(f) }, 'Tải về'), el('button.btn', null, 'Đóng')));
    d.addEventListener('close', () => d.remove());
    document.body.append(d);
    d.showModal();
  }

  // ---- Slack's way of writing. Text is always set as text, never as HTML ----
  const bare = (s) => s.replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&amp;/g, '&');
  const icon = (name) => K.emoji?.get(name.split('::')[0]) || ':' + name + ':';
  const web = (url, label) => /^(https?:|mailto:|tel:)/i.test(url) ? el('a', { href: url, target: '_blank', rel: 'noopener noreferrer' }, label) : label;
  function tag(inside) {
    const cut = inside.indexOf('|'), what = cut < 0 ? inside : inside.slice(0, cut), label = cut < 0 ? '' : bare(inside.slice(cut + 1));
    if (what[0] === '@') { const id = what.slice(1), p = K.people.get(id); return el('button.at' + (id === K.me ? '.me' : ''), { onclick: () => person(id) }, '@' + (p?.name || label || id)); }
    if (what[0] === '#') { const id = what.slice(1), c = K.chats.get(id); return el('button.at', { onclick: () => c && go(id) }, '#' + (c?.name || label || id)); }
    if (what[0] === '!') return el('span.at.me', null, label || '@' + what.slice(1).split('^')[0]);
    return web(bare(what), label || bare(what).replace(/^mailto:/, ''));
  }
  function inline(s) {
    const re = /<([^<>\n]+)>|`([^`\n]+)`|(^|[^\p{L}\p{N}*])\*(?!\s)([^*\n]+?)(?<!\s)\*(?![\p{L}\p{N}*])|(^|[^\p{L}\p{N}_])_(?!\s)([^_\n]+?)(?<!\s)_(?![\p{L}\p{N}_])|(^|[^\p{L}\p{N}~])~(?!\s)([^~\n]+?)(?<!\s)~(?![\p{L}\p{N}~])|:([a-z0-9_+'-]+(?:::skin-tone-\d)?):/gu;
    const out = []; let at = 0, m;
    const add = (t) => t && out.push(bare(t));
    while ((m = re.exec(s))) {
      add(s.slice(at, m.index));
      if (m[1]) out.push(tag(m[1]));
      else if (m[2]) out.push(el('code', null, bare(m[2])));
      else if (m[4]) { add(m[3]); out.push(el('strong', null, inline(m[4]))); }
      else if (m[6]) { add(m[5]); out.push(el('em', null, inline(m[6]))); }
      else if (m[8]) { add(m[7]); out.push(el('s', null, inline(m[8]))); }
      else out.push(icon(m[9]));
      at = m.index + m[0].length;
    }
    add(s.slice(at));
    return out;
  }
  function written(text) {
    const out = [];
    String(text || '').split('```').forEach((part, i, all) => {
      if (i % 2 && i < all.length - 1) return out.push(el('pre', null, bare(part.replace(/^\n|\n$/g, '').replace(/<([^<>|\n]+)(\|[^<>\n]*)?>/g, (_, a, b) => (b ? b.slice(1) : a)))));
      let quote = [], plain = [];
      const flush = () => {
        if (quote.length) out.push(el('blockquote', null, inline(quote.join('\n'))));
        if (plain.join('').trim()) out.push(el('div.txt', null, inline(plain.join('\n').replace(/^\n+|\n+$/g, ''))));
        quote = []; plain = [];
      };
      for (const l of (i % 2 ? '```' + part : part).split('\n')) {
        const q = /^&gt; ?/.exec(l);
        if (q ? plain.length : quote.length) flush();
        (q ? quote : plain).push(q ? l.slice(q[0].length) : l);
      }
      flush();
    });
    return out;
  }
  const flat = (text) => { const d = el('div', null, written(text)); return d.textContent.replace(/\s+/g, ' ').trim(); };

  // ---- names that the assistant uses for a chat ----
  const called = (c) => { const p = K.people.get(c.user); return [names[c.id], ...(c.kind === 'dm' ? [p?.name, p?.real] : [c.name, '#' + c.name])].filter(Boolean); };
  const tasksOf = (c) => S.tasks.filter((t) => t.status !== 'closed' && (t.thread?.startsWith(c.id + ':') || called(c).includes(t.channel) || called(c).includes(t.chat) || called(c).includes(t.waits_in)));
  const pending = (c) => S.tasks.filter((t) => t.waits_in && called(c).includes(t.waits_in));
  const title = (c) => (c.kind === 'channel' ? '# ' : c.kind === 'private' ? '🔒 ' : '') + c.name;

  // ---- the assistant, from a message ----
  async function give(chat, m) {
    const box = el('textarea', { rows: 3, placeholder: 'Để trống thì trợ lý tự xem cần làm gì' }), full = el('input', { type: 'checkbox' });
    const quick = ['Soạn câu trả lời, đưa tôi xem trước', 'Kiểm tra giúp rồi trả lời', 'Sửa lỗi này rồi tạo PR'].map((t) => el('button.btn', { type: 'button', onclick: () => { box.value = t; box.focus(); } }, t));
    const ok = await x.dialog('Giao tin này cho trợ lý', [el('blockquote', null, el('b', null, m.who + ': '), flat(m.text).slice(0, 300) || '(ảnh hoặc file)'), x.field('Bạn muốn làm gì?', box), el('div.row', null, quick),
      el('label.tick', null, full, 'Giao 100%: tự làm tới cùng, tự nhắn người ta, tôi chỉ duyệt code')], 'Giao việc');
    if (!ok) return;
    const r = await tried(() => ask({ what: 'take', chat, ts: m.ts, thread: m.thread || '', text: box.value.trim(), full: full.checked }));
    if (!r) return;
    x.toast('Đã giao việc #' + r.task);
    K.side = { chat, ai: true };
    x.draw(true);
  }
  function emojis(pick) {
    const grid = el('div.emojis'), find = el('input', { placeholder: 'Tìm emoji bằng tiếng Anh, ví dụ: thumbs, heart', oninput: () => fill() });
    const often = ['+1', 'white_check_mark', 'eyes', 'pray', 'heart', 'joy', 'tada', 'fire', 'raised_hands', 'ok_hand', 'thinking_face', 'cry', 'sob', 'grin', 'clap', 'muscle', 'rocket', 'bug'];
    const d = el('dialog', null, el('h2', null, 'Chọn emoji'), x.field('Tìm', find), grid, el('div.row', null, el('button.btn', { onclick: () => d.close() }, 'Đóng')));
    const fill = () => {
      const q = find.value.trim().toLowerCase().replace(/[: ]/g, '_');
      const all = K.emoji || new Map();
      const hits = q ? [...all.keys()].filter((k) => k.includes(q)).slice(0, 96) : often.filter((k) => all.has(k));
      grid.replaceChildren(...hits.map((k) => el('button', { title: k, 'aria-label': k, onclick: () => { d.close(); pick(k); } }, all.get(k))));
    };
    fill();
    d.addEventListener('close', () => d.remove());
    document.body.append(d);
    d.showModal();
    find.focus();
  }
  function react(chat, m, name) {
    const on = !m.marks?.find((r) => r.name === name)?.me;
    each(chat, m.ts, (o) => marked(o, name, on, true, K.people.get(K.me)?.name || 'Bạn'));
    x.draw();
    tried(() => ask({ what: 'react', chat, ts: m.ts, name, on })).then((r) => { if (!r) { each(chat, m.ts, (o) => marked(o, name, !on, true, K.people.get(K.me)?.name || 'Bạn')); x.draw(); } });
  }
  async function edit(chat, m) {
    const plain = m.text.replace(/<@([A-Z0-9]+)(\|[^>]*)?>/g, (_, id) => '@' + (K.people.get(id)?.name || id)).replace(/<([^<>|]+)(\|([^<>]*))?>/g, (_, a) => a);
    const box = el('textarea', { rows: 5, value: bare(plain) });
    if (!await x.dialog('Sửa tin này', x.field('Nội dung', box), 'Lưu') || !box.value.trim()) return;
    if (await tried(() => ask({ what: 'edit', chat, ts: m.ts, text: box.value.trim() }))) x.toast('Đã sửa');
  }
  async function remove(chat, m) {
    if (!await x.sure('Xoá tin này trên Slack?', flat(m.text).slice(0, 200) || 'Tin có ảnh hoặc file', 'Xoá', true)) return;
    if (await tried(() => ask({ what: 'delete', chat, ts: m.ts }))) { each(chat, m.ts, (o, l) => l.splice(l.indexOf(o), 1)); x.draw(); }
  }
  async function person(id) {
    const p = K.people.get(id);
    if (!p || id === K.me) return;
    if (!await x.dialog(p.name, el('p', null, p.real === p.name ? '' : p.real), 'Nhắn riêng')) return;
    const r = await tried(() => ask({ what: 'open', user: id }));
    if (r) { if (!K.chats.has(r.chat)) await load(); go(r.chat); }
  }

  // ---- messages ----
  const BY = { auto: ['AI trả lời', 'Trợ lý tự viết và tự gửi, bạn chưa xem trước'], ok: ['AI soạn, bạn duyệt', 'Trợ lý viết, bạn cho gửi'], me: ['Bạn viết', 'Chính bạn viết câu này'], via: ['Gửi qua trợ lý', 'Gửi từ trước khi có ghi chú này: không rõ ai viết'] };
  function message(chat, m, prev, inThread) {
    const joined = prev && !prev.sub && !m.sub && prev.user === m.user && prev.who === m.who && prev.by === m.by && num(m.ts) - num(prev.ts) < 300000 && x.day(num(m.ts)) === x.day(num(prev.ts));
    if (/^(channel|group)_(join|leave|topic|purpose|name|archive|unarchive)$/.test(m.sub || '')) return el('p.sys', null, written(m.text), ' · ', x.clock(num(m.ts)));
    const act = (name, words, f) => el('button', { title: words, 'aria-label': words, onclick: (e) => { e.stopPropagation(); K.act = null; f(); } }, name);
    return el('article.sm' + (joined ? '.joined' : '') + (K.act === m.ts ? '.on' : '') + (m.text.includes('<@' + K.me) && !m.mine ? '.named' : ''), { onclick: (e) => { if (e.target.closest('a,button,img,summary')) return; if (!matchMedia('(hover:none)').matches) return; K.act = K.act === m.ts ? null : m.ts; x.draw(); } },
      joined ? el('span.when', null, x.clock(num(m.ts))) : face(m.user, m.who),
      el('div.what', null,
        joined ? null : el('div.by', null, el('button', { onclick: () => person(m.user) }, m.who), K.people.get(m.user)?.bot || m.sub === 'bot_message' ? el('span.app', null, 'APP') : null, BY[m.by] ? el('span.app.by-' + m.by, { title: BY[m.by][1] }, BY[m.by][0]) : null, el('time', { title: new Date(num(m.ts)).toLocaleString('vi-VN') }, x.clock(num(m.ts)))),
        written(m.text), m.edited ? el('span.lab', null, '(đã sửa)') : null,
        (m.files || []).map((f) => f.type?.startsWith('image/') && f.thumb ? el('div', null, el('button.shot', { onclick: () => show(f), 'aria-label': 'Xem ảnh ' + f.name }, picture(f.thumb, f.name)))
          : el('button.file', { onclick: () => save(f) }, el('b', null, '📄 ' + f.name), el('span', null, f.size > 1048576 ? (f.size / 1048576).toFixed(1) + ' MB' : Math.ceil((f.size || 0) / 1024) + ' KB'))),
        (m.more || []).map((a) => el('div.more', null, a.from ? el('div.lab', null, a.from) : null, a.title ? el('b', null, a.link ? web(a.link, bare(a.title)) : inline(a.title)) : null, written(a.text))),
        m.marks?.length ? el('div.marks', null, m.marks.map((r) => el('button' + (r.me ? '.me' : ''), { title: (r.who || []).join(', ') + ' · :' + r.name + ':', onclick: () => react(chat, m, r.name) }, icon(r.name), ' ', String(r.n)))) : null,
        !inThread && m.replies ? el('button.replies', { onclick: () => openThread(chat, m.ts) }, m.replies + ' trả lời', el('span', null, ' · mới nhất ' + x.ago(num(m.last)))) : null),
      el('div.acts', null, act('🤖', 'Giao cho trợ lý', () => give(chat, m)), inThread ? null : act('💬', 'Trả lời trong thread', () => openThread(chat, m.thread || m.ts)), act('👍', 'Thả 👍', () => react(chat, m, '+1')), act('😊', 'Thả emoji khác', () => emojis((n) => react(chat, m, n))),
        act('⧉', 'Chép chữ', () => navigator.clipboard?.writeText(flat(m.text)).then(() => x.toast('Đã chép'), () => {})), m.mine ? [act('✎', 'Sửa tin', () => edit(chat, m)), act('🗑', 'Xoá tin', () => remove(chat, m))] : null));
  }
  function talk(chat, items, inThread) {
    const out = []; let prev = null, told = false;
    for (const m of items) {
      if (!prev || x.day(num(prev.ts)) !== x.day(num(m.ts))) { const d = new Date(num(m.ts)); out.push(el('div.day', null, el('span', null, x.day(+d) === x.day(Date.now()) ? 'Hôm nay' : d.toLocaleDateString('vi-VN', { weekday: 'long', day: 'numeric', month: 'numeric' })))); prev = null; }
      if (!inThread && !told && K.mark[chat] && newer(m.ts, K.mark[chat]) && !m.mine) { told = true; out.push(el('div.day.new', null, el('span', null, 'Tin mới'))); prev = null; }
      out.push(message(chat, m, prev, inThread));
      prev = m;
    }
    return out;
  }

  // ---- writing ----
  const post = (chat, thread) => async (text, id, bad) => {
    try {
      const r = await ask({ what: 'post', id, chat, thread: thread || '', text });
      if (thread) { const l = K.threads[chat + ':' + thread]; if (l) put(l, r.m); }
      else if (K.talks[chat]) put(K.talks[chat].items, r.m);
      K.mark[chat] = null;
      x.sent(id);
    } catch (e) { x.toast('Chưa gửi được: ' + (e.message.startsWith('signal') || e.message === 'Failed to fetch' ? 'mất nối, bạn xem tin đã lên chưa rồi hãy gửi lại' : e.message)); bad(); }
  };
  async function upload(chat, thread, files) {
    for (const f of files) {
      if (f.size > 10e6) { x.toast(f.name + ' lớn hơn 10 MB'); continue; }
      if (!await x.sure('Gửi file này?', `${f.name || 'ảnh vừa dán'} tới ${K.chats.get(chat)?.name || 'cuộc trò chuyện này'}`, 'Gửi')) continue;
      const data = await new Promise((ok) => { const r = new FileReader(); r.onload = () => ok(r.result.split(',')[1]); r.readAsDataURL(f); });
      x.toast('Đang gửi ' + (f.name || 'ảnh'));
      if (await tried(() => ask({ what: 'upload', chat, thread: thread || '', name: f.name || 'anh.png', data, text: '' }, 180000))) x.toast('Đã gửi file');
    }
  }
  /** Names that fit what stands behind the last @. */
  function suggest(box, list) {
    const m = /(^|\s)@([^\s@][^\n@]{0,30})$/.exec(box.value.slice(0, box.selectionStart));
    const q = m && x.plain(m[2]);
    const hits = q ? [...K.people.values()].filter((p) => !p.gone && x.plain(p.name + ' ' + p.real).includes(q)).slice(0, 7) : [];
    list.replaceChildren(...hits.map((p) => el('button', { type: 'button', onpointerdown: (e) => {
      e.preventDefault();
      const to = box.selectionStart, from = to - m[2].length;
      box.value = box.value.slice(0, from) + p.name + ' ' + box.value.slice(to);
      box.setSelectionRange(from + p.name.length + 1, from + p.name.length + 1);
      list.replaceChildren();
      box.dispatchEvent(new Event('input'));
    } }, face(p.id, p.name), el('b', null, p.name), p.real !== p.name ? el('span', null, p.real) : null)));
  }
  const writer = (chat, thread, hint) => {
    const file = el('input', { type: 'file', multiple: true, hidden: true, onchange: () => { upload(chat, thread, [...file.files]); file.value = ''; } });
    return x.composer((thread ? 'th:' + thread + ':' : 'sl:') + chat, hint, post(chat, thread), { suggest, paste: (files) => upload(chat, thread, files),
      tools: (box) => [file, el('button.tool', { type: 'button', title: 'Gửi file', 'aria-label': 'Gửi file', onclick: () => file.click() }, '📎'), el('button.tool', { type: 'button', title: 'Chèn emoji', 'aria-label': 'Chèn emoji', onclick: () => emojis((n) => { box.setRangeText(K.emoji.get(n), box.selectionStart, box.selectionEnd, 'end'); box.dispatchEvent(new Event('input')); box.focus(); }) }, '😊')] });
  };

  // ---- screens ----
  async function connect() {
    if (!await x.sure('Nối thẳng với Slack?', 'Trên máy tính sẽ mở một cửa sổ để bạn tự đăng nhập Slack. Trợ lý giữ phiên đó trong kho mật khẩu Windows của máy, không đưa lên điện thoại hay lên mạng. Đây là cách nối không chính thức: quản trị Slack của công ty có thể thấy có app khác đang dùng tài khoản bạn.', 'Mở cửa sổ đăng nhập')) return;
    if (await tried(() => ask({ what: 'enter' }))) x.toast('Đã mở cửa sổ trên máy tính, bạn đăng nhập ở đó nhé');
  }
  const banner = () => K.known && !K.on ? el('div.card.join', null, el('b', null, 'Nối thẳng với Slack'), el('p', null, K.why ? 'Đang chưa nối được: ' + K.why + '.' : 'Thấy đủ kênh, thread, ảnh, và gửi thẳng không cần gõ phím trên máy.'), el('div.row', null, el('button.btn.go', { onclick: connect }, 'Nối Slack'))) : null;
  const counted = (c) => c.muted ? false : c.unread;
  function row(c) {
    const n = tasksOf(c).filter(x.waits).length;
    return el('button.chat' + (counted(c) ? '.un' : '') + (c.muted ? '.mu' : ''), { 'aria-current': String(ui.at.slack === c.id), 'data-k': c.id, onclick: () => { K.side = null; x.open('slack', c.id); } },
      c.kind === 'dm' ? face(c.user, c.name) : el('span.sign', null, c.kind === 'channel' ? '#' : c.kind === 'private' ? '🔒' : '👥'), el('span.name', null, c.name), n ? el('span.ai', { title: n + ' việc chờ bạn' }, '🤖' + n) : null, c.n && !c.muted ? el('span.badge', null, String(c.n)) : null);
  }
  const recent = (a, b) => Number(b.last || 0) - Number(a.last || 0), byName = (a, b) => a.name.localeCompare(b.name, 'vi');
  function list() {
    const all = [...K.chats.values()].filter((c) => c.name), q = x.plain(K.find);
    const box = el('input.find', { type: 'search', placeholder: 'Tìm người, kênh. Enter: tìm trong tin', 'aria-label': 'Tìm', value: K.find, 'data-k': 'find', oninput: (e) => { K.find = e.target.value; x.relist(); }, onkeydown: (e) => { if (e.key === 'Enter' && !e.isComposing && K.find.trim()) search(K.find.trim()); } });
    const rows = [];
    if (q) {
      const hits = all.filter((c) => called(c).some((n) => x.plain(n).includes(q))).sort(recent).slice(0, 30), with_ = new Set(all.filter((c) => c.kind === 'dm').map((c) => c.user));
      const people = [...K.people.values()].filter((p) => !p.gone && !p.bot && !with_.has(p.id) && p.id !== K.me && x.plain(p.name + ' ' + p.real).includes(q)).slice(0, 15);
      rows.push(hits.map(row), people.length ? [x.sect('Chưa từng nhắn'), people.map((p) => el('button.chat', { onclick: () => person(p.id) }, face(p.id, p.name), el('span.name', null, p.name)))] : null, el('button.chat', { onclick: () => search(K.find.trim()) }, el('span.sign', null, '🔎'), el('span.name', null, 'Tìm trong tin nhắn')));
    } else {
      const un = all.filter(counted).sort(recent), rest = all.filter((c) => !counted(c));
      const part = (name, l) => l.length ? [x.sect(name, 0), l.map(row)] : null;
      rows.push(el('button.chat', { 'aria-current': String(ui.at.slack === 'threads'), onclick: () => { K.side = null; x.open('slack', 'threads'); } }, el('span.sign', null, '💬'), el('span.name', null, 'Thread của bạn')),
        part('Chưa đọc', un), part('Nhắn riêng', rest.filter((c) => c.kind === 'dm' && !c.bot && !c.gone).sort(recent).slice(0, 30)), part('Kênh', rest.filter((c) => c.kind === 'channel' || c.kind === 'private').sort((a, b) => !!a.muted - !!b.muted || byName(a, b))),
        part('Nhóm', rest.filter((c) => c.kind === 'group').sort(recent).slice(0, 20)), part('App', rest.filter((c) => c.kind === 'dm' && c.bot && c.last).sort(recent).slice(0, 15)));
    }
    return [el('div.head', null, el('h1', null, K.team || 'Slack'), el('button.link', { title: 'Thôi nối thẳng với Slack', onclick: async () => { if (await x.sure('Thôi nối với Slack?', 'Trợ lý quên phiên đăng nhập này, rồi quay lại đọc thông báo Windows và gõ phím như trước.', 'Thôi nối', true) && await tried(() => ask({ what: 'leave' }))) load(); } }, 'Thôi nối')), box, el('div.rows', null, rows)];
  }
  async function search(text) {
    K.hits = null; K.asked = text; K.side = null;
    x.open('slack', 'search');
    const r = await tried(() => ask({ what: 'search', text }));
    K.hits = r?.items || [];
    x.draw();
  }
  function main(at) {
    if (at === 'threads') return x.pane(x.head('Thread của bạn', 'Những thread bạn có tham gia, mới nhất ở trên'), K.inbox ? K.inbox.length ? K.inbox.map((t) => el('div.card', null, el('div.lab', null, K.chats.has(t.chat) ? title(K.chats.get(t.chat)) : t.chat, t.unread ? ` · ${t.unread} tin mới` : ''), message(t.chat, t.root, null, true), t.last && t.last.ts !== t.root.ts ? message(t.chat, t.last, null, true) : null, el('button.link', { onclick: () => go(t.chat, t.root.ts) }, 'Mở thread'))) : el('p.empty', null, 'Chưa có thread nào.') : el('p.empty', null, 'Đang mở…'));
    if (at === 'search') return x.pane(x.head('Tìm: ' + (K.asked || ''), 'Dùng được cú pháp của Slack: from:@tên, in:#kênh, before:2026-12-01'), K.hits ? K.hits.length ? K.hits.map((m) => el('div.card', null, el('div.lab', null, (K.chats.get(m.chat)?.name || 'kênh khác') + ' · ' + new Date(num(m.ts)).toLocaleString('vi-VN')), message(m.chat, m, null, true), K.chats.has(m.chat) ? el('button.link', { onclick: () => go(m.chat, m.thread || m.ts) }, 'Mở thread') : null)) : el('p.empty', null, 'Không thấy tin nào.') : el('p.empty', null, 'Đang tìm…'));
    const c = K.chats.get(at), t = K.talks[at];
    if (!c) return x.pane(x.head('Slack', K.team || ''), el('p.empty', null, 'Chọn một cuộc trò chuyện.'));
    const n = tasksOf(c), wait = n.filter(x.waits).length, typing = K.typing[at];
    return x.pane(x.head(title(c), c.kind === 'dm' ? K.people.get(c.user)?.real || '' : c.topic, el('button.btn' + (wait ? '.go' : ''), { onclick: () => { K.side = K.side?.ai ? null : { chat: at, ai: true }; x.draw(true); } }, '🤖 Trợ lý' + (wait ? ` (${wait})` : ''))),
      [t ? t.more ? el('button.link', { onclick: () => older(at) }, 'Xem tin cũ hơn') : null : el('p.empty', null, 'Đang mở…'), t ? talk(at, t.items) : null, x.talk(x.waiting('sl:' + at)), typing && !typing.thread && Date.now() - typing.at < 6000 ? el('p.sys', null, typing.who + ' đang gõ…') : null,
        pending(c).map((t) => el('div.card.hold', null, el('b', null, `⏳ Việc #${t.task} đang chờ trả lời ở đây`), el('p', null, t.asked), el('p.dim', null, 'Phiên đã tắt hẳn. Có tin là chạy lại: rõ rồi thì làm, chưa rõ thì hỏi tiếp.'), el('button.link', { onclick: () => x.open('tasks', t.task) }, 'Mở việc này')))], writer(at, '', 'Nhắn ' + c.name));
  }
  function side(at) {
    const s = K.side, c = K.chats.get(s?.chat);
    if (!K.on || !c || s.chat !== at) return null;
    const close = el('button.btn', { 'aria-label': 'Đóng', onclick: () => { K.side = null; x.draw(true); } }, '✕');
    if (s.th) {
      const k = at + ':' + s.th, items = K.threads[k], known = S.threads.find((t) => t.key === k);
      return { key: k, kids: [el('div.head', null, el('div', null, el('h1', null, 'Thread'), el('p', null, title(c))), close), el('div.body', null, el('div.col', null, known ? x.flip('Tự trả lời thread này', known.auto, 'auto_thread', 'Có tin mới trong thread này, trợ lý trả lời ngay bằng tên bạn, không hỏi lại.', { key: k }) : null,
        items ? talk(at, items, true) : el('p.empty', null, 'Đang mở…'), x.talk(x.waiting('th:' + s.th + ':' + at)), S.tasks.filter((t) => t.thread === k && x.waits(t)).map((t) => x.cardOf(t)))), writer(at, s.th, 'Trả lời thread')] };
    }
    const tasks = tasksOf(c).sort((a, b) => x.waits(b) - x.waits(a) || b.at - a.at), direct = S.chats.find((o) => o.direct && called(c).includes(o.chat)), first = tasks[0], all = called(c).some((n) => S.settings.full_chats?.includes(n));
    return { key: at + ':ai', kids: [el('div.head', null, el('div', null, el('h1', null, 'Trợ lý'), el('p', null, title(c))), close), el('div.body', null, el('div.col', null,
      direct ? x.flip('Tự trả lời ' + c.name, direct.auto, 'auto', `Có tin mới từ ${c.name}, trợ lý trả lời ngay bằng tên bạn, không hỏi lại. Việc cần làm vẫn chờ bạn duyệt.`, { chat: direct.chat }) : null,
      el('button.flip', { role: 'switch', 'aria-checked': String(all), onclick: async () => {
        if (!all && !await x.sure('Giao 100% việc từ ' + c.name + '?', (c.kind === 'dm' ? 'Việc mới' : 'Việc mới có nhắc tên bạn') + ' ở đây thì trợ lý tự lo bằng tên bạn: trả lời, hỏi lại tới khi rõ, sửa code, tạo PR. Bạn chỉ duyệt code. Merge, deploy, ghi database vẫn hỏi bạn.', 'Giao 100%')) return;
        await tried(() => ask({ what: 'full', chat: at, on: !all }));
      } }, el('span', null, 'Giao 100% việc mới từ đây'), el('i')),
      tasks.length ? tasks.map((t) => el('div', null, x.cardOf(t), t.full ? el('p.lab', null, '🤝 Đang giao 100% · ', el('button.link', { onclick: () => x.tell({ type: 'text', task: t.task, text: 'bỏ giao 100%', id: crypto.randomUUID() }) }, 'Thôi giao')) : null, el('button.link', { onclick: () => x.open('tasks', t.task) }, 'Mở việc này'))) : el('p.empty', null, 'Chưa có việc nào từ đây. Rê chuột vào một tin (trên điện thoại thì chạm vào tin) rồi bấm 🤖 để giao.'), x.talk(x.waiting('ai:' + at)))),
      x.composer('ai:' + at, first ? 'Dặn thêm về việc #' + first.task : 'Giao việc cho trợ lý', (text, id, bad) => x.tell(first ? { type: 'text', task: first.task, text, id } : { type: 'text', text: `${text}\n(Tôi đang xem cuộc trò chuyện "${c.name}" trên Slack.)`, id }, bad))] };
  }
  const news = () => [...K.chats.values()].reduce((n, c) => n + (c.muted ? 0 : c.n || (c.unread && c.kind === 'dm' ? 1 : 0)), 0);
  return { K, load, take, openChat, banner, list, main, side, news };
};
