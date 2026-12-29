'use strict';
/** Máy khác và điện thoại. devicesView is the only name it adds.
 * One computer does the work; a phone or another computer steers it. Codes are keys: shown only when asked, never logged. */
function devicesView(x) {
  const el = x.el;
  const inApp = !!window.RSP?.ask;
  const here = ['127.0.0.1', 'localhost'].includes(location.hostname);
  // In the app, a page from elsewhere is the other computer's: this one only steers.
  const far = inApp && !here;
  const st = { s: null, qr: null, code: '', shown: false, ping: null, said: '', joining: false, pick: far ? 'steer' : 'work', root: null };
  const NS = 'http://www.w3.org/2000/svg';

  async function ask(what, v = {}) {
    try { return await x.call('ask', { what, ...v }); } catch (e) { return { no: e?.closed ? 'link này hết hiệu lực' : 'mất nối với máy tính' }; }
  }
  const repaint = () => { if (st.root?.isConnected) st.root.replaceChildren(...x.kids(...body())); };

  // The shell says how joining went (desktop main.rs `join`): {"join": why} when it did not.
  const R = window.RSP;
  if (R) {
    const before = typeof R.said === 'function' ? R.said : null;
    R.said = (s) => {
      let v = null;
      try { v = typeof s === 'string' ? JSON.parse(s) : s; } catch { v = null; }
      if (v && typeof v === 'object' && 'join' in v) { st.joining = false; st.said = 'Chưa nối được: ' + String(v.join || 'mã không đúng'); repaint(); return; }
      return before?.(s);
    };
  }
  // The computer keeps itself awake only once it has read the setting.
  if (!far) setTimeout(() => ask('device_state').then((s) => { if (!s.no) st.s = s; }), 4000);

  // ---- small drawings, made here ----
  function svg(w, h, label, shapes) {
    const s = document.createElementNS(NS, 'svg');
    for (const [k, v] of [['viewBox', `0 0 ${w} ${h}`], ['class', 'ddraw'], ['role', 'img'], ['aria-label', label]]) s.setAttribute(k, v);
    for (const [tag, at] of shapes) { const e = document.createElementNS(NS, tag); for (const [k, v] of Object.entries(at)) e.setAttribute(k, String(v)); s.append(e); }
    return s;
  }
  const laptop = (dx = 0) => [['rect', { x: 8 + dx, y: 6, width: 30, height: 20, rx: 2 }], ['path', { d: `M${4 + dx} 30h38` }]];
  const phone = (dx) => [['rect', { x: dx, y: 4, width: 14, height: 26, rx: 3 }], ['path', { d: `M${dx + 5} 26h4` }]];
  const DRAW = [
    () => svg(64, 36, 'Máy làm việc', [...laptop(8), ['circle', { cx: 31, cy: 16, r: 4 }], ['path', { d: 'M31 9v2M31 21v2M24 16h2M36 16h2' }]]),
    () => svg(64, 36, 'Mã QR và mã chép', [['rect', { x: 6, y: 6, width: 22, height: 22, rx: 2 }], ['path', { d: 'M10 10h5v5h-5zM19 10h5v5h-5zM10 19h5v5h-5zM20 20h3v3h-3z' }], ...phone(42)]),
    () => svg(64, 36, 'Máy kia điều khiển', [...laptop(-4), ...phone(46), ['path', { d: 'M36 16h8', 'stroke-dasharray': '2 2' }]]),
  ];
  function qr(size, dark) {
    const n = size + 8;
    let d = '';
    for (let i = 0; i < dark.length; i++) if (dark[i] === '1') d += `M${i % size + 4} ${Math.floor(i / size) + 4}h1v1h-1z`;
    const s = svg(n, n, 'Mã QR để ghép điện thoại', [['rect', { class: 'dqb', x: 0, y: 0, width: n, height: n }], ['path', { class: 'dqf', d }]]);
    s.setAttribute('class', 'dqr');
    s.setAttribute('shape-rendering', 'crispEdges');
    return s;
  }

  // ---- what is asked of the computer ----
  async function look() {
    const s = await ask('device_state');
    st.s = s.no ? null : s;
    if (s.no) st.said = 'Chưa xem được: ' + s.no;
    repaint();
  }
  async function ping() {
    st.ping = 'Đang thử…'; repaint();
    const t = performance.now(), r = await ask('device_ping');
    const ms = Math.round(performance.now() - t);
    st.ping = r.no ? 'Không thấy máy kia: ' + r.no : `Máy kia đang bật, trễ ${ms} ms`;
    repaint();
  }
  async function showQr() {
    if (st.qr) { st.qr = null; return repaint(); }
    const r = await ask('device_qr');
    if (r.no || !r.size) return x.toast(r.no || 'Chưa lấy được mã');
    st.qr = r; repaint();
  }
  async function showCode() {
    if (st.code) { st.shown = !st.shown; return repaint(); }
    const r = await ask('device_code');
    if (r.no || !r.code) return x.toast(r.no || 'Chưa lấy được mã');
    st.code = String(r.code); st.shown = true; repaint();
  }
  function hideAll() { st.code = ''; st.shown = false; st.qr = null; repaint(); }
  async function copy() {
    if (!st.code) return;
    try { await navigator.clipboard.writeText(st.code); x.toast('Đã chép mã. Dán ở máy kia rồi xoá khỏi chỗ tạm.'); }
    catch {
      const t = el('textarea', { value: st.code, readOnly: true, className: 'dhide' });
      document.body.append(t); t.select();
      const ok = document.execCommand('copy');
      t.remove();
      x.toast(ok ? 'Đã chép mã' : 'Chưa chép được, bạn chọn mã rồi Ctrl+C nhé');
    }
  }
  async function set(k, on) {
    const r = await ask('device_set', { k, on });
    if (r.no) return x.toast(r.no);
    if (st.s) st.s[k] = on;
    repaint();
  }
  function login(on) {
    if (!inApp) return x.toast('Chỉ đổi được trong app RSP trên máy này.');
    window.RSP.ask('login', { on });
    setTimeout(look, 1500);
  }
  async function cut() {
    if (!await x.sure('Ngắt tất cả?', 'Mọi mã, link web, trình duyệt và máy khác đang nối đều hết dùng được. Điện thoại cần quét mã mới sau khi trợ lý khởi động lại. Máy này vẫn giữ nguyên việc và dữ liệu.', 'Ngắt tất cả', true)) return;
    const r = await ask('device_cut');
    if (r.no) return x.toast('Chưa ngắt được: ' + r.no);
    st.code = ''; st.qr = null; st.shown = false;
    if (inApp) { window.RSP.ask('restart'); }
    st.said = inApp ? 'Đã ngắt. App đang mở lại trợ lý với khoá mới.' : 'Đã ngắt. Trang này cũng hết dùng được; lấy link mới trong app RSP.';
    repaint();
  }
  function join(input) {
    const code = input.value.trim();
    st.said = '';
    if (!inApp) { st.said = 'Chỉ nối được trong app RSP trên máy tính.'; return repaint(); }
    if (!/^rsp1\.[\w-]{20,}$/.test(code) || code.length > 4096) { st.said = 'Mã không đúng. Chép lại cả mã, bắt đầu bằng rsp1.'; return repaint(); }
    st.joining = true; st.said = 'Đang tìm máy kia…'; repaint();
    window.RSP.ask('join', { code });
    input.value = '';
  }

  // ---- drawing ----
  const sw = (name, sub, on, act, dis) => el('button.flip', { type: 'button', role: 'switch', 'aria-checked': String(!!on), disabled: dis, onclick: act },
    el('span', null, el('b', null, name), sub ? el('small', null, sub) : null), el('i'));
  function lockedWords(s) {
    const no = [];
    if (!s?.slack) no.push('gửi tin Slack (Slack chưa nối trong app nên trợ lý phải gõ phím)');
    if (s?.hands) no.push('bấm, gõ trên màn hình');
    no.push('gọi huddle');
    return 'Khi khoá màn hình vẫn đọc tin, sửa code, chạy test, tạo PR. Không làm được: ' + no.join(', ') + '. Những việc đó chờ tới lúc mở khoá.';
  }
  function work() {
    const s = st.s;
    const seen = s?.phone?.seen ? (s.phone.direct ? 'đang nối' : 'lần cuối ' + x.ago(s.phone.seen) + ' ' + x.clock(s.phone.seen)) : 'chưa thấy';
    const codeBox = el('input.dcode', { type: st.shown ? 'text' : 'password', readOnly: true, value: st.code || '', 'aria-label': 'Mã cho máy khác', autocomplete: 'off' });
    return [
      el('div.dsect', null, el('h4', null, 'Điện thoại'),
        el('p.pick', null, 'Mở app DeskDive trên điện thoại, bấm "Quét mã ghép" rồi quét mã này.'),
        st.qr ? el('div.dqrbox', null, qr(st.qr.size, st.qr.dark), st.qr.home ? null : el('p.pick', null, 'Máy chưa mở được đường ra ngoài, nên điện thoại chỉ nối được qua máy trung chuyển.')) : null,
        el('div.row', null, el('button.btn', { type: 'button', onclick: showQr }, st.qr ? 'Ẩn mã QR' : 'Hiện mã QR'))),
      el('div.dsect', null, el('h4', null, 'Máy tính khác'),
        el('p.pick', null, 'Chép mã này sang máy kia. Mã dùng được tới khi bạn bấm "Ngắt tất cả"; máy này khởi động lại cũng không đổi.'),
        st.code ? el('div.row.dcoderow', null, codeBox, el('button.btn', { type: 'button', onclick: showCode }, st.shown ? 'Che' : 'Hiện'), el('button.btn.go', { type: 'button', onclick: copy }, 'Chép')) : null,
        el('div.row', null, st.code ? el('button.link', { type: 'button', onclick: hideAll }, 'Cất mã đi') : el('button.btn', { type: 'button', onclick: showCode }, 'Lấy mã cho máy khác'))),
      el('p.dwarn', { role: 'note' }, 'Mã là chìa khoá: ai có mã là điều khiển được máy này. Đừng gửi vào nhóm chat, đừng chụp màn hình. Muốn đổi mã thì bấm "Ngắt tất cả" rồi lấy mã mới.'),
      el('div.dsect', null, el('h4', null, 'Đang nối'),
        el('ul.dlist', null, el('li', null, 'Điện thoại: ' + seen), el('li', null, 'Máy khác: ' + (s?.others ? 'mã đang dùng được' : 'chưa lấy mã')),
          el('li', null, 'Đường ra ngoài: ' + (s ? (s.up ? 'đang mở' : 'chưa mở (cần cloudflared)') : '…'))),
        el('div.row', null, el('button.btn', { type: 'button', onclick: look }, 'Xem lại'), el('button.btn.bad', { type: 'button', onclick: cut }, 'Ngắt tất cả'))),
      el('div.sws.dsws', { role: 'group', 'aria-label': 'Máy này khi làm việc' },
        sw('Chạy cùng Windows', s?.login == null ? 'Bật, tắt trong app RSP trên máy này.' : '', s?.login, () => login(!s?.login), !inApp || !here),
        sw('Không ngủ khi cắm sạc', s?.plugged === false ? 'Máy đang chạy pin, nên vẫn ngủ như thường.' : 'Màn hình vẫn tắt, máy vẫn chạy.', s?.awake, () => set('awake', !s?.awake), !s),
        sw('Làm việc cả khi khoá màn hình', lockedWords(s), s?.locked_work ?? true, () => set('locked_work', !(s?.locked_work ?? true)), !s)),
    ];
  }
  function steer() {
    if (far) {
      return [el('div.dsect', null, el('h4', null, 'Máy này đang điều khiển máy kia'),
        el('p', { role: 'status' }, st.ping || 'Bấm "Thử nối" để xem máy kia còn bật không.'),
        el('div.row', null, el('button.btn', { type: 'button', onclick: ping }, 'Thử nối'),
          el('button.btn.bad', { type: 'button', onclick: () => window.RSP.ask('leave') }, 'Thôi điều khiển')))];
    }
    const code = el('input.dcode', { type: 'password', placeholder: 'rsp1.…', 'aria-label': 'Mã của máy làm việc', autocomplete: 'off',
      onkeydown: (e) => { if (e.key === 'Enter') { e.preventDefault(); join(code); } } });
    return [el('div.dsect', null, el('h4', null, 'Dán mã của máy làm việc'),
      el('p.pick', null, 'Sau khi nối, cửa sổ này hiện trang của máy kia: Slack, việc và trợ lý đều chạy ở máy kia.'),
      el('div.row.dcoderow', null, code, el('button.btn.go', { type: 'button', disabled: st.joining, onclick: () => join(code) }, st.joining ? 'Đang nối…' : 'Nối')))];
  }
  function body() {
    const pick = (k, name, sub) => el('button.dpick', { type: 'button', role: 'radio', 'aria-checked': String(st.pick === k), disabled: far && k === 'work',
      onclick: () => { st.pick = k; st.said = ''; repaint(); if (k === 'work' && !st.s) look(); } }, el('b', null, name), el('small', null, sub));
    const said = st.said ? el('p.say', { role: 'status' }, st.said) : null;
    return [
      el('p.pick', null, 'Một máy làm việc: có Slack, repo và trợ lý. Máy khác hoặc điện thoại chỉ điều khiển nó, nội dung đi qua đường đã mã hoá.'),
      el('ol.dsteps', null,
        el('li', null, DRAW[0](), el('span', null, 'Ở máy làm việc, chọn "Máy này làm việc".')),
        el('li', null, DRAW[1](), el('span', null, 'Quét mã QR bằng điện thoại, hoặc chép mã sang máy kia.')),
        el('li', null, DRAW[2](), el('span', null, 'Ở máy kia, chọn "Máy này chỉ để điều khiển" rồi dán mã.'))),
      el('div.dpicks', { role: 'radiogroup', 'aria-label': 'Máy này dùng để' },
        pick('work', 'Máy này làm việc', 'Cho điện thoại và máy khác điều khiển máy này'),
        pick('steer', 'Máy này chỉ để điều khiển', 'Dùng trợ lý đang chạy ở máy khác')),
      said,
      st.pick === 'work' ? work() : steer(),
    ];
  }
  function panel() {
    st.root = el('div.dev');
    st.root.append(...x.kids(...body()));
    if (st.pick === 'work' && !far) look();
    if (far && !st.ping) ping();
    return st.root;
  }

  return { id: 'devices', name: 'Máy khác và điện thoại', always: true, panel };
}
