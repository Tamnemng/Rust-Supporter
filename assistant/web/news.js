'use strict';
/** What is new: a pill in the rail and a banner when a newer version is out, its notes in a dialog, and the list of all versions.
 * The shell calls RSP.fresh, RSP.updated and RSP.versions; RSP.news keeps doing what it did. newsView is the only name it adds. */
function newsView(x) {
  const el = x.el;
  const HIDE = 'dd-news-hide', SEEN = 'dd-news-seen';
  const known = { latest: '', notes: [], word: '', all: null };
  let asked = null; // the history dialog that waits for RSP.versions

  // ---- versions ----
  const parts = (v) => String(v || '').replace(/^v/i, '').split(/[^\d]+/).filter(Boolean).map(Number);
  function cmp(a, b) {
    const [p, q] = [parts(a), parts(b)];
    for (let i = 0; i < Math.max(p.length, q.length); i++) { const d = (p[i] || 0) - (q[i] || 0); if (d) return d; }
    return 0;
  }
  const mine = () => String(x.state?.()?.settings?.version || '');
  const clean = (list) => (Array.isArray(list) ? list : []).filter((n) => n && n.version).map((n) => ({ version: String(n.version), date: String(n.date || ''), text: String(n.text || '') }))
    .sort((a, b) => cmp(b.version, a.version));
  /** The notes of the versions after this one, newest first. */
  const ahead = () => { const now = mine(); return known.notes.filter((n) => !now || cmp(n.version, now) > 0); };
  const has = () => !!known.latest && (!mine() || cmp(known.latest, mine()) > 0) || !!known.word;

  // ---- simple Markdown, as text nodes only: headings, lists, paragraphs, bold, italics, code. Links keep only their words ----
  function inline(s) {
    const out = [], re = /`([^`\n]+)`|\*\*([^*\n]+)\*\*|__([^_\n]+)__|\*([^*\n]+)\*|\[([^\]\n]+)\]\([^)\s]*\)/g;
    let at = 0, m;
    while ((m = re.exec(s))) {
      out.push(s.slice(at, m.index));
      out.push(m[1] != null ? el('code', null, m[1]) : m[2] != null || m[3] != null ? el('strong', null, m[2] ?? m[3]) : m[4] != null ? el('em', null, m[4]) : m[5]);
      at = m.index + m[0].length;
    }
    out.push(s.slice(at));
    return out;
  }
  function md(text) {
    const out = [];
    let list = null, para = [], code = null;
    const endPara = () => { if (para.length) out.push(el('p', null, inline(para.join(' ')))); para = []; };
    const endList = () => { list = null; };
    for (const raw of String(text || '').replace(/\r/g, '').split('\n')) {
      if (code) { if (/^\s*```/.test(raw)) { out.push(el('pre', null, code.join('\n'))); code = null; } else code.push(raw); continue; }
      if (/^\s*```/.test(raw)) { endPara(); endList(); code = []; continue; }
      const line = raw.trim();
      let m;
      if (!line) { endPara(); endList(); continue; }
      if ((m = /^(#{1,6})\s+(.*)$/.exec(line))) { endPara(); endList(); out.push(el(['h3', 'h4', 'h5'][Math.min(2, m[1].length - 1)], null, inline(m[2]))); continue; }
      if ((m = /^([-*+]|\d+[.)])\s+(.*)$/.exec(line))) {
        endPara();
        const kind = /\d/.test(m[1]) ? 'ol' : 'ul';
        if (!list || list.localName !== kind) { list = el(kind); out.push(list); }
        list.append(el('li', null, inline(m[2])));
        continue;
      }
      if (list && /^\s{2,}/.test(raw) && list.lastChild) { list.lastChild.append(' ', ...inline(line)); continue; }
      endList();
      para.push(line);
    }
    if (code) out.push(el('pre', null, code.join('\n')));
    endPara();
    return out;
  }
  const one = (n) => el('article.nver', null, el('h3.nhead', null, 'Bản ' + n.version, n.date ? el('span.dim', null, ' · ' + n.date) : null), el('div.nbody', null, md(n.text)));

  // ---- the dialog ----
  function show(title, notes, update, empty) {
    document.querySelector('dialog.news')?.close();
    const body = el('div.nlist', { tabIndex: 0, role: 'region', 'aria-label': 'Ghi chú phiên bản' }, notes.length ? notes.map(one) : el('p.dim', null, empty || 'Chưa có ghi chú cho bản này.'));
    const go = update ? el('button.btn.go', { type: 'button', onclick: () => { d.close(); window.RSP?.ask?.('update'); x.toast('Đang tải bản mới. App tự đổi bản khi việc đang chạy xong.'); } }, 'Cập nhật ngay') : null;
    const later = el('button.btn', { type: 'button', onclick: () => d.close() }, update ? 'Để sau' : 'Đóng');
    const h = el('h2', { id: 'nh' + Math.random().toString(36).slice(2) }, title);
    const d = el('dialog.news', { 'aria-labelledby': h.id }, el('div.nwrap', null, h, body, el('div.row', null, go, later)));
    d.addEventListener('close', () => { d.remove(); if (asked?.d === d) asked = null; });
    document.body.append(d);
    d.showModal();
    (go || later).focus();
    return { d, body };
  }
  const look = () => show('Có gì mới', ahead(), true, known.word ? `Có bản mới ${known.word}. Chưa có ghi chú.` : '');

  // ---- the pill and the banner, made once ----
  const pillEl = el('button.npill', { type: 'button', hidden: true, onclick: look }, el('span.ndot', { 'aria-hidden': 'true' }), el('span', null, 'Có bản mới'));
  const shut = el('button.ib.nshut', { type: 'button', 'aria-label': 'Ẩn thông báo bản mới', title: 'Ẩn', onclick: () => { localStorage.setItem(HIDE, known.latest || known.word); paint(); } }, '✕');
  const banWords = el('span.nwords');
  const banEl = el('div.nban', { role: 'region', 'aria-label': 'Bản mới', hidden: true }, banWords,
    el('div.row', null, el('button.btn', { type: 'button', onclick: look }, 'Xem có gì mới'), el('button.btn.go', { type: 'button', onclick: () => { window.RSP?.ask?.('update'); x.toast('Đang tải bản mới.'); } }, 'Cập nhật ngay'), shut));
  const histEl = el('button.link', { type: 'button', onclick: showHistory }, 'Lịch sử phiên bản');

  function paint() {
    const on = has(), v = known.latest || known.word;
    pillEl.hidden = !on;
    pillEl.title = on ? 'Có bản mới ' + v : '';
    banWords.textContent = on ? `Có bản mới${v ? ' ' + v : ''}${mine() ? `, bạn đang dùng ${mine()}` : ''}.` : '';
    banEl.hidden = !on || localStorage.getItem(HIDE) === v;
  }

  function showHistory() {
    if (!window.RSP?.ask) return show('Lịch sử phiên bản', [], false, 'Chỉ xem được trong app RSP trên máy tính.');
    asked = show('Lịch sử phiên bản', known.all || [], false, 'Đang tải…');
    asked.d.querySelector('h2').after(el('p.dim', null, mine() ? 'Bạn đang dùng bản ' + mine() + '.' : ''));
    window.RSP.ask('versions');
  }

  // ---- what the shell calls ----
  const R = window.RSP;
  if (R) {
    R.fresh = (v) => { known.latest = String(v?.version || ''); known.notes = clean(v?.notes); paint(); };
    R.updated = (v) => {
      const ver = String(v?.version || '');
      if (!ver || localStorage.getItem(SEEN) === ver) return;
      localStorage.setItem(SEEN, ver);
      known.latest = ''; known.word = ''; paint();
      const notes = clean(v?.notes), own = notes.filter((n) => cmp(n.version, ver) <= 0);
      if (!notes.length) return; // nothing to tell
      show('Đã lên bản ' + ver, own.length ? own : notes, false);
    };
    R.versions = (list) => {
      known.all = clean(list);
      if (asked?.d.isConnected) asked.body.replaceChildren(...(known.all.length ? known.all.map(one) : [el('p.dim', null, 'Chưa có phiên bản nào.')]));
    };
    // RSP.news(word) goes on doing what app.js gave it, whenever app.js gives it, and also lights the pill.
    let inner = typeof R.news === 'function' ? R.news : null;
    const outer = (w) => { known.word = String(w || ''); paint(); return inner?.(w); };
    try {
      Object.defineProperty(R, 'news', { configurable: true, enumerable: true, get: () => outer, set: (f) => { inner = typeof f === 'function' && f !== outer ? f : inner; } });
    } catch { R.news = outer; }
  }

  return { pill: () => (paint(), pillEl), banner: () => (paint(), banEl), history: () => histEl };
}
