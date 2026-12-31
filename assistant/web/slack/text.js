'use strict';
/** Slack's way of writing, its blocks, and emoji. Text is always set as text, never as HTML. */
slackView.text = (z) => {
  const { x, el, K } = z;
  const bare = (s) => String(s).replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&amp;/g, '&');

  /** One emoji: the character, a custom picture, or its name when neither is known. */
  function icon(name) {
    const base = name.split('::')[0];
    let u = K.emoji?.get(base), c = K.custom[base];
    if (u) return u;
    for (let i = 0; i < 4 && typeof c === 'string' && c.startsWith('alias:'); i++) { const a = c.slice(6); u = K.emoji?.get(a); if (u) return u; c = K.custom[a]; }
    if (c) { const i = z.picture(c, ':' + base + ':', 'img.emo'); i.title = ':' + base + ':'; return i; }
    return ':' + name + ':';
  }
  const emojiText = (name) => K.emoji?.get(name) || ':' + name + ':';

  /** A Slack address opens here, in this app. */
  function slackAt(href) {
    let u;
    try { u = new URL(href); } catch { return null; }
    if (u.protocol !== 'https:' || !/(^|\.)slack\.com$/.test(u.hostname)) return null;
    const m = /\/archives\/([CDG][A-Z0-9]+)(?:\/p(\d{10})(\d{6}))?/.exec(u.pathname) || /^\/client\/[A-Z0-9]+\/([CDG][A-Z0-9]+)/.exec(u.pathname);
    return m ? { chat: m[1], ts: m[2] ? m[2] + '.' + m[3] : '', thread: u.searchParams.get('thread_ts') || '' } : null;
  }
  function web(url, label) {
    if (!/^(https?:|mailto:|tel:)/i.test(url)) return label;
    const s = slackAt(url);
    return el('a', { href: url, target: '_blank', rel: 'noopener noreferrer', onclick: s && K.chats.has(s.chat) ? (e) => { e.preventDefault(); if (s.ts) z.jumpTo(s.chat, s.ts, s.thread); else x.open('slack', s.chat); } : null }, label);
  }
  /** The emoji names in the words of a link. */
  const smiled = (t) => el('span', null, t.split(/:([a-z0-9_+'-]+):/).map((p, i) => i % 2 ? icon(p) : p));
  function tag(inside) {
    const cut = inside.indexOf('|'), what = cut < 0 ? inside : inside.slice(0, cut), label = cut < 0 ? '' : bare(inside.slice(cut + 1));
    if (what[0] === '@') { const id = what.slice(1), p = K.people.get(id); return el('button.at' + (id === K.me ? '.me' : ''), { type: 'button', onclick: () => z.person(id) }, '@' + (p?.name || label || id)); }
    if (what[0] === '#') { const id = what.slice(1), c = K.chats.get(id); return el('button.at', { type: 'button', onclick: () => c && x.open('slack', id) }, '#' + (c?.name || label || id)); }
    if (what[0] === '!') { const w = what.slice(1).split('^')[0]; return el('span.at' + (['channel', 'here', 'everyone'].includes(w) ? '.me' : ''), null, label || '@' + w); }
    return web(bare(what), label ? smiled(label) : bare(what).replace(/^mailto:/, ''));
  }
  function inline(s) {
    const re = /<([^<>\n]+)>|`([^`\n]+)`|(^|[^\p{L}\p{N}*])\*(?!\s)([^*\n]+?)(?<!\s)\*(?![\p{L}\p{N}*])|(^|[^\p{L}\p{N}_])_(?!\s)([^_\n]+?)(?<!\s)_(?![\p{L}\p{N}_])|(^|[^\p{L}\p{N}~])~(?!\s)([^~\n]+?)(?<!\s)~(?![\p{L}\p{N}~])|:([a-z0-9_+'-]+(?:::skin-tone-\d)?):/gu;
    const out = []; let at = 0, m;
    const add = (t) => t && out.push(bare(t));
    s = String(s || '');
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
  /** Code blocks, quotes, lists and lines. */
  function written(text) {
    const out = [];
    String(text || '').split('```').forEach((part, i, all) => {
      if (i % 2 && i < all.length - 1) return out.push(el('pre', null, bare(part.replace(/^\n|\n$/g, '').replace(/<([^<>|\n]+)(\|[^<>\n]*)?>/g, (_, a, b) => (b ? b.slice(1) : a)))));
      let kind = '', lines = [];
      const flush = () => {
        if (kind === 'q') out.push(el('blockquote', null, inline(lines.join('\n'))));
        else if (kind) out.push(el(kind, null, lines.map((l) => el('li', null, inline(l)))));
        else { const s = lines.join('\n').replace(/^\n+|\n+$/g, ''); if (s.trim()) out.push(el('div.txt', null, inline(s))); }
        lines = [];
      };
      for (const l of (i % 2 ? '```' + part : part).split('\n')) {
        const q = /^&gt; ?/.exec(l), u = /^\s*[•◦▪] (.*)$/.exec(l), o = /^\s*\d{1,3}\. (.*)$/.exec(l);
        const k = q ? 'q' : u ? 'ul' : o ? 'ol' : '';
        if (k !== kind && lines.length) flush();
        kind = k;
        lines.push(q ? l.slice(q[0].length) : u ? u[1] : o ? o[1] : l);
      }
      if (lines.length) flush();
    });
    return out;
  }
  const flat = (text) => el('div', null, written(text)).textContent.replace(/\s+/g, ' ').trim();

  /** Blocks of apps, as the computer reduced them. Buttons are only links. */
  function blocks(list) {
    const items = (b) => Array.isArray(b.items) ? b.items : Array.isArray(b.fields) ? b.fields : b.text != null ? [b.text] : [];
    return (list || []).map((b) => {
      switch (b?.t) {
        case 'text': {
          // A title that is one link shows its words; the address is in the tip.
          const m = /^([^\n]{1,300}?) \((https?:\/\/[^\s()]+)\)$/.exec(String(b.text || '').trim().replace(/^\*([^\n]+)\*$/, '$1'));
          return el('div.blk', null, m ? el('b', null, el('a', { href: m[2], target: '_blank', rel: 'noopener noreferrer', title: m[2] }, m[1])) : written(b.text));
        }
        case 'image': return b.url ? el('figure.blk', null, b.title ? el('figcaption.lab', null, b.title) : null, z.picture(b.url, b.alt || b.title, 'img.pic', { w: b.w, h: b.h })) : null;
        case 'button': return el('div.blk', null, /^https?:/i.test(b.url || '') ? web(b.url, b.text || b.url) : el('span.bbtn', null, b.text || ''));
        case 'divider': return el('hr.blk');
        case 'fields': return el('div.blk.fields', null, items(b).map((f) => el('div', null, written(f))));
        case 'context': return el('div.blk.ctx', null, items(b).map((f) => el('span', null, inline(f))));
        case 'code': return el('pre', null, bare(b.text || ''));
        case 'list': return el(b.ordered ? 'ol' : 'ul', null, items(b).map((f) => el('li', null, inline(f))));
        case 'quote': return el('blockquote', null, inline(b.text));
        default: return b?.text ? el('div.blk', null, written(b.text)) : null;
      }
    }).filter(Boolean);
  }

  // ---- the emoji picker: search, recent ones, the workspace's own ----
  const OFTEN = ['+1', 'white_check_mark', 'eyes', 'pray', 'heart', 'joy', 'tada', 'fire', 'raised_hands', 'ok_hand', 'thinking_face', 'cry', 'grin', 'clap', 'muscle', 'rocket', '100', 'smile'];
  const recentEmoji = () => { try { return JSON.parse(localStorage.getItem('dd-emo') || '[]'); } catch { return []; } };
  const used = (name) => localStorage.setItem('dd-emo', JSON.stringify([name, ...recentEmoji().filter((n) => n !== name)].slice(0, 27)));
  function emojis(pick) {
    const grid = el('div.emojis', { role: 'listbox', 'aria-label': 'Emoji' });
    const find = el('input.find', { type: 'search', placeholder: 'Tìm emoji, ví dụ: thumbs, heart', 'aria-label': 'Tìm emoji', oninput: () => fill() });
    const d = el('dialog.epick', { 'aria-label': 'Chọn emoji' }, find, grid, el('div.row', null, el('button.btn', { type: 'button', onclick: () => d.close() }, 'Đóng')));
    const one = (k) => el('button', { type: 'button', role: 'option', title: ':' + k + ':', 'aria-label': k, onclick: () => { used(k); d.close(); pick(k); } }, icon(k));
    const part = (name, keys) => keys.length ? [el('div.sect', null, el('span', null, name)), el('div.grid', null, keys.map(one))] : null;
    const fill = () => {
      const q = find.value.trim().toLowerCase().replace(/[: ]/g, '_');
      const all = [...(K.emoji?.keys() || [])], mine = Object.keys(K.custom);
      if (q) { const hits = [...mine, ...all].filter((k) => k.includes(q)).sort((a, b) => !b.startsWith(q) - !a.startsWith(q)).slice(0, 160); grid.replaceChildren(...(hits.length ? [el('div.grid', null, hits.map(one))] : [el('p.empty', null, 'Không thấy emoji nào.')])); return; }
      grid.replaceChildren(...[part('Dùng gần đây', recentEmoji()), part('Hay dùng', OFTEN.filter((k) => K.emoji?.has(k))), part('Của workspace', mine.slice(0, 300)), part('Tất cả', all.slice(0, 900))].flat(2).filter(Boolean));
    };
    fill();
    d.addEventListener('close', () => d.remove());
    document.body.append(d);
    d.showModal();
    find.focus();
  }

  Object.assign(z, { bare, icon, emojiText, slackAt, web, inline, written, flat, blocks, emojis, recentEmoji, usedEmoji: used });
};
