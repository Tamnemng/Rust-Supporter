'use strict';
/** Trí nhớ và skill: nạp, hỏi kỹ, nhập từ file. skillsView is the only name it adds.
 * app.js asks for list() in the column of Trí nhớ, page(at, pane, head) for "skill:…" places, pick() for Explorer and
 * addRepo() for the dialog "Thêm repo". Nothing is drawn while the assistant is closed. */
function skillsView(x) {
  const el = x.el;
  const LONG = 300000; // what Claude writes may take minutes
  const WHEN = [['topic', 'Tự chọn khi hợp'], ['always', 'Luôn dùng'], ['talk', 'Khi viết tin nhắn'], ['code', 'Khi làm trong repo'],
    ['repo', 'Chỉ ở repo đã chọn'], ['person', 'Chỉ với người đã chọn'], ['asked', 'Chỉ khi gọi tên']];
  const whenName = (w) => (WHEN.find((x) => x[0] === w) || WHEN[0])[1];
  const K = { list: null, at: 0, busy: false, err: '' };
  const P = { at: null, page: null };
  const n = (v) => (Number(v) || 0).toLocaleString('vi-VN');
  const tok = (v) => '~' + n(v) + ' token';
  const uid = () => crypto.randomUUID();

  async function ask(what, v = {}, limit = 30000) {
    try { return (await x.call('ask', { what, ...v }, limit)) || {}; } catch (e) { return { no: e.closed ? 'Link này hết hiệu lực.' : 'Mất nối với máy tính.' }; }
  }
  /** A whole list from the computer, after a change. */
  const take = (r) => { if (r && !r.no && Array.isArray(r.skills)) { K.list = r; K.at = Date.now(); K.err = ''; } return r; };
  async function load(force) {
    if (!x.on() || K.busy || (!force && K.at && Date.now() - K.at < 30000)) return;
    K.busy = true;
    const r = await ask('skill_list');
    K.busy = false; K.at = Date.now();
    if (r.no) K.err = r.no; else take(r);
    x.draw();
  }
  const go = (at) => x.go('mind', at);
  /** Where the owner is now, as app.js wrote it in the address. */
  const here = () => { const m = /^#mind\/(.+)$/.exec(location.hash); try { return m ? decodeURIComponent(m[1]) : ''; } catch { return ''; } };
  const sw = (on, label, act, k) => el('button.sw', { type: 'button', role: 'switch', 'aria-checked': String(!!on), 'aria-label': label, title: on ? 'Đang dùng' : 'Đang tắt', 'data-k': k, onclick: act }, el('i'));
  const line = (cls, text) => text ? el('p.' + cls, null, text) : null;

  // ---- Explorer, through the app's window. One callback serves every part that asks ----
  const waits = new Map();
  const R = window.RSP;
  if (R?.ask) {
    const before = R.picked;
    R.picked = (v) => {
      const done = waits.get(v?.id);
      if (!done) return typeof before === 'function' ? before(v) : undefined;
      waits.delete(v.id);
      if (v.far) x.toast('Máy này đang điều khiển trợ lý ở máy khác, nên không chọn thư mục ở đây được.');
      else if (v.busy) x.toast('Đang có một cửa sổ chọn mở. Bạn xong cửa sổ đó trước nhé.');
      done(Array.isArray(v.paths) ? v.paths.map(String).filter(Boolean) : []);
    };
  }
  /** Paths the owner chose. Empty when there is no app window or nothing was chosen. */
  function pick(kind, title, types) {
    if (!window.RSP?.ask) return Promise.resolve([]);
    const id = 'sk-' + uid();
    return new Promise((done) => { waits.set(id, done); x.ask('pick', { id, kind, title, types }); });
  }

  // ---- what is dropped on the page: files and folders, read here as text ----
  const SKIP_DIR = /^(\.|node_modules$|target$)/;
  async function readDrop(dt) {
    const out = [], note = [];
    let size = 0;
    const add = async (file, path) => {
      if (/\.zip$/i.test(file.name)) { note.push('Chưa đọc được file .zip. Bạn giải nén rồi kéo thư mục vào nhé.'); return; }
      if (out.length >= 400 || file.size > 1000000 || size + file.size > 8000000) { note.push('Bỏ qua ' + path + ': lớn quá hoặc quá nhiều file.'); return; }
      try { const text = await file.text(); size += text.length; out.push({ path, text }); } catch { note.push('Không đọc được ' + path + '.'); }
    };
    async function walk(e, path, depth) {
      if (e.isFile) return add(await new Promise((ok, no) => e.file(ok, no)), path + e.name);
      if (!e.isDirectory || depth > 5 || (depth > 0 && SKIP_DIR.test(e.name))) return;
      const r = e.createReader();
      for (let batch; (batch = await new Promise((ok, no) => r.readEntries(ok, no))).length;) for (const c of batch) await walk(c, path + e.name + '/', depth + 1);
    }
    const entries = [...(dt.items || [])].filter((i) => i.kind === 'file').map((i) => i.webkitGetAsEntry?.()).filter(Boolean);
    if (entries.length) { for (const e of entries) await walk(e, '', 0); } else for (const f of dt.files || []) await add(f, f.webkitRelativePath || f.name);
    return { files: out, note: [...new Set(note)].slice(0, 12) };
  }
  /** A place to drop things on, which is also a button for the keyboard. */
  function dropZone(words, take, click) {
    const z = el('div.skdrop', { tabIndex: 0, role: 'button', 'aria-label': words, onclick: click,
      onkeydown: (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); click(); } },
      ondragover: (e) => { e.preventDefault(); z.classList.add('on'); }, ondragleave: () => z.classList.remove('on'),
      ondrop: (e) => { e.preventDefault(); z.classList.remove('on'); take(e.dataTransfer); } }, words);
    return z;
  }

  // ---- in the column of Trí nhớ, above the owner's own ways ----
  function list() {
    if (!x.on()) return null;
    load(false);
    const L = K.list, at = here();
    const head = el('div.sect', null, el('span', null, 'Kỹ năng'), L ? el('span', null, String(L.skills.length)) : null);
    const bar = el('div.skbar', null,
      el('button.link', { type: 'button', 'data-k': 'skill:new', onclick: () => go('skill:new') }, 'Dạy kỹ năng'),
      el('button.link', { type: 'button', 'data-k': 'skill:bring', onclick: () => go('skill:bring') }, 'Mang vào'),
      el('button.link', { type: 'button', 'data-k': 'skill:claude', onclick: () => go('skill:claude') }, 'Lấy từ Claude Code'));
    if (!L) return [head, bar, el('p.empty', null, K.err || 'Đang mở…')];
    const meta = el('p.skmeta', null, `Luôn nạp ${tok(L.always)} · chỉ tên ${tok(L.named)} · tất cả ${tok(L.total)}`);
    const heavy = L.heavy ? el('p.skwarn', { role: 'note' }, `Phần luôn nạp đã ${tok(L.always)}, quá mức gợi ý ${tok(L.limit)}. Mỗi lần trợ lý chạy đều đọc phần này: nên chuyển bớt sang "Tự chọn khi hợp".`) : null;
    const rows = L.skills.map((s) => {
      const k = 'skill:' + s.slug;
      const used = s.used_n ? `dùng ${n(s.used_n)} lần` : 'chưa dùng';
      return el('div.lore' + (s.on ? '' : '.off') + (at === k ? '.cur' : ''), null, el('b', null, s.name),
        sw(s.on, 'Dùng: ' + s.name, () => turn(s), k + ':on'),
        el('span', null, `${whenName(s.when)}${s.scope?.length ? ': ' + s.scope.join(', ') : ''} · ${tok(s.when === 'topic' ? s.list_tokens : s.tokens)} · ${used}`),
        el('div.row', null, el('button.link', { type: 'button', 'data-k': k, 'aria-label': 'Mở: ' + s.name, onclick: () => go(k) }, 'Mở')));
    });
    const drafts = L.drafts?.length ? [el('div.sect', null, el('span', null, 'Đang dạy dở'), el('span', null, String(L.drafts.length))),
      L.drafts.map((d) => el('button.item.skitem', { type: 'button', 'aria-current': String(at === 'skill:draft:' + d.id), 'data-k': 'skill:draft:' + d.id, onclick: () => go('skill:draft:' + d.id) },
        el('b', null, d.title), el('span'), el('span', null, d.made ? 'đã viết, chưa lưu' : `${n(d.steps)} câu đã trả lời`)))] : null;
    const bin = L.bin?.length ? el('button.link.skbin', { type: 'button', 'data-k': 'skill:bin', onclick: () => go('skill:bin') }, `Thùng rác (${L.bin.length})`) : null;
    return [head, bar, meta, heavy, rows.length ? rows : el('p.empty', null, 'Chưa có kỹ năng nào. Dạy trợ lý một việc, hoặc mang skill của Claude Code vào.'), drafts, bin];
  }
  async function turn(s) {
    s.on = !s.on; x.draw();
    const r = await ask('skill_on', { slug: s.slug, on: s.on });
    if (r.no) { s.on = !s.on; x.toast(r.no); }
    load(true);
  }


  // ---- choosing how a skill is loaded ----
  /** A select of WHEN, with the repos or people to tick for the two that need them. `f` holds when and scope. */
  function whenField(f, changed, plain) {
    const id = 'w' + uid(), box = el('div.skwhen');
    const choices = plain ? WHEN.filter(([k]) => k !== 'repo' && k !== 'person') : WHEN;
    const sel = el('select', { id, 'data-k': 'sk-when', onchange: () => { f.when = sel.value; f.scope = []; paint(); if (!needs()) changed?.(); } },
      choices.map(([k, w]) => el('option', { value: k, selected: f.when === k }, w)));
    const needs = () => f.when === 'repo' || f.when === 'person';
    const names = () => {
      const r = x.state().rights || {};
      return f.when === 'repo' ? (r.repos || []).map((x) => String(x.name)) : (r.people || []).map((p) => String(p.name));
    };
    const paint = () => {
      const all = [...new Set([...names(), ...(f.scope || [])])].sort((a, b) => a.localeCompare(b, 'vi'));
      box.replaceChildren(...x.kids(el('div.field', null, el('label', { htmlFor: id }, 'Khi nào dùng'), sel),
        f.when === 'topic' ? el('p.pick', null, 'Trong lời nhắc chỉ có tên và mô tả. Trợ lý tự đọc phần còn lại khi yêu cầu hợp với mô tả.') : null,
        f.when === 'always' ? el('p.pick', null, 'Có trong mọi lần trợ lý viết hay trả lời. Nên ngắn.') : null,
        needs() ? el('fieldset.pickrepo', null, el('legend', null, f.when === 'repo' ? 'Những repo này' : 'Những người này'),
          all.length ? el('div.ticks.skticks', null, all.map((nm) => el('label.tick', null,
            el('input', { type: 'checkbox', checked: (f.scope || []).includes(nm), onchange: (e) => { f.scope = e.target.checked ? [...(f.scope || []), nm] : f.scope.filter((x) => x !== nm); changed?.(); } }),
            el('span', null, nm)))) : el('p.pick', null, f.when === 'repo' ? 'Chưa có repo nào.' : 'Chưa có ai trong mục Quyền.')) : null));
    };
    paint();
    return box;
  }

  // ---- the checks of something brought along, and saving what is ticked ----
  function checks(v) {
    return [
      v.bad ? el('p.say.bad', null, 'Chưa lưu được: ' + v.bad) : null,
      v.secrets ? el('p.skwarn', null, `Có ${n(v.secrets)} dòng giống khoá hay mật khẩu. Đã che đi, không lưu, không gửi cho AI.`) : null,
      v.rules?.length ? el('div.skwarn', null, el('p', null, 'Có chỗ muốn đổi quy tắc của bạn. Trợ lý sẽ không làm theo các chỗ này:'),
        el('ul', null, v.rules.map((r) => el('li', null, r)))) : null,
      v.scripts?.length ? el('p.skwarn', null, 'Có script: ' + v.scripts.join(', ') + '. Được giữ lại để đọc, không bao giờ tự chạy.') : null,
      ...(v.warn || []).map((w) => el('p.pick', null, w)),
    ];
  }
  /** What skill_look found, with a tick each, and the one button that saves the ticked ones. */
  function preview(r, box, done) {
    const on = new Set((r.found || []).filter((v) => !v.bad && !v.exists).map((v) => v.key));
    const f = { when: 'topic', scope: [] }, why = el('p.say.bad', { role: 'alert' });
    const shown = { n: 30 };
    const paint = () => {
      const all = r.found || [];
      box.replaceChildren(...x.kids(
        el('h2', null, all.length ? `Tìm thấy ${n(all.length)} kỹ năng` : 'Không tìm thấy kỹ năng nào'),
        (r.warn || []).length ? el('details.skdet', null, el('summary', null, `${n(r.warn.length)} điều cần biết`), el('ul', null, r.warn.map((w) => el('li', null, w)))) : null,
        all.slice(0, shown.n).map((v) => el('div.card.skfound' + (v.bad ? '.bad' : ''), null,
          el('label.tick', null, el('input', { type: 'checkbox', checked: on.has(v.key), disabled: !!v.bad, onchange: (e) => { if (e.target.checked) on.add(v.key); else on.delete(v.key); } }),
            el('span', null, el('b', null, v.name), el('small', null, [v.description || 'Chưa có mô tả', v.exists ? ' · đã có kỹ năng cùng tên' : ''].join('')))),
          el('p.skmeta', null, `${v.source || ''} · ${n(v.files?.length)} file · ${n(Math.ceil((v.size || 0) / 1024))} KB · ${tok(v.tokens)}`),
          checks(v),
          el('details.skdet', null, el('summary', null, 'Xem nội dung'), el('pre.skpre', null, v.body || ''),
            v.files?.length > 1 ? el('ul.skfiles', null, v.files.map((x) => el('li', null, x.path, x.script ? ' (script, không tự chạy)' : ''))) : null))),
        all.length > shown.n ? el('button.btn', { type: 'button', onclick: () => { shown.n += 30; paint(); } }, 'Hiện thêm') : null,
        all.length ? [whenField(f, null, true), why, el('div.row', null, el('button.btn.go', { type: 'button', 'data-k': 'sk-save', onclick: save }, 'Lưu những mục đã chọn'))] : null));
    };
    async function save() {
      if (!on.size) { why.textContent = 'Bạn chọn ít nhất một kỹ năng nhé.'; return; }
      why.textContent = '';
      const got = take(await ask('skill_save', { import: r.import, pick: [...on], when: f.when }, 60000));
      if (got.no) { why.textContent = got.no; return; }
      if (got.not?.length) x.toast('Chưa lưu: ' + got.not.join('; '));
      else x.toast(`Đã lưu ${n(got.saved?.length)} kỹ năng`);
      done?.(got);
    }
    paint();
  }

  // ---- bringing along: Explorer, dropping, or the file input of a browser ----
  function bringPage() {
    const node = el('div.col.sk'), found = el('div.skres', { 'aria-live': 'polite' }), say = el('p.say', { role: 'status' });
    const show = async (v) => {
      say.textContent = 'Đang xem…'; found.replaceChildren();
      const r = await ask('skill_look', v, 90000);
      say.textContent = r.no || '';
      if (!r.no) preview(r, found, (got) => { if (got.saved?.length === 1) go('skill:' + got.saved[0]); else go(null); });
    };
    const fromDrop = async (dt) => { say.textContent = 'Đang đọc…'; const got = await readDrop(dt); if (!got.files.length) { say.textContent = got.note[0] || 'Không có file nào đọc được.'; return; } show({ files: got.files }).then(() => { if (got.note.length) x.toast(got.note[0]); }); };
    const app = !!window.RSP?.ask;
    const folder = async () => { const p = await pick('folder', 'Chọn thư mục kỹ năng'); if (p.length) show({ paths: p }); };
    const files = async () => { const p = await pick('files', 'Chọn SKILL.md hoặc file .md, .txt', ['md', 'txt', 'markdown']); if (p.length) show({ paths: p }); };
    const inFile = el('input.skhide', { type: 'file', multiple: true, accept: '.md,.txt,.markdown', 'aria-label': 'Chọn file', onchange: (e) => { fromDrop({ files: e.target.files }); e.target.value = ''; } });
    const inDir = el('input.skhide', { type: 'file', multiple: true, 'aria-label': 'Chọn thư mục', onchange: (e) => { fromDrop({ files: e.target.files }); e.target.value = ''; } });
    inDir.setAttribute('webkitdirectory', '');
    node.append(...x.kids(
      el('p', null, 'Một kỹ năng là một thư mục có file SKILL.md, giống Claude Code. Bạn mang cả thư mục, một SKILL.md, hoặc file .md, .txt bất kỳ. File .zip thì giải nén trước.'),
      dropZone('Kéo thư mục hoặc file vào đây', fromDrop, app ? folder : () => inDir.click()),
      el('div.row', null, el('button.btn', { type: 'button', onclick: app ? folder : () => inDir.click() }, 'Chọn thư mục…'),
        el('button.btn', { type: 'button', onclick: app ? files : () => inFile.click() }, 'Chọn file…'), inFile, inDir),
      el('p.pick', null, 'Trước khi lưu, bạn xem nội dung và các điều cần biết. Script trong đó được giữ lại nhưng không bao giờ tự chạy.'),
      say, found));
    return { node, title: () => 'Mang kỹ năng vào', sub: () => '' };
  }

  function claudePage() {
    const node = el('div.col.sk'), found = el('div.skres', { 'aria-live': 'polite' }), say = el('p.say', { role: 'status' }, 'Đang tìm…');
    const on = new Set();
    let all = [];
    (async () => {
      const r = await ask('skill_claude', {}, 60000);
      if (r.no) { say.textContent = r.no; return; }
      all = r.found || [];
      all.filter((v) => !v.known).forEach((v) => on.add(v.path));
      say.textContent = all.length ? '' : 'Không thấy skill nào trong ~/.claude/skills hay .claude/skills của các repo.';
      paint();
    })();
    const paint = () => node.replaceChildren(...x.kids(
      el('p', null, 'Skill của Claude Code trên máy này: trong ~/.claude/skills, và trong .claude/skills của các repo đã thêm.'), say,
      all.length ? [el('div.skticks.card', null, all.map((v) => el('label.tick', null,
        el('input', { type: 'checkbox', checked: on.has(v.path), onchange: (e) => { if (e.target.checked) on.add(v.path); else on.delete(v.path); } }),
        el('span', null, el('b', null, v.name), el('small', null, `${v.from}${v.known ? ' · đã có' : ''} · ${v.description || 'chưa có mô tả'}`))))),
      el('div.row', null, el('button.btn.go', { type: 'button', onclick: look }, 'Xem trước những mục đã chọn'))] : null,
      found));
    async function look() {
      if (!on.size) return x.toast('Bạn chọn ít nhất một skill nhé.');
      found.replaceChildren(...x.kids(el('p.say', { role: 'status' }, 'Đang xem…')));
      const r = await ask('skill_look', { paths: [...on], from: 'Claude Code' }, 90000);
      if (r.no) { found.replaceChildren(...x.kids(el('p.say.bad', null, r.no))); return; }
      preview(r, found, () => go(null));
    }
    paint();
    return { node, title: () => 'Lấy từ Claude Code', sub: () => '' };
  }


  // ---- a skill's text beside a test of it: the same box for one being taught and one that is saved ----
  /** `src` is {id} or {slug}. `f` holds name, description, body. */
  function editor(f, src, changed) {
    const id = 'e' + uid(), count = el('span', { id: id + 'c' });
    const counted = () => { count.textContent = `${n(f.body.length)} ký tự · ${tok(Math.ceil((f.name.length + f.description.length + f.body.length) / 3))}`; };
    const name = el('input', { id: id + 'n', 'data-k': 'sk-name', maxLength: 80, value: f.name, oninput: (e) => { f.name = e.target.value; changed?.(); } });
    const about = el('textarea', { id: id + 'd', 'data-k': 'sk-about', rows: 2, maxLength: 600, value: f.description, oninput: (e) => { f.description = e.target.value; counted(); changed?.(); } });
    const body = el('textarea', { id: id + 'b', 'data-k': 'sk-body', rows: 16, maxLength: 40000, spellcheck: false, 'aria-describedby': id + 'c', value: f.body, oninput: (e) => { f.body = e.target.value; counted(); changed?.(); } });
    counted();
    const sample = el('textarea', { id: id + 's', 'data-k': 'sk-sample', rows: 3, maxLength: 4000, placeholder: 'Ví dụ: Khách hỏi bao giờ xong tính năng xuất hoá đơn' });
    const out = el('div.sktry', { 'aria-live': 'polite' }), tried = el('button.btn', { type: 'button', 'data-k': 'sk-try', onclick: tryIt }, 'Thử');
    async function tryIt() {
      if (!sample.value.trim()) { sample.focus(); return x.toast('Bạn gõ một yêu cầu mẫu nhé.'); }
      tried.disabled = true;
      out.replaceChildren(...x.kids(el('p.say', { role: 'status' }, 'Trợ lý đang thử, có và không có kỹ năng này…')));
      const r = await ask('skill_try', { ...src, sample: sample.value.trim(), body: f.body }, LONG);
      tried.disabled = false;
      if (r.no) return out.replaceChildren(...x.kids(el('p.say.bad', { role: 'alert' }, r.no)));
      out.replaceChildren(...x.kids(el('div.sktwo', null,
        el('section', { 'aria-label': 'Có kỹ năng' }, el('div.lab.out', null, 'Có kỹ năng'), el('div.txt', null, r.with || '')),
        el('section', { 'aria-label': 'Không có kỹ năng' }, el('div.lab', null, 'Không có kỹ năng'), el('div.txt', null, r.without || '')))));
    }
    const fill = (v) => { f.name = name.value = v.name; f.description = about.value = v.description; f.body = body.value = v.body; counted(); };
    const node = el('div.sked', null,
      el('div.sktext', null,
        el('div.field', null, el('label', { htmlFor: id + 'n' }, 'Tên'), name),
        el('div.field', null, el('label', { htmlFor: id + 'd' }, 'Mô tả: làm gì, khi nào dùng'), about),
        el('div.field', null, el('div.split', null, el('label', { htmlFor: id + 'b' }, 'Nội dung (SKILL.md)'), count), body)),
      el('div.card.sktest', null, el('h2', null, 'Thử'),
        el('div.field', null, el('label', { htmlFor: id + 's' }, 'Gõ một yêu cầu mẫu, xem trợ lý sẽ làm gì'), sample),
        el('div.row', null, tried, el('span.pick', null, 'Chỉ là chữ: không gửi, không chạy gì.')), out));
    return { node, fill };
  }

  // ---- "Dạy trợ lý một kỹ năng": first a template or nothing ----
  function startPage() {
    const node = el('div.col.sk'), say = el('p.say', { role: 'status' });
    const begin = async (template) => {
      say.textContent = 'Đang bắt đầu…';
      for (const b of node.querySelectorAll('button')) b.disabled = true;
      const r = await ask('skill_talk', template ? { template } : {}, LONG);
      for (const b of node.querySelectorAll('button')) b.disabled = false;
      if (r.no || !r.id) { say.textContent = r.no || 'Chưa bắt đầu được.'; return; }
      ready.set(r.id, r);
      load(true);
      go('skill:draft:' + r.id);
    };
    const paint = () => {
      const T = K.list?.templates || [];
      node.replaceChildren(...x.kids(
        el('p', null, 'Trợ lý hỏi bạn từng câu, như một người phân tích nghiệp vụ: để làm gì, khi nào dùng và khi nào không, các bước, thế nào là tốt, có ví dụ thật. Đang dở thì để mai làm tiếp cũng được.'),
        el('div.row', null, el('button.btn.go', { type: 'button', 'data-k': 'sk-blank', onclick: () => begin('') }, 'Bắt đầu từ đầu')),
        T.length ? [el('h2', null, 'Hoặc bắt đầu từ một mẫu'), el('div.skgrid', null, T.map((t) => el('button.card.sktpl', { type: 'button', 'data-k': 'sk-t:' + t.key, onclick: () => begin(t.key) },
          el('b', null, t.name), el('span', null, t.about), el('small', null, whenName(t.when)))))] : el('p.empty', null, K.err || 'Đang mở…'),
        say));
    };
    paint();
    return { node, title: () => 'Dạy trợ lý một kỹ năng', sub: () => '', paint };
  }
  /** An answer from starting, so the page that follows need not ask again. */
  const ready = new Map();


  // ---- the interview, one question at a time, then the skill beside its test ----
  function talkPage(id) {
    const S = { v: ready.get(id) || null, busy: '', err: '' };
    ready.delete(id);
    const node = el('div.col.sk');
    const free = el('textarea', { rows: 3, maxLength: 4000, 'data-k': 'sk-answer', 'aria-label': 'Câu trả lời của bạn', placeholder: 'Câu trả lời của bạn',
      onkeydown: (e) => { if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) { e.preventDefault(); answer(free.value); } } });
    const wrong = el('textarea', { rows: 2, maxLength: 4000, 'data-k': 'sk-wrong', 'aria-label': 'Chỗ nào chưa đúng', placeholder: 'Ví dụ: thiếu bước hỏi lại khi khách không ghi mã đơn' });
    const f = { name: '', description: '', body: '', when: 'topic', scope: [] };
    let ed = null, made = '';
    const q = el('h2.skq', { tabIndex: -1 });

    async function send(v, what = 'skill_talk', busy = 'Đang nghĩ câu hỏi tiếp…') {
      if (S.busy) return;
      S.busy = busy; S.err = ''; paint();
      const r = await ask(what, { id, ...v }, LONG);
      S.busy = '';
      if (r.id) S.v = r;
      S.err = r.no || '';
      paint();
      if (r.id) load(true);
      (S.v?.question ? q : node.querySelector('[data-k="sk-save"],[data-k="sk-write"]'))?.focus();
    }
    const answer = (text) => { const t = String(text || '').trim(); if (!t) { free.focus(); return x.toast('Bạn chọn một gợi ý hoặc gõ câu trả lời nhé.'); } free.value = ''; send({ answer: t }); };
    async function save() {
      if (!f.name.trim() || !f.body.trim()) return x.toast('Kỹ năng cần có tên và nội dung.');
      S.busy = 'Đang lưu…'; paint();
      const r = take(await ask('skill_save', { id, name: f.name.trim(), description: f.description.trim(), body: f.body, when: f.when === 'repo' || f.when === 'person' ? 'topic' : f.when }, 60000));
      S.busy = '';
      if (r.no || !r.saved?.length) { S.err = r.no || r.not?.join('; ') || 'Chưa lưu được.'; return paint(); }
      const slug = r.saved[0];
      if ((f.when === 'repo' || f.when === 'person') && f.scope.length) await ask('skill_when', { slug, when: f.when, scope: f.scope });
      x.toast('Đã lưu kỹ năng ' + f.name.trim());
      load(true);
      go('skill:' + slug);
    }
    async function forget() {
      if (!await x.sure('Bỏ bản nháp này?', 'Các câu đã trả lời mất hết.', 'Bỏ', true)) return;
      await ask('skill_forget', { id });
      load(true);
      go(null);
    }

    function paint() {
      const v = S.v;
      if (!v) return node.replaceChildren(...x.kids(el('p.say' + (S.err ? '.bad' : ''), { role: 'status' }, S.err || 'Đang mở…')));
      const done = (v.topics || []).filter((t) => t.done).length, all = (v.topics || []).length || 12;
      const meter = el('i'); meter.style.width = Math.min(100, v.progress || 0) + '%';
      const prog = el('div.skprog', null, el('div.split', null, el('span', null, `Đã rõ ${done}/${all} điều`), el('span', null, `${n(v.steps?.length)} câu đã trả lời`)),
        el('div.meter', { role: 'progressbar', 'aria-valuemin': '0', 'aria-valuemax': '100', 'aria-valuenow': String(v.progress || 0), 'aria-label': 'Đã rõ bao nhiêu' }, meter),
        el('ul.sktopics', { 'aria-label': 'Những điều cần rõ' }, (v.topics || []).map((t) => el('li' + (t.done ? '.done' : ''), null, (t.done ? '✓ ' : '') + t.label))));
      const past = v.steps?.length ? el('details.skdet', null, el('summary', null, 'Các câu đã trả lời'),
        el('ol.skpast', null, v.steps.map((s) => el('li', null, el('div.lab', null, s.q), el('div.txt', null, s.a))))) : null;
      const busy = S.busy ? el('p.say', { role: 'status' }, S.busy) : null, err = S.err ? el('p.say.bad', { role: 'alert' }, S.err) : null;
      const back = el('button.btn', { type: 'button', disabled: !v.steps?.length || !!S.busy, onclick: () => send({ back: true }, 'skill_talk', 'Đang quay lại…') }, 'Quay lại');
      let now = null;
      if (v.question && !v.made) {
        q.textContent = v.question;
        now = el('div.card.skask', null, q,
          v.choices?.length ? el('div.skchoices', { role: 'group', 'aria-label': 'Gợi ý trả lời' }, v.choices.map((c) => el('button.btn.skchoice', { type: 'button', disabled: !!S.busy, onclick: () => answer(c) }, c))) : null,
          free, el('p.pick', null, 'Ctrl+Enter để gửi.'),
          el('div.row', null, el('button.btn.go', { type: 'button', 'data-k': 'sk-send', disabled: !!S.busy, onclick: () => answer(free.value) }, 'Trả lời'),
            el('button.btn', { type: 'button', disabled: !!S.busy, onclick: () => send({ skip: true }) }, 'Bỏ qua'), back,
            el('button.btn', { type: 'button', 'data-k': 'sk-enough', disabled: !!S.busy || !v.steps?.length, onclick: () => send({ enough: true }, 'skill_write', 'Đang viết kỹ năng…') }, 'Đủ rồi, viết đi')));
      } else if (!v.made) {
        now = el('div.card.skask', null, el('h2', null, 'Đã đủ để viết kỹ năng'),
          el('div.row', null, el('button.btn.go', { type: 'button', 'data-k': 'sk-write', disabled: !!S.busy, onclick: () => send({}, 'skill_write', 'Đang viết kỹ năng…') }, 'Viết kỹ năng'), back));
      } else {
        // Written: the text to change, a test, and what is still wrong.
        if (made !== v.made.body) {
          made = v.made.body;
          Object.assign(f, { name: v.made.name, description: v.made.description, body: v.made.body, when: v.made.when || 'topic' });
          if (ed) ed.fill(f); else ed = editor(f, { id });
        }
        now = [el('div.card', null, el('h2', null, 'Kỹ năng trợ lý đã viết'), checks(v.made), whenField(f, null, false), ed.node),
          el('div.card', null, el('div.field', null, el('span', null, 'Chỗ nào chưa đúng? Trợ lý sửa lại theo ý bạn.'), wrong),
            el('div.row', null, el('button.btn', { type: 'button', disabled: !!S.busy, onclick: () => { if (!wrong.value.trim()) return wrong.focus(); const w = wrong.value.trim(); wrong.value = ''; send({ wrong: w, body: f.body }, 'skill_write', 'Đang sửa lại…'); } }, 'Sửa lại'))),
          el('div.row', null, el('button.btn.go', { type: 'button', 'data-k': 'sk-save', disabled: !!S.busy, onclick: save }, 'Lưu kỹ năng'), back)];
      }
      node.replaceChildren(...x.kids(prog, past, now, busy, err, el('div.row', null, el('button.link.bad', { type: 'button', onclick: forget }, 'Bỏ bản nháp'))));
    }
    if (!S.v) send({}, 'skill_talk', 'Đang mở…'); else paint();
    return { node, title: () => S.v?.made?.name || 'Dạy trợ lý một kỹ năng', sub: () => 'Đang dạy · lưu sẵn trên máy, mai làm tiếp được' };
  }


  // ---- one skill that is saved: how it is loaded, its text, its files, a test ----
  function onePage(slug) {
    const S = { v: null, err: '', busy: '' };
    const node = el('div.col.sk'), f = { name: '', description: '', body: '', when: 'topic', scope: [] };
    let ed = null, dirty = false;
    (async () => {
      const r = await ask('skill_read', { slug });
      if (r.no) { S.err = r.no; return paint(); }
      S.v = r;
      Object.assign(f, { name: r.skill.name, description: r.skill.description, body: r.body, when: r.skill.when, scope: r.skill.scope || [] });
      ed = editor(f, { slug }, () => { dirty = true; });
      paint();
      x.draw();
    })();
    async function setWhen() {
      if ((f.when === 'repo' || f.when === 'person') && !f.scope.length) return;
      const r = await ask('skill_when', { slug, when: f.when, scope: f.scope });
      if (r.no) x.toast(r.no); else load(true);
    }
    async function save() {
      if (!f.name.trim() || !f.body.trim()) return x.toast('Kỹ năng cần có tên và nội dung.');
      S.busy = 'Đang lưu…'; paint();
      const r = take(await ask('skill_save', { slug, name: f.name.trim(), description: f.description.trim(), body: f.body }, 60000));
      S.busy = '';
      S.err = r.no || r.not?.join('; ') || '';
      if (!S.err) { dirty = false; x.toast('Đã lưu'); x.draw(); }
      paint();
    }
    async function exportIt() {
      const [to] = await pick('folder', 'Xuất kỹ năng vào thư mục');
      if (!to) return;
      const r = await ask('skill_export', { slug, to });
      x.toast(r.no || 'Đã xuất ra ' + r.path);
    }
    async function drop() {
      if (!await x.sure(`Xoá "${f.name || slug}"?`, 'Kỹ năng vào thùng rác và được giữ 30 ngày. Trong thời gian đó lấy lại được.', 'Xoá', true)) return;
      const r = take(await ask('skill_drop', { slug }));
      if (r.no) return x.toast(r.no);
      x.toast('Đã chuyển vào thùng rác');
      go(null);
    }
    function paint() {
      const v = S.v;
      if (!v) return node.replaceChildren(...x.kids(el('p.say' + (S.err ? '.bad' : ''), { role: S.err ? 'alert' : 'status' }, S.err || 'Đang mở…')));
      const s = v.skill, on = K.list?.skills.find((x) => x.slug === slug)?.on ?? s.on;
      node.replaceChildren(...x.kids(
        el('div.card', null,
          el('div.split.skhead', null, el('span', null, `${s.source || 'tự viết'} · bản ${n(s.version)} · ${s.used_n ? `dùng ${n(s.used_n)} lần, lần cuối ${x.ago(s.used_at)}` : 'chưa dùng'}`),
            el('button.flip.skon', { type: 'button', role: 'switch', 'aria-checked': String(!!on), onclick: () => { const t = K.list?.skills.find((x) => x.slug === slug); if (t) turn(t).then(paint); } }, el('span', null, 'Đang dùng'), el('i'))),
          whenField(f, setWhen, false),
          el('p.skmeta', null, `Khi nạp cả bài: ${tok(s.tokens)} · chỉ tên và mô tả: ${tok(s.list_tokens)}`)),
        ed.node,
        v.files?.length > 1 ? el('div.card', null, el('h2', null, 'File đi kèm'), el('ul.skfiles', null, v.files.map((x) => el('li', null, x.path, ` · ${n(Math.ceil(x.size / 1024))} KB`, x.script ? el('span.skscript', null, ' · script, không bao giờ tự chạy') : null)))) : null,
        S.busy ? el('p.say', { role: 'status' }, S.busy) : null, S.err ? el('p.say.bad', { role: 'alert' }, S.err) : null,
        el('div.row', null, el('button.btn.go', { type: 'button', 'data-k': 'sk-save', onclick: save }, 'Lưu'),
          window.RSP?.ask ? el('button.btn', { type: 'button', onclick: exportIt }, 'Xuất ra thư mục…') : null,
          el('button.btn.bad', { type: 'button', onclick: drop }, 'Xoá'))));
    }
    paint();
    return { node, title: () => f.name || 'Kỹ năng', sub: () => dirty ? 'Có thay đổi chưa lưu' : '' };
  }

  function binPage() {
    const node = el('div.col.sk');
    const paint = () => {
      const all = K.list?.bin || [];
      node.replaceChildren(...x.kids(el('p', null, 'Kỹ năng đã xoá được giữ 30 ngày, rồi mất hẳn.'),
        all.length ? all.map((b) => el('div.card.skbinrow', null, el('div', null, el('b', null, b.name), el('div.pick', null, 'Xoá lúc ' + x.ago(b.at))),
          el('button.btn', { type: 'button', onclick: async () => { const r = take(await ask('skill_back', { bin: b.bin })); if (r.no) return x.toast(r.no); x.toast('Đã lấy lại ' + b.name); paint(); x.draw(); } }, 'Lấy lại')))
          : el('p.empty', null, 'Thùng rác trống.')));
    };
    paint();
    return { node, title: () => 'Thùng rác', sub: () => '', tick: paint };
  }

  /** A page of its own, made once for each place, so what is typed in it stays while the rest is drawn again. */
  function page(at, pane, head) {
    if (!x.on()) return pane(head('Kỹ năng', ''), el('p.empty', null, 'Kết nối Claude để dùng trợ lý.'));
    if (P.at !== at || !P.page) {
      P.at = at;
      const rest = at.slice(6);
      P.page = rest === 'new' ? startPage() : rest === 'bring' ? bringPage() : rest === 'claude' ? claudePage() : rest === 'bin' ? binPage()
        : rest.startsWith('draft:') ? talkPage(rest.slice(6)) : onePage(rest);
      P.drawn = '';
    }
    // Pages without anything to type in follow the list.
    const sig = JSON.stringify([K.at]);
    if ((P.page.tick || P.page.paint) && P.drawn !== sig && !P.page.node.contains(document.activeElement)) { P.drawn = sig; (P.page.tick || P.page.paint)(); }
    return pane(head(P.page.title(), P.page.sub()), P.page.node);
  }

  // ---- "Thêm repo": Explorer, a folder dropped with its path, or a path typed in ----
  async function addRepo() {
    const typed = el('input', { placeholder: 'Ví dụ: D:\\code\\shop-web', autocomplete: 'off', 'aria-label': 'Đường dẫn thư mục' });
    const box = el('div.skfolders', { 'aria-live': 'polite' }), why = el('p.say.bad', { role: 'alert' });
    const seen = new Map(); // path → {v, on, child}
    const paint = () => box.replaceChildren(...x.kids(...[...seen.values()].filter((c) => !c.child).map(({ v }) => folderRow(v))));
    function folderRow(v) {
      const facts = (d) => [d.git ? 'git' : 'không phải git', d.branch ? 'nhánh ' + d.branch : '', d.claude_md ? 'có CLAUDE.md' : '', d.skills ? `${n(d.skills)} skill` : '', d.known ? 'đã có: ' + d.known : ''].filter(Boolean).join(' · ');
      const tick = (d) => el('label.tick', null, el('input', { type: 'checkbox', checked: !!seen.get(d.path)?.on, disabled: !!d.known || !d.git,
        onchange: (e) => { const c = seen.get(d.path) || { v: d }; c.on = e.target.checked; seen.set(d.path, c); } }), el('span', null, el('b', null, d.name || d.path), el('small', null, d.path + ' · ' + facts(d))));
      if (v.git) return tick(v);
      const inside = v.inside || [];
      return el('div.skparent', null, el('p', null, el('b', null, v.name || v.path), ' ', el('span.pick', null, !v.dir ? 'không thấy thư mục này' : inside.length ? `không phải git, bên trong có ${n(inside.length)} repo:` : 'không phải git, bên trong cũng không có repo nào')),
        inside.length ? el('div.ticks', null, inside.map(tick)) : null);
    }
    async function probe(paths) {
      paths = paths.map((p) => String(p).trim()).filter(Boolean);
      if (!paths.length) return false;
      why.textContent = '';
      const r = await ask('skill_folder', { paths });
      if (r.no) { why.textContent = r.no; return false; }
      if (!r.found?.length) { why.textContent = 'Cần đường dẫn đầy đủ, ví dụ D:\\code\\shop-web.'; return false; }
      for (const v of r.found) {
        if (v.git) seen.set(v.path, { v, on: !v.known });
        else { seen.set(v.path, { v, on: false }); for (const d of v.inside || []) seen.set(d.path, { v: d, on: !d.known, child: true }); }
      }
      paint();
      return true;
    }
    const dropped = (dt) => {
      const text = dt.getData('text/uri-list') || dt.getData('text/plain') || '';
      const paths = text.split(/\r?\n/).map((l) => l.trim()).filter((l) => l && !l.startsWith('#')).map((l) => l.startsWith('file:///') ? decodeURIComponent(l.slice(8)).replace(/\//g, '\\') : l).filter((l) => /^[a-zA-Z]:[\\/]/.test(l));
      if (paths.length) return probe(paths);
      why.textContent = 'Trang này không biết đường dẫn của thư mục kéo vào. Bạn bấm "Chọn thư mục…" hoặc dán đường dẫn nhé.';
    };
    const choose = window.RSP?.ask ? el('button.btn', { type: 'button', onclick: async () => probe(await pick('folder', 'Chọn thư mục repo, hoặc thư mục chứa nhiều repo')) }, 'Chọn thư mục…') : null;
    const look = el('button.btn', { type: 'button', onclick: async () => { const t = typed.value; typed.value = ''; if (!await probe([t])) typed.value = t; } }, 'Xem');
    const zone = el('div.skdrop.small', { ondragover: (e) => e.preventDefault(), ondrop: (e) => { e.preventDefault(); dropped(e.dataTransfer); } }, choose || 'Dán đường dẫn bên dưới', choose ? ' hoặc kéo thư mục vào đây' : '');
    const chosen = () => {
      const all = [...seen.values()].filter((c) => c.on && c.v.git && !c.v.known).map((c) => c.v.path);
      const t = typed.value.trim();
      if (t && !seen.has(t)) all.push(t);
      return all;
    };
    const ok = await x.dialog('Thêm repo', [zone, box, el('div.field', null, el('span', null, 'Hoặc gõ đường dẫn thư mục trên máy tính'), el('div.skpath', null, typed, look)), why], 'Thêm', false,
      () => { why.textContent = chosen().length ? '' : 'Bạn chọn thư mục hoặc điền đường dẫn nhé.'; return !why.textContent; });
    if (!ok) return;
    let sent = 0;
    for (const path of chosen().slice(0, 50)) if (await x.tell({ type: 'repo_add', path })) sent++;
    if (sent) x.toast(sent > 1 ? `Đã gửi ${sent} repo tới máy tính` : 'Đã gửi tới máy tính');
  }

  return { list, page, pick, addRepo };
}
