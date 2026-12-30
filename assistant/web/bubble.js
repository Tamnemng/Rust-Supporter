'use strict';
/** The assistant's bubble: a round 🤖 that floats over the page, and a small talk window beside it.
 * Its switches (on, also in chats, movement) are kept in localStorage 'dd-bubble' and set in "Giao diện" (look.js).
 * Its look, name, shortcut and the other places of the assistant come from the part 'aide' (aide.js), when it is there.
 * bubbleView is the only name it adds. */
function bubbleView(x) {
  const el = x.el, M = 12, GAP = 10, KEY = 'dd-bubble-at', OPT = 'dd-bubble';
  let S = 52, name = 'Trợ lý', hello = '';
  const aide = () => x.part?.('aide') || null;
  const look = () => { try { return aide()?.read?.() || null; } catch { return null; } };
  const full = window.RSP?.bubble === true;
  // Whether the assistant is open (Claude connected). Closed, nothing of the bubble is seen or heard.
  const live = () => (typeof x.on === 'function' ? !!x.on() : true);
  const opts = () => { try { return { on: true, everywhere: false, move: true, ...JSON.parse(localStorage.getItem(OPT) || '{}') }; } catch { return { on: true, everywhere: false, move: true }; } };
  const calm = matchMedia('(prefers-reduced-motion: reduce)');
  const TABS = { slack: 'Slack', tasks: 'Việc', code: 'Code', files: 'Files', activity: 'Hoạt động', claude: 'Claude', plan: 'Lịch', team: 'Đội', rights: 'Quyền', mind: 'Trí nhớ' };

  // ---- where the owner is, in words ----
  function words(p) {
    if (!p || !p.tab) return '';
    const name = TABS[p.tab] || p.title || p.tab, bits = [name];
    if (p.title && p.title !== name) bits.push(p.title);
    if (p.chat && p.chat !== p.title) bits.push('chat ' + p.chat);
    if (p.repo) bits.push('repo ' + p.repo);
    if (p.file) bits.push('file ' + p.file);
    return 'Đang xem: ' + bits.join(' · ');
  }
  let place = null, here = '', dropped = '';

  // ---- what the assistant said, as in the conversation in "Việc" ----
  const st = () => x.state?.() || {};
  const waits = (t) => (t.status === 'waiting' || t.status === 'asking') && t.kind !== 'fyi';
  const needs = () => (st().tasks || []).filter(waits).sort((a, b) => (b.priority ?? 1) - (a.priority ?? 1));
  function rows() {
    const tasks = st().tasks || [];
    const mineTask = (n) => !!tasks.find((t) => t.task === n)?.mine;
    return (st().feed || []).filter((v) => {
      const alone = !(v.task > 0) && !v.sid && !v.chat;
      return alone || (v.type === 'text' && v.task > 0 && (v.mine || mineTask(v.task)));
    });
  }
  const working = () => (st().tasks || []).some((t) => t.status === 'fixing' || t.status === 'triaging') || pending.some((p) => !p.failed);
  const two = (n) => String(n).padStart(2, '0');
  const clock = (t) => { const d = new Date(t); return t ? `${two(d.getHours())}:${two(d.getMinutes())}` : ''; };
  const trim = (s) => String(s || '').replace(/^[\p{So}\p{Cn}\uFE0F\u200D\s]+/u, '');

  // ---- the bubble ----
  const face = el('span.bub-face', { 'aria-hidden': 'true' }, '🤖');
  const count = el('span.badge.bub-n', { hidden: true, 'aria-hidden': 'true' });
  const btn = el('button.bub', { type: 'button', 'aria-haspopup': 'dialog', 'aria-expanded': 'false', 'aria-keyshortcuts': 'Control+Shift+J' },
    el('span.bub-ring', { 'aria-hidden': 'true' }), face, count);
  const root = el('div.bubble', { hidden: true }, btn);

  // Kept as an edge and a share of its length, so it stays put when the window changes size; or, away from the edges,
  // as shares of the window ('free').
  const share = (n) => Math.max(0, Math.min(1, +n || 0));
  const loadAt = () => {
    try {
      const v = JSON.parse(localStorage.getItem(KEY) || 'null');
      if (v?.side === 'free') return { side: 'free', fx: share(v.fx), fy: share(v.fy) };
      if (v && ['left', 'right', 'top', 'bottom'].includes(v.side)) return { side: v.side, f: share(v.f) };
    } catch { /* none kept */ }
    return { side: 'right', f: 0.82 };
  };
  let at = loadAt();
  let dodge = null, xy = [0, 0];
  const room = () => [innerWidth, innerHeight];
  function spot(p) {
    const [W, H] = room(), fx = M + p.f * Math.max(0, W - S - 2 * M), fy = M + p.f * Math.max(0, H - S - 2 * M);
    if (p.side === 'free') return [M + p.fx * Math.max(0, W - S - 2 * M), M + p.fy * Math.max(0, H - S - 2 * M)];
    return p.side === 'left' ? [M, fy] : p.side === 'right' ? [W - S - M, fy] : p.side === 'top' ? [fx, M] : [fx, H - S - M];
  }
  function show(p) {
    xy = spot(p);
    root.style.setProperty('--bx', xy[0] + 'px');
    root.style.setProperty('--by', xy[1] + 'px');
    root.dataset.side = p.side;
    if (talk.classList.contains('on')) near();
  }
  /** The nearest edge to a point, and where on it; far from every edge, the point itself. */
  function snap(px, py) {
    const [W, H] = room(), d = { left: px, right: W - px - S, top: py, bottom: H - py - S };
    const side = Object.keys(d).reduce((a, b) => d[a] <= d[b] ? a : b);
    if (d[side] > 64) return { side: 'free', fx: share((px - M) / Math.max(1, W - S - 2 * M)), fy: share((py - M) / Math.max(1, H - S - 2 * M)) };
    const f = side === 'left' || side === 'right' ? (py - M) / Math.max(1, H - S - 2 * M) : (px - M) / Math.max(1, W - S - 2 * M);
    return { side, f: share(f) };
  }

  // ---- never in the way for long: what is under it, or what gets focus there, sends it elsewhere for a while ----
  const BUSY = 'button,a[href],input,textarea,select,[contenteditable=""],[contenteditable=true],[role=button],[tabindex]:not([tabindex="-1"]),.composer,.box';
  const hits = (r, [bx, by]) => r.width && r.height && r.left < bx + S && r.right > bx && r.top < by + S && r.bottom > by;
  function covers(p) {
    const [bx, by] = spot(p);
    for (const [px, py] of [[bx + S / 2, by + S / 2], [bx + 8, by + 8], [bx + S - 8, by + S - 8], [bx + 8, by + S - 8], [bx + S - 8, by + 8]]) {
      const under = document.elementsFromPoint(px, py).find((e) => !root.contains(e) && !talk.contains(e));
      if (under?.closest(BUSY)) return true;
    }
    return false;
  }
  function away() {
    const now = dodge || at, tries = [];
    for (const side of [...new Set([at.side === 'free' ? 'right' : at.side, 'right', 'left', 'bottom', 'top'])])
      for (let f = 0; f <= 1.0001; f += 0.1) tries.push({ side, f: Math.round(f * 10) / 10 });
    const [ox, oy] = spot(now), dist = (p) => { const [a, b] = spot(p); return Math.hypot(a - ox, b - oy); };
    return tries.sort((a, b) => dist(a) - dist(b)).find((p) => !covers(p)) || now;
  }
  let dodgeAt = 0;
  function check() {
    if (root.hidden || dragging || full) return;
    const f = document.activeElement;
    const focused = f && f !== document.body && !root.contains(f) && !talk.contains(f) && hits(f.getBoundingClientRect(), spot(dodge || at));
    if (focused || covers(dodge || at)) { const p = away(); if (p !== (dodge || at)) { dodge = p; dodgeAt = Date.now(); show(p); } return; }
    // Back to its own place once that is free again.
    if (dodge && Date.now() - dodgeAt > 4000 && !covers(at)) { dodge = null; show(at); }
  }
  let held = 0;
  const watch = () => { clearInterval(held); held = setInterval(() => { if (!document.hidden) check(); }, 1500); };
  document.addEventListener('focusin', () => setTimeout(check, 0));
  addEventListener('resize', () => show(dodge || at));

  // ---- dragging; a short press is a click ----
  let dragging = false, from = null, moved = false;
  btn.addEventListener('pointerdown', (e) => {
    if (e.button !== 0) return;
    from = { x: e.clientX, y: e.clientY, bx: xy[0], by: xy[1], id: e.pointerId };
    moved = false;
    btn.setPointerCapture(e.pointerId);
  });
  btn.addEventListener('pointermove', (e) => {
    if (!from || e.pointerId !== from.id) return;
    const dx = e.clientX - from.x, dy = e.clientY - from.y;
    if (!moved && Math.hypot(dx, dy) < 5) return;
    moved = dragging = true;
    root.classList.add('drag');
    const [W, H] = room();
    xy = [Math.max(0, Math.min(W - S, from.bx + dx)), Math.max(0, Math.min(H - S, from.by + dy))];
    root.style.setProperty('--bx', xy[0] + 'px');
    root.style.setProperty('--by', xy[1] + 'px');
  });
  const drop = (e) => {
    if (!from || e.pointerId !== from.id) return;
    from = null;
    if (!moved) return;
    dragging = false;
    root.classList.remove('drag');
    at = snap(xy[0], xy[1]); dodge = null;
    localStorage.setItem(KEY, JSON.stringify(at));
    show(at);
  };
  btn.addEventListener('pointerup', drop);
  btn.addEventListener('pointercancel', drop);
  btn.addEventListener('click', (e) => { if (moved) { moved = false; e.preventDefault(); return; } toggle(); });
  // Without a mouse: Alt and the arrows move it along its edge, or to another edge.
  btn.addEventListener('keydown', (e) => {
    if (!e.altKey || !e.key.startsWith('Arrow')) return;
    e.preventDefault();
    if (at.side === 'free') {
      const d = { ArrowLeft: [-0.05, 0], ArrowRight: [0.05, 0], ArrowUp: [0, -0.05], ArrowDown: [0, 0.05] }[e.key];
      at = { side: 'free', fx: share(at.fx + d[0]), fy: share(at.fy + d[1]) };
    } else {
      const along = at.side === 'left' || at.side === 'right' ? ['ArrowUp', 'ArrowDown'] : ['ArrowLeft', 'ArrowRight'];
      if (along.includes(e.key)) at = { side: at.side, f: Math.max(0, Math.min(1, at.f + (e.key === along[0] ? -0.1 : 0.1))) };
      else at = { side: { ArrowLeft: 'left', ArrowRight: 'right', ArrowUp: 'top', ArrowDown: 'bottom' }[e.key], f: at.f };
    }
    dodge = null;
    localStorage.setItem(KEY, JSON.stringify(at));
    show(at);
  });

  // ---- it looks towards the pointer when that is near ----
  let looking = 0;
  addEventListener('pointermove', (e) => {
    if (looking || root.hidden || dragging) return;
    looking = requestAnimationFrame(() => {
      looking = 0;
      const cx = xy[0] + S / 2, cy = xy[1] + S / 2, dx = e.clientX - cx, dy = e.clientY - cy, d = Math.hypot(dx, dy);
      const k = d > 20 && d < 200 ? 4 / d : 0;
      root.style.setProperty('--lx', (dx * k).toFixed(1) + 'px');
      root.style.setProperty('--ly', (dy * k).toFixed(1) + 'px');
    });
  }, { passive: true });


  // ---- the talk window ----
  const title = el('h2.bt-title', { id: 'bt' + Math.random().toString(36).slice(2) }, 'Trợ lý');
  const shut = el('button.ib.bt-shut', { type: 'button', 'aria-label': 'Đóng (Esc)', title: 'Đóng (Esc)', onclick: () => close(true) }, '✕');
  const log = el('div.bt-log', { role: 'log', 'aria-label': 'Trò chuyện với trợ lý', 'aria-live': 'polite' });
  const nowBox = el('div.bt-now');
  const asks = el('div.bt-asks');
  const scroll = el('div.bt-body', null, nowBox, asks, log);
  const chipWords = el('span.bt-chipw');
  const chip = el('span.bt-chip', { hidden: true }, chipWords,
    el('button.bt-chipx', { type: 'button', 'aria-label': 'Không gửi kèm nơi đang xem', title: 'Không gửi kèm', onclick: () => { dropped = here; paintChip(); box.focus(); } }, '✕'));
  const box = el('textarea.bt-box', { rows: 2, placeholder: 'Giao nhanh một việc…', 'aria-label': 'Nhắn trợ lý' });
  const go = el('button.btn.go.bt-go', { type: 'button', onclick: () => sendNow() }, 'Gửi');
  const talk = el('section.bubtalk' + (full ? '.full.on' : ''), { role: full ? 'main' : 'dialog', 'aria-labelledby': title.id, hidden: !full },
    el('div.bt-head', null, title, el('button.btn.bt-page', { type: 'button', title: 'Mở trang nhắn tin với trợ lý', onclick: () => page('assistant') }, 'Mở trang chat'), full ? null : shut),
    scroll,
    el('div.bt-foot', null, chip, el('div.bt-row', null, box, go)));
  box.addEventListener('keydown', (e) => { if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) { e.preventDefault(); sendNow(); } });
  box.addEventListener('input', () => { box.style.height = 'auto'; box.style.height = Math.min(140, box.scrollHeight) + 'px'; });
  talk.addEventListener('keydown', (e) => { if (e.key === 'Escape' && !full && !e.defaultPrevented) { e.preventDefault(); close(true); } });

  function paintChip() {
    const on = !!here && here !== dropped;
    chip.hidden = !on;
    chipWords.textContent = on ? here : '';
  }

  // Words sent from here that the computer has not repeated yet.
  let pending = [], said0 = null;
  async function sendNow() {
    const text = box.value.trim();
    if (!text) return;
    const where = here && here !== dropped ? here : null, last = Math.max(0, ...(st().feed || []).map((v) => v.n || 0));
    const p = { text, at: Date.now(), last };
    pending.push(p); said0 ??= last;
    box.value = ''; box.style.height = '';
    paintTalk(true);
    let ok;
    try { ok = await x.send(text, where); } catch { ok = null; }
    if (ok === null || ok === false) { p.failed = true; if (!box.value) box.value = text; }
    paintTalk(true); paintBubble();
  }

  let sig = '', askSig = '';
  /** A place of the page: here, or in the window when this stands alone beside the bubble. */
  function page(at) {
    if (full) { x.ask?.('go', { to: 'tasks/' + at }); x.ask?.('close'); return; }
    close(false); x.go?.('tasks', at);
  }
  // What it does now, and what it finished last: this is what the bubble is for.
  let nowSig = '';
  function paintNow() {
    const all = st().tasks || [], busy = all.filter((t) => t.status === 'fixing' || t.status === 'triaging'), done = all.filter((t) => t.status === 'fixed' || t.status === 'closed').sort((a, b) => (b.at || 0) - (a.at || 0)).slice(0, 3);
    const step = (t) => x.lastStep?.(t.task) || trim(t.heading);
    const s = JSON.stringify([busy.map((t) => [t.task, t.title, step(t)]), done.map((t) => [t.task, t.title, t.heading])]);
    if (s === nowSig || nowBox.contains(document.activeElement)) return;
    nowSig = s;
    const row = (t, busyNow) => el('div.bt-row1', null, busyNow ? el('span.spin', { 'aria-hidden': 'true' }) : null,
      el('button.t', { type: 'button', title: 'Mở việc này', onclick: () => page(t.task) }, el('b', null, t.title || 'Đang xem tin…'), el('span', null, busyNow ? step(t) : trim(t.heading) + (t.at ? ' · ' + clock(t.at) : ''))),
      busyNow ? el('button.btn.bad', { type: 'button', onclick: (e) => { e.currentTarget.blur(); x.halt?.(t.task); } }, 'Dừng') : null);
    nowBox.replaceChildren(el('h3.bt-sect', null, busy.length ? 'Đang làm · ' + busy.length : 'Đang rảnh'), ...busy.map((t) => row(t, true)),
      ...(done.length ? [el('h3.bt-sect', null, 'Vừa xong'), ...done.map((t) => row(t, false))] : []));
  }
  function line(v) {
    if (v.type === 'me') return v.action ? null : el('div.bt-msg.me', null, el('div.bt-txt', null, v.text), el('span.bt-when', null, v.state || clock(v.at)));
    if (v.type === 'events') { const s = (v.items || []).at(-1); return s ? el('div.bt-step', null, '● ' + trim(s.text).replace(/\s+/g, ' ').slice(0, 120)) : null; }
    const text = v.type === 'fail' ? '⚠️ Chưa gửi được: ' + (v.error || '') : v.text || v.error || '';
    if (!text) return null;
    return el('div.bt-msg' + (/^⚠/.test(text) ? '.warn' : ''), null, el('div.bt-txt', null, trim(text)),
      el('span.bt-when', null, clock(v.at), v.task > 0 ? [' · ', el('button.link', { type: 'button', onclick: () => page(v.task) }, 'Việc #' + v.task)] : null));
  }
  function paintTalk(down) {
    if (!talk.classList.contains('on')) return;
    paintNow();
    // Of the talk only what came since something was sent from here; all of it stands on the assistant's page.
    const all = said0 == null ? [] : rows().filter((v) => (v.n || 0) > said0).slice(-30);
    pending = pending.filter((p) => !all.some((v) => v.type === 'me' && (v.n || 0) > p.last && v.text === p.text));
    // Steps in a row are shown as their last one.
    const shown = all.filter((v, i) => v.type !== 'events' || all[i + 1]?.type !== 'events');
    const extra = pending.map((p) => ({ type: 'me', text: p.text, at: p.at, state: p.failed ? 'Chưa gửi được' : 'Đang chuyển…' }));
    const busy = working();
    const s = JSON.stringify([shown.map((v) => [v.n, v.type, v.text, v.error]), extra.map((v) => [v.text, v.state]), busy]);
    const low = scroll.scrollHeight - scroll.scrollTop - scroll.clientHeight < 60;
    if (s !== sig) {
      sig = s;
      const kids = [...shown, ...extra].map(line).filter(Boolean);
      log.replaceChildren(...(kids.length ? kids : hello ? [el('p.bt-empty', null, hello)] : []));
      if (busy && kids.length) log.append(el('p.bt-empty', { role: 'status' }, name + ' đang làm…'));
    }
    // What waits for the owner, with its buttons. Not drawn anew while a finger or the focus is in it.
    const need = needs(), a = JSON.stringify(need.map((t) => [t.task, t.rev, t.status, t.buttons]));
    if (a !== askSig && !asks.contains(document.activeElement) && !asks.matches(':hover')) {
      askSig = a;
      asks.replaceChildren(...(need.length ? [el('h3.bt-sect', null, 'Chờ bạn quyết · ' + need.length), ...need.map((t) => x.card?.(t)).filter(Boolean)] : []));
    }
    if (said0 != null && (down || low)) scroll.scrollTop = scroll.scrollHeight;
  }

  /** Beside the bubble, inside the window. */
  function near() {
    if (full) return;
    const [W, H] = room(), r = talk.getBoundingClientRect(), w = Math.min(r.width || 360, W - 2 * M), h = Math.min(r.height || 480, H - 2 * M);
    const [bx, by] = xy, own = (dodge || at).side, side = own === 'free' ? (bx + S / 2 > W / 2 ? 'right' : 'left') : own;
    let l = side === 'left' ? bx + S + GAP : side === 'right' ? bx - w - GAP : bx + S / 2 - w / 2;
    let t = side === 'top' ? by + S + GAP : side === 'bottom' ? by - h - GAP : by + S - h;
    l = Math.max(M, Math.min(W - w - M, l)); t = Math.max(M, Math.min(H - h - M, t));
    talk.style.setProperty('--tx', l + 'px');
    talk.style.setProperty('--ty', t + 'px');
  }
  if (!full && window.ResizeObserver) new ResizeObserver(() => { if (talk.classList.contains('on')) near(); }).observe(talk);

  let back = null;
  function open() {
    if (full || !live()) return;
    if (!talk.isConnected) document.body.append(talk);
    back = document.activeElement && !talk.contains(document.activeElement) ? document.activeElement : btn;
    talk.hidden = false; talk.classList.add('on');
    btn.setAttribute('aria-expanded', 'true');
    root.classList.add('open');
    moved_();
    near();
    sig = ''; askSig = ''; nowSig = ''; said0 = null;
    paintTalk(true);
    box.focus({ preventScroll: true });
  }
  function close(focus) {
    if (full || !talk.classList.contains('on')) return;
    talk.classList.remove('on'); talk.hidden = true;
    btn.setAttribute('aria-expanded', 'false');
    root.classList.remove('open');
    if (focus) (back?.isConnected && back.getClientRects().length ? back : root.hidden ? null : btn)?.focus({ preventScroll: true });
    back = null;
  }
  const toggle = () => talk.classList.contains('on') ? close(true) : open();
  const hit = (e) => { const a = aide(); return a?.key ? a.key(e) : (e.ctrlKey || e.metaKey) && e.shiftKey && !e.altKey && e.code === 'KeyJ'; };
  addEventListener('keydown', (e) => {
    if (full || !live() || !hit(e)) return;
    e.preventDefault();
    if (talk.classList.contains('on') && talk.contains(document.activeElement)) close(true); else open();
  }, true);
  // The other places of the assistant (aide.js) open the same talk window.
  addEventListener('dd-aide-open', () => { if (!full) open(); });
  // A click outside does not close it: it is a window to keep beside the work. Esc and ✕ close it.

  // ---- the bubble's own state: number, hop, ring, shown or not ----
  let was = -1;
  function paintBubble() {
    const o = opts(), n = needs().length, v = look(), kw = aide()?.keyWord?.(v?.key) || 'Ctrl+Shift+J';
    root.classList.toggle('still', !o.move || calm.matches);
    root.classList.toggle('busy', working());
    count.hidden = !n || v?.badge === false; count.textContent = n > 99 ? '99+' : String(n);
    btn.setAttribute('aria-label', name + (n ? `, ${n} việc chờ bạn` : '') + (working() ? ', đang làm' : '') + '. ' + kw);
    btn.setAttribute('aria-keyshortcuts', v?.key || 'Control+Shift+J');
    btn.title = n ? `${n} việc chờ bạn` : `${name} (${kw})`;
    if (was >= 0 && n > was) { root.classList.remove('hop'); void root.offsetWidth; root.classList.add('hop'); aide()?.ding?.(); }
    was = n;
  }
  /** The look chosen in "Trợ lý trong Slack": size, shape, colour, how clear when idle, picture, name, greeting. */
  let lookSig = '';
  function applyLook() {
    const v = look(), mine = JSON.stringify(v) + (aide()?.pics?.() ?? '');
    if (mine === lookSig) return;
    lookSig = mine;
    S = v?.size || 52;
    root.style.setProperty('--bs', S + 'px');
    root.dataset.shape = v?.shape || 'round';
    if (v?.color) root.style.setProperty('--bub-bg', v.color); else root.style.removeProperty('--bub-bg');
    root.style.setProperty('--bub-idle', String((v?.idle ?? 100) / 100));
    let f = null;
    try { f = v ? aide()?.face?.(Math.round(S * 0.62), v) : null; } catch { f = null; }
    face.replaceChildren(f || '🤖');
    name = v?.name || 'Trợ lý'; hello = v?.hello || '';
    title.textContent = name;
    sig = '';
    show(dodge || at);
    paintTalk(false);
  }
  root.addEventListener('animationend', (e) => { if (e.animationName === 'bub-hop') root.classList.remove('hop'); });

  function moved_() {
    place = x.place?.() || null;
    const w = words(place);
    if (w !== here) { here = w; dropped = ''; }
    paintChip();
    if (full) { talk.hidden = !live(); return; }
    if (!live()) close(false);
    const o = opts(), inChat = !!place?.chat;
    // Floating on the whole screen, the desktop shows it instead of the window.
    const hide = !live() || !o.on || (inChat && !o.everywhere) || !!look()?.screen;
    if (hide !== root.hidden) {
      root.hidden = hide; // an open talk window stays open; only the bubble goes
      if (!hide) { show(dodge || at); watch(); } else clearInterval(held);
    }
    if (!hide) setTimeout(check, 50);
  }
  function take() { paintBubble(); paintTalk(false); }
  addEventListener('dd-bubble', () => { at = loadAt(); dodge = null; applyLook(); paintBubble(); moved_(); if (!root.hidden) show(at); });
  calm.addEventListener('change', paintBubble);

  if (full) { talk.hidden = false; requestAnimationFrame(() => { applyLook(); moved_(); paintTalk(true); }); }
  else { applyLook(); show(at); requestAnimationFrame(() => { applyLook(); moved_(); paintBubble(); }); }

  return { root, talk, open, close: () => close(false), moved: moved_, take };
}
