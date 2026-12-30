/** PowerPoint (.pptx) drawn as HTML and SVG, with no library: slides with their layouts and masters, text, pictures, tables, charts.
 * view.js loads this only when such a file comes and hands it its own helpers in one object (kit).
 * Every text goes in as a text node; links are plain <a href> that view.js passes up and never follows. */
(() => {
  const EMU = 9525;
  const R_NS = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships';
  const SVG = 'http://www.w3.org/2000/svg';
  let K = null;

  // ---- xml, read by local names: files written by different programs use different prefixes ----
  const kids = (e, name) => { const out = []; if (e) for (let c = e.firstElementChild; c; c = c.nextElementSibling) if (!name || c.localName === name) out.push(c); return out; };
  const kid = (e, name) => { if (e) for (let c = e.firstElementChild; c; c = c.nextElementSibling) if (c.localName === name) return c; return null; };
  const sub = (e, path) => { for (const n of path.split('/')) { e = kid(e, n); if (!e) return null; } return e; };
  const deep = (e, name) => e ? [...e.getElementsByTagNameNS('*', name)] : [];
  const attr = (e, n) => e?.getAttribute(n) ?? null;
  const int = (e, n, d) => { const v = e?.getAttribute(n); if (v == null || v === '') return d; const x = Number(v); return Number.isFinite(x) ? x : d; };
  const on = (e, n, d) => { const v = e?.getAttribute(n); return v == null ? d : v === '1' || v === 'true' || v === 'on'; };
  const rid = (e, n) => e ? (e.getAttributeNS(R_NS, n) || e.getAttribute('r:' + n)) : null;
  const ext = (name) => (/\.([a-z0-9]{1,8})$/i.exec(name || '')?.[1] || '').toLowerCase();
  const f2 = (v) => (Math.round(v * 100) / 100).toString();
  let uidN = 0;
  const uid = () => 'pp' + (++uidN);
  const sv = (tag, a, ...ch) => {
    const e = document.createElementNS(SVG, tag);
    for (const [k, v] of Object.entries(a || {})) if (v != null) e.setAttribute(k, String(v));
    e.append(...ch.filter((x) => x != null && x !== ''));
    return e;
  };
  /** A grey box that says what could not be drawn. */
  const note = (host, label, lines) => host.append(K.el('div.pnp', null, K.el('b', null, label), (lines || []).slice(0, 12).map((t) => K.el('div', null, t))));

  // ---- the zip: a part is unpacked only when a slide asks for it; xml and pictures are kept once unpacked ----
  const MIME = { png: 'image/png', jpg: 'image/jpeg', jpeg: 'image/jpeg', jpe: 'image/jpeg', jfif: 'image/jpeg', gif: 'image/gif', bmp: 'image/bmp', webp: 'image/webp', svg: 'image/svg+xml', ico: 'image/x-icon', avif: 'image/avif' };
  function joinPath(dir, t) {
    try { t = decodeURIComponent(t); } catch { /* left as written */ }
    const parts = (t.startsWith('/') ? t.slice(1) : dir + t).split('/'), out = [];
    for (const p of parts) { if (p === '..') out.pop(); else if (p !== '.' && p !== '') out.push(p); }
    return out.join('/');
  }
  function zipReader(b, z) {
    const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
    const files = new Map();
    for (const f of z.items) if (!f.dir) files.set(f.name.replace(/^\/+/, '').toLowerCase(), f);
    const xmls = new Map(), pics = new Map(), relMaps = new Map();
    async function bytes(name) {
      const f = files.get(String(name).toLowerCase());
      if (!f || f.locked || f.at + 30 > b.length || v.getUint32(f.at, true) !== 0x04034b50) return null;
      const from = f.at + 30 + v.getUint16(f.at + 26, true) + v.getUint16(f.at + 28, true);
      const raw = b.subarray(from, from + f.csize);
      if (f.method === 0) return raw;
      if (f.method !== 8) return null;
      // inflateCheck has already counted every part, so this one is known to stay within its size.
      return new Uint8Array(await new Response(new Blob([raw]).stream().pipeThrough(new DecompressionStream('deflate-raw'))).arrayBuffer());
    }
    function xml(name) {
      if (!name) return Promise.resolve(null);
      const k = name.toLowerCase();
      if (!xmls.has(k)) xmls.set(k, bytes(name).then((u) => {
        if (!u) return null;
        const s = new TextDecoder().decode(u);
        // Office never writes a DOCTYPE; one here could only be there to blow up the parser with entities.
        if (/<!DOCTYPE/i.test(s.slice(0, 4096))) return null;
        const d = new DOMParser().parseFromString(s, 'application/xml');
        return d.getElementsByTagName('parsererror').length ? null : d.documentElement;
      }).catch(() => null));
      return xmls.get(k);
    }
    function pic(name) {
      const k = name.toLowerCase();
      if (!pics.has(k)) pics.set(k, bytes(name).then((u) => u && K.blobUrl(u, MIME[ext(name)])).catch(() => null));
      return pics.get(k);
    }
    /** The relations of a part: id → { type (last word), target (full part name, or the address when external) }. */
    function rels(part) {
      const k = part.toLowerCase();
      if (!relMaps.has(k)) {
        const i = part.lastIndexOf('/'), dir = part.slice(0, i + 1), base = part.slice(i + 1);
        relMaps.set(k, xml(`${dir}_rels/${base}.rels`).then((root) => {
          const map = new Map();
          for (const r of kids(root, 'Relationship')) {
            const external = attr(r, 'TargetMode') === 'External', t = attr(r, 'Target') || '';
            map.set(attr(r, 'Id'), { type: (attr(r, 'Type') || '').split('/').pop(), target: external ? t : joinPath(dir, t), external });
          }
          return map;
        }));
      }
      return relMaps.get(k);
    }
    const has = (name) => files.has(String(name).toLowerCase());
    return { xml, pic, rels, has };
  }
  const relOfType = (map, type) => { for (const r of map.values()) if (r.type === type && !r.external) return r.target; return null; };


  // ---- theme: colours, fonts and the fill and line styles that shapes point to ----
  const OFFICE = { dk1: '000000', lt1: 'FFFFFF', dk2: '44546A', lt2: 'E7E6E6', accent1: '4472C4', accent2: 'ED7D31', accent3: 'A5A5A5', accent4: 'FFC000', accent5: '5B9BD5', accent6: '70AD47', hlink: '0563C1', folHlink: '954F72' };
  const MAP0 = { bg1: 'lt1', tx1: 'dk1', bg2: 'lt2', tx2: 'dk2', accent1: 'accent1', accent2: 'accent2', accent3: 'accent3', accent4: 'accent4', accent5: 'accent5', accent6: 'accent6', hlink: 'hlink', folHlink: 'folHlink' };
  function readTheme(root) {
    const t = { colors: { ...OFFICE }, major: '', minor: '', fills: [], lines: [], bgFills: [] };
    if (!root) return t;
    for (const c of kids(sub(root, 'themeElements/clrScheme'))) {
      const x = kids(c)[0];
      const hex = x?.localName === 'sysClr' ? attr(x, 'lastClr') || (attr(x, 'val') === 'window' ? 'FFFFFF' : '000000') : attr(x, 'val');
      if (hex && /^[0-9a-f]{6}$/i.test(hex)) t.colors[c.localName] = hex;
    }
    const fs = sub(root, 'themeElements/fontScheme');
    t.major = attr(sub(fs, 'majorFont/latin'), 'typeface') || '';
    t.minor = attr(sub(fs, 'minorFont/latin'), 'typeface') || '';
    const fm = sub(root, 'themeElements/fmtScheme');
    t.fills = kids(kid(fm, 'fillStyleLst')); t.lines = kids(kid(fm, 'lnStyleLst')); t.bgFills = kids(kid(fm, 'bgFillStyleLst'));
    return t;
  }
  /** A colour map (bg1 → lt1 …) laid over another, as masters, layouts and slides say. */
  function readMap(e, base) {
    const m = { ...(base || MAP0) };
    if (e) for (const k of Object.keys(MAP0)) { const v = attr(e, k); if (v) m[k] = v; }
    return m;
  }

  // ---- colours: [r, g, b, a], each 0..1 ----
  const PRST = { black: '000000', white: 'FFFFFF', red: 'FF0000', green: '008000', lime: '00FF00', blue: '0000FF', yellow: 'FFFF00', cyan: '00FFFF', aqua: '00FFFF', magenta: 'FF00FF', fuchsia: 'FF00FF',
    gray: '808080', grey: '808080', darkGray: 'A9A9A9', dkGray: 'A9A9A9', lightGray: 'D3D3D3', ltGray: 'D3D3D3', silver: 'C0C0C0', orange: 'FFA500', purple: '800080', navy: '000080', maroon: '800000',
    olive: '808000', teal: '008080', brown: 'A52A2A', pink: 'FFC0CB', gold: 'FFD700', darkBlue: '00008B', dkBlue: '00008B', darkRed: '8B0000', dkRed: '8B0000', darkGreen: '006400', dkGreen: '006400', indigo: '4B0082', violet: 'EE82EE' };
  const COLOR_TAGS = new Set(['srgbClr', 'schemeClr', 'sysClr', 'prstClr', 'scrgbClr', 'hslClr']);
  const hex = (h) => { const n = parseInt(/^[0-9a-f]{6}$/i.test(h || '') ? h : '000000', 16); return [(n >> 16 & 255) / 255, (n >> 8 & 255) / 255, (n & 255) / 255]; };
  const toLin = (v) => v <= 0.04045 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4);
  const toS = (v) => { v = Math.max(0, Math.min(1, v)); return v <= 0.0031308 ? v * 12.92 : 1.055 * Math.pow(v, 1 / 2.4) - 0.055; };
  function toHsl([r, g, b]) {
    const mx = Math.max(r, g, b), mn = Math.min(r, g, b), l = (mx + mn) / 2, d = mx - mn;
    if (!d) return [0, 0, l];
    const s = l > 0.5 ? d / (2 - mx - mn) : d / (mx + mn);
    const h = mx === r ? ((g - b) / d + (g < b ? 6 : 0)) : mx === g ? (b - r) / d + 2 : (r - g) / d + 4;
    return [h / 6, s, l];
  }
  function fromHsl(h, s, l) {
    if (!s) return [l, l, l];
    const q = l < 0.5 ? l * (1 + s) : l + s - l * s, p = 2 * l - q;
    const f = (t) => { t = (t % 1 + 1) % 1; return t < 1 / 6 ? p + (q - p) * 6 * t : t < 1 / 2 ? q : t < 2 / 3 ? p + (q - p) * (2 / 3 - t) * 6 : p; };
    return [f(h + 1 / 3), f(h), f(h - 1 / 3)];
  }
  /** The colour in a colour element or in the first colour child of e (a fill, a reference); null when none. */
  function colorIn(e, ctx) {
    if (!e) return null;
    const c = COLOR_TAGS.has(e.localName) ? e : kids(e).find((x) => COLOR_TAGS.has(x.localName));
    if (!c) return null;
    let rgb, a = 1;
    switch (c.localName) {
      case 'srgbClr': rgb = hex(attr(c, 'val')); break;
      case 'sysClr': rgb = hex(attr(c, 'lastClr') || (/window$|Background|Face/i.test(attr(c, 'val') || '') && !/Text/.test(attr(c, 'val')) ? 'FFFFFF' : '000000')); break;
      case 'prstClr': rgb = hex(PRST[attr(c, 'val')] || '000000'); break;
      case 'scrgbClr': rgb = ['r', 'g', 'b'].map((k) => toS(int(c, k, 0) / 1e5)); break;
      case 'hslClr': rgb = fromHsl(int(c, 'hue', 0) / 216e5, int(c, 'sat', 0) / 1e5, int(c, 'lum', 0) / 1e5); break;
      default: {
        const v = attr(c, 'val');
        if (v === 'phClr') { if (!ctx.ph) return null; rgb = ctx.ph.slice(0, 3); a = ctx.ph[3]; break; }
        const name = ctx.map?.[v] || v;
        rgb = hex(ctx.theme.colors[name] || OFFICE[name] || '000000');
      }
    }
    for (const m of kids(c)) {
      const x = int(m, 'val', 0) / 1e5;
      switch (m.localName) {
        case 'alpha': a = x; break;
        case 'alphaMod': a *= x; break;
        case 'alphaOff': a += x; break;
        // Office mixes shade and tint in linear light; done the same here so dark and light variants match.
        case 'shade': rgb = rgb.map((v) => toS(toLin(v) * x)); break;
        case 'tint': rgb = rgb.map((v) => toS(1 - (1 - toLin(v)) * x)); break;
        case 'lumMod': case 'lumOff': case 'satMod': case 'satOff': case 'hueMod': case 'hueOff': {
          const h = toHsl(rgb);
          if (m.localName === 'lumMod') h[2] *= x; else if (m.localName === 'lumOff') h[2] += x;
          else if (m.localName === 'satMod') h[1] *= x; else if (m.localName === 'satOff') h[1] += x;
          else if (m.localName === 'hueMod') h[0] *= x; else h[0] += int(m, 'val', 0) / 216e5;
          rgb = fromHsl(h[0], Math.max(0, Math.min(1, h[1])), Math.max(0, Math.min(1, h[2])));
          break;
        }
        case 'gray': { const g = 0.3 * rgb[0] + 0.59 * rgb[1] + 0.11 * rgb[2]; rgb = [g, g, g]; break; }
        case 'inv': rgb = rgb.map((v) => 1 - v); break;
        case 'comp': { const h = toHsl(rgb); rgb = fromHsl(h[0] + 0.5, h[1], h[2]); break; }
      }
    }
    return [...rgb.map((v) => Math.max(0, Math.min(1, v))), Math.max(0, Math.min(1, a))];
  }
  const css = (c) => c ? `rgba(${Math.round(c[0] * 255)},${Math.round(c[1] * 255)},${Math.round(c[2] * 255)},${f2(c[3] ?? 1)})` : 'transparent';
  const schemeColor = (name, ctx) => [...hex(ctx.theme.colors[ctx.map?.[name] || name] || OFFICE[name] || '000000'), 1];


  // ---- geometry: each shape becomes SVG path data in its own box of w × h px ----
  const adj = (g, name, d) => {
    for (const x of kids(kid(g, 'avLst'), 'gd')) if (attr(x, 'name') === name) { const m = /^val\s+(-?\d+)/.exec(attr(x, 'fmla') || ''); if (m) return Number(m[1]); }
    return d;
  };
  const poly = (pts) => 'M' + pts.map((p) => f2(p[0]) + ' ' + f2(p[1])).join(' L') + ' Z';
  /** An arrow pointing to +x in a box L long and T thick. */
  function arrowPts(L, T, a1, a2) {
    const t = T * a1 / 1e5, y1 = (T - t) / 2, y2 = y1 + t, x = Math.max(0, L - Math.min(L, T) * a2 / 1e5);
    return [[0, y1], [x, y1], [x, 0], [L, T / 2], [x, T], [x, y2], [0, y2]];
  }
  const ALIAS = { flowChartConnector: 'ellipse', flowChartAlternateProcess: 'roundRect', flowChartDecision: 'diamond', flowChartInputOutput: 'parallelogram', pentagon: 'homePlate',
    straightConnector1: 'line', curvedConnector2: 'bentConnector2', bentConnector4: 'bentConnector3', bentConnector5: 'bentConnector3', curvedConnector4: 'curvedConnector3', curvedConnector5: 'curvedConnector3' };
  function prstPath(name, w, h, g) {
    name = ALIAS[name] || name;
    const ss = Math.min(w, h), A = (n, d) => adj(g, n, d);
    switch (name) {
      case 'roundRect': {
        const r = Math.max(0, Math.min(ss * A('adj', 16667) / 1e5, ss / 2));
        return { d: `M${f2(r)} 0 H${f2(w - r)} A${f2(r)} ${f2(r)} 0 0 1 ${f2(w)} ${f2(r)} V${f2(h - r)} A${f2(r)} ${f2(r)} 0 0 1 ${f2(w - r)} ${f2(h)} H${f2(r)} A${f2(r)} ${f2(r)} 0 0 1 0 ${f2(h - r)} V${f2(r)} A${f2(r)} ${f2(r)} 0 0 1 ${f2(r)} 0 Z` };
      }
      case 'ellipse': return { d: `M0 ${f2(h / 2)} A${f2(w / 2)} ${f2(h / 2)} 0 1 1 ${f2(w)} ${f2(h / 2)} A${f2(w / 2)} ${f2(h / 2)} 0 1 1 0 ${f2(h / 2)} Z` };
      case 'triangle': return { d: poly([[w * A('adj', 50000) / 1e5, 0], [w, h], [0, h]]) };
      case 'rtTriangle': return { d: poly([[0, 0], [w, h], [0, h]]) };
      case 'diamond': return { d: poly([[w / 2, 0], [w, h / 2], [w / 2, h], [0, h / 2]]) };
      case 'parallelogram': { const x = Math.min(w, ss * A('adj', 25000) / 1e5); return { d: poly([[x, 0], [w, 0], [w - x, h], [0, h]]) }; }
      case 'trapezoid': { const x = Math.min(w / 2, ss * A('adj', 25000) / 1e5); return { d: poly([[0, h], [x, 0], [w - x, 0], [w, h]]) }; }
      case 'hexagon': { const x = Math.min(w / 2, ss * A('adj', 25000) / 1e5); return { d: poly([[x, 0], [w - x, 0], [w, h / 2], [w - x, h], [x, h], [0, h / 2]]) }; }
      case 'chevron': { const x = Math.min(w, ss * A('adj', 50000) / 1e5); return { d: poly([[0, 0], [w - x, 0], [w, h / 2], [w - x, h], [0, h], [x, h / 2]]) }; }
      case 'homePlate': { const x = Math.min(w, ss * A('adj', 50000) / 1e5); return { d: poly([[0, 0], [w - x, 0], [w, h / 2], [w - x, h], [0, h]]) }; }
      case 'rightArrow': return { d: poly(arrowPts(w, h, A('adj1', 50000), A('adj2', 50000))) };
      case 'leftArrow': return { d: poly(arrowPts(w, h, A('adj1', 50000), A('adj2', 50000)).map(([x, y]) => [w - x, y])) };
      case 'downArrow': return { d: poly(arrowPts(h, w, A('adj1', 50000), A('adj2', 50000)).map(([x, y]) => [y, x])) };
      case 'upArrow': return { d: poly(arrowPts(h, w, A('adj1', 50000), A('adj2', 50000)).map(([x, y]) => [y, h - x])) };
      case 'leftRightArrow': {
        const t = h * A('adj1', 50000) / 1e5, y1 = (h - t) / 2, y2 = y1 + t, x = Math.min(w / 2, ss * A('adj2', 50000) / 1e5);
        return { d: poly([[0, h / 2], [x, 0], [x, y1], [w - x, y1], [w - x, 0], [w, h / 2], [w - x, h], [w - x, y2], [x, y2], [x, h]]) };
      }
      case 'cloud': {
        const P = [[.09, .36], [.13, .13, .3, .08, .4, .17], [.48, .02, .64, .02, .69, .12], [.8, 0, .97, .1, .93, .32], [1.02, .42, .99, .66, .86, .69], [.86, .88, .7, .94, .6, .85], [.52, 1.02, .3, 1, .26, .86], [.12, .92, .02, .8, .07, .66], [-.01, .58, -.01, .42, .09, .36]];
        return { d: P.map((q, i) => (i ? 'C' : 'M') + q.map((v, j) => f2(v * (j % 2 ? h : w))).join(' ')).join(' ') + ' Z' };
      }
      case 'line': return { d: `M0 0 L${f2(w)} ${f2(h)}`, open: true };
      case 'bentConnector2': return { d: `M0 0 L${f2(w)} 0 L${f2(w)} ${f2(h)}`, open: true };
      case 'bentConnector3': { const x = w * A('adj1', 50000) / 1e5; return { d: `M0 0 L${f2(x)} 0 L${f2(x)} ${f2(h)} L${f2(w)} ${f2(h)}`, open: true }; }
      case 'curvedConnector3': { const x = w * A('adj1', 50000) / 1e5; return { d: `M0 0 C${f2(x)} 0 ${f2(x)} ${f2(h)} ${f2(w)} ${f2(h)}`, open: true }; }
      // Callouts and every other preset: drawn as their box, so their text still shows where it belongs.
      default: return { d: `M0 0 H${f2(w)} V${f2(h)} H0 Z`, box: true };
    }
  }
  /** custGeom: each path in its own coordinates (w, h of the path), stretched to the shape. */
  function custPaths(g, w, h) {
    const guides = {};
    for (const x of kids(kid(g, 'gdLst'), 'gd')) { const m = /^val\s+(-?\d+)/.exec(attr(x, 'fmla') || ''); if (m) guides[attr(x, 'name')] = Number(m[1]); }
    const out = [];
    for (const p of kids(kid(g, 'pathLst'), 'path')) {
      const pw = int(p, 'w', 0) || w * EMU, ph = int(p, 'h', 0) || h * EMU;
      const sx = pw ? w / pw : 0, sy = ph ? h / ph : 0;
      const val = (s) => { const n = Number(s); return Number.isFinite(n) ? n : guides[s] ?? 0; };
      const P = (pt) => [val(attr(pt, 'x')) * sx, val(attr(pt, 'y')) * sy];
      let d = '', cx = 0, cy = 0;
      for (const c of kids(p)) {
        const pts = kids(c, 'pt').map(P);
        switch (c.localName) {
          case 'moveTo': if (pts[0]) { [cx, cy] = pts[0]; d += `M${f2(cx)} ${f2(cy)} `; } break;
          case 'lnTo': if (pts[0]) { [cx, cy] = pts[0]; d += `L${f2(cx)} ${f2(cy)} `; } break;
          case 'cubicBezTo': if (pts.length === 3) { d += 'C' + pts.map((q) => f2(q[0]) + ' ' + f2(q[1])).join(' ') + ' '; [cx, cy] = pts[2]; } break;
          case 'quadBezTo': if (pts.length === 2) { d += 'Q' + pts.map((q) => f2(q[0]) + ' ' + f2(q[1])).join(' ') + ' '; [cx, cy] = pts[1]; } break;
          case 'arcTo': {
            const rx = val(attr(c, 'wR')) * sx, ry = val(attr(c, 'hR')) * sy;
            const st = val(attr(c, 'stAng')) / 6e4 * Math.PI / 180, sw = val(attr(c, 'swAng')) / 6e4 * Math.PI / 180;
            if (!rx || !ry || !sw) break;
            // The angles are seen angles; the ellipse is walked by its own parameter.
            const par = (a) => Math.atan2(rx * Math.sin(a), ry * Math.cos(a));
            const t1 = par(st), ox = cx - rx * Math.cos(t1), oy = cy - ry * Math.sin(t1);
            let ts = par(st + sw) - t1;
            if (Math.abs(sw) >= 2 * Math.PI - 1e-6) ts = Math.sign(sw) * 2 * Math.PI;
            else if (sw > 0) { while (ts <= 0) ts += 2 * Math.PI; } else { while (ts >= 0) ts -= 2 * Math.PI; }
            // Two halves, so no half is ever more than half the ellipse.
            for (const t of [t1 + ts / 2, t1 + ts]) {
              cx = ox + rx * Math.cos(t); cy = oy + ry * Math.sin(t);
              d += `A${f2(rx)} ${f2(ry)} 0 0 ${ts > 0 ? 1 : 0} ${f2(cx)} ${f2(cy)} `;
            }
            break;
          }
          case 'close': d += 'Z '; break;
        }
      }
      if (d) out.push({ d, fill: attr(p, 'fill') !== 'none', stroke: on(p, 'stroke', true) });
    }
    return out;
  }
  /** The paths of a shape: [{ d, fill, stroke }], and whether it is a plain box (no clipping needed). */
  function shapePaths(g, w, h) {
    if (g?.localName === 'custGeom') { const c = custPaths(g, w, h); if (c.length) return c; }
    const p = prstPath(g?.localName === 'prstGeom' ? attr(g, 'prst') : 'rect', w, h, g);
    const list = [{ d: p.d, fill: !p.open, stroke: true }];
    list.box = !!p.box;
    return list;
  }


  // ---- fills: { none } | { c } | { grad, ang, radial } | { pic, ctx } ----
  const FILLS = new Set(['noFill', 'solidFill', 'gradFill', 'blipFill', 'pattFill', 'grpFill']);
  const fillNode = (e) => kids(e).find((x) => FILLS.has(x.localName)) || null;
  const mix = (a, b, k) => a.map((v, i) => v * (1 - k) + b[i] * k);
  function readFill(f, ctx) {
    if (!f) return null;
    switch (f.localName) {
      case 'noFill': return { none: true };
      case 'solidFill': { const c = colorIn(f, ctx); return c ? { c } : { none: true }; }
      case 'gradFill': {
        const grad = kids(kid(f, 'gsLst'), 'gs').map((g) => ({ at: Math.max(0, Math.min(1, int(g, 'pos', 0) / 1e5)), c: colorIn(g, ctx) || [0, 0, 0, 1] })).sort((a, b) => a.at - b.at);
        if (!grad.length) return { none: true };
        const lin = kid(f, 'lin');
        return { grad, ang: int(lin, 'ang', 0) / 6e4, radial: !lin && !!kid(f, 'path') };
      }
      case 'blipFill': return { pic: f, ctx };
      // A pattern is shown as the mean of its two colours: the dots themselves would be too small to matter.
      case 'pattFill': { const fg = colorIn(kid(f, 'fgClr'), ctx) || [0, 0, 0, 1], bg = colorIn(kid(f, 'bgClr'), ctx) || [1, 1, 1, 1]; return { c: mix(fg, bg, 0.5) }; }
      case 'grpFill': return ctx.grp || { none: true };
    }
    return null;
  }
  /** fillRef / bgRef: a fill of the theme, with phClr as the colour the reference carries. */
  function refFill(r, ctx) {
    if (!r) return null;
    const idx = int(r, 'idx', 0), ph = colorIn(r, ctx);
    if (!idx) return { none: true };
    const node = idx >= 1001 ? ctx.theme.bgFills[idx - 1001] : ctx.theme.fills[idx - 1];
    if (!node) return ph ? { c: ph } : null;
    return readFill(node, { ...ctx, ph });
  }
  const firstColor = (f) => f?.c || f?.grad?.[0]?.c || null;

  // ---- lines: { none, c, w, dash, head, tail } ----
  const endOf = (e) => { const t = attr(e, 'type'); return !t || t === 'none' ? null : { t, w: attr(e, 'w') || 'med', l: attr(e, 'len') || 'med' }; };
  /** A line as `ln` says, over what was there before (from the style or a placeholder). */
  function readLine(ln, ctx, o) {
    o = o ? { ...o } : { none: true, w: 1 };
    if (!ln) return o;
    if (ln.hasAttribute('w')) o.w = Math.max(int(ln, 'w', 0) / EMU, 0.5);
    const f = fillNode(ln);
    if (f) { const x = readFill(f, ctx); if (!x || x.none || x.pic) o.none = true; else { o.none = false; o.c = firstColor(x); } }
    const d = kid(ln, 'prstDash');
    if (d) o.dash = attr(d, 'val');
    const he = kid(ln, 'headEnd'), te = kid(ln, 'tailEnd');
    if (he) o.head = endOf(he);
    if (te) o.tail = endOf(te);
    return o;
  }
  function refLine(r, ctx) {
    if (!r) return null;
    const idx = int(r, 'idx', 0), ph = colorIn(r, ctx);
    if (!idx) return { none: true, w: 1 };
    const node = ctx.theme.lines[idx - 1];
    if (!node) return ph ? { c: ph, w: 1 } : null;
    return readLine(node, { ...ctx, ph }, { none: !ph, c: ph, w: 1 });
  }
  const DASH = { dash: [4, 3], dot: [1, 3], sysDash: [3, 1], sysDot: [1, 1], lgDash: [8, 3], dashDot: [4, 3, 1, 3], lgDashDot: [8, 3, 1, 3], lgDashDotDot: [8, 3, 1, 3, 1, 3], sysDashDot: [3, 1, 1, 1], sysDashDotDot: [3, 1, 1, 1, 1, 1] };
  const ENDS = { triangle: 'M0 0 L10 5 L0 10 Z', arrow: 'M0 0 L10 5 L0 10', stealth: 'M0 0 L10 5 L0 10 L3 5 Z', diamond: 'M0 5 L5 0 L10 5 L5 10 Z', oval: 'M0 5 A5 5 0 1 0 10 5 A5 5 0 1 0 0 5 Z' };
  function marker(defs, end, color) {
    const id = uid(), k = { sm: 2, med: 3, lg: 5 }, open = end.t === 'arrow';
    defs.append(sv('marker', { id, viewBox: '-1 -1 12 12', refX: end.t === 'oval' || end.t === 'diamond' ? 5 : 8, refY: 5, markerWidth: k[end.l] || 3, markerHeight: k[end.w] || 3,
      markerUnits: 'strokeWidth', orient: 'auto-start-reverse', overflow: 'visible', preserveAspectRatio: 'none' },
    sv('path', { d: ENDS[end.t] || ENDS.triangle, fill: open ? 'none' : color, stroke: open ? color : 'none', 'stroke-width': open ? 1.5 : 0, 'stroke-linejoin': 'round' })));
    return `url(#${id})`;
  }
  /** The fill as an SVG paint; gradients go into defs, in px of this box so they keep their angle. */
  function paintOf(fill, defs, w, h) {
    if (!fill || fill.none || fill.pic) return 'none';
    if (fill.c) return css(fill.c);
    if (!fill.grad) return 'none';
    const id = uid();
    let g;
    if (fill.radial) g = sv('radialGradient', { id, cx: '50%', cy: '50%', r: '70%' });
    else {
      const a = fill.ang * Math.PI / 180, dx = Math.cos(a), dy = Math.sin(a), L = (Math.abs(w * dx) + Math.abs(h * dy)) / 2;
      g = sv('linearGradient', { id, gradientUnits: 'userSpaceOnUse', x1: f2(w / 2 - dx * L), y1: f2(h / 2 - dy * L), x2: f2(w / 2 + dx * L), y2: f2(h / 2 + dy * L) });
    }
    for (const s of fill.grad) g.append(sv('stop', { offset: f2(s.at), 'stop-color': css(s.c) }));
    defs.append(g);
    return `url(#${id})`;
  }
  /** The CSS of a fill, for backgrounds and table cells; pictures are set later, once unpacked. */
  function cssFill(fill) {
    if (!fill || fill.none || fill.pic) return '';
    if (fill.c) return css(fill.c);
    const stops = fill.grad.map((s) => `${css(s.c)} ${f2(s.at * 100)}%`).join(', ');
    return fill.radial ? `radial-gradient(circle, ${stops})` : `linear-gradient(${f2(fill.ang + 90)}deg, ${stops})`;
  }
  /** One shape's drawing: its paths filled and stroked. */
  function vector(paths, fill, line, w, h) {
    const svg = sv('svg', { class: 'psv', width: f2(Math.max(w, 1)), height: f2(Math.max(h, 1)), viewBox: `0 0 ${f2(Math.max(w, 1))} ${f2(Math.max(h, 1))}` }), defs = sv('defs');
    svg.append(defs);
    const paint = paintOf(fill, defs, w, h);
    const lc = line && !line.none ? css(line.c || [0, 0, 0, 1]) : null;
    for (const p of paths) {
      const a = { d: p.d, fill: p.fill ? paint : 'none', stroke: p.stroke && lc ? lc : 'none' };
      if (a.stroke !== 'none') {
        a['stroke-width'] = f2(line.w);
        if (DASH[line.dash]) a['stroke-dasharray'] = DASH[line.dash].map((x) => f2(x * line.w)).join(' ');
        if (line.head) a['marker-start'] = marker(defs, line.head, lc);
        if (line.tail) a['marker-end'] = marker(defs, line.tail, lc);
      }
      if (a.fill !== 'none' || a.stroke !== 'none') svg.append(sv('path', a));
    }
    return svg;
  }


  // ---- text: properties gathered from the lowest level up, each level overriding only what it says ----
  const ptPx = (v) => v / 100 * 96 / 72;
  function addR(o, r, ctx) {
    if (!r) return o;
    o = { ...o };
    if (r.hasAttribute('sz')) o.sz = int(r, 'sz', 1800);
    if (r.hasAttribute('b')) o.b = on(r, 'b', false);
    if (r.hasAttribute('i')) o.i = on(r, 'i', false);
    if (r.hasAttribute('u')) o.u = attr(r, 'u') !== 'none';
    if (r.hasAttribute('strike')) o.s = attr(r, 'strike') !== 'noStrike';
    if (r.hasAttribute('baseline')) o.base = int(r, 'baseline', 0);
    if (r.hasAttribute('cap')) o.cap = attr(r, 'cap');
    if (r.hasAttribute('spc')) o.spc = int(r, 'spc', 0);
    const f = fillNode(r);
    if (f) { const x = readFill(f, ctx); o.c = x?.none ? [0, 0, 0, 0] : firstColor(x) || o.c; }
    const face = attr(kid(r, 'latin'), 'typeface') || attr(kid(r, 'ea'), 'typeface');
    if (face) o.font = face;
    return o;
  }
  function addP(o, p, ctx) {
    if (!p) return o;
    o = { ...o, bu: { ...o.bu } };
    for (const k of ['algn', 'fontAlgn']) if (p.hasAttribute(k)) o[k] = attr(p, k);
    for (const k of ['marL', 'indent']) if (p.hasAttribute(k)) o[k] = int(p, k, 0);
    for (const k of ['lnSpc', 'spcBef', 'spcAft']) {
      const s = kid(p, k);
      if (!s) continue;
      const pc = kid(s, 'spcPct'), ps = kid(s, 'spcPts');
      if (pc) o[k] = { pct: int(pc, 'val', 100000) }; else if (ps) o[k] = { pts: int(ps, 'val', 0) };
    }
    for (const c of kids(p)) switch (c.localName) {
      case 'buNone': o.bu.type = null; break;
      case 'buChar': o.bu.type = 'char'; o.bu.char = attr(c, 'char') || '•'; break;
      case 'buAutoNum': o.bu.type = 'num'; o.bu.scheme = attr(c, 'type') || 'arabicPeriod'; o.bu.start = int(c, 'startAt', 1); break;
      case 'buBlip': o.bu.type = 'char'; o.bu.char = '•'; o.bu.font = null; break;
      case 'buFont': o.bu.font = attr(c, 'typeface'); break;
      case 'buFontTx': o.bu.font = null; break;
      case 'buClr': o.bu.c = colorIn(c, ctx); break;
      case 'buClrTx': o.bu.c = null; break;
      case 'buSzPct': o.bu.pct = int(c, 'val', 100000); break;
      case 'buSzTx': o.bu.pct = null; break;
      case 'defRPr': o.r = addR(o.r, c, ctx); break;
    }
    return o;
  }
  // Bullets written in Wingdings or Symbol: the same signs in Unicode, since those fonts may be missing.
  const WING = { '§': '▪', 'Ø': '➢', 'ü': '✓', 'q': '❑', 'v': '❖', 'n': '■', 'l': '●', 'o': '□', 'Ü': '➤', 'à': '→', 'è': '➔', 'ð': '⇨', 'ª': '▪', 'w': '◆', 'u': '◆', 'm': '○', 'p': '□', 'F': '☞', 'J': '☺', 'Ö': '✓', 'þ': '☑', 'ý': '☒' };
  function bulletChar(ch, font) {
    let c = ch || '•';
    if (c.charCodeAt(0) >= 0xf000 && c.charCodeAt(0) <= 0xf0ff) c = String.fromCharCode(c.charCodeAt(0) - 0xf000);
    if (/wingdings/i.test(font || '')) return WING[c] || '•';
    if (/symbol/i.test(font || '')) return c === '·' ? '•' : c === 'Þ' ? '⇒' : c === '®' ? '→' : c;
    return c;
  }
  function autoNum(scheme, n) {
    const alpha = (k) => { let s = ''; while (k > 0) { k--; s = String.fromCharCode(97 + k % 26) + s; k = Math.floor(k / 26); } return s; };
    const roman = (k) => { let s = ''; for (const [v, c] of [[1000, 'm'], [900, 'cm'], [500, 'd'], [400, 'cd'], [100, 'c'], [90, 'xc'], [50, 'l'], [40, 'xl'], [10, 'x'], [9, 'ix'], [5, 'v'], [4, 'iv'], [1, 'i']]) while (k >= v) { s += c; k -= v; } return s; };
    const core = /alphaLc/.test(scheme) ? alpha(n) : /alphaUc/.test(scheme) ? alpha(n).toUpperCase() : /romanLc/.test(scheme) ? roman(n) : /romanUc/.test(scheme) ? roman(n).toUpperCase() : String(n);
    if (/ParenBoth$/.test(scheme)) return `(${core})`;
    if (/ParenR$/.test(scheme)) return core + ')';
    if (/Period$/.test(scheme)) return core + '.';
    return core;
  }
  function fontOf(f, ctx) {
    if (f && f.startsWith('+mj')) f = ctx.theme.major; else if (f && f.startsWith('+mn')) f = ctx.theme.minor;
    f = String(f || '').replace(/["\\;{}]/g, '').trim();
    return f ? `"${f}", "Segoe UI", Arial, sans-serif` : '';
  }
  function runEl(text, r, ctx, scale, href) {
    const s = K.el(href ? 'a.ppl' : 'span', href ? { href } : null, text);
    const st = s.style;
    let px = ptPx(r.sz || 1800) * scale;
    if (r.base) { st.verticalAlign = r.base > 0 ? 'super' : 'sub'; px *= 0.7; }
    st.fontSize = f2(px) + 'px';
    if (r.b) st.fontWeight = '700';
    if (r.i) st.fontStyle = 'italic';
    const deco = [(r.u || href) && 'underline', r.s && 'line-through'].filter(Boolean).join(' ');
    if (deco) st.textDecoration = deco;
    const c = href ? schemeColor('hlink', ctx) : r.c;
    if (c) st.color = css(c);
    const f = fontOf(r.font, ctx);
    if (f) st.fontFamily = f;
    if (r.cap === 'all') st.textTransform = 'uppercase'; else if (r.cap === 'small') st.fontVariant = 'small-caps';
    if (r.spc) st.letterSpacing = f2(ptPx(r.spc)) + 'px';
    return s;
  }
  /** Where a link of a run goes: an address for the owner to decide on, or a slide of this file. */
  function linkOf(rPr, ctx) {
    const h = kid(rPr, 'hlinkClick'), id = rid(h, 'id');
    const rel = id && ctx.rels.get(id);
    if (!rel) return null;
    if (rel.external) return /^(https?:|mailto:)/i.test(rel.target) ? rel.target : null;
    return ctx.anchor?.(rel.target) || null;
  }
  const ALIGN = { l: 'left', ctr: 'center', r: 'right', just: 'justify', dist: 'justify', justLow: 'justify', thaiDist: 'justify' };
  const ANCHOR = { t: 'flex-start', ctr: 'center', b: 'flex-end', just: 'flex-start', dist: 'space-between' };
  /** A text body. src: { lists (lstStyle nodes, lowest first), bodies (bodyPr nodes, lowest first), font (from fontRef), base (rPr defaults) }.
   * flow: inside a table cell, so it takes room instead of filling a box. */
  function drawText(tx, src, ctx, flow) {
    const bp = { lIns: 91440, tIns: 45720, rIns: 91440, bIns: 45720, anchor: 't', wrap: 'square', vert: 'horz', scale: 1, red: 0 };
    for (const b of [...(src.bodies || []), kid(tx, 'bodyPr')]) {
      if (!b) continue;
      for (const k of ['lIns', 'tIns', 'rIns', 'bIns']) if (b.hasAttribute(k)) bp[k] = int(b, k, bp[k]);
      for (const k of ['anchor', 'wrap', 'vert']) if (b.hasAttribute(k)) bp[k] = attr(b, k);
      const na = kid(b, 'normAutofit');
      if (na) { bp.scale = int(na, 'fontScale', 100000) / 1e5; bp.red = int(na, 'lnSpcReduction', 0) / 1e5; } else if (kid(b, 'noAutofit') || kid(b, 'spAutoFit')) { bp.scale = 1; bp.red = 0; }
    }
    const box = K.el('div.' + (flow ? 'ptf' : 'ptx'));
    const st = box.style;
    if (!flow) { st.inset = `${f2(bp.tIns / EMU)}px ${f2(bp.rIns / EMU)}px ${f2(bp.bIns / EMU)}px ${f2(bp.lIns / EMU)}px`; st.justifyContent = ANCHOR[bp.anchor] || 'flex-start'; }
    st.whiteSpace = bp.wrap === 'none' ? 'pre' : 'pre-wrap';
    if (/vert|eaVert|mongolianVert|wordArtVert/.test(bp.vert) && bp.vert !== 'horz') { st.writingMode = 'vertical-rl'; if (bp.vert === 'vert270') st.transform = 'rotate(180deg)'; }
    const minor = fontOf('+mn-lt', ctx);
    if (minor) st.fontFamily = minor;
    const own = kid(tx, 'lstStyle'), counters = [];
    for (const p of kids(tx, 'p')) {
      const pPr = kid(p, 'pPr'), L = Math.min(9, int(pPr, 'lvl', 0) + 1), lv = `lvl${L}pPr`;
      let o = { algn: 'l', marL: 0, indent: 0, bu: {}, r: { sz: 1800, ...(src.base || {}) } };
      for (const l of src.lists || []) o = addP(o, kid(l, lv), ctx);
      if (src.font) o = { ...o, r: { ...o.r, ...src.font } };
      o = addP(addP(o, kid(own, lv), ctx), pPr, ctx);
      const runs = kids(p).filter((x) => x.localName === 'r' || x.localName === 'br' || x.localName === 'fld');
      const first = runs.find((x) => x.localName !== 'br');
      const r0 = addR(o.r, first ? kid(first, 'rPr') : kid(p, 'endParaRPr'), ctx);
      const fs = ptPx(r0.sz || 1800) * bp.scale;
      const div = K.el('div.ppa'), ds = div.style;
      ds.fontSize = f2(fs) + 'px';
      ds.textAlign = ALIGN[o.algn] || 'left';
      if (o.marL) ds.paddingLeft = f2(o.marL / EMU) + 'px';
      if (o.indent) ds.textIndent = f2(o.indent / EMU) + 'px';
      const lnPct = o.lnSpc?.pct != null ? o.lnSpc.pct / 1e5 : 1;
      ds.lineHeight = o.lnSpc?.pts != null ? f2(ptPx(o.lnSpc.pts)) + 'px' : f2(Math.max(0.3, lnPct - bp.red) * 1.2);
      const gap = (s) => s ? (s.pct != null ? s.pct / 1e5 * fs : ptPx(s.pts)) : 0;
      if (o.spcBef) ds.marginTop = f2(gap(o.spcBef)) + 'px';
      if (o.spcAft) ds.marginBottom = f2(gap(o.spcAft)) + 'px';
      const hasText = runs.some((x) => x.localName !== 'br' && (kid(x, 't')?.textContent || '').length);
      counters.length = L;
      if (hasText && o.bu.type) {
        let mark;
        if (o.bu.type === 'num') { counters[L - 1] = (counters[L - 1] ?? (o.bu.start ?? 1) - 1) + 1; mark = autoNum(o.bu.scheme, counters[L - 1]); } else { counters[L - 1] = undefined; mark = bulletChar(o.bu.char, o.bu.font); }
        // The sign is drawn by CSS from an attribute, so finding and copying see only the words.
        const bu = K.el('span.pbu', { 'data-b': mark });
        bu.style.minWidth = o.indent < 0 ? f2(-o.indent / EMU) + 'px' : '';
        bu.style.fontSize = f2(fs * (o.bu.pct ?? 100000) / 1e5) + 'px';
        const bc = o.bu.c || r0.c;
        if (bc) bu.style.color = css(bc);
        if (o.bu.type === 'num') { const f = fontOf(r0.font, ctx); if (f) bu.style.fontFamily = f; } else if (o.bu.font && !/wingdings|symbol/i.test(o.bu.font)) { const f = fontOf(o.bu.font, ctx); if (f) bu.style.fontFamily = f; }
        div.append(bu);
      } else if (hasText) counters[L - 1] = undefined;
      for (const x of runs) {
        if (x.localName === 'br') { div.append(K.el('br')); continue; }
        const rPr = kid(x, 'rPr');
        let t = kid(x, 't')?.textContent || '';
        if (x.localName === 'fld' && attr(x, 'type') === 'slidenum' && ctx.num) t = String(ctx.num);
        if (t) div.append(runEl(t, addR(o.r, rPr, ctx), ctx, bp.scale, linkOf(rPr, ctx)));
      }
      if (!hasText) div.append(K.el('br'));
      box.append(div);
    }
    return box;
  }


  // ---- shapes: each a box at its place (px), turned and flipped as the file says ----
  const nvOf = (n) => kids(n).find((x) => x.localName.startsWith('nv'));
  const phOf = (n) => kid(kid(nvOf(n), 'nvPr'), 'ph');
  /** m maps EMU of the tree being drawn to px of its host: px = o + emu × s. */
  function place(xf, m) {
    const off = kid(xf, 'off'), ex = kid(xf, 'ext');
    if (!off || !ex) return null;
    return { x: m.ox + int(off, 'x', 0) * m.sx, y: m.oy + int(off, 'y', 0) * m.sy, w: int(ex, 'cx', 0) * m.sx, h: int(ex, 'cy', 0) * m.sy,
      rot: int(xf, 'rot', 0) / 6e4, fh: on(xf, 'flipH', false), fv: on(xf, 'flipV', false) };
  }
  function frame(b, cls) {
    const d = K.el('div.' + cls), s = d.style;
    s.left = f2(b.x) + 'px'; s.top = f2(b.y) + 'px'; s.width = f2(b.w) + 'px'; s.height = f2(b.h) + 'px';
    const t = [];
    if (b.rot) t.push(`rotate(${f2(b.rot)}deg)`);
    if (b.fh) t.push('scaleX(-1)');
    if (b.fv) t.push('scaleY(-1)');
    if (t.length) s.transform = t.join(' ');
    return d;
  }
  /** Where the text of a shape takes its looks from, lowest first: master text styles, then the placeholders it follows, then its style. */
  function textSrc(ph, inh, style, ctx) {
    const type = ph ? attr(ph, 'type') || 'body' : '';
    const tx = sub(ctx.master?.root, 'txStyles');
    const lists = [!ph ? ctx.defText : type === 'title' || type === 'ctrTitle' ? kid(tx, 'titleStyle') : ['dt', 'ftr', 'sldNum', 'hdr'].includes(type) ? kid(tx, 'otherStyle') : kid(tx, 'bodyStyle')];
    for (const s of inh) lists.push(sub(s, 'txBody/lstStyle'));
    const fr = kid(style, 'fontRef');
    let font = null;
    if (fr) {
      font = {};
      const c = colorIn(fr, ctx), idx = attr(fr, 'idx');
      if (c) font.c = c;
      if (idx === 'major') font.font = '+mj-lt'; else if (idx === 'minor') font.font = '+mn-lt';
    }
    return { lists: lists.filter(Boolean), bodies: inh.map((s) => sub(s, 'txBody/bodyPr')), font, base: { c: schemeColor('tx1', ctx) } };
  }
  /** The text box of a shape; it is not mirrored when the shape is (PowerPoint keeps text readable). */
  function textInto(d, n, b, src, ctx) {
    const tx = kid(n, 'txBody');
    if (!tx || !deep(tx, 'p').length) return;
    const box = drawText(tx, src, ctx, false);
    const txf = kid(n, 'txXfrm');
    let host = d;
    if (txf) {
      // SmartArt drawings place their text in a box of its own, given in the same space as the shape.
      const tb = place(txf, { ox: -b.x0, oy: -b.y0, sx: b.k, sy: b.k });
      if (tb) { host = frame({ ...tb, rot: 0, fh: false, fv: false }, 'ptb'); d.append(host); }
    }
    if (b.fh !== b.fv) box.style.transform = (box.style.transform ? box.style.transform + ' ' : '') + 'scaleX(-1)';
    host.append(box);
  }
  function drawShape(n, host, m, ctx) {
    const spPr = kid(n, 'spPr'), ph = phOf(n), inh = ph ? ctx.phChain(ph) : [];
    const pr = [spPr, ...inh.map((s) => kid(s, 'spPr')).reverse()];
    const xf = pr.map((s) => kid(s, 'xfrm')).find(Boolean);
    const b = xf && place(xf, m);
    if (!b || !(b.w >= 0 && b.h >= 0)) return;
    b.x0 = b.x - m.ox; b.y0 = b.y - m.oy; b.k = m.sx;
    const d = frame(b, 'psh');
    const style = kid(n, 'style') || inh.map((s) => kid(s, 'style')).filter(Boolean).pop() || null;
    let fill = null;
    for (const s of pr) { const f = fillNode(s); if (f) { fill = readFill(f, ctx); break; } }
    if (!fill && style) fill = refFill(kid(style, 'fillRef'), ctx);
    let line = style ? refLine(kid(style, 'lnRef'), ctx) : null;
    for (const s of [...pr].reverse()) line = readLine(kid(s, 'ln'), ctx, line);
    const g = pr.map((s) => kid(s, 'prstGeom') || kid(s, 'custGeom')).find(Boolean);
    const paths = shapePaths(g, b.w, b.h);
    if (fill?.pic) d.append(picBox(fill.pic, fill.ctx, b.w, b.h, paths));
    if ((fill && !fill.none && !fill.pic) || (line && !line.none)) d.append(vector(paths, fill, line, b.w, b.h));
    textInto(d, n, b, textSrc(ph, inh, style, ctx), ctx);
    host.append(d);
  }

  // ---- pictures: <img> with a blob: address (the page allows img-src blob:), cropped and clipped to the shape ----
  function picBox(blipFill, ctx, w, h, paths) {
    const box = K.el('div.ppf');
    if (paths && !paths.box && paths[0]) box.style.clipPath = `path("${paths[0].d.trim()}")`;
    const blip = kid(blipFill, 'blip');
    const svgB = blip && deep(blip, 'svgBlip')[0];
    const id = rid(svgB, 'embed') || rid(blip, 'embed');
    const rel = id && ctx.rels.get(id);
    if (!rel || rel.external) { box.classList.add('pnp'); box.append(K.el('span', null, 'Hình ảnh nằm ngoài file')); return box; }
    const e = ext(rel.target);
    if (!MIME[e]) { box.classList.add('pnp'); box.append(K.el('span', null, `Hình dạng ${e ? e.toUpperCase() : 'này'} chưa xem được`)); return box; }
    const sr = kid(blipFill, 'srcRect'), l = int(sr, 'l', 0) / 1e5, t = int(sr, 't', 0) / 1e5, r = int(sr, 'r', 0) / 1e5, bt = int(sr, 'b', 0) / 1e5;
    const iw = w / Math.max(0.01, 1 - l - r), ih = h / Math.max(0.01, 1 - t - bt);
    const img = K.el('img', { alt: '', draggable: false, decoding: 'async' }), s = img.style;
    s.left = f2(-l * iw) + 'px'; s.top = f2(-t * ih) + 'px'; s.width = f2(iw) + 'px'; s.height = f2(ih) + 'px';
    const am = kid(blip, 'alphaModFix');
    if (am) s.opacity = String(int(am, 'amt', 100000) / 1e5);
    ctx.zip.pic(rel.target).then((u) => { if (u) img.src = u; else { box.classList.add('pnp'); box.replaceChildren(K.el('span', null, 'Không đọc được hình này')); } });
    box.append(img);
    return box;
  }
  function drawPic(n, host, m, ctx) {
    const spPr = kid(n, 'spPr'), ph = phOf(n), inh = ph ? ctx.phChain(ph) : [];
    const xf = [spPr, ...inh.map((s) => kid(s, 'spPr')).reverse()].map((s) => kid(s, 'xfrm')).find(Boolean);
    const b = xf && place(xf, m);
    if (!b) return;
    const d = frame(b, 'psh');
    const paths = shapePaths(kid(spPr, 'prstGeom') || kid(spPr, 'custGeom'), b.w, b.h);
    d.append(picBox(kid(n, 'blipFill'), ctx, b.w, b.h, paths));
    const line = readLine(kid(spPr, 'ln'), ctx, refLine(sub(n, 'style/lnRef'), ctx));
    if (!line.none) d.append(vector(paths, null, line, b.w, b.h));
    host.append(d);
  }

  // ---- groups: the children are in the group's own space (chOff, chExt), mapped onto its box ----
  async function drawGroup(n, host, m, ctx) {
    const gp = kid(n, 'grpSpPr'), xf = kid(gp, 'xfrm'), b = xf && place(xf, m);
    const gf = fillNode(gp), gctx = gf ? { ...ctx, grp: readFill(gf, ctx) } : ctx;
    if (!b) { for (const c of kids(n)) await drawNode(c, host, m, gctx); return; }
    const d = frame(b, 'pgp');
    const co = kid(xf, 'chOff'), ce = kid(xf, 'chExt'), cw = int(ce, 'cx', 0), ch = int(ce, 'cy', 0);
    const sx = cw ? b.w / cw : m.sx, sy = ch ? b.h / ch : m.sy;
    const inner = { ox: -int(co, 'x', 0) * sx, oy: -int(co, 'y', 0) * sy, sx, sy };
    for (const c of kids(n)) await drawNode(c, d, inner, gctx);
    host.append(d);
  }
  /** One element of a shape tree. One that fails is left out; the rest of the slide is still drawn. */
  async function drawNode(n, host, m, ctx) {
    try {
      if (on(kid(nvOf(n), 'cNvPr'), 'hidden', false)) return;
      switch (n.localName) {
        case 'sp': case 'cxnSp': drawShape(n, host, m, ctx); break;
        case 'pic': drawPic(n, host, m, ctx); break;
        case 'grpSp': await drawGroup(n, host, m, ctx); break;
        case 'graphicFrame': await drawFrame(n, host, m, ctx); break;
        case 'AlternateContent': { const pick = kid(n, 'Fallback') || kid(n, 'Choice'); for (const c of kids(pick)) await drawNode(c, host, m, ctx); break; }
      }
    } catch { /* this shape is skipped */ }
  }
  async function drawTree(tree, host, m, ctx, skipPh) {
    for (const c of kids(tree)) { if (skipPh && phOf(c)) continue; await drawNode(c, host, m, ctx); }
  }


  // ---- graphic frames: tables, charts, SmartArt; anything else says what it is ----
  async function drawFrame(n, host, m, ctx) {
    const gd = sub(n, 'graphic/graphicData'), uri = attr(gd, 'uri') || '';
    if (/\/ole$/.test(uri)) {
      // An embedded object carries a picture of itself; that picture is what PowerPoint shows too.
      const p = deep(gd, 'pic')[0];
      if (p && !sub(p, 'spPr/xfrm')) { const own = kid(p, 'spPr') || p.appendChild(p.ownerDocument.createElementNS(p.namespaceURI, 'spPr')); own.prepend(kid(n, 'xfrm').cloneNode(true)); }
      if (p) { drawPic(p, host, m, ctx); return; }
    }
    const b = place(kid(n, 'xfrm'), m);
    if (!b) return;
    const d = frame(b, 'pgf');
    host.append(d);
    if (kid(gd, 'tbl')) await drawTable(kid(gd, 'tbl'), d, m.sx, ctx);
    else if (/\/chart$/.test(uri)) await drawChart(gd, d, b, ctx);
    else if (/\/diagram$/.test(uri)) await drawDiagram(gd, d, m, ctx);
    else if (/\/ole$/.test(uri)) note(d, 'Đối tượng nhúng chưa xem được');
    else if (/chartex/.test(uri)) note(d, 'Biểu đồ loại này chưa xem được');
    else note(d, 'Phần này chưa xem được');
  }

  // ---- tables: the grid, merged cells, the table style's parts, then the cell's own fill and borders ----
  async function drawTable(tbl, d, k, ctx) {
    const tblPr = kid(tbl, 'tblPr');
    const style = await ctx.tableStyle(kid(tblPr, 'tableStyleId')?.textContent?.trim());
    const F = (n) => on(tblPr, n, false);
    const cols = kids(kid(tbl, 'tblGrid'), 'gridCol').map((c) => int(c, 'w', 0) * k);
    const t = K.el('table.ptab'), cg = K.el('colgroup');
    for (const w of cols) { const c = K.el('col'); c.style.width = f2(w) + 'px'; cg.append(c); }
    t.append(cg);
    t.style.width = f2(cols.reduce((a, b) => a + b, 0)) + 'px';
    const rows = kids(tbl, 'tr'), nr = rows.length, nc = cols.length;
    const tbody = K.el('tbody');
    const bfill = fillNode(tblPr);
    if (bfill) t.style.background = cssFill(readFill(bfill, ctx));
    const border = (ln) => { const l = readLine(ln, ctx, null); return l.none ? '' : `${f2(l.w)}px ${l.dash && l.dash !== 'solid' ? 'dashed' : 'solid'} ${css(l.c)}`; };
    const bdrLn = (e) => kid(e, 'ln') || null;
    rows.forEach((tr, ri) => {
      const row = K.el('tr');
      row.style.height = f2(int(tr, 'h', 0) * k) + 'px';
      // Every grid column has its own tc (the covered ones marked hMerge), so each counts as one.
      let ci = 0;
      for (const tc of kids(tr, 'tc')) {
        const at = ci;
        ci += 1;
        if (on(tc, 'hMerge', false) || on(tc, 'vMerge', false)) continue;
        const span = int(tc, 'gridSpan', 1), rs = int(tc, 'rowSpan', 1);
        const td = K.el('td', { colSpan: span > 1 ? span : null, rowSpan: rs > 1 ? rs : null }), s = td.style;
        // The parts of the table style that touch this cell, the weakest first.
        const body = ri - (F('firstRow') ? 1 : 0), bc = at - (F('firstCol') ? 1 : 0);
        const parts = ['wholeTbl'];
        if (F('bandCol') && bc >= 0) parts.push(bc % 2 ? 'band2V' : 'band1V');
        if (F('bandRow') && body >= 0) parts.push(body % 2 ? 'band2H' : 'band1H');
        if (F('lastCol') && at + span >= nc) parts.push('lastCol');
        if (F('firstCol') && at === 0) parts.push('firstCol');
        if (F('lastRow') && ri + rs >= nr) parts.push('lastRow');
        if (F('firstRow') && ri === 0) parts.push('firstRow');
        const base = { c: schemeColor('tx1', ctx) };
        let fill = null;
        const edge = { left: '', right: '', top: '', bottom: '' };
        for (const p of parts) {
          const e = kid(style, p);
          if (!e) continue;
          const ts = kid(e, 'tcTxStyle'), cs = kid(e, 'tcStyle');
          if (ts) {
            if (ts.hasAttribute('b')) base.b = attr(ts, 'b') === 'on';
            if (ts.hasAttribute('i')) base.i = attr(ts, 'i') === 'on';
            const c = colorIn(ts, ctx) || colorIn(kid(ts, 'fontRef'), ctx);
            if (c) base.c = c;
          }
          const fe = kid(cs, 'fill');
          if (fe && fillNode(fe)) fill = readFill(fillNode(fe), ctx); else if (kid(cs, 'fillRef')) fill = refFill(kid(cs, 'fillRef'), ctx);
          const bd = kid(cs, 'tcBdr');
          if (bd) {
            const side = (outer, inner, isOuter) => bdrLn(kid(bd, isOuter ? outer : inner));
            const L = side('left', 'insideV', at === 0), R = side('right', 'insideV', at + span >= nc), T = side('top', 'insideH', ri === 0), B = side('bottom', 'insideH', ri + rs >= nr);
            if (L) edge.left = border(L); if (R) edge.right = border(R); if (T) edge.top = border(T); if (B) edge.bottom = border(B);
          }
        }
        const pr = kid(tc, 'tcPr');
        const own = fillNode(pr);
        if (own) fill = readFill(own, ctx);
        if (fill) s.background = cssFill(fill);
        for (const [key, tag] of [['left', 'lnL'], ['right', 'lnR'], ['top', 'lnT'], ['bottom', 'lnB']]) { const l = kid(pr, tag); if (l) edge[key] = border(l) || 'none'; }
        for (const [key, v] of Object.entries(edge)) if (v) s['border' + key[0].toUpperCase() + key.slice(1)] = v;
        s.padding = `${f2(int(pr, 'marT', 45720) / EMU)}px ${f2(int(pr, 'marR', 91440) / EMU)}px ${f2(int(pr, 'marB', 45720) / EMU)}px ${f2(int(pr, 'marL', 91440) / EMU)}px`;
        s.verticalAlign = { ctr: 'middle', b: 'bottom' }[attr(pr, 'anchor')] || 'top';
        const tx = kid(tc, 'txBody');
        // The table style's text look goes over the presentation's default text, as in PowerPoint.
        if (tx) td.append(drawText(tx, { lists: [ctx.defText].filter(Boolean), font: base }, ctx, true));
        row.append(td);
      }
      tbody.append(row);
    });
    t.append(tbody);
    d.append(t);
  }

  /** "Medium Style 2", the look a new table gets. PowerPoint knows it by number, and many programs name it without writing it into the file. */
  const MEDIUM2 = { '5C22544A-7EE6-4342-B048-85BDC9FD1C3A': 'accent1', '21E4AEA4-8DFA-4A89-87EB-49C32662AFE0': 'accent2', 'F5AB1C69-6EDB-4FF4-983F-18BD219EF322': 'accent3',
    '00A15C55-8517-42AA-B614-E9B94910E393': 'accent4', '7DF18680-E054-41AD-8BC1-D1AEF772440D': 'accent5', '93296810-A885-4BE3-A3E7-6D5BEEA58F35': 'accent6', '073A0DAA-6AF3-43AB-8588-CEC1D06C72B9': 'dk1' };
  function builtIn(id) {
    const c = MEDIUM2[String(id || '').replace(/[{}]/g, '').toUpperCase()];
    if (!c) return null;
    const fill = (tint) => `<fill><solidFill><schemeClr val="${c}">${tint ? `<tint val="${tint}"/>` : ''}</schemeClr></solidFill></fill>`;
    const ln = (side, w) => `<${side}><ln w="${w}"><solidFill><schemeClr val="lt1"/></solidFill></ln></${side}>`;
    const strong = (part, edge) => `<${part}><tcTxStyle b="on"><schemeClr val="lt1"/></tcTxStyle><tcStyle><tcBdr>${edge}</tcBdr>${fill()}</tcStyle></${part}>`;
    return new DOMParser().parseFromString(`<tblStyle><wholeTbl><tcTxStyle><schemeClr val="dk1"/></tcTxStyle><tcStyle><tcBdr>${['left', 'right', 'top', 'bottom', 'insideH', 'insideV'].map((s) => ln(s, 12700)).join('')}</tcBdr>${fill(20000)}</tcStyle></wholeTbl>`
      + `<band1H><tcStyle>${fill(40000)}</tcStyle></band1H><band1V><tcStyle>${fill(40000)}</tcStyle></band1V>${strong('firstCol', '')}${strong('lastCol', '')}${strong('lastRow', ln('top', 38100))}${strong('firstRow', ln('bottom', 38100))}</tblStyle>`, 'application/xml').documentElement;
  }

  // ---- charts: drawn simply in SVG from the values the file keeps with the chart ----
  const CHARTS = new Set(['barChart', 'bar3DChart', 'lineChart', 'line3DChart', 'pieChart', 'pie3DChart', 'doughnutChart', 'areaChart', 'area3DChart']);
  // A chart far beyond what can be told apart on a slide would only freeze the page.
  const MOST_POINTS = 5000;
  function cacheOf(e) {
    const c = deep(e, 'strCache')[0] || deep(e, 'numCache')[0] || deep(e, 'lvl')[0];
    const out = [];
    if (c) for (const p of kids(c, 'pt')) { const i = int(p, 'idx', out.length); if (i >= 0 && i < MOST_POINTS) out[i] = kid(p, 'v')?.textContent ?? ''; }
    else for (const p of kids(deep(e, 'strLit')[0] || deep(e, 'numLit')[0], 'pt')) { const i = int(p, 'idx', out.length); if (i >= 0 && i < MOST_POINTS) out[i] = kid(p, 'v')?.textContent ?? ''; }
    return out;
  }
  const nice = (span) => { const p = Math.pow(10, Math.floor(Math.log10(span / 5))), x = span / 5 / p; return (x <= 1 ? 1 : x <= 2 ? 2 : x <= 5 ? 5 : 10) * p; };
  const svgText = (x, y, s, a) => sv('text', { x: f2(x), y: f2(y), 'font-size': 11, fill: '#595959', ...a }, s);
  async function drawChart(gd, d, b, ctx) {
    const rel = ctx.rels.get(rid(deep(gd, 'chart')[0], 'id'));
    const root = rel && await ctx.zip.xml(rel.target);
    const chart = kid(root, 'chart'), plot = kid(chart, 'plotArea');
    const T = kids(plot).find((x) => CHARTS.has(x.localName));
    if (!T) { note(d, root ? 'Biểu đồ loại này chưa xem được' : 'Biểu đồ'); return; }
    const kind = T.localName.replace('3D', '').replace('Chart', '');
    const grouping = attr(kid(T, 'grouping'), 'val') || 'clustered', horiz = attr(kid(T, 'barDir'), 'val') === 'bar';
    const accent = (i) => { const c = schemeColor('accent' + (i % 6 + 1), ctx); return i >= 6 ? c.map((v, j) => j < 3 ? v * 0.7 : v) : c; };
    const series = kids(T, 'ser').map((s, i) => {
      const sp = kid(s, 'spPr');
      const c = firstColor(readFill(fillNode(sp), ctx)) || (kind === 'line' ? colorIn(fillNode(kid(sp, 'ln')), ctx) : null) || accent(i);
      const pts = {};
      for (const dp of kids(s, 'dPt')) { const pc = firstColor(readFill(fillNode(kid(dp, 'spPr')), ctx)); if (pc) pts[int(kid(dp, 'idx'), 'val', 0)] = pc; }
      return { name: cacheOf(kid(s, 'tx'))[0] || deep(kid(s, 'tx'), 'v')[0]?.textContent || `Chuỗi ${i + 1}`, cats: cacheOf(kid(s, 'cat')), vals: cacheOf(kid(s, 'val')).map((v) => Number(v)), c, pts };
    });
    if (!series.length) { note(d, 'Biểu đồ trống'); return; }
    const W = Math.max(b.w, 40), H = Math.max(b.h, 40);
    const svg = sv('svg', { class: 'pch', width: f2(W), height: f2(H), viewBox: `0 0 ${f2(W)} ${f2(H)}` });
    const title = deep(kid(chart, 'title'), 't').map((t) => t.textContent).join('');
    let top = 8;
    if (title) { svg.append(svgText(W / 2, 20, title, { 'text-anchor': 'middle', 'font-size': 14, fill: '#404040' })); top = 30; }
    const pie = kind === 'pie' || kind === 'doughnut';
    const ncat = Math.max(...series.map((s) => Math.max(s.vals.length, s.cats.length)), 1);
    const cats = Array.from({ length: ncat }, (_, i) => series[0].cats[i] ?? String(i + 1));
    const legendItems = pie ? cats.map((c, i) => [c, series[0].pts[i] || accent(i)]) : series.map((s) => [s.name, s.c]);
    const legend = kid(chart, 'legend') ? attr(kid(kid(chart, 'legend'), 'legendPos'), 'val') || 'r' : null;
    let right = W - 8, bottom = H - 8;
    if (legend === 'b' || legend === 't') {
      const wide = legendItems.slice(0, 20).reduce((a, [name]) => a + 22 + Math.min(30, String(name).length) * 6, 0);
      let x = Math.max(8, (W - wide) / 2); const y = legend === 'b' ? H - 10 : top + 4;
      for (const [name, c] of legendItems.slice(0, 20)) { svg.append(sv('rect', { x: f2(x), y: f2(y - 8), width: 9, height: 9, fill: css(c) }), svgText(x + 13, y, String(name).slice(0, 30))); x += 22 + Math.min(30, String(name).length) * 6; }
      if (legend === 'b') bottom -= 20; else top += 20;
    } else if (legend) {
      const lw = Math.min(W * 0.3, 14 + Math.max(...legendItems.map(([n]) => Math.min(24, String(n).length))) * 6.5);
      right -= lw;
      legendItems.slice(0, 24).forEach(([name, c], i) => { const y = top + 14 + i * 16; svg.append(sv('rect', { x: f2(right + 8), y: f2(y - 8), width: 9, height: 9, fill: css(c) }), svgText(right + 21, y, String(name).slice(0, 24))); });
    }
    if (pie) {
      const s = series[0], vals = s.vals.map((v) => Math.max(0, v || 0)), sum = vals.reduce((a, v) => a + v, 0) || 1;
      const cx = (8 + right) / 2, cy = (top + bottom) / 2, R = Math.max(4, Math.min(right - 8, bottom - top) / 2 - 4);
      const hole = kind === 'doughnut' ? R * int(kid(T, 'holeSize'), 'val', 50) / 100 : 0;
      let a = (int(kid(T, 'firstSliceAng'), 'val', 0) - 90) * Math.PI / 180;
      vals.forEach((v, i) => {
        const sw = v / sum * 2 * Math.PI, a2 = a + sw, big = sw > Math.PI ? 1 : 0, P = (r, t) => `${f2(cx + r * Math.cos(t))} ${f2(cy + r * Math.sin(t))}`;
        const dd = sw >= 2 * Math.PI - 1e-6 ? `M${P(R, a)} A${R} ${R} 0 1 1 ${P(R, a + Math.PI)} A${R} ${R} 0 1 1 ${P(R, a)} Z`
          : hole ? `M${P(R, a)} A${R} ${R} 0 ${big} 1 ${P(R, a2)} L${P(hole, a2)} A${hole} ${hole} 0 ${big} 0 ${P(hole, a)} Z` : `M${f2(cx)} ${f2(cy)} L${P(R, a)} A${R} ${R} 0 ${big} 1 ${P(R, a2)} Z`;
        if (v) svg.append(sv('path', { d: dd, fill: css(s.pts[i] || accent(i)), stroke: '#fff', 'stroke-width': 1 }));
        a = a2;
      });
      if (hole && vals.every((v) => !v)) svg.append(sv('circle', { cx, cy, r: R, fill: 'none', stroke: '#ccc' }));
      d.append(svg);
      return;
    }
    // Axes: values from 0 (or below, when some are), stacked when the chart says so.
    const stacked = grouping === 'stacked' || grouping === 'percentStacked', pct = grouping === 'percentStacked';
    const at = (s, i) => Number.isFinite(s.vals[i]) ? s.vals[i] : 0;
    const totals = cats.map((_, i) => series.reduce((a, s) => a + Math.abs(at(s, i)), 0) || 1);
    const value = (s, i) => pct ? at(s, i) / totals[i] * 100 : at(s, i);
    let lo = 0, hi = 0;
    cats.forEach((_, i) => {
      if (stacked) { let p = 0, n = 0; for (const s of series) { const v = value(s, i); if (v >= 0) p += v; else n += v; } hi = Math.max(hi, p); lo = Math.min(lo, n); } else for (const s of series) { hi = Math.max(hi, value(s, i)); lo = Math.min(lo, value(s, i)); }
    });
    if (hi === lo) hi = lo + 1;
    const step = nice(hi - lo);
    lo = Math.floor(lo / step) * step; hi = Math.ceil(hi / step) * step;
    const left = 8 + Math.max(String(K.num(hi)).length, String(K.num(lo)).length) * 6.5 + 6;
    const catW = horiz ? Math.min(W * 0.3, 10 + Math.max(...cats.map((c) => Math.min(20, String(c).length))) * 6) : 0;
    const x0 = horiz ? 14 + catW : left, x1 = right, y0 = top + 4, y1 = bottom - 18;
    const pw = Math.max(10, x1 - x0), ph = Math.max(10, y1 - y0);
    const V = (v) => horiz ? x0 + (v - lo) / (hi - lo) * pw : y1 - (v - lo) / (hi - lo) * ph;
    for (let v = lo; v <= hi + step / 2; v += step) {
      const p = V(v);
      svg.append(horiz ? sv('line', { x1: f2(p), x2: f2(p), y1: f2(y0), y2: f2(y1), stroke: '#d9d9d9' }) : sv('line', { x1: f2(x0), x2: f2(x1), y1: f2(p), y2: f2(p), stroke: '#d9d9d9' }));
      svg.append(horiz ? svgText(p, y1 + 14, K.num(v), { 'text-anchor': 'middle' }) : svgText(x0 - 4, p + 4, K.num(v), { 'text-anchor': 'end' }));
    }
    const band = (horiz ? ph : pw) / ncat, every = Math.max(1, Math.ceil(ncat * 40 / (horiz ? ph * 2 : pw)));
    cats.forEach((c, i) => {
      if (i % every) return;
      const u = (i + 0.5) * band;
      svg.append(horiz ? svgText(x0 - 4, y1 - u + 4, String(c).slice(0, 20), { 'text-anchor': 'end' }) : svgText(x0 + u, y1 + 14, String(c).slice(0, 16), { 'text-anchor': 'middle' }));
    });
    const zero = V(Math.max(lo, Math.min(hi, 0)));
    if (kind === 'bar') {
      const gap = int(kid(T, 'gapWidth'), 'val', 150) / 100, inner = band / (1 + gap), bw = stacked ? inner : inner / series.length;
      cats.forEach((_, i) => {
        let pos = 0, neg = 0;
        series.forEach((s, k) => {
          const v = value(s, i);
          let a, z;
          if (stacked) { if (v >= 0) { a = pos; pos += v; z = pos; } else { a = neg; neg += v; z = neg; } } else { a = 0; z = v; }
          const p1 = V(Math.max(lo, Math.min(hi, a))), p2 = V(Math.max(lo, Math.min(hi, z)));
          const u = i * band + (band - inner) / 2 + (stacked ? 0 : k * bw);
          const r = horiz ? { x: Math.min(p1, p2), y: y1 - u - bw, width: Math.abs(p2 - p1), height: bw } : { x: x0 + u, y: Math.min(p1, p2), width: bw, height: Math.abs(p2 - p1) };
          svg.append(sv('rect', { x: f2(r.x), y: f2(r.y), width: f2(r.width), height: f2(r.height), fill: css(s.pts[i] || s.c) }));
        });
      });
    } else {
      const acc = cats.map(() => 0);
      series.forEach((s) => {
        const pts = cats.map((_, i) => { const v = value(s, i) + (stacked ? acc[i] : 0); if (stacked) acc[i] = v; return [x0 + (i + 0.5) * band, V(Math.max(lo, Math.min(hi, v)))]; });
        const line = pts.map((p) => f2(p[0]) + ' ' + f2(p[1])).join(' L');
        if (kind === 'area') svg.append(sv('path', { d: `M${f2(pts[0][0])} ${f2(zero)} L${line} L${f2(pts[pts.length - 1][0])} ${f2(zero)} Z`, fill: css(s.c), 'fill-opacity': stacked ? 1 : 0.75 }));
        else {
          svg.append(sv('path', { d: 'M' + line, fill: 'none', stroke: css(s.c), 'stroke-width': 2.25, 'stroke-linejoin': 'round' }));
          if (int(kid(T, 'marker'), 'val', 0) || on(kid(T, 'marker'), 'val', false)) for (const [x, y] of pts.slice(0, 500)) svg.append(sv('circle', { cx: f2(x), cy: f2(y), r: 3, fill: css(s.c) }));
        }
      });
    }
    svg.append(horiz ? sv('line', { x1: f2(zero), x2: f2(zero), y1: f2(y0), y2: f2(y1), stroke: '#bfbfbf' }) : sv('line', { x1: f2(x0), x2: f2(x1), y1: f2(zero), y2: f2(zero), stroke: '#bfbfbf' }));
    d.append(svg);
  }

  // ---- SmartArt: PowerPoint keeps a drawing of it (shapes like any other); without one, its words are listed ----
  async function drawDiagram(gd, d, m, ctx) {
    const ids = deep(gd, 'relIds')[0], dm = ctx.rels.get(rid(ids, 'dm'));
    const data = dm && await ctx.zip.xml(dm.target);
    const relId = attr(deep(data, 'dataModelExt')[0], 'relId');
    const part = relId && ctx.rels.get(relId)?.target;
    const root = part && await ctx.zip.xml(part), tree = root && deep(root, 'spTree')[0];
    if (tree) {
      const dctx = { ...ctx, rels: await ctx.zip.rels(part) };
      await drawTree(tree, d, { ox: 0, oy: 0, sx: m.sx, sy: m.sy }, dctx, false);
      return;
    }
    const words = deep(data, 'pt').filter((p) => !attr(p, 'type') || attr(p, 'type') === 'node').map((p) => deep(p, 't').map((t) => t.textContent).join('')).filter((t) => t.trim());
    note(d, 'SmartArt', words);
  }

  // ---- the deck: slide size and order; each slide with its layout, master and theme ----
  async function readDeck(zip) {
    const path = relOfType(await zip.rels(''), 'officeDocument') || 'ppt/presentation.xml';
    const pres = await zip.xml(path);
    if (!pres || pres.localName !== 'presentation') return null;
    const rels = await zip.rels(path), sz = kid(pres, 'sldSz');
    const slides = kids(kid(pres, 'sldIdLst'), 'sldId').map((s) => rels.get(rid(s, 'id'))).filter((r) => r && !r.external && r.type === 'slide').map((r) => r.target);
    return { W: Math.max(1, int(sz, 'cx', 12192000) / EMU), H: Math.max(1, int(sz, 'cy', 6858000) / EMU), slides, defText: kid(pres, 'defaultTextStyle'), tableStyles: relOfType(rels, 'tableStyles') };
  }
  /** Layouts, masters, themes and table styles, each read once for all slides. */
  function deckKit(zip, deck) {
    const parts = new Map(), themes = new Map();
    const info = (path) => {
      if (!path) return Promise.resolve(null);
      if (!parts.has(path)) parts.set(path, (async () => {
        const root = await zip.xml(path);
        if (!root) return null;
        const tree = sub(root, 'cSld/spTree'), phs = [];
        for (const c of kids(tree)) { const ph = phOf(c); if (ph) phs.push({ type: attr(ph, 'type') || '', idx: attr(ph, 'idx'), node: c }); }
        return { root, rels: await zip.rels(path), tree, phs, bg: sub(root, 'cSld/bg') };
      })());
      return parts.get(path);
    };
    const theme = (path) => { if (!themes.has(path)) themes.set(path, (path ? zip.xml(path) : Promise.resolve(null)).then(readTheme)); return themes.get(path); };
    let styles = null;
    const tableStyle = async (id) => (await writtenStyle(id)) || builtIn(id);
    const writtenStyle = async (id) => {
      if (!id || !deck.tableStyles) return null;
      styles ||= zip.xml(deck.tableStyles);
      return kids(await styles, 'tblStyle').find((s) => attr(s, 'styleId') === id) || null;
    };
    const index = new Map(deck.slides.map((p, i) => [p.toLowerCase(), i]));
    const anchor = (target) => { const i = index.get(String(target).toLowerCase()); return i == null ? null : '#s-' + (i + 1); };
    return { info, theme, tableStyle, anchor };
  }
  const norm = (t) => ({ ctrTitle: 'title', subTitle: 'body', obj: 'body', '': 'body' })[t] ?? t;
  /** The placeholders a slide's placeholder follows, [master, layout]: by idx in the layout, else by type; by type in the master. */
  function phChain(ph, layout, master) {
    const type = attr(ph, 'type') || '', idx = attr(ph, 'idx');
    let lp = null;
    if (layout) {
      if (idx != null && idx !== '') lp = layout.phs.find((p) => p.idx === idx);
      lp ||= layout.phs.find((p) => p.type === type) || layout.phs.find((p) => norm(p.type) === norm(type));
    }
    const mt = norm(lp ? lp.type : type);
    const mp = master && (master.phs.find((p) => norm(p.type) === mt) || (['title', 'dt', 'ftr', 'sldNum', 'hdr'].includes(mt) ? null : master.phs.find((p) => p.type === 'body')));
    return [mp?.node, lp?.node].filter(Boolean);
  }
  /** A background from bg (of the slide, layout or master): true when that part has one. */
  async function paintBg(box, bg, ctx) {
    if (!bg) return false;
    const pr = kid(bg, 'bgPr'), fill = pr ? readFill(fillNode(pr), ctx) : refFill(kid(bg, 'bgRef'), ctx);
    if (!fill) return false;
    if (fill.pic) {
      const id = rid(kid(fill.pic, 'blip'), 'embed'), rel = id && fill.ctx.rels.get(id);
      if (rel && !rel.external && MIME[ext(rel.target)]) {
        const u = await ctx.zip.pic(rel.target);
        if (u) { box.style.backgroundImage = `url("${u}")`; box.style.backgroundSize = '100% 100%'; }
      }
      return true;
    }
    const c = cssFill(fill);
    if (fill.grad) box.style.backgroundImage = c; else if (c) box.style.backgroundColor = c;
    return true;
  }
  /** One slide as a box of its real size in px: background, the master's and layout's own shapes, then its shapes. */
  async function drawSlide(env, i) {
    const { zip, deck, kit } = env, path = deck.slides[i];
    const box = K.el('div.pp');
    box.style.width = f2(deck.W) + 'px'; box.style.height = f2(deck.H) + 'px';
    const root = await zip.xml(path);
    if (!root) { note(box, 'Không đọc được trang chiếu này'); return { box, hidden: false }; }
    const rels = await zip.rels(path);
    const layout = await kit.info(relOfType(rels, 'slideLayout'));
    const master = layout && await kit.info(relOfType(layout.rels, 'slideMaster'));
    const theme = await kit.theme(master && relOfType(master.rels, 'theme'));
    let map = readMap(kid(master?.root, 'clrMap'));
    map = readMap(sub(layout?.root, 'clrMapOvr/overrideClrMapping'), map);
    map = readMap(sub(root, 'clrMapOvr/overrideClrMapping'), map);
    const ctx = { zip, theme, map, rels, defText: deck.defText, master, layout, num: i + 1, anchor: kit.anchor, tableStyle: kit.tableStyle, grp: null, ph: null,
      phChain: (ph) => phChain(ph, layout, master) };
    const own = (p) => ({ ...ctx, rels: p.rels });
    const top = { ox: 0, oy: 0, sx: 1 / EMU, sy: 1 / EMU };
    try {
      let done = await paintBg(box, sub(root, 'cSld/bg'), ctx);
      if (!done && layout) done = await paintBg(box, layout.bg, own(layout));
      if (!done && master) await paintBg(box, master.bg, own(master));
    } catch { /* the background is left white */ }
    if (on(root, 'showMasterSp', true)) {
      if (master && on(layout?.root, 'showMasterSp', true)) await drawTree(master.tree, box, top, own(master), true);
      if (layout) await drawTree(layout.tree, box, top, own(layout), true);
    }
    await drawTree(sub(root, 'cSld/spTree'), box, top, ctx, false);
    return { box, hidden: attr(root, 'show') === '0' };
  }
  /** The speaker notes of a slide, one string per paragraph; none when they are empty. */
  async function notesOf(zip, path) {
    const np = relOfType(await zip.rels(path), 'notesSlide'), root = np && await zip.xml(np), out = [];
    for (const s of deep(root, 'sp')) {
      if (attr(phOf(s), 'type') !== 'body') continue;
      for (const p of kids(kid(s, 'txBody'), 'p')) out.push(deep(p, 't').map((t) => t.textContent).join(''));
    }
    while (out.length && !out[out.length - 1].trim()) out.pop();
    return out.some((t) => t.trim()) ? out : [];
  }
  /** The words of a slide for finding, read from its xml so slides not drawn yet are found too. */
  async function wordsOf(zip, path) {
    const root = await zip.xml(path);
    return deep(root, 'p').map((p) => deep(p, 't').map((t) => t.textContent).join('')).join('\n').toLowerCase();
  }


  // ---- the view: slides one under another, small previews at the left, drawn only when they come near ----
  async function open(kit, b) {
    K = kit;
    const { el, btn, Shown } = kit;
    if (b[0] === 0xd0 && b[1] === 0xcf && b[2] === 0x11 && b[3] === 0xe0) throw new Shown('File PowerPoint này có mật khẩu hoặc là dạng đời cũ (.ppt), nên chưa xem được ở đây. Bạn lưu lại thành .pptx hoặc tải về để mở bằng PowerPoint.');
    if (typeof DecompressionStream !== 'function') throw new Shown('Máy này chưa xem được file PowerPoint ở đây. Bạn tải về để mở bằng PowerPoint.');
    const z = kit.safeZip(b);
    await kit.inflateCheck(b, z);
    const zip = zipReader(b, z);
    const deck = await readDeck(zip);
    if (!deck) throw new Shown('File PowerPoint bị hỏng: không đọc được danh sách trang chiếu.');
    const n = deck.slides.length;
    if (!n) throw new Shown('File PowerPoint này không có trang chiếu nào.');
    const env = { zip, deck, kit: deckKit(zip, deck) };

    const main = el('div.scroll.ppm', { tabindex: 0, role: 'document', 'aria-label': 'Các trang chiếu' });
    const side = el('nav.ppn', { 'aria-label': 'Xem nhanh các trang chiếu' });
    const TW = 150, tk = TW / deck.W;
    const figs = [], thumbs = [];
    for (let i = 0; i < n; i++) {
      const holder = el('div.ppz', { id: `s-${i + 1}`, 'data-i': i });
      const cap = el('div.pcap', null, el('span.dim', null, String(i + 1)));
      const fig = el('section.pps', { 'aria-label': `Trang chiếu ${i + 1}` }, holder, cap);
      figs.push({ fig, holder, cap, drawn: false, job: null, slide: null, extra: false });
      main.append(fig);
      const tbox = el('div.ppy', { 'aria-hidden': 'true' });
      tbox.style.width = TW + 'px'; tbox.style.height = f2(deck.H * tk) + 'px';
      const tb = el('button.pth', { type: 'button', 'data-i': i, title: `Trang chiếu ${i + 1}`, onclick: () => goTo(i) }, el('span.dim', null, String(i + 1)), tbox);
      thumbs.push({ b: tb, box: tbox, drawn: false });
      side.append(tb);
    }

    // ---- size: 100% is the width of the window; the zoom of the bar multiplies it ----
    let fitK = 1, zoomV = 1, k = 1;
    const fit = () => Math.max(0.05, (main.clientWidth - 48) / deck.W);
    const current = () => {
      const y = main.scrollTop + main.clientHeight / 3;
      let lo = 0, hi = n - 1;
      while (lo < hi) { const mid = (lo + hi + 1) >> 1; if (figs[mid].fig.offsetTop <= y) lo = mid; else hi = mid - 1; }
      return lo;
    };
    function layoutAll(keep) {
      const at = keep ? current() : -1, f = figs[at];
      const off = f ? (main.scrollTop - f.fig.offsetTop) / Math.max(1, f.fig.offsetHeight) : 0;
      k = fitK * zoomV;
      for (const x of figs) {
        x.holder.style.width = f2(deck.W * k) + 'px'; x.holder.style.height = f2(deck.H * k) + 'px';
        if (x.slide) x.slide.style.transform = `scale(${k})`;
      }
      if (f) main.scrollTop = f.fig.offsetTop + off * f.fig.offsetHeight;
    }
    const zm = kit.zoomer(null, (v) => { zoomV = v; layoutAll(true); });

    // ---- drawing near the screen; far slides give back their memory ----
    let q = '';
    const ranges = new Map(), drawnSet = new Set();
    function extras(i, hidden) {
      const f = figs[i];
      if (hidden) { f.cap.append(el('span.phid', null, 'Ẩn')); f.fig.classList.add('hid'); thumbs[i].b.append(el('span.phid', null, 'Ẩn')); }
      notesOf(zip, deck.slides[i]).then((lines) => {
        if (!lines.length) return;
        const box = el('div.pnote', { hidden: true }, lines.map((t) => el('p', null, t)));
        const nb = btn('Ghi chú', () => { box.hidden = !box.hidden; nb.setAttribute('aria-expanded', String(!box.hidden)); }, 'Ghi chú của người trình bày');
        nb.setAttribute('aria-expanded', 'false');
        f.cap.append(nb);
        f.fig.append(box);
      }).catch(() => {});
    }
    function trim() {
      if (drawnSet.size <= 40) return;
      const mid = current();
      [...drawnSet].sort((a, c) => Math.abs(c - mid) - Math.abs(a - mid)).slice(0, drawnSet.size - 40).forEach((j) => {
        const f = figs[j];
        f.holder.replaceChildren(); f.drawn = false; f.slide = null;
        drawnSet.delete(j); ranges.delete(j);
      });
      mark();
    }
    function draw(i) {
      const f = figs[i];
      if (f.drawn) return Promise.resolve();
      return f.job ||= (async () => {
        try {
          const s = await drawSlide(env, i);
          s.box.style.transform = `scale(${k})`;
          f.holder.replaceChildren(s.box);
          f.slide = s.box;
          if (!f.extra) { f.extra = true; extras(i, s.hidden); }
        } catch {
          f.holder.replaceChildren(el('p.dim.pnp', null, 'Không vẽ được trang chiếu này.'));
        } finally { f.drawn = true; f.job = null; }
        drawnSet.add(i);
        if (q) { ranges.set(i, find(f.holder)); mark(); }
        trim();
      })();
    }
    async function drawThumb(i) {
      const t = thumbs[i];
      if (t.drawn) return;
      t.drawn = true;
      try {
        const s = await drawSlide(env, i);
        s.box.style.transform = `scale(${tk})`;
        s.box.inert = true;
        t.box.replaceChildren(s.box);
      } catch { /* the preview stays empty; the slide itself says what failed */ }
    }
    const watch = new IntersectionObserver((list) => { for (const o of list) if (o.isIntersecting) draw(Number(o.target.dataset.i)); }, { root: main, rootMargin: '1200px 0px' });
    const twatch = new IntersectionObserver((list) => { for (const o of list) if (o.isIntersecting) drawThumb(Number(o.target.dataset.i)); }, { root: side, rootMargin: '300px 0px' });
    figs.forEach((f) => watch.observe(f.holder));
    thumbs.forEach((t) => twatch.observe(t.b));

    // ---- the bar, scrolling, keys ----
    const pageNo = el('input.pno', { type: 'number', min: 1, max: n, value: 1, 'aria-label': 'Số trang chiếu' });
    const goTo = (i) => figs[Math.max(0, Math.min(n - 1, i))].fig.scrollIntoView({ block: 'start' });
    pageNo.addEventListener('change', () => goTo((Number(pageNo.value) || 1) - 1));
    let raf = 0, shown = -1;
    const onScroll = () => {
      raf = 0;
      const i = current();
      if (document.activeElement !== pageNo) pageNo.value = i + 1;
      if (i === shown) return;
      thumbs[shown]?.b.removeAttribute('aria-current');
      thumbs[i].b.setAttribute('aria-current', 'true');
      if (side.offsetParent) thumbs[i].b.scrollIntoView({ block: 'nearest' });
      shown = i;
    };
    main.addEventListener('scroll', () => { if (!raf) raf = requestAnimationFrame(onScroll); }, { passive: true });
    main.addEventListener('wheel', (e) => { if (!e.ctrlKey) return; e.preventDefault(); zm.set(zm.get() * (e.deltaY < 0 ? 1.1 : 1 / 1.1)); }, { passive: false });
    // PageUp/PageDown/Home/End step by slides; the arrows stay with view.js, which passes them up to step between files.
    const keys = (e) => {
      if (e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey || /^(INPUT|TEXTAREA|SELECT)$/.test(e.target.tagName || '')) return;
      const i = current();
      let to;
      if (e.key === 'PageDown') to = i + 1;
      else if (e.key === 'PageUp') to = figs[i].fig.offsetTop < main.scrollTop - 4 ? i : i - 1;
      else if (e.key === 'Home') to = 0;
      else if (e.key === 'End') to = n - 1;
      else return;
      e.preventDefault();
      goTo(to);
    };
    document.addEventListener('keydown', keys);
    let rz = 0;
    const seen = new ResizeObserver(() => { cancelAnimationFrame(rz); rz = requestAnimationFrame(() => { const v = fit(); if (Math.abs(v - fitK) > 1e-3) { fitK = v; layoutAll(true); } }); });
    kit.later(() => { watch.disconnect(); twatch.disconnect(); seen.disconnect(); document.removeEventListener('keydown', keys); cancelAnimationFrame(raf); cancelAnimationFrame(rz); });

    // ---- finding: the words of every slide come from its xml; the marks are set in the slides that are drawn ----
    const words = [];
    let hits = [];
    function find(root) {
      const out = [];
      if (!q) return out;
      const walk = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
      for (let t = walk.nextNode(); t && out.length < 5000; t = walk.nextNode()) {
        const s = t.data.toLowerCase();
        for (let p = s.indexOf(q); p >= 0 && out.length < 5000; p = s.indexOf(q, p + q.length)) { const r = new Range(); r.setStart(t, p); r.setEnd(t, p + q.length); out.push(r); }
      }
      return out;
    }
    function mark() {
      if (!window.Highlight) return;
      const all = [...ranges.values()].flat().slice(0, 5000);
      if (all.length) CSS.highlights.set('hits', new Highlight(...all)); else CSS.highlights.delete('hits');
    }
    kit.setSeek({
      async run(qq, old) {
        q = qq; hits = []; ranges.clear();
        CSS.highlights?.delete('hit');
        if (q) for (let i = 0; i < n && hits.length < 5000; i++) {
          words[i] ??= await wordsOf(zip, deck.slides[i]);
          if (old?.()) return 0;
          let c = 0;
          for (let p = words[i].indexOf(q); p >= 0 && hits.length < 5000; p = words[i].indexOf(q, p + q.length)) hits.push([i, c++]);
        }
        if (q) figs.forEach((f, i) => { if (f.slide) ranges.set(i, find(f.holder)); });
        mark();
        return hits.length;
      },
      async go(h) {
        const [i, c] = hits[h] || [];
        if (i == null) return;
        await draw(i);
        if (!ranges.has(i)) { ranges.set(i, find(figs[i].holder)); mark(); }
        const list = ranges.get(i), r = list[Math.min(c, list.length - 1)];
        if (r && window.Highlight) CSS.highlights.set('hit', new Highlight(r));
        (r?.startContainer.parentElement || figs[i].fig).scrollIntoView({ block: 'center', inline: 'nearest' });
      },
    });

    kit.put(kit.bar(el('span.dim', null, 'Trang chiếu'), pageNo, el('span.dim', null, `/ ${kit.num(n)} · ${kit.mb(b.length)}`), el('span.grow'),
      zm.tools, btn('Tìm', () => kit.finder.open(), 'Ctrl+F')), el('div.ppx', null, side, main));
    fitK = fit();
    layoutAll(false);
    seen.observe(main);
    onScroll();
    main.focus();
  }

  window.Slides = { open };
})();
