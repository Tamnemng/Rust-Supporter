'use strict';
/** Máy của bạn: the owner's computers that use this Slack, which one works for the assistant, and pairing a new one.
 * The program on this computer answers everything here itself. twinsView is the only name it adds. */
function twinsView(x) {
  const el = x.el;
  const NS = 'http://www.w3.org/2000/svg';
  const T = { v: null, err: '', busy: '', waited: '', box: null, timer: 0 };

  // ---- small pieces ----
  /** A laptop or a desktop, drawn with lines in the colour of the text. */
  function icon(name) {
    const laptop = /lap|book|note|xps|think|surface|mac/i.test(name || '');
    const svg = document.createElementNS(NS, 'svg');
    for (const [k, v] of Object.entries({ viewBox: '0 0 32 24', width: '32', height: '24', 'aria-hidden': 'true', focusable: 'false', class: 'twicon' })) svg.setAttribute(k, v);
    const part = (tag, at) => { const p = document.createElementNS(NS, tag); for (const [k, v] of Object.entries(at)) p.setAttribute(k, v); svg.append(p); };
    const line = { fill: 'none', stroke: 'currentColor', 'stroke-width': '1.6', 'stroke-linejoin': 'round', 'stroke-linecap': 'round' };
    if (laptop) {
      part('rect', { x: '6', y: '3', width: '20', height: '13', rx: '1.5', ...line });
      part('path', { d: 'M2 20h28l-2 2H4z', ...line });
    } else {
      part('rect', { x: '3', y: '2', width: '26', height: '16', rx: '1.5', ...line });
      part('path', { d: 'M13 18v3M19 18v3M10 22h12', ...line });
    }
    return svg;
  }
  const verOf = (s) => String(s || '').split('.').map(Number);
  const sameVer = (a, b) => !a || !b || verOf(a).join('.') === verOf(b).join('.');
  const at = (t) => t ? x.ago(t) : '';

  async function ask(what, v = {}) {
    try { return await x.call('ask', { what, ...v }, what === 'twin_take' || what === 'twin_same' ? 120000 : 30000); }
    catch (e) { return { no: e.closed ? 'Link này hết hiệu lực.' : 'Mất nối với chương trình trên máy này.' }; }
  }
  /** Asks, takes the new view in, and says what went wrong in plain words. */
  async function act(what, v, busy) {
    T.busy = busy || 'Đang làm…'; paint();
    const r = await ask(what, v);
    T.busy = '';
    if (r?.me) { T.v = r; T.err = ''; } else if (r?.no) T.err = r.no;
    paint();
    return r;
  }
  async function load() {
    const r = await ask('twin_state');
    if (r?.me) { T.v = r; T.err = ''; } else if (r?.no) T.err = r.no;
    paint();
  }

  // ---- what the owner does ----
  function nameOf(id) {
    const v = T.v;
    if (!v) return 'máy khác';
    if (id === v.me.id) return v.me.name;
    return v.peers.find((p) => p.id === id)?.name || 'máy khác';
  }
  async function rename() {
    const box = el('input', { type: 'text', value: T.v?.me.name || '', maxLength: 40, autocomplete: 'off', spellcheck: false });
    const ok = await x.dialog('Đổi tên máy này', [x.field('Tên máy', box), el('p.dim', null, 'Tên này chỉ để bạn nhận ra máy, các máy khác của bạn thấy nó.')], 'Lưu');
    if (ok && box.value.trim()) await act('twin_name', { name: box.value.trim() }, 'Đang lưu…');
  }
  /** Moves the work to `id`: this computer, or another one, which then takes it as if pressed there. */
  async function moveTo(id) {
    const v = T.v, here = id === v.me.id, from = nameOf(v.worker);
    const words = `${from} sẽ thôi nhận tin mới, dừng việc đang chạy ở bước kế tiếp, rồi ${here ? 'máy này' : nameOf(id)} nhận việc. Việc đang dở ở máy cũ vẫn ở máy đó.`;
    if (!await x.sure(`Chuyển việc sang ${here ? 'máy này' : nameOf(id)}?`, words, 'Chuyển')) return paint();
    const r = await act('twin_take', here ? {} : { id }, 'Đang hỏi ' + from + '…');
    if (r?.no && r.off) {
      const force = await x.sure(`${from} không trả lời`, `Chuyển mà không chờ thì ${here ? 'máy này' : nameOf(id)} bắt đầu làm sau 11 phút, khi chắc chắn ${from} đã dừng. Khi ${from} bật lại, nó tự biết và không nhận việc nữa. Việc đang dở ở máy cũ vẫn ở máy đó.`, 'Chuyển không chờ', true);
      if (force) await act('twin_take', here ? { force: true } : { id, force: true }, 'Đang báo các máy…');
    } else if (r?.no && !T.box?.isConnected) x.toast(r.no);
    x.draw();
  }
  async function drop(p) {
    const mine = p.id === T.v.me.id;
    const ok = await x.sure(mine ? 'Cho máy này ra khỏi nhóm?' : `Bỏ ${p.name} khỏi nhóm?`,
      mine ? 'Máy này thôi nhận việc và quên khoá của các máy khác. Slack trên máy này vẫn dùng bình thường.' : `${p.name} không vào được các máy còn lại nữa: các máy đó đổi khoá ngay. Muốn dùng lại thì nối lại từ đầu.`, mine ? 'Ra khỏi nhóm' : 'Bỏ máy', true);
    if (ok) await act('twin_drop', { id: p.id }, 'Đang bỏ…');
  }

  // ---- drawing ----
  function status(p) {
    const ways = { direct: ' · nối thẳng', relay: ' · qua trạm trung chuyển', cloud: ' · qua Cloudflare' };
    if (p.on) return 'đang bật' + (p.ms != null ? ` · trễ ${p.ms} ms` : '') + (ways[p.way] || '');
    const since = p.lost || p.seen;
    return since ? 'chưa nối được từ ' + at(since) : 'chưa thấy trả lời';
  }
  function card(p, me) {
    const v = T.v, works = p.id === v.worker;
    const kids = [
      icon(p.name),
      el('div.twtext', null,
        el('b', null, p.name, me ? el('span.dim', null, ' · máy này') : null),
        el('span.dim', null, me ? 'bản ' + p.v : [status(p), p.v ? ' · bản ' + p.v : null]),
        !me && p.v && !sameVer(p.v, v.me.v) ? el('span.twwarn', null, 'Khác phiên bản với máy này. Nên cập nhật để hai máy giống nhau.') : null,
        works ? el('span.twtag', null, 'Máy làm việc') : null),
      el('div.twacts', null,
        me ? el('button.link', { type: 'button', onclick: rename }, 'Đổi tên') : null,
        el('button.link.bad', { type: 'button', onclick: () => drop(p) }, me ? 'Ra khỏi nhóm' : 'Bỏ máy')),
    ];
    return el('li.twcard' + (works ? '.on' : ''), null, kids);
  }
  /** One clear choice of the computer that works. Only once the assistant is connected. */
  function choice() {
    const v = T.v, group = 'tw' + v.me.id.slice(0, 8);
    const all = [{ ...v.me, on: true }, ...v.peers];
    const pick = (e) => { const id = e.target.value; if (id !== v.worker) moveTo(id); };
    return el('fieldset.pickrepo.twpick', { onchange: pick, disabled: !!T.busy },
      el('legend', null, 'Máy làm việc'),
      el('p.dim', null, 'Slack dùng được trên mọi máy. Trợ lý chỉ đọc tin, làm việc và điều khiển màn hình trên một máy.'),
      all.map((p) => el('label.tick', null, el('input', { type: 'radio', name: group, value: p.id, checked: p.id === v.worker }), p.id === v.me.id ? p.name + ' (máy này)' : p.name)));
  }
  function workerNote() {
    const v = T.v;
    if (!v.worker || v.worker === v.me.id) {
      if (v.worker === v.me.id && v.from > Date.now()) return el('p.say', { role: 'status' }, 'Máy này bắt đầu nhận việc lúc ' + x.clock(v.from) + '.');
      if (v.worker === v.me.id && !v.works) return el('p.say', { role: 'status' }, 'Đang xem lại máy nào làm việc. Tin tới lúc này được giữ, xong là trợ lý làm tiếp.');
      return null;
    }
    const w = v.peers.find((p) => p.id === v.worker);
    if (!w || w.on || T.waited === v.worker + v.epoch) return null;
    return el('div.twoff', { role: 'status' },
      el('span', null, `Máy làm việc ${w.name} ${status(w)}: máy đó tắt, hoặc đang bật mà mạng chưa thông. Không có gì tự chuyển: tin mới chờ nối lại được.`),
      el('div.row', null, el('button.btn', { type: 'button', onclick: () => { T.waited = v.worker + v.epoch; paint(); } }, 'Chờ'),
        el('button.btn.go', { type: 'button', onclick: () => moveTo(v.me.id) }, 'Chuyển sang máy này')));
  }
  function pairing() {
    const p = T.v.pair;
    if (!p) return null;
    const left = Math.max(0, Math.ceil((p.ends - Date.now()) / 60000));
    if (!p.digits) return el('div.twpair', { role: 'status' }, el('b', null, 'Đang nối với ' + p.name + '…'), el('span.dim', null, 'Chờ máy kia trả lời. Còn ' + left + ' phút.'));
    return el('div.twpair', { role: 'group', 'aria-label': 'So số với ' + p.name },
      el('b', null, 'So số với ' + p.name),
      el('p', null, 'Hai máy phải hiện cùng một số. Giống nhau thì bấm "Giống nhau" ở cả hai máy.'),
      el('div.twdigits', { 'aria-label': 'Số: ' + p.digits.split('').join(' ') }, p.digits.slice(0, 3) + ' ' + p.digits.slice(3)),
      p.pressed ? el('p.dim', null, 'Đã bấm ở máy này. Chờ bấm ở ' + p.name + '. Còn ' + left + ' phút.')
        : el('div.row', null, el('button.btn.go', { type: 'button', onclick: () => act('twin_same', {}, 'Đang gửi…') }, 'Giống nhau'),
          el('button.btn', { type: 'button', onclick: () => act('twin_differ', {}, 'Đang dừng…') }, 'Khác nhau')));
  }
  function strangers() {
    const v = T.v;
    if (v.pair || !v.strangers.length) return null;
    return el('ul.twnew', { 'aria-label': 'Máy mới' }, v.strangers.map((s) => el('li', null,
      icon(s.name), el('span', null, `Thấy máy ${s.name} cũng dùng Slack này. Nối hai máy?`),
      el('button.btn.go', { type: 'button', disabled: !!T.busy, onclick: () => act('twin_pair', { id: s.id }, 'Đang nối…') }, 'Nối'))));
  }
  function body() {
    const v = T.v;
    if (!v) return [el('p.dim', null, T.err || 'Đang xem…')];
    if (v.left) return [el('p', null, 'Máy này đã ra khỏi nhóm nên trợ lý không làm ở đây. Slack vẫn dùng bình thường.'),
      el('div.row', null, el('button.btn', { type: 'button', onclick: () => act('twin_alone', {}, 'Đang đổi…') }, 'Cho trợ lý chạy riêng trên máy này'))];
    const alone = !v.peers.length;
    return [
      alone && !v.pair && !v.strangers.length ? el('div.twhow', null,
        el('p', null, v.slack ? 'Có máy tính khác? Cài RSP ở máy đó và đăng nhập cùng tài khoản Slack này.' : 'Nối Slack trên máy này trước, rồi các máy dùng cùng tài khoản Slack sẽ tự thấy nhau.'),
        el('p.dim', null, 'Hai máy tự thấy nhau ở đây, bạn so 6 chữ số rồi bấm nối. Không có gì được viết vào Slack.')) : null,
      el('ul.twcards', { 'aria-label': 'Các máy' }, card(v.me, true), v.peers.map((p) => card(p, false))),
      pairing(), strangers(),
      !alone ? (x.on() ? choice() : el('p.dim', null, 'Kết nối Claude rồi chọn ở đây máy nào làm việc cho trợ lý.')) : null,
      !alone ? workerNote() : null,
      !alone && v.open === false ? el('p.say', { role: 'status' }, 'Máy khác chưa vào được máy này vì đường ra ngoài đang hỏng. RSP đang tự thử lại.') : null,
    ];
  }
  function paint() {
    const b = T.box;
    if (!b) return;
    // The radio being chosen, or a button in focus, keeps its place.
    const focus = document.activeElement && b.contains(document.activeElement) ? [...b.querySelectorAll('button,input')].indexOf(document.activeElement) : -1;
    const word = T.busy || T.err || T.v?.word || '';
    b.replaceChildren(...body().flat(9).filter(Boolean), el('p.say' + (T.err ? '.bad' : ''), { role: 'status', 'aria-live': 'polite' }, word));
    if (focus >= 0) b.querySelectorAll('button,input')[focus]?.focus({ preventScroll: true });
  }

  /** The page in the settings. Asked again every few seconds while it is open, from this computer only. */
  function panel() {
    T.box = el('div.twins');
    T.err = '';
    paint();
    load();
    clearInterval(T.timer);
    T.timer = setInterval(() => { if (!T.box?.isConnected) { clearInterval(T.timer); T.timer = 0; return; } if (!T.busy && !document.hidden) load(); }, 3000);
    return T.box;
  }

  /** The line at the head of the assistant: where the work happens, and what to do when that computer is off. */
  function head(t) {
    if (!t?.at) return null;
    if (!t.off) return el('span.twinat', { role: 'status' }, String(t.at));
    const words = t.seen ? `Chưa nối được với máy làm việc ${t.name} từ ${at(t.seen)}` : String(t.at);
    if (T.waited === 'head' + t.name) return el('span.twinat.bad', { role: 'status' }, words);
    return el('span.twinat.bad', { role: 'status' }, words,
      el('button.link', { type: 'button', onclick: () => { T.waited = 'head' + t.name; x.draw(); } }, 'Chờ'),
      el('button.link', { type: 'button', onclick: async () => { if (!T.v) await load(); if (T.v) moveTo(T.v.me.id); } }, 'Chuyển sang máy này'));
  }

  return { id: 'twins', name: 'Máy của bạn', always: true, panel, head };
}
