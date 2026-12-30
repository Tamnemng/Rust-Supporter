// The line. Given to the hidden view of Slack's real page in RSP, main frame only, before the page's own code.
// Slack's page keeps its sign-in to itself: what leaves here are frames its socket received, answers to the
// assistant's orders and who is signed in. Never the token: it is taken out of every message before it goes.
// Nothing here types or clicks in the page, and nothing is sent on the page's socket.
(() => {
  'use strict';
  if (location.protocol !== 'https:' || location.hostname !== 'app.slack.com' || window.top !== window) return;

  // Taken now, before the page's code can change them.
  const ipc = window.ipc;
  const post = ipc && typeof ipc.postMessage === 'function' ? ipc.postMessage.bind(ipc) : null;
  const enc = JSON.stringify;
  const dec = JSON.parse;
  const get = window.fetch.bind(window);
  const Form = window.FormData;
  const Xhr = window.XMLHttpRequest;
  const say = {};
  for (const k of ['open', 'send', 'getResponseHeader']) say[k] = Xhr.prototype[k];

  // A POST as the page makes it: an XMLHttpRequest with the cookie along. Slack allows the cookie only with _x_gantry.
  const ask = (url, form) => new Promise((done, bad) => {
    const x = new Xhr();
    say.open.call(x, 'POST', url);
    x.withCredentials = true;
    x.timeout = 25000;
    x.onload = () => done({ status: x.status, wait: say.getResponseHeader.call(x, 'retry-after'), body: x.responseText });
    x.onerror = () => bad(new TypeError('xhr ' + x.status));
    x.ontimeout = () => bad(new TypeError('xhr timeout'));
    say.send.call(x, form);
  });
  const Real = window.WebSocket;
  const store = window.localStorage;
  const toB64 = window.btoa.bind(window);
  const fromB64 = window.atob.bind(window);

  const FRAME = 4 * 1024 * 1024; // larger frames are not passed on
  const FILE = 10000000; // uploads, as slack.rs allows
  const LOAD = 50000000; // files fetched for the assistant's own work, as slack.rs allows
  const PART = 256 * 1024;
  const KEEP = 120000; // pieces of an upload wait this long
  const LOOK = 2000; // how often who is signed in is looked at, never under 2 s
  // A message to itself lets other answers out between the pieces of a large file. Timers of a hidden page are slowed
  // down, messages are not.
  const Channel = window.MessageChannel;
  const pause = () => (Channel ? new Promise((done) => {
    const c = new Channel();
    c.port1.onmessage = () => { c.port1.close(); done(); };
    c.port2.postMessage(0);
  }) : Promise.resolve());

  // Only one page of the app is the line: the one that holds the lock.
  let on = false;

  // Slack's own record of its sign-ins, read at most every 2 s.
  let conf = { teams: {} };
  let read = -1e9;
  const config = () => {
    const now = Date.now();
    if (now - read < 2000) return conf;
    read = now;
    try {
      const c = dec(store.getItem('localConfig_v2') || '{}') || {};
      conf = { teams: c.teams && typeof c.teams === 'object' ? c.teams : {}, last: c.lastActiveTeamId };
    } catch (e) { conf = { teams: {} }; }
    return conf;
  };
  const tokens = () => Object.values(config().teams).map((t) => t && t.token).filter((x) => typeof x === 'string' && x.length > 8);

  // The team shown in the page's address, else the last active one.
  const team = () => {
    const c = config();
    const all = c.teams;
    const m = /^\/client\/([A-Z0-9]+)/.exec(location.pathname);
    const id = m && all[m[1]] ? m[1] : c.last;
    const t = all[id];
    if (!t || typeof t.token !== 'string' || !t.token.startsWith('xox')) return null;
    let host = '';
    try {
      const u = new URL(String(t.url || ''));
      if (u.protocol === 'https:' && u.hostname.endsWith('.slack.com')) host = u.hostname;
    } catch (e) { return null; }
    if (!host) return null;
    return { token: t.token, host, id: String(t.id || id || ''), user: String(t.user_id || '') };
  };

  // Every message, with every token taken out wherever it stands.
  const send = (v) => {
    const p = post || (window.ipc && typeof window.ipc.postMessage === 'function' ? window.ipc.postMessage.bind(window.ipc) : null);
    if (!p || !on) return;
    let s;
    try { s = enc({ line: v }); } catch (e) { return; }
    for (const t of tokens()) s = s.split(t).join('');
    try { p(s); } catch (e) { /* RSP is gone */ }
  };

  // ---- who is signed in ----

  let told = '';
  const who = () => {
    const t = team();
    const inside = location.pathname === '/client' || location.pathname.startsWith('/client/');
    const ok = !!t && inside;
    return { signed_in: ok, team: ok && /^[A-Z0-9]{1,40}$/.test(t.id) ? t.id : '', user: ok && /^[A-Z0-9]{1,40}$/.test(t.user) ? t.user : '' };
  };
  const tell = (always) => {
    const w = who();
    const k = enc(w);
    if (always || k !== told) {
      told = k;
      send(Object.assign({ t: 'who' }, w));
    }
  };

  // ---- the page's socket, only listened to ----

  let live = 0;
  const slackSocket = (u) => {
    try {
      const x = new URL(String(u), location.href);
      return x.protocol === 'wss:' && x.hostname.endsWith('.slack.com');
    } catch (e) { return false; }
  };
  const watch = (ws) => {
    let open = false;
    ws.addEventListener('open', () => {
      open = true;
      live += 1;
      if (live === 1) { tell(false); send({ t: 'sock', open: true }); }
    });
    ws.addEventListener('close', () => {
      if (!open) return;
      open = false;
      live -= 1;
      if (live === 0) send({ t: 'sock', open: false });
    });
    ws.addEventListener('message', (e) => {
      if (typeof e.data === 'string' && e.data.length <= FRAME) send({ t: 'frame', text: e.data });
    });
  };
  // A Proxy keeps prototype, constants, instanceof and toString of the real one.
  window.WebSocket = new Proxy(Real, {
    construct(target, args, next) {
      const ws = Reflect.construct(target, args, next);
      try { if (slackSocket(args[0])) watch(ws); } catch (e) { /* the page goes on as before */ }
      return ws;
    },
  });

  // ---- orders ----

  // `why` is the browser's own word for it, for the log.
  const fail = (error, sent, e) => ({ ok: false, sent: !!sent, error, why: e ? String(e.name + ': ' + e.message).slice(0, 160) : '' });

  const b64 = (u8) => {
    let s = '';
    for (let i = 0; i < u8.length; i += 0x8000) s += String.fromCharCode.apply(null, u8.subarray(i, i + 0x8000));
    return toB64(s);
  };
  const bytes = (s) => {
    const x = fromB64(s);
    const u = new Uint8Array(x.length);
    for (let i = 0; i < x.length; i += 1) u[i] = x.charCodeAt(i);
    return u;
  };

  // The same POST the page makes itself: multipart, the token in the form, its cookie along.
  const api = async (o) => {
    const t = team();
    if (!t) return fail('signed_out');
    if (typeof o.method !== 'string' || o.method.length > 100 || !/^[a-zA-Z.]+$/.test(o.method)) return fail('bad_method');
    const args = o.args && typeof o.args === 'object' ? o.args : {};
    const form = new Form();
    for (const k of Object.keys(args)) {
      if (k.toLowerCase() === 'token') return fail('bad_args');
      form.append(k, String(args[k]));
    }
    form.append('token', t.token);
    let r;
    try {
      r = await ask('https://' + t.host + '/api/' + o.method + '?_x_gantry=true', form);
    } catch (e) { return fail('net', true, e); }
    const wait = parseInt(r.wait || '', 10);
    const body = r.body;
    return { ok: true, status: r.status, retry_after: wait > 0 ? wait : null, body };
  };

  const fileHost = (u) => u.protocol === 'https:' && (u.hostname.endsWith('.slack.com') || u.hostname.endsWith('.slack-edge.com'));

  const file = async (o, id) => {
    let u;
    try { u = new URL(String(o.url)); } catch (e) { return fail('bad_url'); }
    if (!fileHost(u)) return fail('bad_url');
    const most = Math.min(Number(o.most) || FILE, LOAD);
    let r;
    try { r = await get(u.href, { credentials: 'include' }); } catch (e) { return fail('net', true, { name: u.hostname, message: e.message }); }
    let end;
    try { end = new URL(r.url || u.href); } catch (e) { return fail('bad_url', true); }
    if (!fileHost(end)) return fail('bad_url', true);
    if (!r.ok) return { ok: true, status: r.status, parts: 0 };
    if (Number(r.headers.get('content-length')) > most) return fail('too_big', true);
    let all;
    try { all = new Uint8Array(await r.arrayBuffer()); } catch (e) { return fail('cut', true, e); }
    if (all.length > most) return fail('too_big', true);
    let n = 0;
    for (let i = 0; i < all.length; i += PART) {
      send({ t: 're', id, part: n, data: b64(all.subarray(i, i + PART)) });
      n += 1;
      if (n % 4 === 0) await pause();
    }
    return { ok: true, status: r.status, type: String(r.headers.get('content-type') || '').slice(0, 200), parts: n, size: all.length };
  };

  // An upload comes in pieces first, then the order to send them.
  const pieces = new Map();
  const piece = (o) => {
    const now = Date.now();
    for (const [k, v] of pieces) if (now - v.at > KEEP) pieces.delete(k);
    if (typeof o.key !== 'string' || !/^[a-zA-Z0-9-]{8,64}$/.test(o.key)) return fail('bad_args');
    if (!Number.isInteger(o.n) || o.n < 0 || o.n > Math.ceil(FILE / PART)) return fail('bad_args');
    if (typeof o.data !== 'string' || o.data.length > PART * 2) return fail('bad_args');
    const one = pieces.get(o.key) || { at: now, list: [] };
    one.list[o.n] = o.data;
    pieces.set(o.key, one);
    if (pieces.size > 4) { pieces.delete(o.key); return fail('too_big'); }
    return { ok: true };
  };

  const put = async (o) => {
    const one = pieces.get(o.key);
    pieces.delete(o.key);
    let u;
    try { u = new URL(String(o.url)); } catch (e) { return fail('bad_url'); }
    if (u.protocol !== 'https:' || u.hostname !== 'files.slack.com') return fail('bad_url');
    const n = Number(o.parts);
    if (!Number.isInteger(n) || n < 0 || (n > 0 && !one)) return fail('bad_args');
    const list = [];
    let size = 0;
    for (let i = 0; i < n; i += 1) {
      if (typeof one.list[i] !== 'string') return fail('bad_args');
      const b = bytes(one.list[i]);
      size += b.length;
      if (size > FILE) return fail('too_big');
      list.push(b);
    }
    let r;
    try { r = await get(u.href, { method: 'POST', body: new Blob(list), credentials: 'omit', cache: 'no-store' }); } catch (e) { return fail('net', true, e); }
    return { ok: true, status: r.status };
  };

  const take = (o) => {
    if (!o || typeof o !== 'object' || !Number.isSafeInteger(o.id) || o.id < 1) return;
    const id = o.id;
    let job;
    if (!on) job = Promise.resolve(fail('signed_out'));
    else if (o.do === 'api') job = api(o);
    else if (o.do === 'file') job = file(o, id);
    else if (o.do === 'piece') job = Promise.resolve(piece(o));
    else if (o.do === 'put') job = put(o);
    else if (o.do === 'who') job = Promise.resolve(Object.assign({ ok: true }, who()));
    else job = Promise.resolve(fail('unknown'));
    job.catch((e) => fail('failed', true, e)).then((v) => send(Object.assign({ t: 're', id }, v)));
  };
  Object.defineProperty(window, '__rspLine', { value: take, writable: false, configurable: false, enumerable: false });

  // ---- start ----

  const begin = () => {
    on = true;
    tell(true);
    if (live > 0) send({ t: 'sock', open: true });
    setInterval(() => tell(false), LOOK);
    // Leaving or reloading: RSP hears it as signed out until the next page says otherwise.
    window.addEventListener('pagehide', () => {
      send({ t: 'sock', open: false });
      send({ t: 'who', signed_in: false, team: '', user: '' });
    });
  };
  try {
    navigator.locks.request('rsp-line', { ifAvailable: true }, (lock) => {
      if (!lock) return undefined;
      begin();
      return new Promise(() => {});
    }).catch(() => { if (!on) begin(); });
  } catch (e) {
    begin();
  }
})();
