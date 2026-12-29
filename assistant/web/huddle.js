'use strict';
/** Huddles: Slack's calls, joined here with amazon-chime-sdk-js. The computer only gets the meeting from Slack; sound and
 * picture run in this page. Nothing starts a call but the owner's click. */
window.huddleView = (x) => {
  const { el } = x;
  const SUM = '{{chime}}';
  const H = { rooms: new Map(), known: [], call: null, ringing: null, last: null, dev: { mic: localStorage.getItem('hd-mic') || '', spk: localStorage.getItem('hd-spk') || '' } };
  const ask = async (v) => {
    const r = await x.call('slack', v, 30000);
    if (r.no) throw new Error(r.no);
    return r;
  };
  const name = (id) => (id && id === x.me() ? 'Bạn' : x.name(id));
  const userOf = (ext) => String(ext || '').replace(/#content$/, '').split('-').pop();
  const two = (n) => String(n).padStart(2, '0');
  const long = (ms) => { const s = Math.max(0, Math.floor(ms / 1000)); return (s >= 3600 ? Math.floor(s / 3600) + ':' : '') + two(Math.floor(s / 60) % 60) + ':' + two(s % 60); };
  const caller = (chat) => { const c = x.chat(chat), r = H.rooms.get(chat); return c?.kind === 'dm' ? x.name(c.user) : r?.who?.[0] ? x.name(r.who[0]) : c?.name || 'Ai đó'; };
  const where = (chat) => { const c = x.chat(chat); return !c ? 'huddle' : c.kind === 'dm' ? c.name : (c.kind === 'channel' ? '#' : '') + c.name; };

  // ---- icons, drawn here: the page loads no files ----
  const ICON = {
    head: 'M4 15v-3a8 8 0 0 1 16 0v3|M4 15h3v5H5a1 1 0 0 1-1-1z|M20 15h-3v5h2a1 1 0 0 0 1-1z',
    mic: 'M12 3a3 3 0 0 0-3 3v6a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3z|M5 11a7 7 0 0 0 14 0|M12 18v3',
    off: 'M12 3a3 3 0 0 0-3 3v6a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3z|M5 11a7 7 0 0 0 14 0|M12 18v3|M3 3l18 18',
    screen: 'M3 5h18v12H3z|M8 21h8|M12 17v4',
    set: 'M4 7h9|M17 7h3|M15 5v4|M4 17h3|M11 17h9|M9 15v4',
    end: 'M3 14c5-5 13-5 18 0l-2 3-4-1v-2.5a9 9 0 0 0-6 0V16l-4 1z',
  };
  function glyph(d) {
    const ns = 'http://www.w3.org/2000/svg', s = document.createElementNS(ns, 'svg');
    for (const [k, v] of [['viewBox', '0 0 24 24'], ['width', '18'], ['height', '18'], ['fill', 'none'], ['stroke', 'currentColor'], ['stroke-width', '2'], ['stroke-linecap', 'round'], ['stroke-linejoin', 'round'], ['aria-hidden', 'true'], ['focusable', 'false']]) s.setAttribute(k, v);
    for (const p of d.split('|')) { const e = document.createElementNS(ns, 'path'); e.setAttribute('d', p); s.append(e); }
    return s;
  }

  // ---- what the computer says about calls ----
  async function load(chats) {
    if (chats) H.known = chats;
    try {
      const r = await ask({ what: 'huddle_state', chats: H.known });
      H.rooms = new Map(r.items.map((n) => [n.chat, n]));
      for (const n of r.items) rang(n);
      if (H.ringing && !H.rooms.get(H.ringing)?.ring) quiet();
    } catch { /* the next news brings it */ }
    paint(); x.draw();
  }
  function take(v) {
    if (!v) return;
    if (v.again) { load(); return; }
    let any = false;
    for (const n of v.news) {
      if (n.type !== 'huddle') continue;
      any = true;
      if (n.on) H.rooms.set(n.chat, n); else H.rooms.delete(n.chat);
      rang(n);
      if (H.call?.chat === n.chat && H.call.state === 'in' && !n.on && !H.call.people.size) H.call.note = 'Mọi người đã rời cuộc gọi.';
    }
    if (any) { paint(); x.draw(); }
  }
  function rang(n) {
    if (n.ring && H.call?.chat !== n.chat && H.ringing !== n.chat) ring(n.chat);
    else if (!n.ring && H.ringing === n.chat) quiet();
  }

  // ---- an incoming call ----
  let tone = null;
  function ring(chat) {
    // Beside Slack's own page, Slack rings itself.
    if (x.panel) return;
    H.ringing = chat;
    toneOn();
    if (window.RSP?.told && !(document.hasFocus() && !document.hidden)) window.RSP.told({ slack: true, title: 'Huddle', body: caller(chat) + ' đang gọi bạn', to: 'slack/' + encodeURIComponent(chat) });
    else if (!window.RSP?.told && document.hidden && window.Notification?.permission === 'granted') try { new Notification('Huddle', { body: caller(chat) + ' đang gọi bạn', tag: 'huddle' }); } catch { /* not on every phone */ }
    paintIn();
  }
  function quiet() { H.ringing = null; toneOff(); paintIn(); }
  /** Two soft falling notes and a pause, every three seconds, as slaq rings. */
  function toneOn() {
    if (tone) return;
    const A = window.AudioContext || window.webkitAudioContext;
    if (!A) return;
    const ctx = new A();
    const once = () => {
      const t0 = ctx.currentTime + 0.05;
      for (const [at, len, f] of [[0, 0.42, 659.25], [0.45, 0.6, 523.25]]) for (const [k, loud] of [[1, 1], [2, 0.3]]) {
        const o = ctx.createOscillator(), g = ctx.createGain();
        o.frequency.value = f * k;
        g.gain.setValueAtTime(0, t0 + at);
        g.gain.linearRampToValueAtTime(0.17 * loud, t0 + at + 0.01);
        g.gain.exponentialRampToValueAtTime(0.0001, t0 + at + len);
        o.connect(g).connect(ctx.destination);
        o.start(t0 + at); o.stop(t0 + at + len + 0.05);
      }
    };
    ctx.resume().catch(() => {});
    once();
    // A missed call stops ringing on its own, and stays in the chat to join.
    tone = { ctx, every: setInterval(once, 3000), end: setTimeout(() => quiet(), 45000) };
  }
  function toneOff() {
    if (!tone) return;
    clearInterval(tone.every); clearTimeout(tone.end);
    tone.ctx.close().catch(() => {});
    tone = null;
  }
  const inc = el('section.hd-in', { role: 'alertdialog', 'aria-label': 'Cuộc gọi đến', hidden: true });
  function paintIn() {
    const chat = H.ringing;
    inc.hidden = !chat;
    if (!chat) return inc.replaceChildren();
    const c = x.chat(chat);
    inc.replaceChildren(el('div.hd-pulse', null, glyph(ICON.head)), el('div', null, el('b', null, caller(chat) + ' đang gọi bạn'), el('p', null, c && c.kind !== 'dm' ? 'Huddle ở ' + where(chat) : 'Huddle')),
      el('div.row', null, el('button.btn.go', { onclick: () => enter(chat, false) }, 'Trả lời'), el('button.btn', { onclick: () => { quiet(); ask({ what: 'huddle_decline', chat }).catch(() => {}); } }, 'Bỏ qua')));
  }

  // ---- the SDK, loaded only when a call starts ----
  let sdk = null;
  const load_sdk = () => sdk ||= new Promise((ok, no) => {
    if (window.ChimeSDK) return ok(window.ChimeSDK);
    const s = document.createElement('script');
    s.src = 'chime.js';
    if (SUM.startsWith('sha')) s.integrity = SUM;
    s.onload = () => (window.ChimeSDK ? ok(window.ChimeSDK) : no(new Error('phần gọi điện không chạy được')));
    s.onerror = () => { sdk = null; s.remove(); no(new Error('không tải được phần gọi điện')); };
    document.head.append(s);
  });
  /** The SDK's own words, without the join token in them, and only when something went wrong. */
  function logger(S, token) {
    const clean = (m) => (token ? String(m).split(token).join('…') : String(m));
    return { info() {}, debug() {}, warn: (m) => console.warn('[huddle]', clean(m)), error: (m) => console.error('[huddle]', clean(m)), setLogLevel() {}, getLogLevel: () => S.LogLevel.WARN };
  }

  // ---- a call ----
  const sound = el('audio', { autoplay: true, hidden: true });
  const view = el('video', { autoplay: true, muted: true, playsInline: true });
  // One meter in the bar, one beside the device list.
  const level = el('i'), level2 = el('i');
  const live = (c, g) => H.call === c && c.gen === g;

  async function enter(chat, start) {
    if (H.call?.chat === chat) return;
    if (H.call && !await x.sure('Rời cuộc gọi đang nghe?', 'Bạn đang ở huddle ' + where(H.call.chat) + '. Vào cuộc này thì rời cuộc kia.', 'Rời và vào')) return;
    if (H.call) await leave();
    if (H.ringing === chat) quiet();
    if (!navigator.mediaDevices?.getUserMedia) return x.toast('Trang này chưa dùng được micro. Mở bằng link https của trợ lý hoặc trên chính máy tính.');
    const c = H.call = { chat, start, state: 'joining', at: 0, gen: 0, muted: false, mic: '', note: '', people: new Map(), mine: false, screen: null, tries: 0 };
    H.last = null;
    paint(); x.draw();
    try { await join(c, await load_sdk()); }
    catch (e) { if (H.call === c) end(c, 'Chưa vào được cuộc gọi: ' + (/^(closed|Failed|signal)/.test(e.message) ? 'mất nối với máy tính' : e.message)); }
  }

  async function join(c, S) {
    const g = ++c.gen;
    const r = await ask({ what: c.start && !c.tries ? 'huddle_start' : 'huddle_join', chat: c.chat });
    if (!live(c, g)) return;
    const token = r.attendee.JoinToken || r.attendee.joinToken, log = logger(S, token);
    const devices = new S.DefaultDeviceController(log, { enableWebAudio: false });
    const session = new S.DefaultMeetingSession(new S.MeetingSessionConfiguration(r.meeting, r.attendee), log, devices);
    const av = session.audioVideo;
    Object.assign(c, { S, av, devices, self: r.attendee.AttendeeId || r.attendee.attendeeId });
    av.addObserver({
      audioVideoDidStartConnecting: (again) => { if (live(c, g)) { c.state = again ? 'again' : 'joining'; paint(); } },
      audioVideoDidStart: () => {
        if (!live(c, g)) return;
        Object.assign(c, { state: 'in', tries: 0, note: '' });
        c.at ||= Date.now();
        paint(); x.draw();
      },
      audioVideoDidStop: (s) => stopped(c, g, s),
      connectionDidBecomePoor: () => { if (live(c, g)) { c.poor = true; paint(); } },
      connectionDidBecomeGood: () => { if (live(c, g)) { c.poor = false; paint(); } },
      videoTileDidUpdate: (t) => tile(c, g, t),
      videoTileWasRemoved: (id) => { if (live(c, g) && c.screen?.tile === id) unshow(c); },
    });
    av.addContentShareObserver({
      contentShareDidStart: () => { if (live(c, g)) { c.mine = true; paint(); } },
      contentShareDidStop: () => { if (live(c, g)) { c.mine = false; paint(); } },
    });
    av.realtimeSubscribeToMuteAndUnmuteLocalAudio((m) => { if (live(c, g)) { c.muted = m; paint(); } });
    av.realtimeSubscribeToAttendeeIdPresence((id, here, ext) => {
      if (!live(c, g) || id.endsWith('#content')) return;
      if (!here) { c.people.delete(id); paint(); return; }
      if (c.people.has(id)) return;
      const p = { user: userOf(ext), vol: 0, muted: false };
      c.people.set(id, p);
      av.realtimeSubscribeToVolumeIndicator(id, (_, vol, muted) => {
        if (vol != null) p.vol = vol;
        if (muted != null) p.muted = muted;
        soon();
      });
      paint();
    });
    devices.addDeviceChangeObserver({
      audioInputsChanged: () => { if (live(c, g) && c.devs) devs(c); },
      audioOutputsChanged: () => { if (live(c, g) && c.devs) devs(c); },
      audioInputStreamEnded: () => { if (live(c, g)) { c.mic = 'Micro vừa bị rút ra. Cắm lại hoặc chọn micro khác trong Thiết bị.'; paint(); } },
    });
    await av.bindAudioElement(sound);
    await mic(c);
    if (H.dev.spk) await av.chooseAudioOutput(H.dev.spk).catch(() => { H.dev.spk = ''; localStorage.removeItem('hd-spk'); });
    if (!live(c, g)) return;
    av.start();
  }

  /** As Slack does, the microphone is on from the start; what it is doing is always shown. */
  async function mic(c) {
    const want = { echoCancellation: true, noiseSuppression: true, autoGainControl: true };
    if (H.dev.mic) want.deviceId = { exact: H.dev.mic };
    try {
      await c.av.startAudioInput(want);
      c.mic = '';
    } catch (e) {
      const why = `${e?.name} ${e?.message} ${e?.cause?.name || ''}`;
      if (H.dev.mic && /NotFound|Overconstrained/i.test(why)) { H.dev.mic = ''; localStorage.removeItem('hd-mic'); return mic(c); }
      c.mic = /Permission|NotAllowed|Security/i.test(why) ? 'Micro đang bị chặn nên mọi người chưa nghe được bạn. Mở Cài đặt Windows > Quyền riêng tư > Micro, cho phép dùng micro, rồi bấm Thử lại micro.'
        : /NotFound|Overconstrained/i.test(why) ? 'Không thấy micro nào nên bạn đang chỉ nghe. Cắm micro hoặc tai nghe rồi bấm Thử lại micro.'
        : /NotReadable|TrackStart|Abort/i.test(why) ? 'Micro đang bị app khác giữ. Tắt app đó rồi bấm Thử lại micro.'
        : 'Chưa mở được micro (' + (e?.message || e?.name || 'lỗi lạ') + '). Bấm Thử lại micro.';
    }
    if (c.mic) c.av.realtimeMuteLocalAudio();
    else if (c.muted) c.av.realtimeMuteLocalAudio();
    meter(c);
    paint();
  }
  function meter(c) {
    unmeter(c);
    level.style.width = level2.style.width = '0';
    if (c.mic) return;
    const a = c.devices.createAnalyserNodeForAudioInput?.();
    if (!a) return;
    const buf = new Uint8Array(a.fftSize);
    c.meter = { a, every: setInterval(() => {
      a.getByteTimeDomainData(buf);
      let sum = 0;
      for (const v of buf) sum += ((v - 128) / 128) ** 2;
      level.style.width = level2.style.width = Math.round(Math.min(1, Math.sqrt(sum / buf.length) * 5) * 100) + '%';
    }, 100) };
  }
  function unmeter(c) {
    if (!c.meter) return;
    clearInterval(c.meter.every);
    try { c.meter.a.removeOriginalInputs?.(); c.meter.a.disconnect(); } catch { /* already gone */ }
    c.meter = null;
  }
  function hush() {
    const c = H.call;
    if (!c?.av) return;
    if (c.mic) return x.toast(c.mic);
    if (c.muted) { if (!c.av.realtimeUnmuteLocalAudio()) x.toast('Chưa bật được micro'); }
    else c.av.realtimeMuteLocalAudio();
  }

  function stopped(c, g, s) {
    if (!live(c, g)) return;
    const S = c.S, code = s?.statusCode?.(), C = S.MeetingSessionStatusCode;
    if (code === C.Left) return end(c, '');
    const over = { [C.MeetingEnded]: 'Cuộc gọi đã kết thúc.', [C.AudioCallEnded]: 'Cuộc gọi đã kết thúc.', [C.AudioJoinedFromAnotherDevice]: 'Bạn vừa vào cuộc gọi này từ máy khác, ở đây đã rời.', [C.AudioCallAtCapacity]: 'Cuộc gọi đã đủ người.', [C.AudioAuthenticationRejected]: 'Slack không cho vào cuộc gọi này nữa.' }[code];
    if (over) return end(c, over);
    // Anything else is the line: a fresh way in from Slack, a few times.
    if (c.tries >= 3) return end(c, 'Mất nối cuộc gọi.', true);
    c.tries++;
    // What the old try still says is not heard any more.
    c.gen++;
    Object.assign(c, { state: 'again', note: navigator.onLine ? 'Mất nối, đang nối lại…' : 'Máy đang mất mạng, có mạng là nối lại…' });
    drop(c);
    paint();
    setTimeout(async () => {
      if (H.call !== c) return;
      try { await join(c, S); } catch (e) { if (H.call === c) stopped(c, c.gen, null); }
    }, 1500 * c.tries);
  }
  /** Lets go of everything of one try. */
  function drop(c) {
    unmeter(c);
    const av = c.av;
    c.av = null;
    if (!av) return;
    try { if (c.mine) av.stopContentShare(); } catch { /* gone */ }
    try { av.stop(); } catch { /* gone */ }
    av.stopAudioInput?.().catch(() => {});
    try { av.unbindAudioElement(); } catch { /* gone */ }
    c.mine = false;
    unshow(c);
  }
  function end(c, note, again) {
    if (H.call !== c) return;
    c.gen++;
    drop(c);
    clearInterval(c.tick);
    H.call = null;
    ask({ what: 'huddle_leave', chat: c.chat }).catch(() => {});
    H.last = note ? { chat: c.chat, note, again } : null;
    if (H.last && !again) setTimeout(() => { if (H.last?.note === note) { H.last = null; paint(); } }, 8000);
    paint(); x.draw();
  }
  async function leave() { if (H.call) end(H.call, ''); }

  // ---- screens ----
  async function share(c) {
    if (!c.av) return;
    if (c.mine) { c.av.stopContentShare(); return; }
    try { await c.av.startContentShareFromScreenCapture(undefined, 15); }
    catch (e) { if (!/NotAllowed|Permission|Abort/i.test(`${e?.name} ${e?.message}`)) x.toast('Chưa chia sẻ được màn hình: ' + (e?.message || e?.name)); }
  }
  function tile(c, g, t) {
    if (!live(c, g) || !t.isContent || t.localTile || !t.boundAttendeeId || t.boundAttendeeId === c.self + '#content') return;
    if (c.screen?.tile === t.tileId) return;
    c.screen = { tile: t.tileId, user: userOf(t.boundExternalUserId || t.boundAttendeeId), shut: false };
    c.av.bindVideoElement(t.tileId, view);
    paint();
  }
  function unshow(c) {
    if (!c.screen) return;
    try { c.av?.unbindVideoElement(c.screen.tile); } catch { /* gone */ }
    if (document.pictureInPictureElement === view) document.exitPictureInPicture().catch(() => {});
    c.screen = null;
    paint();
  }
  async function apart() {
    if (!document.pictureInPictureEnabled) return x.toast('Ở đây chưa mở được cửa sổ riêng, bạn kéo góc khung để phóng to');
    try { if (document.pictureInPictureElement === view) await document.exitPictureInPicture(); else await view.requestPictureInPicture(); }
    catch { x.toast('Chưa mở được cửa sổ riêng'); }
  }
  const scr = el('section.hd-scr', { hidden: true, 'aria-label': 'Màn hình được chia sẻ' });

  // ---- the devices ----
  const box = el('div.hd-devs', { hidden: true });
  async function devs(c) {
    c.devs = true;
    let ins = [], outs = [];
    try { [ins, outs] = await Promise.all([c.av.listAudioInputDevices(), c.av.listAudioOutputDevices()]); } catch { /* lists stay empty */ }
    const pick = (label, list, now, on) => el('label.field', null, el('span', null, label), el('select', { onchange: (e) => on(e.target.value) },
      el('option', { value: '', selected: !now }, 'Mặc định của Windows'), list.filter((d) => d.deviceId && d.deviceId !== 'default').map((d, i) => el('option', { value: d.deviceId, selected: d.deviceId === now }, d.label || label + ' ' + (i + 1)))));
    box.replaceChildren(el('div.head', null, el('b', null, 'Thiết bị'), el('button.btn', { 'aria-label': 'Đóng', onclick: () => { c.devs = false; box.hidden = true; } }, '✕')),
      pick('Micro', ins, H.dev.mic, async (id) => { H.dev.mic = id; if (id) localStorage.setItem('hd-mic', id); else localStorage.removeItem('hd-mic'); await mic(c); }),
      el('div.hd-level', { title: 'Tiếng micro đang thu' }, level2),
      el('p.lab', null, 'Lọc ồn và khử tiếng vọng đang bật.'),
      outs.length ? pick('Loa', outs, H.dev.spk, async (id) => {
        try { await c.av.chooseAudioOutput(id || null); H.dev.spk = id; if (id) localStorage.setItem('hd-spk', id); else localStorage.removeItem('hd-spk'); }
        catch { x.toast('Ở đây chưa đổi được loa, tiếng ra loa mặc định'); }
      }) : el('p.lab', null, 'Tiếng ra loa mặc định của Windows.'));
    box.hidden = false;
  }

  // ---- drawing. Everything here lives outside the page's own drawing, so a redraw never cuts the sound ----
  const bar = el('section.hd-bar', { hidden: true, role: 'region', 'aria-label': 'Huddle' });
  const clock = el('span.hd-time');
  const crowd = el('div.hd-people');
  let due = 0;
  const soon = () => { due ||= requestAnimationFrame(() => { due = 0; people(); }); };
  function people() {
    const c = H.call;
    if (!c) return crowd.replaceChildren();
    const all = [...c.people.entries()].sort((a, b) => (a[0] === c.self) - (b[0] === c.self));
    crowd.replaceChildren(...all.map(([id, p]) => {
      const me = id === c.self, off = me ? c.muted || !!c.mic : p.muted, talk = !off && p.vol > 0.08;
      return el('span.hd-who' + (talk ? '.talk' : '') + (off ? '.mute' : ''), { title: name(p.user) + (off ? ' · đang tắt micro' : talk ? ' · đang nói' : '') }, me ? 'Bạn' : name(p.user), off ? glyph(ICON.off) : null);
    }));
    if (!all.length && c.state === 'in') crowd.append(el('span.lab', null, 'Chỉ có bạn. Mọi người trong chat thấy huddle đang mở.'));
  }
  function paint() {
    const c = H.call, l = H.last;
    clearInterval(paint.tick);
    if (!c && !l) { bar.hidden = true; scr.hidden = true; box.hidden = true; return; }
    bar.hidden = false;
    if (!c) {
      bar.className = 'hd-bar ended';
      bar.replaceChildren(el('p', { role: 'status' }, l.note), el('div.row', null, l.again ? el('button.btn.go', { onclick: () => enter(l.chat, false) }, 'Vào lại') : null, el('button.btn', { onclick: () => { H.last = null; paint(); } }, 'Đóng')));
      scr.hidden = true; box.hidden = true;
      return;
    }
    const muted = c.muted || !!c.mic;
    const state = c.state === 'joining' ? 'Đang vào…' : c.state === 'again' ? 'Đang nối lại…' : c.poor ? 'Mạng yếu' : '';
    const tick = () => { clock.textContent = c.at ? long(Date.now() - c.at) : ''; };
    tick();
    paint.tick = setInterval(tick, 1000);
    bar.className = 'hd-bar' + (c.state === 'in' ? '' : ' wait') + (muted ? ' muted' : '');
    const btn = (cls, label, d, on, more) => el('button.hd-act' + cls, { type: 'button', title: label, 'aria-label': label, onclick: on }, glyph(d), more);
    bar.replaceChildren(
      el('div.hd-top', null, el('span.hd-dot'), el('button.link', { onclick: () => x.go(c.chat), title: 'Mở chat này' }, el('b', null, where(c.chat))), clock, state ? el('span.hd-state', { role: 'status' }, state) : null),
      crowd,
      c.note || c.mic ? el('p.hd-note', { role: 'alert' }, c.mic || c.note, c.mic ? el('button.link', { onclick: () => c.av && mic(c) }, 'Thử lại micro') : null) : null,
      el('div.hd-acts', null,
        el('button.hd-mic' + (muted ? '.off' : ''), { type: 'button', 'aria-pressed': String(!muted), title: (muted ? 'Bật micro' : 'Tắt micro') + ' (Ctrl+Shift+Space)', onclick: hush },
          glyph(muted ? ICON.off : ICON.mic), el('span', null, c.mic ? 'Không có micro' : muted ? 'Micro đang tắt' : 'Micro đang bật'), muted ? null : el('span.hd-level', null, level)),
        btn('', 'Thiết bị', ICON.set, () => { if (!box.hidden) { box.hidden = true; c.devs = false; } else if (c.av) devs(c); }),
        btn(c.mine ? '.on' : '', c.mine ? 'Dừng chia sẻ màn hình' : 'Chia sẻ màn hình', ICON.screen, () => share(c), c.mine ? el('span', null, 'Đang chia sẻ') : null),
        c.screen?.shut ? el('button.btn', { onclick: () => { c.screen.shut = false; paint(); } }, 'Xem màn hình') : null,
        btn('.end', 'Rời cuộc gọi', ICON.end, leave, el('span', null, 'Rời'))));
    people();
    const shown = !!c.screen && !c.screen.shut;
    scr.hidden = !shown;
    if (shown) scr.replaceChildren(el('div.head', null, el('b', null, name(c.screen.user) + ' đang chia sẻ màn hình'),
      el('div.row', null, el('button.btn', { onclick: apart }, 'Cửa sổ riêng'), el('button.btn', { onclick: () => scr.requestFullscreen?.().catch(() => {}) }, 'Toàn màn hình'), el('button.btn', { 'aria-label': 'Ẩn', onclick: () => { c.screen.shut = true; paint(); } }, 'Ẩn'))), view);
  }

  /** The headphones beside a chat's name: who is in, and a click to start or join. */
  function button(chat) {
    const r = H.rooms.get(chat), inside = H.call?.chat === chat, who = (r?.who || []).filter((u) => u !== x.me());
    const names = who.map(x.name), n = names.length;
    const label = inside ? 'Bạn đang ở huddle này' : n ? `Huddle đang mở: ${names.join(', ')}. Bấm để vào` : 'Bắt đầu huddle';
    return el('button.btn.hd-btn' + (inside ? '.in' : n ? '.on' : ''), { type: 'button', title: label, 'aria-label': label, onclick: () => (inside ? bar.querySelector('.hd-mic')?.focus() : enter(chat, !n)) },
      glyph(ICON.head), inside ? el('span', null, 'Đang gọi') : n ? el('span', null, (n > 2 ? names.slice(0, 2).join(', ') + ' +' + (n - 2) : names.join(', '))) : null);
  }

  // ---- keys, and leaving with the page ----
  document.addEventListener('keydown', (e) => {
    if (H.call && e.ctrlKey && e.shiftKey && !e.altKey && e.code === 'Space') { e.preventDefault(); hush(); }
  });
  addEventListener('online', () => { if (H.call?.state === 'again') { H.call.note = 'Có mạng lại, đang nối…'; paint(); } });
  addEventListener('offline', () => { if (H.call) { H.call.note = 'Máy đang mất mạng.'; paint(); } });
  addEventListener('pagehide', () => {
    const c = H.call;
    if (!c) return;
    H.call = null;
    try { c.av?.stop(); } catch { /* the page is going anyway */ }
  });
  // The app's window may hang up when it goes away.
  window.rspHangUp = () => leave();

  const all = el('div.hd', null, scr, bar, box, sound);
  return { button, bar: () => all, incoming: () => inc, load, take, leave };
};
