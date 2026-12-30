'use strict';
/** AI: Claude, Antigravity, Codex, API key. brainsView is the only name it adds.
 * A page of the settings, there also before the assistant is open: this is where an AI is connected.
 * Keys are sent once and cleared; the page only learns whether there is one and its last 4 letters. */
function brainsView(x) {
  const el = x.el;
  // Own letters, no makers' logos.
  const MARK = { claude_cli: 'CL', claude_key: 'CK', agy: 'AG', codex: 'CX', gemini_key: 'GE', openai_like: 'API' };
  const STATE = { ready: 'sẵn sàng', signed_out: 'chưa đăng nhập', missing: 'chưa cài', installed: 'đã cài' };
  const LISTS = ['agy', 'gemini_key', 'openai_like', 'claude_key'];
  const K = { data: null, say: '', bad: false, box: null, draft: {}, tests: {}, models: {}, looking: null };
  const uid = Math.random().toString(36).slice(2);

  async function ask(what, v = {}, limit = 60000) {
    try { return await x.call('ask', { what, ...v }, limit); } catch (e) { return { no: e.closed ? 'link này hết hiệu lực' : 'mất nối với máy tính' }; }
  }
  const say = (w, bad) => { K.say = w || ''; K.bad = !!bad; paint(); };
  /** Takes a new list, or says why not. True when it came. A quiet one waits while the owner types in a field. */
  function took(r, quiet) {
    if (!r || r.no) { if (!quiet) say(r?.no || 'Chưa làm được.', true); return false; }
    if (Array.isArray(r.items)) K.data = r;
    const f = document.activeElement;
    if (quiet && K.box?.contains(f) && f.tagName === 'INPUT') f.addEventListener('blur', () => setTimeout(paint), { once: true });
    else paint();
    return true;
  }
  const load = async (fresh, quiet) => took(await ask(fresh ? 'ai_look' : 'ai_list'), quiet);
  /** Looks again in the background: the assistant opens by itself once an AI can read. */
  function look() {
    clearTimeout(K.looking);
    K.looking = setTimeout(() => load(true, true), 400);
  }
  async function set(c, patch) {
    const ok = took(await ask('ai_set', { id: c.id, ...patch }));
    if (ok) { K.say = ''; K.bad = false; paint(); if ('on' in patch || 'uses' in patch || 'model' in patch || 'base' in patch) look(); }
    return ok;
  }

  const num = (n) => Math.round(n || 0).toLocaleString('vi-VN');
  const usd = (n) => (n || 0).toLocaleString('vi-VN', { maximumFractionDigits: 4 }) + ' USD';

  // ---- what the buttons do ----
  async function install(c) {
    if (c.kind === 'claude_cli' && window.RSP?.ask) { x.ask('get', 'claude'); return say('Đang cài Claude Code trên máy. Xong rồi bấm Kiểm tra.'); }
    const r = await ask('ai_install', { id: c.id });
    say(r.no ? r.no : c.keyed ? 'Đã mở trang lấy khoá của hãng trên máy tính.' : 'Đã mở trang tải của hãng trên máy tính. Cài xong bấm Kiểm tra lại tất cả.', !!r.no);
  }
  async function signin(c) {
    say('Đang mở…');
    const r = await ask('ai_signin', { id: c.id });
    say(r.no ? 'Chưa mở được: ' + r.no : 'Đã mở cửa sổ đăng nhập của ' + c.name + ' trên máy tính. Đăng nhập bằng tài khoản của bạn, xong bấm Kiểm tra.', !!r.no);
    if (!r.no) setTimeout(() => load(true, true), 20000);
  }
  async function test(c) {
    K.tests[c.id] = 'Đang hỏi thử…';
    paint();
    const r = await ask('ai_test', { id: c.id }, 120000);
    K.tests[c.id] = r.no ? 'Chưa được: ' + r.no : `${((r.ms || 0) / 1000).toLocaleString('vi-VN', { maximumFractionDigits: 1 })} giây · ${r.answer || '(trống)'}`;
    await load(false);
    if (!r.no) look();
  }
  async function models(c) {
    say('Đang tải danh sách model…');
    const r = await ask('ai_models', { id: c.id });
    if (r.no) return say(r.no, true);
    K.models[c.id] = Array.isArray(r.items) ? r.items.map(String) : [];
    say(K.models[c.id].length ? `Có ${K.models[c.id].length} model. Gõ vào ô Model để chọn.` : 'Hãng không trả về model nào.');
  }
  async function saveKey(c, field) {
    const key = field.value.trim();
    field.value = '';
    if (!key) return say('Chưa dán khoá.', true);
    say('Đang lưu khoá…');
    if (took(await ask('ai_key', { id: c.id, key }))) { say('Đã lưu khoá vào Windows Credential Manager.'); look(); }
  }
  async function unkey(c) {
    if (!await x.sure('Xoá khoá của ' + c.name + '?', 'Khoá bị xoá khỏi máy. Muốn dùng lại thì dán khoá lần nữa.', 'Xoá khoá', true)) return;
    if (took(await ask('ai_unkey', { id: c.id }))) look();
  }
  async function drop(c) {
    if (!await x.sure('Bỏ ' + c.name + '?', 'Trợ lý thôi dùng AI này' + (c.keyed ? ', và khoá của nó bị xoá khỏi máy.' : '.'), 'Bỏ', true)) return;
    if (took(await ask('ai_drop', { id: c.id }))) look();
  }
  const move = async (c, by) => took(await ask('ai_move', { id: c.id, by }));
  async function add(kind) {
    if (took(await ask('ai_add', { kind }))) { const last = K.data.items[K.data.items.length - 1]; if (last) requestAnimationFrame(() => K.box?.querySelector(`[data-k="${CSS.escape(last.id + ':on')}"]`)?.focus()); }
  }

  // ---- parts of a card ----
  /** A field that is saved when it is left or on Enter. What is typed survives a new drawing. */
  function input(c, key, value, props, save) {
    const dk = c.id + ':' + key;
    const i = el('input', { ...props, 'data-k': dk, value: dk in K.draft ? K.draft[dk] : String(value ?? '') });
    i.addEventListener('input', () => { K.draft[dk] = i.value; });
    const go = async () => { if (!(dk in K.draft)) return; const v = K.draft[dk]; if (await save(v)) delete K.draft[dk]; };
    i.addEventListener('change', go);
    // Enter would close the settings: it saves instead.
    i.addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); go(); } });
    return i;
  }
  function keyPart(c, btn) {
    const field = el('input', { type: 'password', autocomplete: 'off', spellcheck: false, 'data-k': c.id + ':keyin', placeholder: c.key?.has ? 'Dán khoá mới để thay' : 'Dán khoá vào đây' });
    field.addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); saveKey(c, field); } });
    return el('div.bkey', null,
      c.key?.has ? el('p', null, 'Đã có khoá …' + (c.key.last4 || ''), ' ', el('button.link', { type: 'button', 'data-k': c.id + ':unkey', onclick: () => unkey(c) }, 'Xoá khoá')) : null,
      c.local && !c.key?.has ? el('p.dim', null, 'Model trên máy này không cần khoá.') : null,
      el('div.row.bline', null, x.field(c.key?.has ? 'Khoá mới' : 'Khoá API', field), btn('Lưu khoá', 'savekey', () => saveKey(c, field))),
      c.local ? null : el('button.link', { type: 'button', 'data-k': c.id + ':getkey', onclick: () => install(c) }, 'Lấy khoá ở trang của hãng'));
  }
  function modelPart(c, btn) {
    const listId = 'bm' + uid + c.id.replace(/[^\w-]/g, '');
    const need = c.kind === 'gemini_key' || c.kind === 'openai_like';
    const i = input(c, 'model', c.model, { type: 'text', list: listId, autocomplete: 'off', spellcheck: false, placeholder: need ? 'bắt buộc' : 'để trống: mặc định của hãng' }, (v) => set(c, { model: v.trim() }));
    return el('div.row.bline', null, x.field('Model', i), el('datalist', { id: listId }, (K.models[c.id] || []).map((m) => el('option', { value: m }))),
      LISTS.includes(c.kind) ? btn('Tải danh sách', 'models', () => models(c)) : null);
  }
  function usesPart(c, uses) {
    return el('fieldset.buses', null, el('legend', null, 'Dùng cho'), uses.map((u) => {
      const why = c.can?.[u.id] || '', on = !why && (c.uses || []).includes(u.id), wid = 'bw' + uid + c.id + u.id;
      const next = on ? c.uses.filter((v) => v !== u.id) : [...(c.uses || []), u.id];
      return el('div.buse', null,
        el('button.sw', { type: 'button', role: 'switch', 'aria-checked': String(on), disabled: !!why, title: why || null, 'aria-label': u.words + ': ' + c.name, 'aria-describedby': why ? wid : null, 'data-k': c.id + ':use:' + u.id, onclick: () => set(c, { uses: next }) }, el('i')),
        el('span', null, u.words), why ? el('span.dim.bwhy', { id: wid }, why) : null);
    }));
  }
  function usage(c) {
    const money = c.keyed && !c.local;
    const one = (w, t) => !t?.n ? w + ': chưa dùng' : `${w}: ${num(t.n)} lần${t.in || t.out ? ', ' + num((t.in || 0) + (t.out || 0)) + ' token' : ''}${money ? ', ' + usd(t.usd) : ''}`;
    return el('p.dim.bused', null, one('Hôm nay', c.used?.day), ' · ', one('Tháng này', c.used?.month));
  }
  function money(c) {
    const box = (key, label, step) => x.field(label, input(c, key, c[key], { type: 'number', min: 0, max: 10000, step, inputMode: 'decimal' }, (v) => {
      const n = Number(String(v).replace(',', '.'));
      if (!Number.isFinite(n) || n < 0) { say('Ghi một số từ 0 trở lên.', true); return Promise.resolve(false); }
      return set(c, { [key]: n });
    }));
    return el('div.bmoney', null, box('day_usd', 'Tối đa mỗi ngày (USD)', 0.5), box('price_in', 'Giá 1 triệu token gửi đi', 0.01), box('price_out', 'Giá 1 triệu token nhận về', 0.01),
      el('p.dim', null, c.kind === 'claude_key' ? 'Claude Code tự báo số tiền thật. Hai ô giá chỉ dùng khi gọi thẳng bằng khoá.' : 'Giá ghi sẵn là ước tính. Sửa theo bảng giá của hãng để số tiền đúng.'));
  }
  function card(c, i, n, uses) {
    const btn = (w, s, f, go) => el('button.btn' + (go ? '.go' : ''), { type: 'button', 'data-k': c.id + ':' + s, onclick: f }, w);
    const st = c.state, word = c.keyed && st === 'signed_out' && !c.key?.has && !c.local ? 'chưa có khoá' : STATE[st] || st || '…';
    const acts = [];
    if (c.program && st === 'missing') acts.push(btn('Cài', 'install', () => install(c), true));
    else if (c.program && st !== 'ready') acts.push(btn('Đăng nhập', 'signin', () => signin(c), st === 'signed_out'));
    acts.push(btn('Kiểm tra', 'test', () => test(c)));
    const hid = 'bt' + uid + c.id;
    return el('article.bcard' + (c.on ? '' : '.off'), { 'aria-labelledby': hid },
      el('div.bhead', null,
        el('span.bmark', { 'aria-hidden': 'true', 'data-kind': c.kind }, MARK[c.kind] || '?'),
        el('div.btitle', null, el('b', { id: hid }, (i + 1) + '. ' + c.name), el('span.bstate', { 'data-s': st || '' }, word)),
        el('button.sw', { type: 'button', role: 'switch', 'aria-checked': String(!!c.on), 'aria-label': 'Dùng ' + c.name, title: c.on ? 'Đang dùng' : 'Đang tắt', 'data-k': c.id + ':on', onclick: () => set(c, { on: !c.on }) }, el('i'))),
      c.need ? el('p.dim', null, c.need) : null,
      el('div.row', null, acts),
      el('p.btest', { role: 'status' }, K.tests[c.id] || ''),
      c.keyed ? keyPart(c, btn) : null,
      c.kind === 'openai_like' ? x.field('Địa chỉ (để trống: OpenAI)', input(c, 'base', c.base, { type: 'url', autocomplete: 'off', spellcheck: false, placeholder: 'https://…/v1 hoặc http://127.0.0.1:11434/v1' }, (v) => set(c, { base: v.trim() }))) : null,
      modelPart(c, btn),
      usesPart(c, uses),
      usage(c),
      c.keyed && !c.local ? money(c) : null,
      el('div.row.bfoot', null,
        el('button.btn.bsm', { type: 'button', 'data-k': c.id + ':up', disabled: i === 0, 'aria-label': 'Đưa ' + c.name + ' lên trước', onclick: () => move(c, -1) }, '↑ Lên'),
        el('button.btn.bsm', { type: 'button', 'data-k': c.id + ':down', disabled: i === n - 1, 'aria-label': 'Đưa ' + c.name + ' xuống sau', onclick: () => move(c, 1) }, '↓ Xuống'),
        el('button.link.bad', { type: 'button', 'data-k': c.id + ':drop', onclick: () => drop(c) }, 'Bỏ')));
  }

  // ---- the page ----
  function note() {
    return el('div.bnote', null, el('h4', null, 'Cách nào an toàn'), el('ul', null,
      el('li', null, 'Dùng cho riêng bạn: đăng nhập bằng tài khoản của bạn, qua chương trình của chính hãng.'),
      el('li', null, 'Chia sẻ hoặc bán cho người khác dùng: dùng khoá API.'),
      el('li', null, 'Không bao giờ để nhiều người dùng chung một tài khoản.')),
      el('p.dim', null, 'Khoá chỉ nằm trong Windows Credential Manager của máy này. Trang này chỉ thấy 4 chữ cuối.'));
  }
  function adder(d) {
    const kinds = (d.kinds || []).filter((k) => k.id !== 'claude_cli' || !d.items.some((c) => c.kind === 'claude_cli'));
    const pick = el('select', { 'data-k': 'add:kind' }, kinds.map((k) => el('option', { value: k.id }, k.name)));
    return el('div.row.badd', null, x.field('Thêm AI', pick),
      el('button.btn', { type: 'button', 'data-k': 'add', onclick: () => add(pick.value) }, 'Thêm'),
      el('button.btn', { type: 'button', 'data-k': 'lookall', onclick: async () => { say('Đang kiểm tra…'); if (await load(true)) say('Đã kiểm tra lại.'); } }, 'Kiểm tra lại tất cả'));
  }
  function paint() {
    const box = K.box;
    if (!box) return;
    const f = document.activeElement, fk = box.contains(f) ? f.dataset.k : null, d = K.data, g = d?.claude;
    const open = g?.state === 'ready' || g?.state === 'lost';
    box.replaceChildren(...x.kids(
      el('h3', { id: box.dataset.hid }, 'AI'),
      el('p', null, 'Trợ lý cần ít nhất một AI đọc được tin và viết được câu trả lời. AI đứng trước làm trước. Khi nó hết lượt hoặc lỗi, trợ lý dùng tạm AI kế tiếp và báo bạn mỗi ngày một lần.'),
      g ? el('p.bgate' + (open ? '' : '.no'), null, g.state === 'ready' ? 'Trợ lý đang chạy.' : g.state === 'off' ? 'Bạn đã tắt trợ lý.' : g.why || 'Trợ lý chưa mở.') : null,
      note(),
      d ? el('ol.blist', { 'aria-label': 'Các AI theo thứ tự' }, d.items.map((c, i) => el('li', null, card(c, i, d.items.length, d.uses || [])))) : el('p.dim', null, K.bad ? '' : 'Đang tải…'),
      d ? el('p.dim', null, 'AI khác Claude đọc tin mà không xem được code trong repo. Sửa code luôn do phiên Claude mở trong repo đó làm. Antigravity và Codex chỉ ghi file trong thư mục riêng của việc.') : null,
      d ? adder(d) : null,
      el('p.say' + (K.bad ? '.bad' : ''), { role: 'status' }, K.say)));
    if (fk) box.querySelector(`[data-k="${CSS.escape(fk)}"]`)?.focus();
  }
  function panel() {
    const box = el('section.brains');
    box.dataset.hid = 'bh' + uid;
    box.setAttribute('aria-labelledby', box.dataset.hid);
    K.box = box; K.say = ''; K.bad = false;
    paint();
    load(false);
    return box;
  }

  return { id: 'brains', name: 'AI', always: true, panel };
}
