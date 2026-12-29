'use strict';
/** Gợi ý trả lời trong ô soạn tin: grey text taken with Tab, the rest of a sentence, and "Tóm tắt" for what was missed.
 * write.js calls attach(w, z, box) for each box it makes; talk.js calls head(c, p, z) for the head of a chat.
 * Nothing here is ever sent: Tab only puts words in the box. Switches live in localStorage 'dd-suggest'.
 * suggestView is the only name it adds. */
function suggestView(x) {
  const el = x.el, OPT = 'dd-suggest', HINT = 'dd-suggest-hint', WAIT = 700, PAUSE = 600, MANY = 10, LONG = 8;
  const BASE = { on: true, dms: false, more: true };
  const opts = () => { try { return { ...BASE, ...JSON.parse(localStorage.getItem(OPT) || '{}') }; } catch { return { ...BASE }; } };
  const live = () => (typeof x.on === 'function' ? !!x.on() : true);
  const boxes = new Set();
  let rest = 0; // until when the computer said there is nothing left for today

  // ---- one quiet voice for screen readers ----
  let voice = null;
  function say(words) {
    if (!voice) { voice = el('div.sg-live', { role: 'status', 'aria-live': 'polite' }); document.body.append(voice); }
    voice.textContent = '';
    setTimeout(() => { voice.textContent = words; }, 60);
  }
  async function ask(v) {
    if (Date.now() < rest) return null;
    try {
      const r = await x.call('ask', v, 30000);
      if (r?.out) rest = Date.now() + 30 * 60000;
      return r || null;
    } catch { return null; }
  }

  // ---- where it may suggest ----
  const listOf = (K, chat, thread) => (thread ? K.threads[chat + ':' + thread] : K.talks[chat]?.items) || [];
  const real = (m) => m && !/^(channel|group)_/.test(m.sub || '');
  function fits(s) {
    const o = opts(), K = s.z.K, c = K.chats.get(s.w.chat);
    if (!live() || !o.on || !c || s.w.mode !== 'sl') return false;
    const own = c.kind === 'dm' || c.kind === 'group';
    return o.dms ? own : own || !!s.w.thread;
  }
  function lastOther(s) {
    const K = s.z.K, t = s.w.thread ? null : K.talks[s.w.chat];
    if (t?.newer) return null;
    const m = listOf(K, s.w.chat, s.w.thread).filter(real).at(-1);
    return m && !m.mine && m.user !== K.me ? m : null;
  }
  const listOpen = (s) => s.w.node.querySelector('.sugg')?.hidden === false;

  // ---- the grey text over the box ----
  function place(s) {
    const ta = s.w.ta, cs = getComputedStyle(ta), g = s.ghost;
    for (const k of ['font-family', 'font-size', 'font-weight', 'line-height', 'letter-spacing', 'padding-top', 'padding-right', 'padding-bottom', 'padding-left', 'border-top-width', 'border-left-width', 'text-indent', 'tab-size'])
      g.style.setProperty(k, cs.getPropertyValue(k));
    g.style.setProperty('left', ta.offsetLeft + 'px');
    g.style.setProperty('top', ta.offsetTop + 'px');
    g.style.setProperty('width', ta.offsetWidth + 'px');
    g.style.setProperty('height', ta.offsetHeight + 'px');
    g.scrollTop = ta.scrollTop;
  }
  function paint(s) {
    const on = !!s.kind;
    s.ghost.hidden = !on;
    if (!on) { s.pre.textContent = ''; s.tail.textContent = ''; s.hint.hidden = true; return; }
    s.pre.textContent = s.kind === 'more' ? s.w.ta.value : '';
    s.tail.textContent = s.kind === 'more' ? s.rest : s.items[s.at];
    s.w.ta.placeholder = s.kind === 'answer' ? '' : s.ph;
    place(s);
  }
  function show(s, kind) {
    s.kind = kind;
    const n = Number(localStorage.getItem(HINT) || 0);
    s.hint.hidden = n >= 5;
    if (n < 5) localStorage.setItem(HINT, String(n + 1));
    s.hint.textContent = 'Tab để dùng gợi ý';
    paint(s);
    say(kind === 'answer' ? `Gợi ý trả lời${s.items.length > 1 ? ` 1 trên ${s.items.length}` : ''}: ${s.items[s.at]}. Tab để dùng${s.items.length > 1 ? ', Alt+] xem câu khác' : ''}.` : `Gợi ý viết tiếp: ${s.rest}. Tab để dùng.`);
  }
  function hide(s) {
    if (!s.kind) return;
    s.kind = null; s.items = []; s.rest = '';
    s.w.ta.placeholder = s.ph;
    paint(s);
  }
  /** Puts the words in the box. They are only written there: sending stays the owner's own key. */
  function take(s) {
    const ta = s.w.ta;
    if (s.kind === 'answer') ta.value = s.items[s.at];
    else ta.setRangeText(s.rest, ta.value.length, ta.value.length, 'end');
    hide(s);
    ta.setSelectionRange(ta.value.length, ta.value.length);
    s.base = ta.value;
    s.skip = true;
    ta.dispatchEvent(new Event('input'));
    say('Đã đưa gợi ý vào ô. Sửa rồi bấm Enter để gửi.');
  }

  // ---- asking ----
  function check(s) {
    clearTimeout(s.wait);
    if (s.kind || document.activeElement !== s.w.ta || s.w.ta.value || !fits(s) || Date.now() < rest) return;
    const m = lastOther(s);
    if (!m || s.asked.has(m.ts)) return;
    s.wait = setTimeout(async () => {
      const now = lastOther(s);
      if (!now || now.ts !== m.ts || s.w.ta.value || document.activeElement !== s.w.ta || !fits(s) || s.asked.has(m.ts)) return;
      s.asked.add(m.ts);
      const r = await ask({ what: 'suggest', chat: s.w.chat, thread: s.w.thread || '' });
      const items = (r?.items || []).filter((t) => typeof t === 'string' && t.trim()).slice(0, 3);
      if (!items.length || s.w.ta.value || document.activeElement !== s.w.ta || lastOther(s)?.ts !== m.ts || !fits(s)) return;
      s.items = items; s.at = 0;
      show(s, 'answer');
    }, WAIT);
  }
  function typed(s) {
    clearTimeout(s.wait); clearTimeout(s.more);
    const ta = s.w.ta, v = ta.value;
    if (s.kind === 'answer') hide(s);
    if (s.kind === 'more') {
      const added = v.startsWith(s.base) ? v.slice(s.base.length) : null;
      // The same letters as the grey text eat it; anything else drops it.
      if (added && s.rest.startsWith(added)) { s.rest = s.rest.slice(added.length); s.base = v; if (!s.rest) hide(s); else paint(s); return; }
      hide(s);
    }
    s.base = v;
    if (!v) return check(s);
    if (!opts().more || !fits(s) || v.trim().length < 3 || v.startsWith('/') || v.length > 500) return;
    s.more = setTimeout(async () => {
      if (ta.value !== v || document.activeElement !== ta || ta.selectionEnd !== v.length || listOpen(s)) return;
      const r = await ask({ what: 'suggest_more', chat: s.w.chat, thread: s.w.thread || '', text: v });
      const got = typeof r?.rest === 'string' ? r.rest.replace(/\n.*/s, '') : '';
      if (!got.trim() || ta.value !== v || document.activeElement !== ta || ta.selectionEnd !== v.length || s.kind) return;
      s.rest = got; s.base = v;
      show(s, 'more');
    }, PAUSE);
  }

  function keys(s, e) {
    if (!s.kind || e.defaultPrevented || e.isComposing) return;
    if (e.key === 'Tab' && !e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey) { e.preventDefault(); return take(s); }
    if (e.altKey && !e.ctrlKey && !e.metaKey && (e.code === 'BracketRight' || e.code === 'BracketLeft')) {
      e.preventDefault();
      if (s.kind !== 'answer' || s.items.length < 2) return;
      s.at = (s.at + (e.code === 'BracketRight' ? 1 : s.items.length - 1)) % s.items.length;
      paint(s);
      return say(`Gợi ý ${s.at + 1} trên ${s.items.length}: ${s.items[s.at]}`);
    }
    if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); return hide(s); }
    if (e.key === 'Enter' || (s.kind === 'more' && /^(Arrow|Home$|End$|Page)/.test(e.key))) hide(s);
  }

  /** Called by write.js for every box it makes. `box` holds the textarea. */
  function attach(w, z, box) {
    if (!w?.ta || w.sg) return;
    const ta = w.ta, s = { w, z, kind: null, items: [], at: 0, rest: '', base: ta.value, asked: new Set(), wait: 0, more: 0, ph: ta.placeholder, skip: false };
    s.pre = el('span.sg-pre'); s.tail = el('span.sg-tail');
    s.ghost = el('div.sg-ghost', { 'aria-hidden': 'true', hidden: true }, s.pre, s.tail);
    s.hint = el('p.sg-hint', { 'aria-hidden': 'true', hidden: true }, 'Tab để dùng gợi ý');
    const host = box || ta.parentNode;
    host.classList.add('sg-host');
    ta.after(s.ghost);
    host.after(s.hint);
    w.sg = s;
    boxes.add(s);
    ta.addEventListener('focus', () => check(s));
    ta.addEventListener('blur', () => { clearTimeout(s.wait); clearTimeout(s.more); hide(s); });
    ta.addEventListener('input', () => { if (s.skip) { s.skip = false; s.base = ta.value; return; } typed(s); });
    ta.addEventListener('scroll', () => { s.ghost.scrollTop = ta.scrollTop; });
    ta.addEventListener('keydown', (e) => keys(s, e));
    ta.addEventListener('pointerdown', () => { if (s.kind === 'more') hide(s); });
    if (w.thread) requestAnimationFrame(() => threadHead(s));
  }

  // ---- catching up: a card above the messages, made only on a click ----
  const KIND = { decided: 'Đã chốt', asked: 'Hỏi bạn', waits: 'Đang chờ', note: 'Đáng biết' };
  const cards = new Map();
  async function sum(key, chat, thread, since, z, where, before) {
    const had = cards.get(key);
    if (had?.isConnected) return had.querySelector('.sg-sb button, .ib')?.focus();
    const title = el('h2.sg-st', { id: 'sgs' + Math.random().toString(36).slice(2) }, thread ? 'Tóm tắt thread' : 'Tóm tắt tin chưa đọc');
    const body = el('div.sg-sb', { role: 'status' }, el('p.dim', null, 'Đang tóm tắt…'));
    const shut = el('button.ib', { type: 'button', 'aria-label': 'Đóng tóm tắt', title: 'Đóng', onclick: () => { node.remove(); cards.delete(key); } }, '✕');
    const node = el('section.sg-sum', { role: 'region', 'aria-labelledby': title.id }, el('div.sg-sh', null, title, shut), body);
    node.addEventListener('keydown', (e) => { if (e.key === 'Escape') { e.stopPropagation(); shut.click(); } });
    where.insertBefore(node, before && before.parentNode === where ? before : null);
    cards.set(key, node);
    let r = null;
    try { r = await x.call('ask', { what: 'suggest_sum', chat, thread, since: since || '' }, 90000); } catch { r = { no: 'mất nối với máy tính' }; }
    if (!node.isConnected) return;
    const lines = Array.isArray(r?.lines) ? r.lines : [];
    if (r?.no || !lines.length) {
      body.replaceChildren(...x.kids(el('p.dim', null, r?.no ? 'Chưa tóm tắt được: ' + r.no : 'Không có gì đáng tóm tắt.')));
      return;
    }
    body.replaceChildren(...x.kids(el('ul.sg-sl', null, lines.map((l) => el('li', null, el('span.sg-k.sg-' + (KIND[l.kind] ? l.kind : 'note'), null, KIND[l.kind] || KIND.note),
      el('button.link.sg-go', { type: 'button', title: 'Tới tin này', onclick: () => z.jumpTo(chat, String(l.ts || ''), String(l.thread || thread || '')) }, String(l.text || '')))))));
    body.querySelector('button')?.focus({ preventScroll: true });
  }

  /** Called by talk.js in the head of a chat. A button only when more than MANY messages came since it was last read. */
  const heads = new Map();
  function head(c, p, z) {
    if (!live() || !c || !z?.K) return null;
    const K = z.K, t = K.talks[c.id], mark = K.mark?.[c.id];
    const n = mark && t ? t.items.filter((m) => real(m) && !m.mine && z.num(m.ts) > z.num(mark)).length : 0;
    if (n <= MANY) return null;
    let b = heads.get(c.id);
    if (!b) {
      b = el('button.btn.sg-sumb', { type: 'button', onclick: () => sum('c:' + c.id, c.id, '', b.since, z, p.node, p.body) }, 'Tóm tắt');
      heads.set(c.id, b);
    }
    b.since = mark;
    b.dataset.sig = 'sum' + n + mark;
    b.title = `Tóm tắt ${t.more ? 'hơn ' : ''}${n} tin chưa đọc`;
    b.setAttribute('aria-label', b.title);
    return b;
  }
  /** A thread with many replies gets the same button in its own head. */
  function threadHead(s) {
    const sec = s.w.node.closest('section.thread'), ah = sec?.querySelector(':scope>.ah');
    if (!ah) return;
    const n = Math.max(0, listOf(s.z.K, s.w.chat, s.w.thread).length - 1);
    if (!live() || n < LONG) { s.sumB?.remove(); return; }
    s.sumB ||= el('button.btn.sg-sumb', { type: 'button', title: 'Tóm tắt thread', 'aria-label': 'Tóm tắt thread',
      onclick: () => sum('t:' + s.w.chat + ':' + s.w.thread, s.w.chat, s.w.thread, '', s.z, sec, sec.querySelector(':scope>.abody')) }, 'Tóm tắt');
    if (s.sumB.parentNode !== ah) ah.insertBefore(s.sumB, ah.lastElementChild);
  }

  // One slow look for every box: new messages, a box emptied by sending, a closed assistant.
  setInterval(() => {
    if (document.hidden) return;
    for (const s of boxes) {
      if (!s.w.node.isConnected) continue;
      if (s.w.thread) threadHead(s);
      if (!live()) { hide(s); continue; }
      if (document.activeElement !== s.w.ta) continue;
      const v = s.w.ta.value;
      if (s.kind && (!fits(s) || (s.kind === 'answer' ? !!v : v !== s.base))) hide(s);
      else if (s.kind) place(s);
      else check(s);
    }
  }, 1000);

  // ---- the settings page ----
  function panel() {
    const box = el('section.sg-prefs', { 'aria-label': 'Gợi ý trả lời' }), o = opts();
    const tick = (k, w) => {
      const c = el('input', { type: 'checkbox', checked: !!o[k], onchange: () => { localStorage.setItem(OPT, JSON.stringify({ ...opts(), [k]: c.checked })); for (const s of boxes) hide(s); } });
      return el('label.tick', null, c, w);
    };
    const use = el('p.dim', { role: 'status' });
    ask({ what: 'suggest_use' }).then((r) => { if (typeof r?.used === 'number') use.textContent = `Hôm nay đã dùng ${r.used} trên ${r.cap} lượt.`; });
    box.append(...x.kids(el('fieldset.pickrepo', null, el('legend', null, 'Gợi ý trả lời'),
      tick('on', 'Gợi ý câu trả lời trong ô soạn tin'), tick('dms', 'Chỉ trong tin nhắn riêng'), tick('more', 'Gợi ý viết tiếp khi đang gõ'),
      el('p.dim', null, 'Tab đưa gợi ý vào ô, Alt+] và Alt+[ đổi câu, Esc ẩn. Gợi ý không bao giờ tự gửi.'), use)));
    return box;
  }

  return { id: 'suggest', name: 'Gợi ý trả lời', panel, attach, head };
}
