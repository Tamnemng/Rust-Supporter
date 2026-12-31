'use strict';
/** Slack in the page, made of the parts in web/slack/. They share the object z made here; slackView is the only name they add. */
function slackView(x) {
  // Whether the assistant is open (Claude connected). Every part of the assistant here asks this before it is built.
  const el = x.el, z = { x, el, who: x.who, on: () => (x.on ? !!x.on() : true) };
  // What Slack's parts ask to be drawn is drawn once, in the next frame, however many ask for it before.
  const now = x.draw;
  let frame = 0, force = false;
  x.draw = (f) => { force ||= !!f; if (!frame) frame = requestAnimationFrame(() => { frame = 0; const g = force; force = false; now(g); }); };
  x.drawNow = now;
  for (const part of ['data', 'text', 'side', 'bar', 'talk', 'lines', 'conv', 'write', 'notes', 'views', 'more']) slackView[part](z);
  const { K } = z;

  // ---- the look: dark by default, light, or as the system says ----
  const media = matchMedia('(prefers-color-scheme: light)');
  const theme = () => localStorage.getItem('dd-theme') || 'dark';
  // When the look part is there it keeps the theme itself (lookView.start), so this stays out of its way.
  const apply = () => { if (window.lookView) return; const t = theme(); document.documentElement.dataset.theme = t === 'system' ? (media.matches ? 'light' : 'dark') : t; };
  z.theme = theme;
  z.setTheme = (t) => { localStorage.setItem('dd-theme', t); apply(); };
  media.addEventListener('change', apply);
  apply();

  const mid = el('main.mid', { 'aria-label': 'Nội dung' }), slot = el('div.aslot');
  const aside = el('aside.aside', { 'aria-label': 'Cột bên phải', hidden: true }, z.grip('side', 300, 640, 380, -1, 'Độ rộng cột bên phải'), slot);
  const blank = el('div.blank', null, el('p.empty', null, 'Chọn một cuộc trò chuyện bên trái.'));

  /** Draws what changed for this place: a chat id, a view name, or null. Says whether something is open and whether the right side is. */
  function paint(at) {
    const view = z.isView(at) ? at : null;
    const chat = view ? null : at && K.chats.has(at) ? at : !at && z.wide() && K.last && K.chats.has(K.last) ? K.last : null;
    const was = K.cur;
    z.at(chat);
    if (chat && chat !== was) { performance.mark('sl:open'); z.openChat(chat); }
    if (view) z.paintView(view, mid);
    else if (chat) z.paintConv(chat, mid);
    else if (at) mid.replaceChildren(el('div.blank', null, el('p.empty', null, 'Không thấy chat này. Có thể bạn chưa vào kênh này.')));
    else if (mid.firstChild !== blank) mid.replaceChildren(blank);
    if (chat && chat !== was) try { performance.measure('sl:open', 'sl:open'); } catch { /* no mark */ }
    const side = !view && z.paintAside(slot);
    aside.hidden = !side;
    z.paintBar();
    z.railPaint();
    return { open: !!(view || at), side };
  }
  const news = () => [...K.chats.values()].reduce((n, c) => n + (c.muted ? 0 : c.n || (c.unread && c.kind === 'dm' ? 1 : 0)), 0);
  /** The assistant opened or closed: what was drawn with or without it is drawn again. */
  function gateChanged() {
    if (!z.on() && K.side?.ai) K.side = null;
    z.aiGate?.();
    z.paintBar();
    z.railPaint();
  }

  return { K, load: z.load, take: z.take, paint, news, gateChanged, rail: z.rail, top: z.top, bar: z.bar, mid, aside, railPaint: z.railPaint, addPill: z.addPill, signin: z.signin, banner: z.banner, search: z.search, find: z.find };
}
