'use strict';
/** A conversation: what can be done with a message, the messages themselves, and the thread beside them. */
slackView.talk = (z) => {
  const { x, el, K, glyph, ib } = z;
  const myName = () => K.people.get(K.me)?.name || 'Bạn';
  const plain = (t) => z.bare(String(t || '').replace(/<@([A-Z0-9]+)(\|[^>]*)?>/g, (_, id) => '@' + (K.people.get(id)?.name || id)).replace(/<#\w+\|([^>]*)>/g, '#$1').replace(/<([^<>|]+)(\|([^<>]*))?>/g, (_, a) => a));

  // ---- what can be done with one message ----
  function react(chat, m, name) {
    let on = true;
    z.each(chat, m.ts, (o) => { on = !o.marks?.find((r) => r.name === name)?.me; });
    z.each(chat, m.ts, (o) => z.marked(o, name, on, true, myName()));
    z.usedEmoji(name);
    x.draw();
    z.tried(() => z.ask({ what: 'react', chat, ts: m.ts, name, on })).then((r) => { if (!r) { z.each(chat, m.ts, (o) => z.marked(o, name, !on, true, myName())); x.draw(); } });
  }
  async function edit(chat, m) {
    const box = el('textarea', { rows: 5, value: plain(m.text) });
    if (!await x.dialog('Sửa tin này', x.field('Nội dung', box), 'Lưu') || !box.value.trim()) return;
    if (await z.tried(() => z.ask({ what: 'edit', chat, ts: m.ts, text: box.value.trim() }))) x.toast('Đã sửa');
  }
  async function remove(chat, m) {
    if (!await x.sure('Xoá tin này trên Slack?', z.flat(m.text).slice(0, 200) || 'Tin có ảnh hoặc file', 'Xoá', true)) return;
    if (await z.tried(() => z.ask({ what: 'delete', chat, ts: m.ts }))) { z.each(chat, m.ts, (o, l) => l.splice(l.indexOf(o), 1)); x.draw(); }
  }
  async function flag(chat, m, what, key) {
    const on = !m[key];
    z.each(chat, m.ts, (o, l) => { l[l.indexOf(o)] = { ...o, [key]: on }; });
    x.draw();
    if (!await z.tried(() => z.ask({ what, chat, ts: m.ts, on }))) { z.each(chat, m.ts, (o, l) => { l[l.indexOf(o)] = { ...o, [key]: !on }; }); x.draw(); return; }
    if (what === 'save') { K.v.saved = null; x.toast(on ? 'Đã lưu lại' : 'Đã bỏ lưu'); }
    if (what === 'pin') delete K.v['pins:' + chat];
  }
  async function unread(chat, m) {
    const c = K.chats.get(chat), items = K.talks[chat]?.items || [], i = items.findIndex((o) => o.ts === m.ts);
    const before = i > 0 ? items[i - 1].ts : String(Math.floor(Number(m.ts)) - 1) + '.000000';
    if (!c || !await z.tried(() => z.ask({ what: 'unread', chat, ts: m.ts }))) return;
    Object.assign(c, { unread: true, read: before });
    K.mark[chat] = before; K.hold = chat;
    x.draw();
  }
  async function forward(chat, m) {
    const list = [...K.chats.values()].filter((c) => c.name && !c.gone).sort(z.recent).slice(0, 400);
    const to = el('input', { autocomplete: 'off', placeholder: 'Tên kênh hoặc người' }), say = el('textarea', { rows: 2, placeholder: 'Thêm lời nhắn, không bắt buộc' }), why = el('p.say.bad', { role: 'alert' });
    to.setAttribute('list', 'sl-to');
    const pick = () => list.find((c) => z.title(c) === to.value.trim() || c.name === to.value.trim());
    const ok = await x.dialog('Chuyển tiếp tin', [el('blockquote', null, z.flat(m.text).slice(0, 300) || '(ảnh hoặc file)'), x.field('Gửi tới', to), el('datalist', { id: 'sl-to' }, list.map((c) => el('option', { value: z.title(c) }))), x.field('Lời nhắn', say), why],
      'Chuyển tiếp', false, () => { why.textContent = pick() ? '' : 'Chọn một kênh hoặc người trong danh sách.'; return !why.textContent; });
    const c = ok && pick();
    if (c && await z.tried(() => z.ask({ what: 'forward', chat, ts: m.ts, to: c.id, text: say.value.trim() }))) x.toast('Đã chuyển tới ' + c.name);
  }
  function remind(chat, m, at) {
    const when = [['Sau 20 phút', 'in 20 minutes'], ['Sau 1 giờ', 'in 1 hour'], ['Sau 3 giờ', 'in 3 hours'], ['9 giờ sáng mai', 'tomorrow at 9am'], ['Thứ 2 tuần sau', 'next Monday at 9am']];
    z.menu(at, ['Nhắc tôi về tin này', ...when.map(([w, en]) => [w, async () => {
      const l = z.can('link') ? await z.quiet({ what: 'link', chat, ts: m.ts }) : null;
      const about = (l?.url || z.flat(m.text).slice(0, 80) || 'tin này').replace(/"/g, "'");
      if (await z.tried(() => z.ask({ what: 'command', chat, thread: '', text: `/remind me "${about}" ${en}` }))) x.toast('Đã hẹn nhắc: ' + w.toLowerCase());
    }])], 'Nhắc tôi');
  }
  /** The owner gives a message to the assistant. */
  async function give(chat, m) {
    const box = el('textarea', { rows: 3, placeholder: 'Để trống thì trợ lý tự xem cần làm gì' }), full = el('input', { type: 'checkbox' });
    const quick = ['Soạn câu trả lời, đưa tôi xem trước', 'Kiểm tra giúp rồi trả lời', 'Sửa lỗi này rồi tạo PR'].map((t) => el('button.btn', { type: 'button', onclick: () => { box.value = t; box.focus(); } }, t));
    const ok = await x.dialog('Giao tin này cho trợ lý', [el('blockquote', null, m.who ? el('b', null, m.who + ': ') : null, z.flat(m.text).slice(0, 300) || '(ảnh hoặc file)'), x.field('Bạn muốn làm gì?', box), el('div.row', null, quick),
      el('label.tick', null, full, 'Giao 100%: tự làm tới cùng, tự nhắn người ta, tôi chỉ duyệt code')], 'Giao việc');
    if (!ok) return;
    const r = await z.tried(() => z.ask({ what: 'take', chat, ts: m.ts, thread: m.thread || '', text: box.value.trim(), full: full.checked }));
    if (!r) return;
    x.toast('Đã giao việc #' + r.task);
    K.side = { chat, ai: true };
    x.draw();
  }
  async function dmWith(id) {
    const r = await z.tried(() => z.ask({ what: 'open', user: id }));
    if (!r) return;
    if (!K.chats.has(r.chat)) await z.load();
    x.open('slack', r.chat);
  }
  async function person(id) {
    const p = K.people.get(id);
    if (!p) return;
    const more = await z.quiet({ what: 'person', user: id }) || {}, pr = K.pres[id] || {};
    let local = '';
    try { if (more.tz) local = new Date().toLocaleTimeString('vi-VN', { timeZone: more.tz, hour: '2-digit', minute: '2-digit' }); } catch { /* an unknown zone */ }
    const said = more.text || pr.text, sign = more.emoji || pr.emoji;
    const ok = await x.dialog(p.name, [el('div.prof', null, z.face(id, p.name), el('div', null, el('b', null, more.real || p.real), more.title ? el('p.dim', null, more.title) : null,
      el('p.dim', null, pr.on ? '● Đang hoạt động' : '○ Vắng mặt', pr.dnd ? ' · tạm dừng thông báo' : ''))),
      said || sign ? el('p', null, sign ? z.icon(String(sign).replace(/:/g, '')) : null, ' ', said || '') : null, local ? el('p.dim', null, 'Giờ ở chỗ họ: ' + local) : null,
      more.email ? el('p', null, z.web('mailto:' + more.email, more.email)) : null, more.phone ? el('p', null, z.web('tel:' + more.phone, more.phone)) : null], id === K.me ? 'Đóng' : 'Nhắn riêng');
    if (ok && id !== K.me) dmWith(id);
  }
  function moreMenu(chat, m, at) {
    const can = z.can;
    z.menu(at, [
      m.mine ? ['Sửa tin', () => edit(chat, m)] : null,
      can('pin') ? [m.pinned ? 'Bỏ ghim' : 'Ghim vào kênh', () => flag(chat, m, 'pin', 'pinned')] : null,
      can('link') ? ['Chép link', () => z.copyLink(chat, m.ts)] : null,
      ['Chép chữ', () => navigator.clipboard?.writeText(z.flat(m.text)).then(() => x.toast('Đã chép'), () => {})],
      can('unread') && !m.thread ? ['Đánh dấu chưa đọc từ đây', () => unread(chat, m)] : null,
      can('command') ? ['Nhắc tôi về tin này…', () => remind(chat, m, at)] : null,
      m.mine ? '-' : null, m.mine ? ['Xoá tin', () => remove(chat, m), { bad: true }] : null,
    ], 'Thêm thao tác');
  }

  // ---- pictures, with a viewer that zooms, steps and downloads ----
  // A picture without a small copy shows itself, up to 10 MB; one Slack is still preparing waits in a box of its size.
  const isPic = (f) => /^image\//.test(f.type || '') && !!(f.thumb || f.early || (f.url && (f.size || 0) <= 10e6));
  function viewer(chat, f) {
    const all = (K.talks[chat]?.items || []).flatMap((m) => (m.files || []).filter((o) => isPic(o) && o.url));
    let i = Math.max(0, all.findIndex((o) => o.url === f.url)), zoom = 1;
    if (!all.length) all.push(f);
    const stage = el('div.vimg'), cap = el('span.nm');
    const size = () => { const p = stage.firstChild; if (p?.style) p.style.transform = `scale(${zoom})`; };
    const show = () => { const g = all[i]; zoom = 1; stage.replaceChildren(z.picture(g.url, g.name, 'img.vp', { early: g.early })); cap.textContent = g.name + (all.length > 1 ? ` (${i + 1}/${all.length})` : ''); size(); };
    const step = (n) => { i = (i + n + all.length) % all.length; show(); };
    const zoomBy = (n) => { zoom = Math.max(0.25, Math.min(6, n ? zoom * n : 1)); size(); };
    const d = el('dialog.viewer', { 'aria-label': 'Xem ảnh', onkeydown: (e) => {
      if (e.key === 'ArrowLeft') step(-1); else if (e.key === 'ArrowRight') step(1); else if (e.key === '+' || e.key === '=') zoomBy(1.25); else if (e.key === '-') zoomBy(0.8); else if (e.key === '0') zoomBy(0);
    } }, el('div.vbar', null, cap, all.length > 1 ? [ib('back', 'Ảnh trước', () => step(-1)), ib('fwd', 'Ảnh sau', () => step(1))] : null,
      el('button.ib', { type: 'button', 'aria-label': 'Thu nhỏ', title: 'Thu nhỏ', onclick: () => zoomBy(0.8) }, '−'), el('button.ib', { type: 'button', 'aria-label': 'Phóng to', title: 'Phóng to', onclick: () => zoomBy(1.25) }, '+'),
      el('button.btn', { type: 'button', onclick: () => zoomBy(0) }, 'Vừa khung'), el('button.btn', { type: 'button', onclick: () => z.save(all[i]) }, 'Tải về'), ib('close', 'Đóng', () => d.close())), stage);
    d.addEventListener('close', () => d.remove());
    document.body.append(d);
    show();
    d.showModal();
  }

  // ---- other files: shown in web/view.html, a sandboxed page that reaches nothing and gets only the bytes ----
  const DOC = /\.(xlsx|xlsm|xlsb|xls|ods|csv|tsv|docx|docm|dotx|doc|rtf|pptx|pptm|ppsx|potx|ppsm|potm|ppt|pdf|glb|gltf|obj|stl|fbx|ply|html?|xhtml|md|markdown|txt|log|jsonl?|xml|ya?ml|toml|ini|cfg|conf|js|mjs|ts|tsx|jsx|css|scss|rs|py|go|java|kt|c|h|cpp|hpp|cs|rb|php|sh|ps1|bat|sql|swift|lua|diff|patch|srt|vtt|zip|mp3|wav|ogg|oga|m4a|aac|flac|opus|mp4|webm|mov|m4v|ogv|svg|png|jpe?g|gif|webp|bmp|avif)$/i;
  const canDoc = (f) => !!f?.url && !isPic(f) && DOC.test(f.name || '');
  const MOST = 50e6;
  const bytesOf = (b64) => { const s = atob(b64), out = new Uint8Array(s.length); for (let i = 0; i < s.length; i++) out[i] = s.charCodeAt(i); return out; };
  // The app on the computer may open a file itself; a shell that says it cannot is not asked.
  // A file from somebody else is started by an app of this computer only when the shell offers it; it does not today.
  const canOpen = () => window.RSP?.can?.('open_file') === true;
  /** A file of a message or of the Files view, in a large overlay; the arrow keys step through the files of the same chat. */
  function docView(chat, f, list) {
    const all = list
      ? list.filter((o) => canDoc(o) && (!chat || o.chat === chat)).map((o) => ({ f: o, user: o.user, ts: o.ts }))
      : (K.talks[chat]?.items || []).flatMap((m) => (m.files || []).filter(canDoc).map((o) => ({ f: o, user: m.user, ts: m.ts })));
    let i = all.findIndex((o) => o.f.url === f.url);
    if (i < 0) { all.unshift({ f, user: f.user, ts: f.ts }); i = 0; }
    let frame = null, got = null, timer = 0, seq = 0;
    const cap = el('span.nm'), from = el('span.dim'), place = el('div');
    Object.assign(place.style, { flex: '1', minHeight: '0', display: 'flex', flexDirection: 'column', background: 'var(--bg)' });
    const save = () => {
      if (!got) return z.save(all[i].f);
      const url = URL.createObjectURL(new Blob([bytesOf(got.data)], { type: 'application/octet-stream' }));
      el('a', { href: url, download: got.name }).click();
      setTimeout(() => URL.revokeObjectURL(url), 60000);
    };
    const openBtn = canOpen() ? el('button.btn', { type: 'button', disabled: true, onclick: () => { if (!got) return; window.RSP.ask('open_file', { name: got.name, data: got.data }); x.toast('Đang mở bằng app trên máy…'); } }, 'Mở bằng app trên máy') : null;
    const step = (n) => { if (all.length < 2) return; i = (i + n + all.length) % all.length; show(); };
    function key(k) {
      if (k === 'ArrowLeft') step(-1); else if (k === 'ArrowRight') step(1); else if (k === 'Escape') d.close();
    }
    const d = el('dialog.viewer', { 'aria-label': 'Xem file', onkeydown: (e) => {
      if (/^(INPUT|TEXTAREA)$/.test(e.target.tagName)) return;
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'f' && frame) { e.preventDefault(); frame.contentWindow?.postMessage({ rsp: 'find' }, '*'); frame.focus(); return; }
      if (!e.altKey && !e.ctrlKey && !e.metaKey && (e.key === 'ArrowLeft' || e.key === 'ArrowRight')) { e.preventDefault(); key(e.key); }
    } }, el('div.vbar', null, el('span.nm', null, cap, ' ', from), all.length > 1 ? [ib('back', 'File trước', () => step(-1)), ib('fwd', 'File sau', () => step(1))] : null,
      el('button.btn', { type: 'button', onclick: save }, 'Tải về'), openBtn, ib('close', 'Đóng', () => d.close())), place);
    function gone(why) {
      clearTimeout(timer);
      frame?.remove(); frame = null;
      const p = el('div', null, el('p', null, why), el('div.row', null, el('button.btn.go', { type: 'button', onclick: save }, 'Tải về')));
      Object.assign(p.style, { padding: '24px', display: 'grid', gap: '12px', maxWidth: '560px' });
      place.replaceChildren(p);
    }
    function send() {
      if (!frame || !got) return;
      const bin = bytesOf(got.data), css = getComputedStyle(document.documentElement), colors = {};
      for (const k of ['--bg', '--card', '--code', '--ink', '--soft', '--line', '--accent', '--on', '--link', '--hl', '--field', '--menu', '--hover', '--alert', '--good']) colors[k] = css.getPropertyValue(k).trim();
      frame.contentWindow.postMessage({ rsp: 'show', name: got.name, size: bin.length, bytes: bin.buffer, theme: document.documentElement.dataset.theme === 'light' ? 'light' : 'dark', colors }, '*', [bin.buffer]);
      clearTimeout(timer);
      // A file that does not open in time is stopped: the page that shows it is taken away.
      timer = setTimeout(() => gone('File này mở quá lâu nên đã dừng.'), 45000);
    }
    function hear(e) {
      if (!frame || e.source !== frame.contentWindow) return;
      const m = e.data || {};
      if (m.rsp === 'ready') send();
      else if (m.rsp === 'done') { clearTimeout(timer); if (d.contains(document.activeElement) || document.activeElement === document.body) frame.focus(); }
      else if (m.rsp === 'fail') { clearTimeout(timer); gone(String(m.why || 'Không mở được file này.').slice(0, 300)); }
      else if (m.rsp === 'key') key(m.key);
      else if (m.rsp === 'link') link(m.url);
    }
    async function link(url) {
      let u;
      try { u = new URL(String(url)); } catch { return; }
      if (!['http:', 'https:', 'mailto:'].includes(u.protocol) || u.href.length > 2048) return;
      if (!await x.sure('Mở link trong file?', `${u.href}\nLink này nằm trong file người khác gửi. Chỉ mở khi bạn tin nó.`, 'Mở')) return;
      el('a', { href: u.href, target: '_blank', rel: 'noopener noreferrer' }).click();
    }
    async function show() {
      const mine = ++seq, o = all[i];
      cap.textContent = o.f.name + (all.length > 1 ? ` (${i + 1}/${all.length})` : '');
      from.textContent = [K.people.get(o.user)?.name, o.ts ? new Date(z.num(o.ts)).toLocaleString('vi-VN', { dateStyle: 'short', timeStyle: 'short' }) : ''].filter(Boolean).join(' · ');
      got = null;
      if (openBtn) openBtn.disabled = true;
      clearTimeout(timer);
      frame?.remove(); frame = null;
      if (o.f.size > MOST) return gone('File lớn hơn 50 MB nên không xem ở đây. Bạn tải về để mở trên máy.');
      const wait = el('p.dim', { role: 'status' }, 'Đang tải ' + o.f.name + '…');
      wait.style.padding = '24px';
      place.replaceChildren(wait);
      let r;
      try { r = await z.ask({ what: 'file', url: o.f.url }, 120000); } catch (e) { if (mine === seq) gone(e.message || 'Không tải được file.'); return; }
      if (mine !== seq || !d.open) return;
      if (!r?.data || r.data.length > MOST * 4 / 3 + 4) return gone(r?.data ? 'File lớn hơn 50 MB nên không xem ở đây. Bạn tải về để mở trên máy.' : 'Không tải được file.');
      got = { name: o.f.name, data: r.data };
      if (openBtn) openBtn.disabled = false;
      frame = el('iframe', { src: 'view', title: 'Nội dung ' + o.f.name, sandbox: 'allow-scripts', referrerPolicy: 'no-referrer' });
      Object.assign(frame.style, { flex: '1', width: '100%', minHeight: '0', border: '0', background: 'var(--bg)' });
      place.replaceChildren(frame);
      timer = setTimeout(() => gone('Trang xem file không trả lời.'), 15000);
    }
    addEventListener('message', hear);
    d.addEventListener('close', () => { seq++; removeEventListener('message', hear); clearTimeout(timer); frame?.remove(); d.remove(); });
    document.body.append(d);
    d.showModal();
    show();
  }

  Object.assign(z, { react, edit, remove, flag, unread, forward, remind, give, dmWith, person, moreMenu, viewer, isPic, plain, doc: docView, canDoc });
};


/** Messages as Slack draws them. Each is drawn once and drawn again only when it changed. */
slackView.lines = (z) => {
  const { x, el, K, glyph } = z;
  const BY = { auto: ['AI trả lời', 'Trợ lý tự viết và tự gửi, bạn chưa xem trước'], ok: ['AI soạn, bạn duyệt', 'Trợ lý viết, bạn cho gửi'], me: ['Tôi', 'Chính bạn viết câu này'], via: ['Gửi qua trợ lý', 'Gửi từ trước khi có ghi chú này: không rõ ai viết'] };
  const QUICK = ['white_check_mark', 'eyes', 'raised_hands'];
  const SYS = /^(channel|group)_(join|leave|topic|purpose|name|archive|unarchive)$/;
  const size = z.size = (n) => n > 1048576 ? (n / 1048576).toFixed(1) + ' MB' : Math.ceil((n || 0) / 1024) + ' KB';
  const DAYS = ['Chủ nhật', 'Thứ 2', 'Thứ 3', 'Thứ 4', 'Thứ 5', 'Thứ 6', 'Thứ 7'];
  function dayName(t) {
    const d = new Date(t), today = x.day(Date.now()), y = x.day(Date.now() - 864e5);
    if (x.day(t) === today) return 'Hôm nay';
    if (x.day(t) === y) return 'Hôm qua';
    return DAYS[d.getDay()] + ', ' + d.toLocaleDateString('vi-VN', { day: 'numeric', month: 'numeric', year: d.getFullYear() === new Date().getFullYear() ? undefined : 'numeric' });
  }
  // Who wrote a message the owner sent: only while the assistant is open.
  const label = (m) => z.on() && BY[m.by] ? el('span.by-' + m.by + '.who', { title: BY[m.by][1] }, BY[m.by][0]) : null;

  // ---- files: pictures at their size from the start, a card for the others, sound and video played in place ----
  const KINDS = [['pdf', /^pdf$/, 'PDF', 'PDF'], ['word', /^(docx?|docm|dotx|rtf|odt|pages)$/, 'Tài liệu Word', 'W'], ['excel', /^(xlsx?|xlsm|xlsb|csv|tsv|ods|numbers)$/, 'Bảng tính Excel', 'X'],
    ['ppt', /^(pptx?|pptm|ppsx|potx|odp|key)$/, 'Trình chiếu PowerPoint', 'P'], ['zip', /^(zip|rar|7z|gz|tgz|tar|bz2)$/, 'File nén', 'ZIP'], ['text', /^(txt|md|markdown|log|rst)$/, 'Văn bản', 'TXT'],
    ['code', /^(js|mjs|ts|tsx|jsx|json|jsonl|css|scss|html?|xml|ya?ml|toml|ini|rs|py|go|java|kt|c|h|cpp|hpp|cs|rb|php|sh|ps1|bat|sql|swift|lua|diff|patch)$/, 'Code', '</>'],
    ['pic', /^(png|jpe?g|gif|webp|bmp|avif|heic|heif|svg|tiff?)$/, 'Ảnh', 'IMG'], ['media', /^(mp4|webm|mov|m4v|mp3|m4a|wav|ogg|oga|aac|flac|opus)$/, 'Âm thanh, video', '▶']];
  const kindOf = (f) => { const e = String(f.ext || f.name?.split('.').pop() || '').toLowerCase(); return KINDS.find((k) => k[1].test(e)) || ['other', null, f.pretty || 'File', (e || 'file').slice(0, 4).toUpperCase()]; };
  const dur = (ms) => ms > 0 ? `${Math.floor(ms / 60000)}:${String(Math.round(ms / 1000) % 60).padStart(2, '0')}` : '';
  function card(chat, f) {
    const [k, , words, mark] = kindOf(f), open = !!f.url && !f.local;
    return el('button.file.k-' + k, { type: 'button', disabled: !open, 'aria-label': (z.canDoc(f) ? 'Xem ' : 'Tải ') + (f.name || 'file'), onclick: () => z.canDoc(f) ? z.doc(chat, f) : z.save(f) },
      el('span.frow', null, el('span.fi', { 'aria-hidden': 'true' }, mark), el('span.fb', null, el('b', null, f.name || 'File'), el('span.dim', null, [words, f.size ? size(f.size) : ''].filter(Boolean).join(' · ')))),
      // The first lines as plain words; Slack's coloured copy is HTML and is never used.
      f.lines ? el('pre.fl', null, f.lines) : null,
      f.pdf ? el('span.fp', null, z.picture(f.pdf, '', 'img.pic', { w: f.pw, h: f.ph, most: 280 })) : null);
  }
  function mediaNode(f) {
    const video = /^video\//.test(f.type || '') || (/^(mp4|webm|mov|m4v)$/i.test(f.ext || '') && !/^audio\//.test(f.type || ''));
    const box = el('div.media' + (video ? '.vid' : '.aud'));
    const btn = el('button.play', { type: 'button', 'aria-label': 'Phát ' + (f.name || ''), title: 'Phát', disabled: !f.url || f.local }, '▶');
    btn.addEventListener('click', async (e) => {
      e.stopPropagation();
      btn.disabled = true; btn.textContent = '…';
      try {
        const src = await z.play(f), m = el(video ? 'video' : 'audio', { controls: true, src, preload: 'auto' });
        if (video) z.boxOf(m, f.w, f.h);
        box.replaceChildren(m);
        m.play?.().catch(() => {});
      } catch (err) { btn.disabled = false; btn.textContent = '▶'; x.toast(err.message || 'Không phát được'); }
    });
    if (video) box.append(f.poster ? z.picture(f.poster, f.name, 'img.pic', { w: f.w, h: f.h }) : z.boxOf(el('span.pic.ph'), f.w, f.h), btn);
    else box.append(btn, el('span.fb', null, el('b', null, f.name || 'Âm thanh'), el('span.dim', null, [dur(f.dur), f.size ? size(f.size) : ''].filter(Boolean).join(' · '))));
    return box;
  }
  function fileNode(chat, f) {
    if (isPicFile(f)) {
      const img = z.picture(f.thumb || f.url, f.name, 'img.pic', { w: f.w, h: f.h, early: f.early });
      return el('button.shot', { type: 'button', 'aria-label': 'Xem ảnh ' + (f.name || ''), onclick: () => f.url && z.viewer(chat, f) }, img);
    }
    // Slack says nothing of it yet: a box of a picture's size, until it does.
    if (f.wait) return el('span.shot.wait', { role: 'img', 'aria-label': 'Slack đang chuẩn bị file' }, z.boxOf(el('span.pic.ph'), f.w, f.h));
    if (f.media && (/^(video|audio)\//.test(f.type || '') || f.dur)) return mediaNode(f);
    return card(chat, f);
  }
  const isPicFile = (f) => z.isPic(f);
  /** A message on its way: a word at its corner, which takes no room, and the owner's buttons when it did not go. */
  function localLine(m) {
    const words = { files: 'Đang gửi…', slow: 'Đang gửi…', failed: 'Chưa gửi được', maybe: 'Mất nối giữa chừng: tin CÓ THỂ đã gửi rồi' }[m.state];
    if (!words) return null;
    const bad = m.state === 'failed' || m.state === 'maybe', b = (w, f) => el('button.link', { type: 'button', onclick: f }, w);
    return el('div.lst' + (bad ? '.bad' : ''), { role: bad ? 'alert' : 'status', title: m.why || '' }, el('span', null, words + (m.state === 'failed' && m.why ? ': ' + m.why : '')),
      m.state === 'failed' ? [b('Gửi lại', () => z.retry(m)), b('Bỏ', () => z.drop(m))] : null,
      m.state === 'maybe' ? [b('Xem lại', () => m.thread ? z.openThread(m.chat, m.thread) : z.refresh(m.chat)), b('Bỏ', () => z.drop(m))] : null);
  }

  function message(chat, m, joined, inThread) {
    const when = new Date(z.num(m.ts));
    if (SYS.test(m.sub || '')) return el('div.sys', { 'data-ts': m.ts }, z.written(m.text), el('span.dim', null, ' · ', x.clock(+when)));
    const p = K.people.get(m.user), pr = K.pres[m.user], bot = !!p?.bot || m.sub === 'bot_message';
    const textless = bot && m.blocks?.some((b) => ['text', 'list', 'quote', 'code'].includes(b?.t));
    const time = el('time', { dateTime: when.toISOString(), title: when.toLocaleString('vi-VN') }, x.clock(+when));
    const files = (m.files || []).map((f) => fileNode(chat, f));
    const more = m.blocks?.length ? z.blocks(m.blocks) : (m.more || []).map((a) => el('div.more', null, a.from ? el('div.lab', null, a.from) : null, a.title ? el('b', null, a.link ? z.web(a.link, z.bare(a.title)) : z.inline(a.title)) : null, z.written(a.text)));
    const marks = m.marks?.length ? el('div.marks', null, m.marks.map((r) => el('button' + (r.me ? '.me' : ''), { type: 'button', 'aria-pressed': String(!!r.me), title: (r.who || []).join(', ') + ' đã thả :' + r.name + ':', 'aria-label': `:${r.name}: ${r.n} người`, onclick: () => z.react(chat, m, r.name) }, z.icon(r.name), el('span', null, String(r.n)))),
      el('button.add', { type: 'button', title: 'Thả emoji', 'aria-label': 'Thả emoji', onclick: () => z.emojis((n) => z.react(chat, m, n)) }, glyph('emoji', 16))) : null;
    const thread = !inThread && m.replies ? el('button.tline', { type: 'button', onclick: () => z.openThread(chat, m.ts) }, (m.users || []).slice(0, 4).map((u) => z.face(u, K.people.get(u)?.name)),
      el('b', null, m.replies + ' trả lời'), el('span.dim', null, 'Trả lời mới nhất ' + (x.day(z.num(m.last)) === x.day(Date.now()) ? 'lúc ' + x.clock(z.num(m.last)) : x.ago(z.num(m.last)))), el('span.view', null, 'Xem thread')) : null;
    const flags = m.saved || m.pinned ? el('div.flag', null, m.saved ? '🔖 Đã lưu' : null, m.saved && m.pinned ? ' · ' : null, m.pinned ? '📌 Đã ghim' : null) : null;
    return el('article.msg' + (joined ? '.joined' : '') + (m.text.includes('<@' + K.me) && !m.mine ? '.named' : '') + (m.saved ? '.saved' : '') + (m.local ? '.local.s-' + m.state : ''), { 'data-ts': m.ts, tabIndex: -1 }, flags, m.local ? localLine(m) : null,
      el('div.mrow', null,
        joined ? el('span.when', { 'aria-hidden': 'true' }, x.clock(+when)) : el('button.fbtn', { type: 'button', tabIndex: -1, 'aria-label': 'Xem ' + (m.who || ''), onclick: () => z.person(m.user) }, z.face(m.user, m.who)),
        el('div.mb', null,
          joined ? (z.on() && BY[m.by] ? el('div.by.small', null, label(m)) : null) : el('div.by', null, el('button.nm', { type: 'button', onclick: () => z.person(m.user) }, m.who || p?.name || ''),
            pr?.emoji ? el('span.se', { title: pr.text || '' }, z.icon(String(pr.emoji).replace(/:/g, ''))) : null, bot ? el('span.app', null, 'APP') : null, time, label(m)),
          !inThread && (m.sub === 'thread_broadcast' || m.root) ? el('div.rt', null, 'đã trả lời một thread: ', el('button.link', { type: 'button', onclick: () => z.openThread(chat, m.thread) }, z.flat(m.root?.text || '').slice(0, 90) || 'xem thread')) : null,
          textless ? null : z.written(m.text), m.edited ? el('span.ed', null, '(đã sửa)') : null, files, more, marks, thread)));
  }

  // ---- one bar of actions, moved to the message under the mouse or the focus ----
  function hover(list, chat, inThread, find) {
    let on = null, hb = null;
    const btn = (kid, words, f) => el('button', { type: 'button', title: words, 'aria-label': words, onclick: (e) => { e.stopPropagation(); f(e); } }, kid);
    const put = (art) => {
      if (art === on && hb?.isConnected) return;
      const m = find(art.dataset.ts);
      if (!m || m.local) return;
      hb?.remove();
      on = art;
      hb = el('div.hb', { role: 'toolbar', 'aria-label': 'Thao tác với tin' },
        QUICK.map((n) => btn(z.icon(n), 'Thả :' + n + ':', () => z.react(chat, m, n))), btn(glyph('emoji', 18), 'Thả emoji khác', () => z.emojis((n) => z.react(chat, m, n))),
        inThread ? null : btn(glyph('thread', 18), 'Trả lời trong thread', () => z.openThread(chat, m.thread || m.ts)),
        z.can('forward') ? btn(glyph('forward', 18), 'Chuyển tiếp', () => z.forward(chat, m)) : null,
        z.can('save') ? btn(glyph('saved', 18), m.saved ? 'Bỏ lưu' : 'Lưu lại', () => z.flag(chat, m, 'save', 'saved')) : null,
        z.on() ? el('button.give', { type: 'button', title: 'Giao việc cho trợ lý', 'aria-label': 'Giao việc cho trợ lý', onclick: (e) => { e.stopPropagation(); z.give(chat, m); } }, '🤖 Giao việc') : null,
        btn(glyph('dots', 18), 'Thêm', (e) => z.moreMenu(chat, m, e.currentTarget)));
      art.append(hb);
    };
    list.addEventListener('pointerover', (e) => { if (e.pointerType === 'touch') return; const a = e.target.closest?.('article.msg'); if (a && list.contains(a)) put(a); });
    list.addEventListener('focusin', (e) => { const a = e.target.closest?.('article.msg'); if (a) put(a); });
    // A finger taps a message to show its bar.
    list.addEventListener('click', (e) => { if (!matchMedia('(hover:none)').matches || e.target.closest('a,button,img,label,input')) return; const a = e.target.closest('article.msg'); if (a) put(a); });
    list.addEventListener('keydown', (e) => {
      const a = e.target.closest?.('article.msg');
      if (!a || e.target !== a || !['ArrowUp', 'ArrowDown'].includes(e.key)) return;
      e.preventDefault();
      const all = [...list.querySelectorAll('article.msg')], i = all.indexOf(a), n = all[i + (e.key === 'ArrowDown' ? 1 : -1)];
      if (n) { a.tabIndex = -1; n.tabIndex = 0; n.focus(); }
    });
  }

  // What does not change of a message is turned into words once.
  const said = new WeakMap();
  const once = (o, f) => { if (!o) return ''; let s = said.get(o); if (s == null) said.set(o, s = f(o)); return s; };
  const fileSig = (l) => l.map((f) => [f.id, f.thumb, f.url, f.name, f.size, f.wait ? 1 : 0, f.early ? 1 : 0, f.w, f.h, f.media, f.pdf, f.lines ? f.lines.length : 0].join(':')).join('|');
  let customs = null, customN = 0;
  /** What every message depends on: emoji, the assistant, what this assistant can do. */
  function baseSig() {
    if (customs !== K.custom) { customs = K.custom; customN = Object.keys(K.custom).length; }
    return (K.emoji ? 1 : 0) + ':' + customN + ':' + K.lack.size + ':' + (z.on() ? 1 : 0);
  }
  /** The same node with what a new drawing has: whatever points at it stays, and the list does not move it. */
  function morph(old, n) {
    for (const a of [...old.attributes]) if (!n.hasAttribute(a.name)) old.removeAttribute(a.name);
    for (const a of n.attributes) if (old.getAttribute(a.name) !== a.value) old.setAttribute(a.name, a.value);
    old.replaceChildren(...n.childNodes);
  }

  /** The nodes of a list of messages, from what is kept where nothing changed. Notes of the assistant go in at their time. */
  function fill(st, chat, items, inThread, notes) {
    const out = [], mark = inThread ? null : K.mark[chat], base = baseSig();
    let prev = null, told = false, j = 0;
    const ns = notes || [];
    const upTo = (t) => { while (j < ns.length && (t == null || (ns[j].at || 0) <= t)) { out.push(ns[j++].node); prev = null; } };
    items.forEach((m, i) => {
      const d = x.day(z.num(m.ts));
      if (!inThread && (!prev || x.day(z.num(prev.ts)) !== d)) {
        upTo(new Date(z.num(m.ts)).setHours(0, 0, 0, 0) - 1);
        if (!st.days.has(d)) st.days.set(d, el('div.day', { role: 'separator' }, el('button.dl', { type: 'button', 'aria-label': dayName(z.num(m.ts)) + ': tới ngày khác', onclick: (e) => z.dateMenu(chat, e.currentTarget) }, dayName(z.num(m.ts)), glyph('caret', 12))));
        out.push(st.days.get(d)); prev = null;
      }
      upTo(z.num(m.ts));
      if (!told && mark && z.newer(m.ts, mark) && !m.mine) { told = true; out.push(st.fresh ||= el('div.day.new', { role: 'separator', 'aria-label': 'Tin mới' }, el('span', null, 'Mới'))); prev = null; }
      const joined = !!prev && !prev.sub && !m.sub && prev.user === m.user && prev.who === m.who && prev.by === m.by && z.num(m.ts) - z.num(prev.ts) < 300000;
      const sig = [m.text, m.edited, m.replies, m.last, (m.users || []).join(), (m.marks || []).map((r) => r.name + r.n + (r.me ? 1 : 0)).join(), m.by, m.saved, m.pinned, joined, once(m.files, fileSig),
        once(m.blocks || m.more, JSON.stringify), K.pres[m.user]?.emoji, m.root?.text, m.local ? m.state + (m.why || '') : '', base].join('\u0001');
      let c = st.cache.get(m.ts);
      if (!c) st.cache.set(m.ts, c = { sig, node: message(chat, m, joined, inThread) });
      else if (c.sig !== sig) { morph(c.node, message(chat, m, joined, inThread)); c.sig = sig; }
      out.push(c.node);
      if (inThread && i === 0 && items.length > 1) out.push(st.count ||= el('div.rc', { role: 'separator' }));
      prev = m;
    });
    upTo(null);
    if (st.count) st.count.textContent = (items.length - 1) + ' trả lời';
    if (st.cache.size > items.length + 300) { const keep = new Set(items.map((m) => m.ts)); for (const k of st.cache.keys()) if (!keep.has(k)) st.cache.delete(k); }
    const last = out.findLast((n) => n.matches('article.msg'));
    if (last && !st.list.contains(document.activeElement)) { for (const n of st.list.querySelectorAll('article.msg[tabindex="0"]')) n.tabIndex = -1; last.tabIndex = 0; }
    return out;
  }
  /** Puts the wanted children in place, touching only what moved. */
  function patch(box, want) {
    const keep = new Set(want);
    for (const c of [...box.children]) if (!keep.has(c)) c.remove();
    want.forEach((w, i) => { const c = box.children[i]; if (c !== w) box.insertBefore(w, c || null); });
  }
  /** Keeps the message that was at the top of the view where it was, or the end in view if it was there. */
  function keepPlace(body, work) {
    const end = body.scrollHeight - body.scrollTop - body.clientHeight < 60;
    const held = end ? null : takePlace(body);
    work();
    if (end) body.scrollTop = body.scrollHeight;
    else letPlace(body, held);
  }
  /** The first message in view and where its lower edge is: that message itself may change (it loses its head when an older
   * one of the same person comes before it), and what stands below it must still not move. */
  const foot = (n) => n.offsetTop + n.offsetHeight;
  function takePlace(body) {
    for (const n of body.querySelectorAll('article.msg')) if (foot(n) > body.scrollTop) return { n, off: foot(n) - body.scrollTop };
    return null;
  }
  const letPlace = (body, h) => { if (h?.n.isConnected) body.scrollTop = foot(h.n) - h.off; return !!h?.n.isConnected; };
  /** The day lines open a menu that goes to another day. */
  function dateMenu(chat, at) {
    const go = (days) => () => { const d = new Date(); d.setHours(0, 0, 0, 0); d.setDate(d.getDate() - days); z.jumpDay(chat, +d); };
    const pickDay = async () => {
      const box = el('input', { type: 'date', max: x.day(Date.now()) });
      if (await x.dialog('Tới ngày', x.field('Ngày', box), 'Tới') && box.value) z.jumpDay(chat, +new Date(box.value + 'T00:00:00'));
    };
    z.menu(at, ['Tới', ['Mới nhất', () => z.toNewest(chat)], ['Hôm qua', go(1)], ['Tuần trước', go(7)], ['Tháng trước', go(30)], ['Chọn ngày…', pickDay]], 'Tới ngày');
  }

  Object.assign(z, { message, hover, fill, patch, keepPlace, takePlace, letPlace, dateMenu, dayName, baseSig });
};


/** The open conversation in the middle and a thread on the right. Both are kept, so coming back to them is instant. */
slackView.conv = (z) => {
  const { x, el, K, glyph, ib } = z;
  const put = (n, ...kids) => n.replaceChildren(...kids.flat(9).filter((k) => k != null && k !== false && k !== ''));
  const panes = new Map(), ths = new Map();
  function pane(chat) {
    let p = panes.get(chat);
    if (p) { panes.delete(chat); panes.set(chat, p); return p; }
    p = { chat, tab: 'msgs', fresh: true, st: { list: el('div.ml', { role: 'log', 'aria-label': 'Tin nhắn' }), cache: new Map(), days: new Map() } };
    p.head = el('header.chh');
    p.tabs = el('div.tabs', { role: 'tablist', 'aria-label': 'Phần của chat' });
    p.top = el('div.sent'); p.bottom = el('div.sent');
    p.held = el('div.held'); p.typing = el('p.typing', { 'aria-live': 'polite' });
    p.body = el('div.mbody.talkground', null, p.top, p.st.list, p.bottom, p.held, p.typing);
    // One look per frame while it scrolls, reading everything before writing anything.
    p.body.addEventListener('scroll', () => { if (!p.frame) p.frame = requestAnimationFrame(() => { p.frame = 0; look(p); }); }, { passive: true });
    // The box below grows and shrinks; who reads the end stays at the end.
    // So does the list itself: a card, a video or a late word that makes it longer.
    if (window.ResizeObserver) { const ro = new ResizeObserver(() => { if (p.low) p.body.scrollTop = p.body.scrollHeight; }); ro.observe(p.body); ro.observe(p.st.list); }
    p.alt = el('div.alt', { hidden: true });
    p.newest = el('button.newest', { type: 'button', hidden: true, onclick: () => toNewest(chat) }, '↓ Tới tin mới nhất');
    p.unread = el('button.newest.up', { type: 'button', hidden: true, onclick: () => { const f = p.st.fresh; if (f?.isConnected) p.body.scrollTop = Math.max(0, f.offsetTop - 80); } }, '↑ Tới tin chưa đọc');
    p.node = el('section.conv', null, p.head, p.tabs, p.body, p.alt, p.unread, p.newest, z.writer(chat, ''));
    p.node.pane = p;
    p.unseen = 0;
    // Older messages are fetched three screens before the top, so the reader never waits at it.
    const io = new IntersectionObserver((all) => { for (const e of all) if (e.isIntersecting) edge(p, e.target === p.top ? -1 : 1); }, { root: p.body, rootMargin: '300% 0px 300% 0px' });
    io.observe(p.top); io.observe(p.bottom);
    z.hover(p.st.list, chat, false, (ts) => K.talks[chat]?.items.find((m) => m.ts === ts));
    panes.set(chat, p);
    if (panes.size > 8) { const old = panes.keys().next().value; if (old !== K.cur) panes.delete(old); }
    return p;
  }
  /** Slack's message took the place of one sent from here: the node stays and is known by the new time. */
  function rekey(chat, from, to) {
    const sts = [panes.get(chat)?.st, ...[...ths].filter(([k]) => k.startsWith(chat + ':')).map((e) => e[1].st)];
    for (const st of sts) {
      const c = st?.cache.get(from);
      if (!c) continue;
      st.cache.delete(from); st.cache.set(to, c);
      c.node.dataset.ts = to;
    }
  }
  function head(p, c) {
    const aiOn = z.on(), n = aiOn ? z.tasksOf(c).filter(x.waits).length : 0, pr = c.kind === 'dm' ? K.pres[c.user] || {} : {}, side = K.side?.chat === c.id ? (K.side.ai ? 'ai' : K.side.info || 'th') : '';
    // The headphones of the huddle part, made anew each time: they show who is in the call now.
    const hb = x.huddle?.(c.id) || null, off = z.notesOff();
    // Buttons the parts add here: "Tóm tắt" for many unread, and the assistant itself when it is placed in the head.
    const adds = ['suggest', 'aide'].map((k) => { try { return x.part?.(k)?.head?.(c, p, z) || null; } catch { return null; } }).filter(Boolean);
    const sig = [c.name, c.star, c.topic, c.members, n, pr.on, pr.dnd, pr.emoji, pr.text, side, K.lack.size, hb ? hb.className + '|' + hb.title : '', off, aiOn, adds.map((b) => b.dataset.sig || '').join()].join('|');
    if (p.hsig === sig) return;
    p.hsig = sig;
    const star = z.can('star') ? ib('star', c.star ? 'Bỏ gắn sao' : 'Gắn sao', () => z.star(c), { 'aria-pressed': String(!!c.star) }) : null;
    star?.classList.add('star');
    const real = K.people.get(c.user)?.real;
    const topic = c.kind === 'dm' ? (pr.emoji || pr.text ? [pr.emoji ? z.icon(String(pr.emoji).replace(/:/g, '')) : null, ' ', pr.text || ''] : real && real !== c.name ? real : '') : c.topic ? z.inline(c.topic) : '';
    const info = (which) => { K.side = side === which ? null : { chat: c.id, info: which }; x.draw(); };
    const ai = side === 'ai';
    put(p.head, el('button.back', { type: 'button', 'aria-label': 'Quay lại danh sách', onclick: () => x.open('slack', null) }, glyph('back', 20)), star,
      el('h1', null, el('button.cn', { type: 'button', title: 'Chi tiết', onclick: () => info('about') }, c.kind === 'dm' ? el('span.pf', null, z.face(c.user, c.name), c.bot ? null : el('i.pd' + (pr.on ? '.on' : '') + (pr.dnd ? '.dnd' : '')))
        : el('span.sg', null, c.kind === 'private' ? glyph('lock', 16) : c.kind === 'group' ? '👥' : '#'), el('span', null, c.name), glyph('caret', 14))),
      el('span.tp', { title: c.kind === 'dm' ? '' : z.flat(c.topic || '') }, topic),
      el('div.hr', null,
        c.members ? el('button.mem', { type: 'button', title: 'Thành viên', 'aria-label': c.members + ' thành viên', onclick: () => info('members') }, glyph('team', 16), String(c.members)) : null,
        hb, adds,
        x.pane ? null : ib('split', 'Mở bên cạnh (Ctrl+\\)', () => x.beside(c.id)),
        ib('search', 'Tìm trong chat này', () => z.find('all', `in:${c.kind === 'dm' ? '@' + (K.people.get(c.user)?.name || c.name) : '#' + c.name} `)),
        aiOn ? el('button.ib.nsw', { type: 'button', role: 'switch', 'aria-checked': String(off), 'aria-label': 'Ẩn ghi chú trợ lý', title: off ? 'Đang ẩn ghi chú trợ lý. Bấm để hiện' : 'Ẩn ghi chú trợ lý', onclick: () => z.setNotesOff(!off) }, glyph(off ? 'eyeoff' : 'eye', 18)) : null,
        aiOn ? el('button.aibtn' + (n ? '.hot' : ''), { type: 'button', 'aria-pressed': String(ai), title: 'Trợ lý cho chat này', onclick: () => { K.side = ai ? null : { chat: c.id, ai: true }; x.draw(); } }, '🤖 Trợ lý', n ? el('span.badge', { 'aria-label': n + ' việc chờ bạn' }, String(n)) : null) : null,
        ib('dots', 'Thêm', (e) => z.chatMenu(c, e.currentTarget))));
  }
  function tabs(p) {
    const all = [['msgs', 'Tin nhắn'], z.can('files') ? ['files', 'Files & links'] : null, z.can('pins') ? ['pins', 'Pins'] : null].filter(Boolean);
    if (!all.some((a) => a[0] === p.tab)) p.tab = 'msgs';
    const sig = all.map((a) => a[0]).join() + ':' + p.tab;
    if (p.tsig === sig) return;
    p.tsig = sig;
    const keys = (e) => { if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return; const b = [...p.tabs.children], i = b.indexOf(e.target), n = b[(i + (e.key === 'ArrowRight' ? 1 : b.length - 1)) % b.length]; n.focus(); n.click(); };
    put(p.tabs, all.map(([k, w]) => el('button', { type: 'button', role: 'tab', 'aria-selected': String(p.tab === k), tabIndex: p.tab === k ? 0 : -1, onclick: () => { p.tab = k; x.draw(); }, onkeydown: keys }, w)));
  }
  async function edge(p, dir) {
    const t = K.talks[p.chat];
    if (!t || p.edging || (dir < 0 ? !t.more : !t.newer)) return;
    p.edging = true;
    const ok = dir < 0 ? await z.older(p.chat) : await z.newerPage(p.chat);
    p.edging = false;
    if (!ok) return;
    x.draw();
    // Still at the edge: the observer says nothing new, so look once more.
    requestAnimationFrame(() => { const e = (dir < 0 ? p.top : p.bottom).getBoundingClientRect(), b = p.body.getBoundingClientRect(), m = b.height * 3; if (p.node.isConnected && e.bottom > b.top - m && e.top < b.bottom + m) edge(p, dir); });
  }
  /** Where the reader is: the end or not, the buttons that lead back, the one day pill at the top. All is read first,
   * then written, once per frame. A stuck divider hides while the next divider is within its height. */
  function look(p) {
    const b = p.body, top = b.scrollTop, gap = b.scrollHeight - top - b.clientHeight, t = K.talks[p.chat], c = K.chats.get(p.chat);
    const f = p.st.fresh, above = !!f?.isConnected && f.offsetTop + f.offsetHeight < top;
    const box = b.getBoundingClientRect().top, days = [...p.st.list.querySelectorAll(':scope>.day:not(.new)')], rs = days.map((d) => d.getBoundingClientRect());
    p.low = gap < 60;
    if (p.low) p.unseen = 0;
    const far = !!t?.newer || gap > 800 || (p.unseen > 0 && !p.low);
    const newest = '↓ Tới tin mới nhất' + (p.unseen ? ` (${p.unseen})` : '');
    if (p.newest.hidden !== !far) p.newest.hidden = !far;
    if (p.newest.textContent !== newest) p.newest.textContent = newest;
    const n = c?.n || 0, unread = '↑ Tới tin chưa đọc' + (n ? ` (${n})` : '');
    if (p.unread.hidden !== !above) p.unread.hidden = !above;
    if (p.unread.textContent !== unread) p.unread.textContent = unread;
    days.forEach((d, i) => {
      const stuck = rs[i].top <= box + 1, nx = rs[i + 1];
      d.classList.toggle('under', stuck && !!nx && nx.top < box + rs[i].height + 2);
    });
  }
  async function toNewest(chat) {
    const p = panes.get(chat);
    if (p) p.toEnd = true;
    if (K.talks[chat]?.newer) { delete K.talks[chat]; if (p) p.fresh = true; await z.openChat(chat); K.mark[chat] = null; if (p) p.toEnd = true; }
    x.draw();
  }
  async function jumpDay(chat, t) {
    const r = await z.tried(() => z.ask({ what: 'chat', chat, before: String(Math.floor(t / 1000) + 86400) + '.000000' }));
    if (!r) return;
    const c = K.chats.get(chat), first = r.items.find((m) => z.num(m.ts) >= t) || r.items.at(-1);
    K.talks[chat] = { items: r.items, more: r.more, newer: !r.items.some((m) => m.ts === c?.last), at: Date.now() };
    if (first) K.jump = { chat, ts: first.ts };
    x.draw();
  }
  const held = (c, slim) => !z.on() ? [] : z.pending(c).map((t) => slim
    ? el('div.anote.slim', { role: 'note' }, el('span', { 'aria-hidden': 'true' }, '⏳ '), el('b', null, `Việc #${t.task} đang chờ trả lời ở đây`), el('span.anp', null, t.asked || ''))
    : el('div.card.hold', null, el('b', null, `⏳ Việc #${t.task} đang chờ trả lời ở đây`), el('p', null, t.asked),
      el('p.dim', null, 'Phiên đã tắt hẳn. Có tin là chạy lại: rõ rồi thì làm, chưa rõ thì hỏi tiếp.'), el('button.link', { type: 'button', onclick: () => x.open('tasks', t.task) }, 'Mở việc này')));

  /** Grey rows in the shape of messages, while a chat that was never seen is fetched. */
  const skeleton = () => el('div.skel', { role: 'status', 'aria-label': 'Đang mở' }, [0, 1, 2, 3, 4].map((i) => el('div.sk', null, el('span.sf'), el('span.sb', null, el('i'), el('i'), i % 2 ? el('i') : null))));
  const same = (a, b) => !!a && a.length === b.length && a.every((n, i) => n === b[i]);
  /** The ends of the list. */
  function toEnd(chat, thread) {
    if (thread) { const s = ths.get(chat + ':' + thread); if (s) s.toEnd = true; return; }
    const p = panes.get(chat);
    if (p) p.toEnd = true;
  }

  function paintConv(chat, mid) {
    performance.mark('sl:draw');
    const c = K.chats.get(chat), p = pane(chat), back = mid.firstChild !== p.node;
    if (back) {
      const o = mid.firstChild?.pane;
      if (o?.body.clientHeight) { o.end = o.body.scrollHeight - o.body.scrollTop - o.body.clientHeight < 60; o.at = o.body.scrollTop; o.held = z.takePlace(o.body); }
      mid.replaceChildren(p.node);
      // Pictures let go while this list was away come again.
      z.revive(p.st.list);
    }
    head(p, c); tabs(p);
    const msgs = p.tab === 'msgs';
    p.body.hidden = !msgs; p.alt.hidden = msgs;
    if (!msgs) { p.newest.hidden = p.unread.hidden = true; z.chatTab(p.tab, c, p.alt); return; }
    // While the assistant's column is open beside this chat, its cards are there; here only one slim line each.
    const slim = K.side?.chat === chat && !!K.side.ai;
    // A long chat lets its far end go while the reader is at the other end.
    if (K.talks[chat] && !back && !p.fresh && p.body.clientHeight) z.trimTalk(chat, !!p.low, p.body.scrollTop < p.body.clientHeight);
    const t = K.talks[chat], first = t?.items.length ? z.num(t.items[0].ts) : 0;
    const notes = t ? z.notesOf(c, slim).filter((n) => !t.more || !first || (n.at || 0) >= first) : [], ns = notes.map((n) => n.node);
    const ls = t ? [K.ver, t.items.length, K.mark[chat], z.baseSig(), slim, t.more].join('|') : '';
    const hs = z.pending(c).map((w) => w.task + ':' + w.rev).join() + ':' + slim + ':' + z.on();
    // A typing word or a presence changes nothing here: the list is not touched then.
    const change = !t || p.ls !== ls || p.items !== t.items || !same(p.ns, ns) || p.hs !== hs || !!p.st.list.querySelector(':scope>.skel,:scope>.empty');
    const ai = z.aiOn(chat, '');
    const work = () => {
      if (!t) {
        // Nothing blinks when it comes within 150 ms; after that, rows in the shape of messages.
        if (!p.waitAt) { p.waitAt = Date.now(); setTimeout(() => x.draw(), 160); }
        else if (Date.now() - p.waitAt >= 150 && !p.st.list.querySelector(':scope>.skel')) p.st.list.replaceChildren(skeleton());
        return;
      }
      p.waitAt = 0;
      if (p.ls !== ls || p.items !== t.items || !same(p.ns, ns) || p.st.list.querySelector(':scope>.skel,:scope>.empty')) {
        Object.assign(p, { ls, items: t.items, ns, ticks: null });
        z.patch(p.st.list, z.fill(p.st, chat, t.items, false, notes));
      }
      if (ai || p.ticks !== ai) { z.paintTicks(p.st.list, chat, ''); p.ticks = ai; }
      if (p.hs !== hs) { p.hs = hs; put(p.held, held(c, slim)); }
    };
    const was = p.lastTs;
    if (p.fresh) work();
    else if (back) { work(); if (p.end) p.body.scrollTop = p.body.scrollHeight; else if (!z.letPlace(p.body, p.held)) p.body.scrollTop = p.at || 0; }
    else if (change) z.keepPlace(p.body, work);
    else work();
    const ty = K.typing[chat], typing = ty && !ty.thread && Date.now() - ty.at < 6000 ? (ty.who || 'Ai đó') + ' đang gõ…' : '';
    if (p.typing.textContent !== typing) p.typing.textContent = typing;
    // What came while the reader is further up: counted on the button that leads down.
    const last = z.lastReal(t?.items);
    if (was && last && last !== was && !p.low && !p.fresh && !back) p.unseen += t.items.filter((m) => !m.local && !m.mine && z.newer(m.ts, was)).length;
    p.lastTs = last;
    const n = K.jump?.chat === chat && p.st.cache.get(K.jump.ts)?.node;
    if (n?.isConnected) { n.scrollIntoView({ block: 'center' }); n.classList.add('hl'); setTimeout(() => n.classList.remove('hl'), 2500); K.jump = null; p.fresh = false; }
    else if (p.fresh && t && K.jump?.chat !== chat) {
      const f = p.st.fresh;
      p.body.scrollTop = f?.isConnected ? Math.max(0, f.offsetTop - 80) : p.body.scrollHeight;
      p.fresh = false;
    }
    if (p.toEnd && t) { p.body.scrollTop = p.body.scrollHeight; p.toEnd = false; p.low = true; p.unseen = 0; }
    look(p);
    try { performance.measure('sl:draw', 'sl:draw'); } catch { /* no mark */ }
  }

  function threadSide(chat, th, again) {
    const key = chat + ':' + th, c = K.chats.get(chat), items = K.threads[key];
    let s = ths.get(key);
    if (!s) {
      s = { st: { list: el('div.ml', { role: 'log', 'aria-label': 'Tin trong thread' }), cache: new Map(), days: new Map() }, extra: el('div.tx'), fresh: true };
      s.body = el('div.abody', null, s.extra, s.st.list);
      s.node = el('section.thread', { 'aria-label': 'Thread' }, el('div.ah', null, el('div', null, el('h2', null, 'Thread'), el('p.dim', null, z.title(c))), ib('close', 'Đóng thread', () => { K.side = null; x.draw(); })), s.body, z.writer(chat, th));
      z.hover(s.st.list, chat, true, (ts) => K.threads[key]?.find((m) => m.ts === ts));
      ths.set(key, s);
      if (ths.size > 8) ths.delete(ths.keys().next().value);
    }
    if (again) s.fresh = true;
    const aiOn = z.on(), known = aiOn ? x.S.threads.find((o) => o.key === key) : null, cards = aiOn ? x.S.tasks.filter((o) => o.thread === key && x.waits(o)) : [];
    const sig = JSON.stringify([known?.auto, !!known, cards.map((o) => [o.task, o.rev, x.ui.tap[o.task]?.at, x.ui.edit?.task === o.task])]);
    if (s.sig !== sig && !s.extra.contains(document.activeElement)) {
      s.sig = sig;
      put(s.extra, known ? x.flip('Tự trả lời thread này', known.auto, 'auto_thread', 'Có tin mới trong thread này, trợ lý trả lời ngay bằng tên bạn, không hỏi lại.', { key }) : null, cards.map((o) => x.cardOf(o)));
    }
    if (!items) { if (!s.st.list.firstChild) s.st.list.replaceChildren(skeleton()); }
    else if (s.fresh) { z.patch(s.st.list, z.fill(s.st, chat, items, true)); s.body.scrollTop = s.body.scrollHeight; s.fresh = false; }
    else z.keepPlace(s.body, () => z.patch(s.st.list, z.fill(s.st, chat, items, true)));
    if (items) z.paintTicks(s.st.list, chat, th);
    if (s.toEnd && items) { s.body.scrollTop = s.body.scrollHeight; s.toEnd = false; }
    return s.node;
  }

  Object.assign(z, { fillIn: put, paintConv, threadSide, toNewest, jumpDay, held, rekey, toEnd });
};
