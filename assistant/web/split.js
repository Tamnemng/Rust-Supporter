'use strict';
/** Chats side by side, and more windows. A pane is this same page in a frame that shows one chat only; it hears of news
 * from the first page (see "news" in app.js), so it holds no connection of its own. splitView is the only name it adds. */
function splitView(x, me) {
  const el = x.el, KEY = 'dd-panes', MIN = 300, MAX = 3;
  const root = el('aside.panes', { hidden: true, 'aria-label': 'Các chat mở bên cạnh' });
  let all = [];
  const room = () => Math.max(0, Math.min(MAX, Math.floor((innerWidth - 630) / MIN)));
  const keep = () => { if (!me.extra) try { localStorage.setItem(KEY, JSON.stringify(all.map((p) => p.to))); } catch { /* not kept then */ } };
  function name(to) {
    if (to === 'tasks/assistant') return 'Trợ lý';
    const c = x.slack().K.chats.get(decodeURIComponent(to.split('/')[1] || ''));
    return c ? (c.kind === 'channel' || c.kind === 'private' ? '# ' : '') + c.name : 'Chat';
  }
  function names() { for (const p of all) { const n = name(p.to); if (p.word.textContent !== n) { p.word.textContent = n; p.frame.title = n; } } }
  /** Panes that find no room wait hidden until the window is wide again. */
  function lay() {
    const n = Math.min(all.length, room()), seen = all.slice(-n || all.length);
    for (const p of all) {
      p.node.hidden = !n || !seen.includes(p);
      p.node.style.width = (p.w ? Math.max(MIN, p.w) : Math.floor((innerWidth - 310) / (n + 1))) + 'px';
    }
    root.hidden = !n;
    document.documentElement.classList.toggle('split', n > 0);
  }
  function drop(p) {
    p.node.remove(); all = all.filter((o) => o !== p);
    for (const o of all) o.w = 0;
    keep(); lay();
  }
  function add(to) {
    const word = el('b', null, ''), frame = el('iframe', { src: me.link(to), title: '' });
    const p = { to, word, frame, w: 0 };
    // Set after the frame is made: it is how the page inside knows what it is.
    frame.name = 'dd-pane';
    const grip = el('div.pgrip', { role: 'separator', 'aria-orientation': 'vertical', 'aria-label': 'Kéo để đổi độ rộng', title: 'Kéo để đổi độ rộng, bấm đúp để chia đều', ondblclick: () => { for (const o of all) o.w = 0; lay(); } });
    grip.addEventListener('pointerdown', (e) => {
      e.preventDefault(); grip.setPointerCapture(e.pointerId); root.classList.add('drag');
      const seen = all.filter((o) => !o.node.hidden), left = seen[seen.indexOf(p) - 1], from = e.clientX;
      for (const o of seen) o.w = o.node.offsetWidth;
      const [a, b] = [p.w, left?.w || 0], main = document.getElementById('app').offsetWidth;
      const move = (v) => {
        const d = Math.max(left ? MIN - b : 560 - main, Math.min(a - MIN, v.clientX - from));
        p.w = a - d; if (left) left.w = b + d;
        lay();
      };
      const end = () => { grip.removeEventListener('pointermove', move); root.classList.remove('drag'); };
      grip.addEventListener('pointermove', move);
      grip.addEventListener('pointerup', end, { once: true }); grip.addEventListener('pointercancel', end, { once: true });
    });
    p.node = el('section.pn', null, grip,
      el('div.pnh', null, word, el('button.ib', { type: 'button', title: 'Mở thành cửa sổ riêng', 'aria-label': 'Mở thành cửa sổ riêng', onclick: () => { if (win(p.to)) drop(p); } }, '↗'),
        el('button.ib', { type: 'button', title: 'Đóng', 'aria-label': 'Đóng', onclick: () => drop(p) }, '✕')), frame);
    all.push(p); root.append(p.node);
    return p;
  }
  function beside(to) {
    if (me.pane) return up('beside', to);
    const had = all.find((p) => p.to === to);
    if (had) { if (had.node.hidden) { all = [...all.filter((p) => p !== had), had]; lay(); } return had.frame.focus(); }
    if (!room()) return x.toast('Cửa sổ hẹp quá. Kéo rộng ra, hoặc chọn "Mở cửa sổ riêng".');
    while (all.length >= room()) { const p = all[0]; p.node.remove(); all.shift(); }
    for (const p of all) p.w = 0;
    add(to); keep(); lay(); names();
  }
  function win(to) {
    if (me.pane) { up('win', to); return true; }
    if (window.RSP?.ask) { x.ask('window', { to }); return true; }
    const w = window.open(me.link(to), 'dd-win-' + Date.now(), 'width=780,height=720');
    if (!w) x.toast('Trình duyệt đang chặn cửa sổ mới.');
    return !!w;
  }
  const up = (what, to) => parent.postMessage({ dd: what, to }, location.origin);
  addEventListener('message', (e) => {
    if (e.origin !== location.origin || !e.data?.dd) return;
    const p = all.find((o) => o.frame.contentWindow === e.source);
    if (!p) return;
    const to = String(e.data.to || '');
    if (e.data.dd === 'at') { p.to = to; names(); keep(); }
    else if (e.data.dd === 'beside') beside(to);
    else if (e.data.dd === 'win') win(to);
    else if (e.data.dd === 'open') { const [tab, at] = to.split('/'); x.go(tab, at == null ? null : tab === 'tasks' && /^\d+$/.test(at) ? Number(at) : decodeURIComponent(at)); }
  });
  addEventListener('resize', () => { if (all.length) lay(); });
  addEventListener('keydown', (e) => {
    const K = x.slack().K;
    if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && e.key === '\\' && K.on && K.chats.has(K.cur) && !me.pane) { e.preventDefault(); beside('slack/' + encodeURIComponent(K.cur)); }
    else if ((e.ctrlKey || e.metaKey) && e.shiftKey && e.code === 'KeyN') { e.preventDefault(); win('slack'); }
  });

  // A chat dragged from the list onto the right side opens there.
  const zone = el('div.pzone', { hidden: true }, 'Thả vào đây để mở bên cạnh');
  let held = '';
  addEventListener('dragstart', (e) => { const c = e.target.closest?.('.ch[data-c]')?.dataset.c; if (!c || me.pane) return; held = c; e.dataTransfer.setData('text/plain', ''); setTimeout(() => { zone.hidden = !held; }); });
  addEventListener('dragend', () => { held = ''; zone.hidden = true; });
  zone.addEventListener('dragover', (e) => { e.preventDefault(); zone.classList.add('on'); });
  zone.addEventListener('dragleave', () => zone.classList.remove('on'));
  zone.addEventListener('drop', (e) => { e.preventDefault(); zone.classList.remove('on'); if (held) beside('slack/' + encodeURIComponent(held)); });
  if (!me.pane) document.body.append(root, zone);

  let begun = false;
  /** Called when the chats are known: the panes of last time come back. */
  function ready() {
    if (me.pane) return;
    if (!begun && !me.extra) {
      begun = true;
      let old = [];
      try { old = JSON.parse(localStorage.getItem(KEY) || '[]'); } catch { /* none */ }
      for (const to of Array.isArray(old) ? old.slice(0, MAX) : []) if (typeof to === 'string' && /^(slack\/[\w%-]+|tasks\/assistant)$/.test(to)) add(to);
      if (all.length) lay();
    }
    names();
  }
  return { beside, win, ready, up };
}
