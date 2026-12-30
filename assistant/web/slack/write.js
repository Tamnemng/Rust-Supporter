'use strict';
/** The box where the owner writes, as in Slack: format bar, files, emoji, suggestions, drafts and sending later. */
slackView.write = (z) => {
  const { x, el, K, glyph } = z, keep = x.store;
  let drafts = {};
  try { drafts = JSON.parse(keep.getItem('dd-drafts') || '{}'); } catch { /* none kept */ }
  let saving = 0;
  const store = () => { clearTimeout(saving); saving = setTimeout(() => keep.setItem('dd-drafts', JSON.stringify(drafts)), 400); };
  const keyOf = (chat, thread) => thread ? 'th:' + chat + ':' + thread : 'sl:' + chat;
  const hasDraft = (chat) => !!drafts['sl:' + chat]?.text?.trim();
  const draftCount = () => Object.values(drafts).filter((d) => d?.text?.trim()).length;
  const CMDS = [['/remind', 'Hẹn nhắc'], ['/status', 'Đặt trạng thái'], ['/away', 'Đổi vắng mặt'], ['/dnd', 'Tạm dừng thông báo'], ['/msg', 'Nhắn riêng'], ['/invite', 'Mời vào kênh'], ['/topic', 'Đặt chủ đề'], ['/leave', 'Rời kênh'], ['/me', 'Tin kiểu hành động'], ['/shrug', '¯\\_(ツ)_/¯']];
  const writers = new Map();
  const fillTools = (n, ...kids) => { n.append(...kids.flat(9).filter((k) => k != null && k !== false)); return n; };
  let fmtOn = localStorage.getItem('dd-fmt') !== '0';
  // What is written for the assistant is kept apart from the Slack drafts: it never goes to Slack and is not counted there.
  let aiDrafts = {};
  try { aiDrafts = JSON.parse(keep.getItem('dd-ai-drafts') || '{}'); } catch { /* none kept */ }
  let aiSaving = 0;
  const aiStore = () => { clearTimeout(aiSaving); aiSaving = setTimeout(() => keep.setItem('dd-ai-drafts', JSON.stringify(aiDrafts)), 400); };
  // The same drafts are open in other windows and panes: what was typed or sent there is taken over here, but never under
  // the owner's hands.
  addEventListener('storage', (e) => {
    if (e.key !== 'dd-drafts' && e.key !== 'dd-ai-drafts') return;
    let v = {};
    try { v = JSON.parse(e.newValue || '{}'); } catch { return; }
    const ai = e.key === 'dd-ai-drafts', old = ai ? aiDrafts : drafts;
    for (const [k, w] of writers) {
      const t = ai ? w.node.querySelector('.aibox .ta') : w.ta, word = (ai ? v[k] : v[k]?.text) || '';
      if (t === document.activeElement && document.hasFocus()) { if (old[k]) v[k] = old[k]; else delete v[k]; } else if (t.value !== word) t.value = word;
    }
    if (ai) aiDrafts = v; else { drafts = v; z.paintBar(); }
  });
  const CHIPS = [['handle', 'Xử lý case này'], ['draft', 'Soạn câu trả lời'], ['check', 'Kiểm tra giúp'], ['note', 'Ghi chú']];
  const LEAD = { handle: 'Xử lý case này', draft: 'Soạn câu trả lời, đưa tôi xem trước', check: 'Kiểm tra giúp rồi trả lời' };
  const FULL = 'Giao 100%: tự làm tới cùng, tự nhắn người ta khi chưa rõ, tôi chỉ duyệt code.';

  function writer(chat, thread) {
    const k = keyOf(chat, thread);
    if (writers.has(k)) return writers.get(k).node;
    const c = K.chats.get(chat), files = [];
    const ta = el('textarea.ta', { rows: 1, value: drafts[k]?.text || '', placeholder: thread ? 'Trả lời…' : 'Nhắn ' + (c ? (c.kind === 'dm' || c.kind === 'group' ? c.name : '#' + c.name) : ''),
      'aria-label': thread ? 'Trả lời trong thread' : 'Soạn tin cho ' + (c?.name || ''), 'aria-autocomplete': 'list', 'aria-controls': 'sg-' + k, spellcheck: true });
    const sg = el('div.sugg', { id: 'sg-' + k, role: 'listbox', 'aria-label': 'Gợi ý', hidden: true });
    const att = el('div.att', { hidden: true });
    const file = el('input', { type: 'file', multiple: true, hidden: true, onchange: () => { add([...file.files]); file.value = ''; } });
    const also = thread ? el('input', { type: 'checkbox' }) : null;
    const tool = (name, label, f, kid) => el('button.tb', { type: 'button', title: label, 'aria-label': label, onmousedown: (e) => e.preventDefault(), onclick: f }, kid || glyph(name, 18));
    const fmt = el('div.fmt', { role: 'toolbar', 'aria-label': 'Định dạng', hidden: !fmtOn },
      tool('', 'Đậm (Ctrl+B)', () => wrap('*', '*'), el('b', null, 'B')), tool('', 'Nghiêng (Ctrl+I)', () => wrap('_', '_'), el('i', null, 'I')), tool('', 'Gạch ngang (Ctrl+Shift+X)', () => wrap('~', '~'), el('s', null, 'S')),
      tool('', 'Chèn link', () => link(), '🔗'), el('span.sep'), tool('', 'Danh sách', () => lines('• '), '•≡'), tool('', 'Danh sách đánh số', () => lines('1. '), '1≡'), tool('', 'Trích dẫn', () => lines('> '), '❝'),
      el('span.sep'), tool('', 'Code', () => wrap('`', '`'), '</>'), tool('', 'Khối code', () => wrap('```\n', '\n```'), '{ }'));
    const send = el('button.send', { type: 'button', title: 'Gửi (Enter)', 'aria-label': 'Gửi', onclick: () => go() }, '➤');
    const later = z.can('schedule') ? el('button.sched', { type: 'button', title: 'Hẹn giờ gửi', 'aria-label': 'Hẹn giờ gửi', onclick: (e) => schedMenu(e.currentTarget) }, glyph('caret', 14)) : null;
    const who = c ? (c.kind === 'dm' || c.kind === 'group' ? c.name : '#' + c.name) : 'người trong chat';
    // Whom the box speaks to, in sight above it. Only with the assistant there; else the box is Slack's alone.
    const tab = (m, word, tip) => el('button.wtab', { type: 'button', 'aria-pressed': String(m === 'sl'), title: tip, onmousedown: (e) => e.preventDefault(), onclick: () => { setMode(m); if (w.mode === m) (m === 'ai' ? aiTa : ta).focus(); } }, word, m === 'ai' ? el('kbd', null, 'Ctrl+J') : null);
    const tSl = tab('sl', 'Slack', 'Nhắn ' + who), tAi = tab('ai', '🤖 Trợ lý', 'Dặn trợ lý, ' + who + ' không thấy (Ctrl+J)');
    const swSl = el('div.wtabs', { role: 'group', 'aria-label': 'Nhắn cho ai', hidden: !z.on() }, tSl, tAi);
    const wtools = el('div.wtools', null);
    const wbox = el('div.wbox', null, fmt, att, ta,
      // In a thread: its own line above the tools, so the row of tools is never squeezed.
      also ? el('label.also.line', null, also, 'Cũng gửi vào kênh') : null,
      fillTools(wtools, tool('plus', 'Gửi file', () => file.click()), tool('', 'Hiện hoặc ẩn thanh định dạng', () => toggleFmt(), 'Aa'), tool('emoji', 'Chèn emoji', () => z.emojis((n) => insert(K.custom[n] && !K.emoji?.has(n) ? ':' + n + ': ' : z.emojiText(n)))),
        tool('', 'Nhắc tên ai đó', () => { insert((/\S$/.test(ta.value.slice(0, ta.selectionStart)) ? ' ' : '') + '@'); suggest(); }, '@'),
        el('span.grow'), el('div.sendg', null, send, later)));
    // ---- the box for the assistant: its own text, its own keys, and no way from it to Slack ----
    const hintId = 'ah-' + k;
    const aiHint = el('div.aihint', { id: hintId, hidden: true }, el('span', { 'aria-hidden': 'true' }, '🤖 '), 'Chỉ bạn và trợ lý thấy · ' + who + ' không thấy');
    const aiTa = el('textarea.ta', { rows: 1, value: aiDrafts[k] || '', placeholder: 'Dặn trợ lý về cuộc trò chuyện này…', 'aria-label': 'Dặn trợ lý về cuộc trò chuyện này', 'aria-describedby': hintId, spellcheck: true });
    const fullTick = el('input', { type: 'checkbox' });
    const picks = el('span.aipk', { 'aria-live': 'polite' });
    const aiBox = el('div.wbox.aibox', { hidden: true }, aiTa,
      el('div.aichips', { role: 'group', 'aria-label': 'Việc nhanh cho trợ lý' }, CHIPS.map(([kind, word]) => el('button.aichip', { type: 'button', onclick: () => aiGo(kind) }, word))),
      el('div.wtools', null, picks, el('label.also', null, fullTick, 'Giao 100%'), el('span.grow'), el('button.aigo', { type: 'button', title: 'Giao cho trợ lý (Enter)', onclick: () => aiGo('') }, 'Giao')));
    const aiNames = el('div.names');
    x.atNames?.(aiTa, aiNames);
    const node = el('div.wr', { role: 'group', 'aria-label': 'Soạn tin' }, sg, aiNames, aiHint, swSl, wbox, aiBox, file);
    const w = { node, ta, fmt, chat, thread, mode: 'sl', picked: new Set(), swSl, wtools };
    writers.set(k, w);
    // The parts that add to the box: suggestions under the text, the assistant's own button in the tools.
    for (const p of ['suggest', 'aide']) try { x.part?.(p)?.attach?.(w, z, wbox); } catch (e) { console.error(e); }

    /** Slack or the assistant. The texts stay in their own boxes; only the box in view can be sent. */
    function setMode(m, focus = true) {
      if (w.mode === m || (m === 'ai' && !z.on())) return;
      w.mode = m;
      const ai = m === 'ai';
      wbox.hidden = ai; aiBox.hidden = aiHint.hidden = !ai;
      node.classList.toggle('ai', ai);
      tSl.setAttribute('aria-pressed', String(!ai)); tAi.setAttribute('aria-pressed', String(ai));
      node.setAttribute('aria-label', ai ? 'Dặn trợ lý' : 'Soạn tin');
      sg.hidden = true; hits = [];
      if (!ai) { w.picked.clear(); fullTick.checked = false; }
      count();
      if (focus) { const t = ai ? aiTa : ta; t.focus(); requestAnimationFrame(() => fitOf(t)); }
      x.draw();
    }
    function count() {
      const n = w.picked.size;
      picks.textContent = n ? n + ' tin đi kèm' : 'Tick tin ở trên để gửi kèm';
    }
    w.set = setMode; w.count = count;
    count();

    const fitOf = (t) => x.grow(t, Math.round(innerHeight * 0.4), node);
    const fit = () => fitOf(ta);
    requestAnimationFrame(fit);
    const keepDraft = () => {
      const had = !!drafts[k]?.text?.trim();
      if (ta.value.trim()) drafts[k] = { text: ta.value, at: Date.now() }; else delete drafts[k];
      store();
      if (had !== !!ta.value.trim()) z.paintBar();
    };
    function insert(s) { ta.focus(); ta.setRangeText(s, ta.selectionStart, ta.selectionEnd, 'end'); ta.dispatchEvent(new Event('input')); }
    function wrap(a, b) {
      const [s, e] = [ta.selectionStart, ta.selectionEnd], mid = ta.value.slice(s, e);
      ta.focus(); ta.setRangeText(a + mid + b, s, e, 'select');
      if (!mid) ta.setSelectionRange(s + a.length, s + a.length); else ta.setSelectionRange(s + a.length, s + a.length + mid.length);
      ta.dispatchEvent(new Event('input'));
    }
    function lines(p) {
      const s = ta.value.lastIndexOf('\n', ta.selectionStart - 1) + 1, e = ta.selectionEnd, part = ta.value.slice(s, e);
      ta.focus(); ta.setRangeText(part.split('\n').map((l, i) => (p === '1. ' ? i + 1 + '. ' : p) + l).join('\n'), s, e, 'end');
      ta.dispatchEvent(new Event('input'));
    }
    async function link() {
      const url = el('input', { type: 'url', placeholder: 'https://…' });
      if (await x.dialog('Chèn link', x.field('Địa chỉ', url), 'Chèn') && /^https?:\/\/\S+$/i.test(url.value.trim())) { const sel = ta.value.slice(ta.selectionStart, ta.selectionEnd); insert((sel ? sel + ' ' : '') + url.value.trim()); }
    }
    function add(list) {
      for (const f of list) {
        if (f.size > 10e6) { x.toast((f.name || 'File') + ' lớn hơn 10 MB'); continue; }
        files.push(f);
      }
      paintAtt();
      ta.focus();
    }
    function paintAtt() {
      att.hidden = !files.length;
      att.replaceChildren(...files.map((f, i) => {
        const shot = el('span.ap');
        if (f.type?.startsWith('image/')) { const r = new FileReader(); r.onload = () => shot.replaceChildren(el('img', { src: r.result, alt: '' })); r.readAsDataURL(f); } else shot.textContent = (f.name.split('.').pop() || 'file').slice(0, 4).toUpperCase();
        return el('div.af', null, shot, el('span.nm', null, f.name || 'ảnh vừa dán'), el('button.ib', { type: 'button', 'aria-label': 'Bỏ ' + (f.name || 'ảnh'), title: 'Bỏ', onclick: () => { files.splice(i, 1); paintAtt(); } }, '×'));
      }));
    }

    // ---- @ # : / suggestions, chosen by keyboard or mouse ----
    let hits = [], act = 0, from = 0;
    function suggest() {
      const before = ta.value.slice(0, ta.selectionStart);
      const m = /^\/([a-z]*)$/.exec(before) ? ['/', /^\/([a-z]*)$/.exec(before)[1]] : (/(^|[\s(])([@#:])([^\s@#:]{0,30})$/.exec(before) || []).slice(2);
      const [kind, q0] = m, q = x.plain(q0 || '');
      hits = [];
      if (kind === '@') {
        if (!K.groups && z.can('groups')) { K.groups = []; z.quiet({ what: 'groups' }).then((r) => { K.groups = r?.items || []; suggest(); }); }
        hits = [...[...K.people.values()].filter((p) => !p.gone && x.plain(p.name + ' ' + p.real).includes(q)).slice(0, 8).map((p) => ({ icon: z.face(p.id, p.name), label: p.name, sub: p.real !== p.name ? p.real : '', put: '@' + p.name + ' ' })),
          ...(K.groups || []).filter((g) => x.plain(g.handle + ' ' + g.name).includes(q)).slice(0, 3).map((g) => ({ icon: el('span.sg', null, '👥'), label: '@' + g.handle, sub: g.name, put: '@' + g.handle + ' ' })),
          ...['here', 'channel'].filter((s) => !thread && s.startsWith(q)).map((s) => ({ icon: el('span.sg', null, '@'), label: '@' + s, sub: s === 'here' ? 'Báo người đang hoạt động' : 'Báo mọi người trong kênh', put: '@' + s + ' ' }))];
      } else if (kind === '#') {
        hits = [...K.chats.values()].filter((o) => (o.kind === 'channel' || o.kind === 'private') && x.plain(o.name).includes(q)).sort(z.recent).slice(0, 8).map((o) => ({ icon: el('span.sg', null, '#'), label: o.name, put: '#' + o.name + ' ' }));
      } else if (kind === ':' && q.length >= 2) {
        hits = [...Object.keys(K.custom), ...(K.emoji?.keys() || [])].filter((n) => n.includes(q)).sort((a, b) => !b.startsWith(q) - !a.startsWith(q)).slice(0, 8)
          .map((n) => ({ icon: z.icon(n), label: ':' + n + ':', put: K.emoji?.has(n) ? z.emojiText(n) : ':' + n + ': ', emoji: n }));
      } else if (kind === '/') hits = CMDS.filter(([c]) => c.startsWith('/' + q)).map(([c, w]) => ({ icon: el('span.sg', null, '/'), label: c, sub: w, put: c + ' ' }));
      from = ta.selectionStart - (kind ? 1 + (q0 || '').length : 0);
      act = Math.min(act, Math.max(0, hits.length - 1));
      sg.hidden = !hits.length;
      sg.replaceChildren(...hits.map((h, i) => el('div.opt', { id: `sg-${k}-${i}`, role: 'option', 'aria-selected': String(i === act), onpointerdown: (e) => { e.preventDefault(); pick(i); } }, h.icon, el('span.nm', null, h.label), h.sub ? el('span.dim', null, h.sub) : null)));
      if (hits.length) ta.setAttribute('aria-activedescendant', `sg-${k}-${act}`); else ta.removeAttribute('aria-activedescendant');
    }
    function pick(i) {
      const h = hits[i];
      if (!h) return;
      ta.setRangeText(h.put, from, ta.selectionStart, 'end');
      if (h.emoji) z.usedEmoji(h.emoji);
      hits = []; sg.hidden = true; ta.focus();
      ta.dispatchEvent(new Event('input'));
    }

    let typed = 0;
    ta.addEventListener('input', () => {
      fit(); keepDraft(); suggest();
      if (ta.value && Date.now() - typed > 3000 && z.can('typing')) { typed = Date.now(); z.quiet({ what: 'typing', chat, thread: thread || '' }); }
    });
    ta.addEventListener('blur', () => setTimeout(() => { sg.hidden = true; }, 150));
    ta.addEventListener('paste', (e) => { const f = [...e.clipboardData.files]; if (f.length) { e.preventDefault(); add(f); } });
    node.addEventListener('dragover', (e) => { if (e.dataTransfer?.types.includes('Files')) { e.preventDefault(); if (w.mode !== 'ai') node.classList.add('drop'); } });
    node.addEventListener('dragleave', () => node.classList.remove('drop'));
    node.addEventListener('drop', (e) => {
      node.classList.remove('drop');
      if (!e.dataTransfer?.files.length) return;
      e.preventDefault();
      // A file dropped on the assistant's box must not end up in Slack.
      if (w.mode === 'ai') return x.toast('Ô dặn trợ lý không nhận file. Bấm 🤖 để về ô nhắn Slack rồi thả file.');
      add([...e.dataTransfer.files]);
    });
    node.addEventListener('keydown', (e) => {
      if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'j' && z.on()) { e.preventDefault(); setMode(w.mode === 'ai' ? 'sl' : 'ai'); }
    });
    aiTa.addEventListener('input', () => { fitOf(aiTa); if (aiTa.value.trim()) aiDrafts[k] = aiTa.value; else delete aiDrafts[k]; aiStore(); });
    aiTa.addEventListener('keydown', (e) => {
      if (e.key === 'Enter' && !e.shiftKey && !e.isComposing && matchMedia('(pointer:fine)').matches) { e.preventDefault(); aiGo(''); }
    });
    ta.addEventListener('keydown', (e) => {
      const mod = e.ctrlKey || e.metaKey;
      if (!sg.hidden && hits.length) {
        if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); act = (act + (e.key === 'ArrowDown' ? 1 : hits.length - 1)) % hits.length; suggest(); return; }
        if ((e.key === 'Enter' || e.key === 'Tab') && !e.isComposing) { e.preventDefault(); pick(act); return; }
        if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); sg.hidden = true; return; }
      }
      if (mod && !e.shiftKey && e.key.toLowerCase() === 'b') { e.preventDefault(); wrap('*', '*'); }
      else if (mod && !e.shiftKey && e.key.toLowerCase() === 'i') { e.preventDefault(); wrap('_', '_'); }
      else if (mod && e.shiftKey && e.key.toLowerCase() === 'x') { e.preventDefault(); wrap('~', '~'); }
      else if (e.key === 'Enter' && !e.shiftKey && !e.isComposing && matchMedia('(pointer:fine)').matches) { e.preventDefault(); go(); }
      else if (e.key === 'ArrowUp' && !ta.value && !e.altKey) {
        const mine = (thread ? K.threads[chat + ':' + thread] : K.talks[chat]?.items)?.findLast((m) => m.mine && !m.sub);
        if (mine) { e.preventDefault(); z.edit(chat, mine); }
      }
    });

    // ---- sending, now or later ----
    async function go(at) {
      // Only the Slack box sends to Slack, and only while it is the one in view.
      if (w.mode !== 'sl') return;
      const text = ta.value.trim(), list = [...files];
      if (!text && !list.length) return;
      const all = /(^|\s)@(channel|here|everyone)\b/.exec(text);
      if (all && !await x.sure('Báo cho mọi người?', `Tin này có @${all[2]}: mọi người trong ${c ? z.title(c) : 'kênh này'} đều nhận thông báo.`, 'Vẫn gửi')) return;
      const clear = () => { ta.value = ''; files.length = 0; paintAtt(); fit(); keepDraft(); };
      const back = () => { ta.value = text; files.push(...list.filter((f) => !files.includes(f))); paintAtt(); fit(); keepDraft(); };
      clear();
      if (at) {
        if (await z.tried(() => z.ask({ what: 'schedule', chat, thread: thread || '', text, at: Math.round(at / 1000) }))) { K.v.scheduled = null; x.toast('Đã hẹn gửi lúc ' + new Date(at).toLocaleString('vi-VN', { hour: '2-digit', minute: '2-digit', day: 'numeric', month: 'numeric' })); } else back();
        return;
      }
      if (text.startsWith('/') && !list.length && z.can('command')) {
        if (!await z.tried(() => z.ask({ what: 'command', chat, text, thread: thread || '' }))) back();
        return;
      }
      if (list.length) {
        for (const [i, f] of list.entries()) {
          const data = await new Promise((ok) => { const r = new FileReader(); r.onload = () => ok(String(r.result).split(',')[1]); r.readAsDataURL(f); });
          x.toast('Đang gửi ' + (f.name || 'ảnh'));
          if (!await z.tried(() => z.ask({ what: 'upload', chat, thread: thread || '', name: f.name || 'anh.png', data, text: i === 0 ? text : '' }, 180000))) { back(); return; }
        }
        return x.toast('Đã gửi');
      }
      try {
        const r = await z.ask({ what: 'post', id: crypto.randomUUID(), chat, thread: thread || '', text, also: !!also?.checked });
        if (thread) { const l = K.threads[chat + ':' + thread]; if (l) z.put(l, r.m); } else if (K.talks[chat] && !K.talks[chat].newer) z.put(K.talks[chat].items, r.m);
        if (!thread || also?.checked) { const o = K.chats.get(chat); if (o) Object.assign(o, { last: r.m.ts, read: r.m.ts, unread: false, n: 0 }); }
        if (also) also.checked = false;
        K.mark[chat] = null;
        if (!thread && K.talks[chat]?.newer) z.toNewest(chat); else x.draw();
      } catch (e) { x.toast('Chưa gửi được: ' + (/^(signal|Failed|closed)/.test(e.message) ? 'mất nối, bạn xem tin đã lên chưa rồi hãy gửi lại' : e.message)); back(); }
    }
    /** Gives the words of the assistant's box, with the ticked messages, to the assistant. Nothing here reaches Slack. */
    async function aiGo(kind) {
      const said = aiTa.value.trim(), cc = K.chats.get(chat) || c;
      if (!cc || !z.on()) return;
      const items = (thread ? K.threads[chat + ':' + thread] : K.talks[chat]?.items) || [];
      const picked = items.filter((m) => w.picked.has(m.ts));
      const clear = () => { aiTa.value = ''; delete aiDrafts[k]; aiStore(); fitOf(aiTa); };
      const back = () => { if (!aiTa.value.trim()) { aiTa.value = said; aiDrafts[k] = said; aiStore(); fitOf(aiTa); } };
      if (kind === 'note') {
        if (!said) { x.toast('Viết điều cần nhớ vào ô trước, rồi bấm Ghi chú'); return aiTa.focus(); }
        clear();
        const id = crypto.randomUUID();
        z.noteLocal(chat, { cid: id, text: 'Ghi chú: ' + said });
        if (await x.tell({ type: 'memory_save', n: 0, text: `Về ${z.title(cc)} trên Slack: ${said}`, id }, () => { z.noteDrop(chat, id); back(); x.draw(); })) { z.noteLocal(chat, { cid: id, state: 'Đã ghi nhớ', kept: true }); x.toast('Trợ lý đã ghi nhớ'); x.draw(); }
        return;
      }
      const text = [LEAD[kind], said].filter(Boolean).join('. ');
      if (!text && !picked.length) { x.toast('Viết điều cần dặn, hoặc tick tin ở trên'); return aiTa.focus(); }
      const full = fullTick.checked, shown = said || LEAD[kind] || 'Giao các tin đã chọn';
      clear();
      if (picked.length) {
        // The first ticked message becomes the task; the others are named in its words.
        const [first, ...rest] = picked, line = (m) => `- ${m.who || K.people.get(m.user)?.name || 'Ai đó'}: ${z.flat(z.plain(m.text)).slice(0, 300) || '(ảnh hoặc file)'}`;
        const words = [text, rest.length ? 'Kèm các tin này:\n' + rest.map(line).join('\n') : ''].filter(Boolean).join('\n\n');
        const id = crypto.randomUUID();
        z.noteLocal(chat, { cid: id, text: shown + (picked.length > 1 ? ` (${picked.length} tin đi kèm)` : '') });
        const r = await z.tried(() => z.ask({ what: 'take', chat, ts: first.ts, thread: first.thread || thread || '', text: words, full }));
        if (!r) { z.noteDrop(chat, id); back(); return; }
        z.noteLocal(chat, { cid: id, task: r.task });
        w.picked.clear(); fullTick.checked = false; count();
        x.toast('Đã giao việc #' + r.task);
        return x.draw();
      }
      // Without ticked messages: a word for the task that waits here, or a word about this chat.
      const wait = !kind ? z.tasksOf(cc).filter(x.waits).sort((a, b) => b.at - a.at)[0] : null;
      const body = (full ? text + '\n' + FULL : text) + (thread ? `\n(Trong thread của tin: "${z.flat(z.plain(items[0]?.text || '')).slice(0, 120)}")` : '');
      const id = crypto.randomUUID();
      z.noteLocal(chat, { cid: id, text: shown });
      fullTick.checked = false;
      x.draw();
      await x.tell(wait ? { type: 'text', task: wait.task, text: body, id } : { type: 'text', text: body + z.noteMark(cc), id }, () => { z.noteDrop(chat, id); back(); x.draw(); });
    }
    function schedMenu(at) {
      const t = (h, m, days = 0, monday) => { const d = new Date(); if (monday) d.setDate(d.getDate() + ((8 - d.getDay()) % 7 || 7)); else d.setDate(d.getDate() + days); d.setHours(h, m, 0, 0); return +d; };
      const pickTime = async () => {
        const box = el('input', { type: 'datetime-local' });
        if (await x.dialog('Hẹn giờ gửi', x.field('Gửi lúc', box), 'Hẹn') && box.value) { const when = +new Date(box.value); if (when > Date.now() + 60000) go(when); else x.toast('Chọn một lúc sau bây giờ'); }
      };
      if (!ta.value.trim()) return x.toast('Viết tin trước rồi hẹn giờ');
      z.menu(at, ['Hẹn giờ gửi', ['30 phút nữa', () => go(Date.now() + 18e5)], ['1 giờ nữa', () => go(Date.now() + 36e5)], ['9 giờ sáng mai', () => go(t(9, 0, 1))], ['Thứ 2 tới, 9 giờ', () => go(t(9, 0, 0, true))], ['Chọn giờ…', pickTime]], 'Hẹn giờ gửi');
    }
    return node;
  }
  function toggleFmt() {
    fmtOn = !fmtOn;
    localStorage.setItem('dd-fmt', fmtOn ? '1' : '0');
    for (const w of writers.values()) w.fmt.hidden = !fmtOn;
  }
  const focusWriter = (chat, thread) => { const w = writers.get(keyOf(chat, thread)); (w?.mode === 'ai' ? w.node.querySelector('.aibox .ta') : w?.ta)?.focus(); };
  const dropDraft = (k) => { delete drafts[k]; store(); const w = writers.get(k); if (w) w.ta.value = ''; z.paintBar(); };
  /** Another chat in view: every box of the other chats speaks to Slack again. */
  function aiReset(chat) { for (const w of writers.values()) if (w.chat !== chat && w.mode === 'ai') w.set('sl', false); }
  function aiToggle(chat, thread) { const w = writers.get(keyOf(chat, thread || '')); if (w && z.on()) w.set(w.mode === 'ai' ? 'sl' : 'ai'); }
  /** The assistant opened or closed: the 🤖 of every box follows, and a box that spoke to it speaks to Slack again. */
  function aiGate() { const open = z.on(); for (const w of writers.values()) { w.swSl.hidden = !open; if (!open && w.mode === 'ai') w.set('sl', false); } }
  const aiOn = (chat, thread) => writers.get(keyOf(chat, thread || ''))?.mode === 'ai';
  /** Tick boxes at the messages while the box speaks to the assistant. The last three of the others are suggested, not ticked. */
  function paintTicks(list, chat, thread) {
    const w = writers.get(keyOf(chat, thread || '')), on = w?.mode === 'ai';
    list.classList.toggle('picking', !!on);
    if (!on) { for (const t of list.querySelectorAll('.mtick')) t.remove(); return; }
    const items = (thread ? K.threads[chat + ':' + thread] : K.talks[chat]?.items) || [], by = new Map(items.map((m) => [m.ts, m]));
    const sug = new Set(items.filter((m) => !m.mine && m.user !== K.me && !/^(channel|group)_/.test(m.sub || '')).slice(-3).map((m) => m.ts));
    for (const a of list.querySelectorAll('article.msg')) {
      const ts = a.dataset.ts, m = by.get(ts);
      let t = a.querySelector(':scope>.mtick');
      if (!m) { t?.remove(); continue; }
      if (!t) {
        const box = el('input', { type: 'checkbox', onchange: (e) => { if (e.target.checked) w.picked.add(ts); else w.picked.delete(ts); t.classList.toggle('on', e.target.checked); w.count(); } });
        t = el('label.mtick', null, box);
        a.prepend(t);
      }
      const box = t.firstChild, s = sug.has(ts), picked = w.picked.has(ts);
      box.checked = picked;
      t.classList.toggle('maybe', s); t.classList.toggle('on', picked);
      const words = 'Gửi kèm cho trợ lý: ' + (m.who || K.people.get(m.user)?.name || '') + ', ' + z.flat(z.plain(m.text)).slice(0, 60) + (s ? ' (gợi ý)' : '');
      if (box.getAttribute('aria-label') !== words) { box.setAttribute('aria-label', words); t.title = s ? 'Gợi ý gửi kèm cho trợ lý' : 'Gửi kèm cho trợ lý'; }
    }
  }

  Object.assign(z, { writer, hasDraft, draftCount, drafts: () => drafts, dropDraft, focusWriter, toggleFmt, keyOf, aiReset, aiToggle, aiGate, aiOn, paintTicks });
};



/** What the owner and the assistant said about a chat, shown in it at its time as notes only the owner sees.
 * They are made from the tasks and the feed the page already has; nothing here is sent anywhere. */
slackView.notes = (z) => {
  const { x, el, K } = z;
  const kept = new Map(), folds = {}, local = {};
  let off = localStorage.getItem('dd-notes-off') === '1';
  const noteMark = (c) => `\n(Tôi đang xem cuộc trò chuyện "${c.name}" trên Slack.)`;
  /** Words given here and not yet seen in the feed; kept by their id. */
  function noteLocal(chat, v) {
    const list = local[chat] ||= [], o = list.find((n) => n.cid === v.cid);
    if (o) Object.assign(o, v); else list.push({ at: Date.now(), ...v });
  }
  const noteDrop = (chat, cid) => { if (local[chat]) local[chat] = local[chat].filter((n) => n.cid !== cid); };
  function setOff(on) {
    off = !!on;
    localStorage.setItem('dd-notes-off', off ? '1' : '0');
    x.draw();
  }
  /** The tasks that belong to this chat, closed ones too: their words stay in the conversation. */
  function linked(c) {
    const names = z.called(c);
    return new Set(x.S.tasks.filter((t) => t.thread?.startsWith(c.id + ':') || [t.channel, t.chat, t.waits_in, t.asked_in].some((n) => n && names.includes(n))).map((t) => t.task));
  }
  function rows(c) {
    const feed = x.feed?.() || [], tasks = linked(c), mark = noteMark(c), out = [], cids = new Set(), told = new Set();
    for (const v of feed) {
      if (v.cid) cids.add(v.cid);
      if (v.type === 'events') continue;
      // A word that went to Slack (it names a chat) is not a note; what is sent there is in the conversation itself.
      if (v.type === 'me' && !v.action && !v.chat && (tasks.has(v.task) || (!v.task && String(v.text || '').includes(mark)))) {
        if (v.task) told.add(v.task);
        out.push({ key: 'f' + v.n, at: v.at, me: true, text: String(v.text || '').split(mark).join('').trim() });
      } else if ((v.type === 'text' || v.type === 'fail') && v.task > 0 && tasks.has(v.task)) {
        const text = v.type === 'fail' ? '⚠️ Chưa gửi được: ' + (v.error || '') : String(v.text || v.error || '');
        out.push({ key: 'f' + v.n, at: v.at, text, warn: /^⚠/.test(text) });
      }
    }
    for (const n of local[c.id] || []) {
      if ((cids.has(n.cid) && !n.kept) || (n.task && told.has(n.task)) || !n.text) continue;
      out.push({ key: 'l' + n.cid, at: n.at, me: true, text: n.text, state: n.state || (n.task ? 'Đã giao việc #' + n.task : 'Đang chuyển…') });
    }
    for (const t of x.S.tasks) if (tasks.has(t.task) && x.waits(t)) out.push({ key: 'c' + t.task, at: t.at || Date.now(), card: t });
    return out.sort((a, b) => (a.at || 0) - (b.at || 0));
  }
  const toAside = () => document.querySelector('.aside .aside-in button, .aside .aside-in textarea')?.focus();
  function make(r, slim) {
    if (r.card && slim) {
      const t = r.card;
      return el('div.anote.slim', { role: 'note' }, el('span', { 'aria-hidden': 'true' }, '🤖 '), el('b', null, `Việc #${t.task} chờ bạn`), el('span.anp', null, t.title || ''),
        el('button.link', { type: 'button', onclick: toAside }, 'Xem ở cột Trợ lý'));
    }
    const preview = r.card ? r.card.title || '' : z.flat(r.text).slice(0, 90);
    const body = r.card ? [x.cardOf(r.card), el('button.link', { type: 'button', onclick: () => x.open('tasks', r.card.task) }, 'Mở việc này')]
      : r.me ? el('div.txt', null, r.text) : x.rich ? x.rich(r.text) : el('div.txt', null, r.text);
    return el('details.anote' + (r.me ? '.mine' : '') + (r.warn ? '.warn' : '') + (r.card ? '.hascard' : ''), { open: folds[r.key] ?? true, ontoggle: (e) => { folds[r.key] = e.target.open; } },
      el('summary', null, el('span.anb', { 'aria-hidden': 'true' }, '🤖'), el('b', null, r.me ? 'Bạn dặn trợ lý' : r.card ? 'Việc chờ bạn' : 'Trợ lý'),
        el('span.anw', null, 'Chỉ bạn thấy'), el('time', null, r.at ? x.clock(r.at) : ''), r.state ? el('span.anw', null, r.state) : null, el('span.anp', null, preview)),
      el('div.anbody', null, body));
  }
  /** The notes of a chat, each with its time. A card is one slim line while the assistant's column beside it is open. */
  function notesOf(c, slim) {
    if (off || !c || !z.on()) return [];
    const out = [];
    for (const r of rows(c)) {
      const t = r.card, sig = JSON.stringify(t ? [t.rev, t.status, t.title, t.heading, t.body, t.copy, t.buttons, x.ui.tap[t.task], x.ui.edit?.task === t.task, slim] : [r.text, r.state, r.warn]);
      let k = kept.get(r.key);
      const busy = k?.node.contains(document.activeElement) && document.activeElement.matches('input,textarea,select');
      if (!k || (k.sig !== sig && !busy)) kept.set(r.key, k = { sig, node: make(r, slim) });
      out.push({ at: r.at, node: k.node });
    }
    if (kept.size > out.length + 400) { const keep = new Set(out.map((o) => o.node)); for (const [key, v] of kept) if (!keep.has(v.node)) kept.delete(key); }
    return out;
  }

  Object.assign(z, { noteLocal, noteDrop, noteMark, notesOf, notesOff: () => off, setNotesOff: setOff });
};
