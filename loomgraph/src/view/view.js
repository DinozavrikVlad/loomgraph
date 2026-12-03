// js: inlined into the one HTML file loomgraph writes; the Rust crate has no JavaScript build.
(function () {
  "use strict";

  const data = JSON.parse(document.getElementById("lg-data").textContent);
  const N = data.nodes.length;
  const E = data.edges.length;
  const reduced = matchMedia("(prefers-reduced-motion: reduce)");

  // ---- the graph, in arrays ----
  const kind = data.nodes.map((n) => n[1]);
  const fileOf = data.nodes.map((n) => (n[2] >= 0 ? data.files[n[2]] : ""));
  // A file is named by its folder and name: `mod.rs` alone names a dozen.
  const label = data.nodes.map((n, i) => (kind[i] === "file" ? n[0].split("/").slice(-2).join("/") : n[0]));
  const lineOf = data.nodes.map((n) => n[3]);
  const group = Uint8Array.from(data.nodes, (n) => n[4]);
  const src = Uint32Array.from(data.edges, (e) => e[0]);
  const dst = Uint32Array.from(data.edges, (e) => e[1]);
  const rel = Uint8Array.from(data.edges, (e) => e[2]);
  const via = Int8Array.from(data.edges, (e) => e[3]);
  const degree = new Uint32Array(N);
  for (let e = 0; e < E; e++) {
    degree[src[e]]++;
    degree[dst[e]]++;
  }
  // Edges by node, both directions.
  const start = new Uint32Array(N + 1);
  for (let e = 0; e < E; e++) {
    start[src[e] + 1]++;
    start[dst[e] + 1]++;
  }
  for (let i = 0; i < N; i++) start[i + 1] += start[i];
  const incident = new Uint32Array(2 * E);
  const fill = start.slice(0, N);
  for (let e = 0; e < E; e++) {
    incident[fill[src[e]]++] = e;
    incident[fill[dst[e]]++] = e;
  }
  const kinds = [...new Set(kind)].sort();
  const kindIndex = Uint8Array.from(kind, (k) => kinds.indexOf(k));
  // The links a reader is least sure of: the one definition by a name in
  // the folder or the tree.
  const uncertain = new Set(["folder", "tree"].map((v) => data.vias.indexOf(v)).filter((v) => v >= 0));
  // By size, so the labels of the most linked nodes win their place.
  const byDegree = Uint32Array.from({ length: N }, (_, i) => i).sort((a, b) => degree[b] - degree[a]);

  // ---- what is shown ----
  const relationOn = new Array(data.relations.length).fill(true);
  const kindOn = new Array(kinds.length).fill(true);
  const shown = new Uint8Array(N);
  const edgeShown = new Uint8Array(E);
  let only = -1; // the node whose links alone are shown
  let selected = -1;
  let hovered = -1;
  let groupLit = -1;

  function refresh() {
    for (let i = 0; i < N; i++) shown[i] = kindOn[kindIndex[i]] ? 1 : 0;
    if (only >= 0) {
      const keep = new Uint8Array(N);
      keep[only] = 1;
      for (let k = start[only]; k < start[only + 1]; k++) {
        const e = incident[k];
        if (relationOn[rel[e]]) keep[src[e] === only ? dst[e] : src[e]] = 1;
      }
      for (let i = 0; i < N; i++) shown[i] &= keep[i];
    }
    let nodes = 0;
    let links = 0;
    for (let i = 0; i < N; i++) nodes += shown[i];
    for (let e = 0; e < E; e++) {
      edgeShown[e] = relationOn[rel[e]] && shown[src[e]] && shown[dst[e]] ? 1 : 0;
      links += edgeShown[e];
    }
    count.textContent = `${nodes.toLocaleString("en-US")} nodes, ${links.toLocaleString("en-US")} links`;
  }

  // ---- layout: a force simulation with Barnes-Hut repulsion ----
  const x = new Float64Array(N);
  const y = new Float64Array(N);
  const vx = new Float64Array(N);
  const vy = new Float64Array(N);
  const fixed = new Int32Array(N).fill(0);
  let alpha = 1;
  let alphaTarget = 0;
  const alphaMin = 0.002;
  const alphaDecay = 1 - Math.pow(alphaMin, 1 / 300);
  const velocityDecay = 0.4;
  const theta2 = 0.81;

  function seed() {
    // The same graph lays out the same way: a fixed pseudo-random seed.
    let s = 0x9e3779b9;
    const random = () => {
      s = (s + 0x6d2b79f5) | 0;
      let t = Math.imul(s ^ (s >>> 15), 1 | s);
      t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
      return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
    const groups = data.groups.length;
    const size = new Uint32Array(groups);
    for (let i = 0; i < N; i++) size[group[i]]++;
    const ring = 12 * Math.sqrt(N);
    const home = (g) => {
      const a = (2 * Math.PI * g) / Math.max(1, groups);
      return [ring * Math.cos(a), ring * Math.sin(a)];
    };
    // Files first, then what they contain near them.
    const placed = new Uint8Array(N);
    for (let i = 0; i < N; i++) {
      if (kind[i] !== "file") continue;
      const [hx, hy] = home(group[i]);
      const r = 8 * Math.sqrt(size[group[i]]) * Math.sqrt(random());
      const a = 2 * Math.PI * random();
      x[i] = hx + r * Math.cos(a);
      y[i] = hy + r * Math.sin(a);
      placed[i] = 1;
    }
    const contains = data.relations.indexOf("contains");
    for (let pass = 0; pass < 4; pass++) {
      for (let e = 0; e < E; e++) {
        if (rel[e] !== contains || !placed[src[e]] || placed[dst[e]]) continue;
        const t = dst[e];
        x[t] = x[src[e]] + 20 * (random() - 0.5);
        y[t] = y[src[e]] + 20 * (random() - 0.5);
        placed[t] = 1;
      }
    }
    for (let i = 0; i < N; i++) {
      if (placed[i]) continue;
      const [hx, hy] = home(group[i]);
      const r = 8 * Math.sqrt(size[group[i]]) * Math.sqrt(random());
      const a = 2 * Math.PI * random();
      x[i] = hx + r * Math.cos(a);
      y[i] = hy + r * Math.sin(a);
    }
  }

  // The quadtree, rebuilt each tick in flat arrays.
  let cap = 0;
  let qx0, qy0, qs, qm, qmx, qmy, qbody, qkid;
  let cells = 0;

  function grow(need) {
    if (need <= cap) return;
    cap = Math.max(need, cap * 2, 1024);
    qx0 = new Float64Array(cap);
    qy0 = new Float64Array(cap);
    qs = new Float64Array(cap);
    qm = new Float64Array(cap);
    qmx = new Float64Array(cap);
    qmy = new Float64Array(cap);
    qbody = new Int32Array(cap);
    qkid = new Int32Array(cap * 4);
  }

  function cell(x0, y0, size) {
    if (cells >= cap) {
      // Keep what is built: copy into larger arrays.
      const old = [qx0, qy0, qs, qm, qmx, qmy, qbody, qkid];
      cap = 0;
      grow(cells * 2);
      [qx0, qy0, qs, qm, qmx, qmy, qbody].forEach((a, k) => a.set(old[k]));
      qkid.set(old[7]);
    }
    const c = cells++;
    qx0[c] = x0;
    qy0[c] = y0;
    qs[c] = size;
    qm[c] = 0;
    qmx[c] = 0;
    qmy[c] = 0;
    qbody[c] = -1;
    qkid[4 * c] = qkid[4 * c + 1] = qkid[4 * c + 2] = qkid[4 * c + 3] = -1;
    return c;
  }

  function quadrant(c, px, py) {
    const h = qs[c] / 2;
    return (px >= qx0[c] + h ? 1 : 0) + (py >= qy0[c] + h ? 2 : 0);
  }

  function child(c, q) {
    let k = qkid[4 * c + q];
    if (k < 0) {
      const h = qs[c] / 2;
      k = cell(qx0[c] + (q & 1 ? h : 0), qy0[c] + (q & 2 ? h : 0), h);
      qkid[4 * c + q] = k;
    }
    return k;
  }

  function insert(i) {
    let c = 0;
    for (let depth = 0; depth < 48; depth++) {
      qm[c] += 1;
      qmx[c] += x[i];
      qmy[c] += y[i];
      if (qbody[c] === -1 && qkid[4 * c] < 0 && qkid[4 * c + 1] < 0 && qkid[4 * c + 2] < 0 && qkid[4 * c + 3] < 0) {
        qbody[c] = i;
        return;
      }
      if (qbody[c] >= 0) {
        const j = qbody[c];
        qbody[c] = -2;
        if (x[j] === x[i] && y[j] === y[i]) {
          // On the same point: nudge, so the two can part.
          x[i] += 1e-3 * (i % 7) + 1e-3;
          y[i] += 1e-3 * (i % 5) + 1e-3;
        }
        const k = child(c, quadrant(c, x[j], y[j]));
        qm[k] += 1;
        qmx[k] += x[j];
        qmy[k] += y[j];
        qbody[k] = j;
      }
      c = child(c, quadrant(c, x[i], y[i]));
    }
  }

  const stack = new Int32Array(4096);

  function tick() {
    alpha += (alphaTarget - alpha) * alphaDecay;
    let x0 = Infinity;
    let y0 = Infinity;
    let x1 = -Infinity;
    let y1 = -Infinity;
    let any = false;
    for (let i = 0; i < N; i++) {
      if (!shown[i]) continue;
      any = true;
      if (x[i] < x0) x0 = x[i];
      if (y[i] < y0) y0 = y[i];
      if (x[i] > x1) x1 = x[i];
      if (y[i] > y1) y1 = y[i];
    }
    if (!any) return;
    grow(4 * N + 16);
    cells = 0;
    cell(x0 - 1, y0 - 1, Math.max(x1 - x0, y1 - y0) + 2);
    for (let i = 0; i < N; i++) if (shown[i]) insert(i);
    // Repulsion.
    const strength = -40 * alpha;
    for (let i = 0; i < N; i++) {
      if (!shown[i]) continue;
      let top = 0;
      stack[top++] = 0;
      while (top > 0) {
        const c = stack[--top];
        if (qm[c] === 0) continue;
        const dx = qmx[c] / qm[c] - x[i];
        const dy = qmy[c] / qm[c] - y[i];
        let l = dx * dx + dy * dy;
        if (qbody[c] >= 0 || (qs[c] * qs[c]) / theta2 < l) {
          if (qbody[c] === i) continue;
          if (l < 1) l = Math.sqrt(l) || 1;
          const w = (strength * qm[c]) / l;
          vx[i] += dx * w;
          vy[i] += dy * w;
        } else {
          for (let q = 0; q < 4; q++) {
            const k = qkid[4 * c + q];
            if (k >= 0 && top < stack.length) stack[top++] = k;
          }
        }
      }
    }
    // Links pull their ends to a rest length.
    for (let e = 0; e < E; e++) {
      if (!edgeShown[e]) continue;
      const s = src[e];
      const t = dst[e];
      const dx = x[t] + vx[t] - x[s] - vx[s] || 1e-6;
      const dy = y[t] + vy[t] - y[s] - vy[s] || 1e-6;
      const l = Math.sqrt(dx * dx + dy * dy);
      const rest = data.relations[rel[e]] === "contains" ? 24 : 48;
      const strengthE = 1 / Math.min(degree[s], degree[t]);
      const k = ((l - rest) / l) * alpha * strengthE;
      const bias = degree[s] / (degree[s] + degree[t]);
      vx[t] -= dx * k * bias;
      vy[t] -= dy * k * bias;
      vx[s] += dx * k * (1 - bias);
      vy[s] += dy * k * (1 - bias);
    }
    // A weak pull to the middle keeps parts that no link joins in view.
    for (let i = 0; i < N; i++) {
      if (!shown[i]) continue;
      vx[i] -= x[i] * 0.02 * alpha;
      vy[i] -= y[i] * 0.02 * alpha;
      if (fixed[i]) {
        vx[i] = 0;
        vy[i] = 0;
        continue;
      }
      vx[i] *= 1 - velocityDecay;
      vy[i] *= 1 - velocityDecay;
      x[i] += vx[i];
      y[i] += vy[i];
    }
  }

  // ---- drawing ----
  const canvas = document.getElementById("lg-canvas");
  const ctx = canvas.getContext("2d");
  const count = document.getElementById("lg-count");
  const status = document.getElementById("lg-status");
  let width = 0;
  let height = 0;
  let ratio = 1;
  let k = 1;
  let tx = 0;
  let ty = 0;
  let colors = {};
  let font = "";
  let dirty = true;
  let touched = false; // the reader moved the view: no more automatic fitting

  function readColors() {
    const css = getComputedStyle(document.documentElement);
    const v = (name) => css.getPropertyValue(name).trim();
    colors = {
      surface: v("--surface"),
      text: v("--text"),
      text2: v("--text-2"),
      edge: v("--edge"),
      strong: v("--edge-strong"),
      halo: v("--halo"),
      selected: v("--selected"),
      groups: [1, 2, 3, 4, 5, 6, 7, 8].map((n) => v(`--g${n}`)),
    };
    // The last group is "Other" when there are more folders than hues.
    if (data.groups[data.groups.length - 1] === "Other") {
      colors.groups[data.groups.length - 1] = v("--g8");
    }
    font = `12px ${v("--font")}`;
    dirty = true;
  }

  function resize() {
    ratio = window.devicePixelRatio || 1;
    width = canvas.clientWidth;
    height = canvas.clientHeight;
    canvas.width = Math.round(width * ratio);
    canvas.height = Math.round(height * ratio);
    dirty = true;
  }

  const radius = (i) => 2.5 + Math.sqrt(degree[i]) * 1.1;

  function focusNode() {
    return hovered >= 0 ? hovered : selected;
  }

  function lit(i) {
    const focus = focusNode();
    if (groupLit >= 0) return group[i] === groupLit;
    if (focus < 0) return true;
    return i === focus || neighbors.has(i);
  }

  function touches(e) {
    const focus = focusNode();
    if (focus >= 0) return src[e] === focus || dst[e] === focus;
    return groupLit >= 0 && group[src[e]] === groupLit && group[dst[e]] === groupLit;
  }

  let neighbors = new Set();
  function setNeighbors() {
    neighbors = new Set();
    const focus = focusNode();
    if (focus >= 0) {
      for (let q = start[focus]; q < start[focus + 1]; q++) {
        const e = incident[q];
        if (edgeShown[e]) neighbors.add(src[e] === focus ? dst[e] : src[e]);
      }
    }
    dirty = true;
  }

  // ---- fades ----
  // Each value eases to its target by exponential approach: it is an
  // ease-out, and a new target picks up from wherever the fade is.
  const DIM = 0.15; // a dimmed node's opacity
  const nodeA = new Float32Array(N).fill(1);
  const edgeA = new Float32Array(E); // how much a link stands out
  const labelA = new Float32Array(N);
  const labelWanted = new Uint8Array(N);
  let dimA = 0; // how far the whole graph is dimmed
  let lastFade = 0;

  // Steps every fade by dt milliseconds; true while any still moves.
  function fade(now) {
    const dt = lastFade ? Math.min(64, now - lastFade) : 16;
    lastFade = now;
    // 95% of the way in 150 ms coming in, 120 ms going out.
    const rise = reduced.matches ? 1 : 1 - Math.exp(-dt / 50);
    const fall = reduced.matches ? 1 : 1 - Math.exp(-dt / 40);
    const step = (v, t) => {
      const d = t - v;
      if (Math.abs(d) < 0.004) return t;
      return v + d * (d > 0 ? rise : fall);
    };
    let moving = false;
    const dimming = focusNode() >= 0 || groupLit >= 0;
    const d = step(dimA, dimming ? 1 : 0);
    if (d !== dimA) moving = true;
    dimA = d;
    for (let i = 0; i < N; i++) {
      const v = step(nodeA[i], !dimming || lit(i) ? 1 : DIM);
      if (v !== nodeA[i]) moving = true;
      nodeA[i] = v;
      const l = step(labelA[i], labelWanted[i]);
      if (l !== labelA[i]) moving = true;
      labelA[i] = l;
    }
    for (let e = 0; e < E; e++) {
      const v = step(edgeA[e], dimming && touches(e) ? 1 : 0);
      if (v !== edgeA[e]) moving = true;
      edgeA[e] = v;
    }
    return moving;
  }

  function draw() {
    dirty = false;
    ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
    ctx.fillStyle = colors.surface;
    ctx.fillRect(0, 0, width, height);
    // Links: certain ones solid, the least certain dashed.
    ctx.lineWidth = 1;
    ctx.strokeStyle = colors.edge;
    ctx.globalAlpha = 1 - 0.7 * dimA;
    for (const dashed of [false, true]) {
      ctx.setLineDash(dashed ? [3, 3] : []);
      ctx.beginPath();
      for (let e = 0; e < E; e++) {
        if (!edgeShown[e] || uncertain.has(via[e]) !== dashed || edgeA[e] > 0.99) continue;
        ctx.moveTo(x[src[e]] * k + tx, y[src[e]] * k + ty);
        ctx.lineTo(x[dst[e]] * k + tx, y[dst[e]] * k + ty);
      }
      ctx.stroke();
    }
    // Nodes.
    for (let i = 0; i < N; i++) {
      if (!shown[i]) continue;
      const sx = x[i] * k + tx;
      const sy = y[i] * k + ty;
      const r = Math.max(1.5, radius(i) * k);
      if (sx < -r || sy < -r || sx > width + r || sy > height + r) continue;
      ctx.globalAlpha = nodeA[i];
      ctx.fillStyle = colors.groups[group[i]] || colors.groups[7];
      ctx.beginPath();
      ctx.arc(sx, sy, r, 0, 2 * Math.PI);
      ctx.fill();
    }
    // The links of the node in focus, with their direction, over the rest.
    ctx.strokeStyle = colors.strong;
    ctx.fillStyle = colors.strong;
    ctx.lineWidth = 1.5;
    let any = false;
    for (let e = 0; e < E; e++) {
      if (!edgeShown[e] || edgeA[e] < 0.01) continue;
      any = true;
      ctx.globalAlpha = edgeA[e];
      ctx.setLineDash(uncertain.has(via[e]) ? [4, 3] : []);
      const ax = x[src[e]] * k + tx;
      const ay = y[src[e]] * k + ty;
      const bx = x[dst[e]] * k + tx;
      const by = y[dst[e]] * k + ty;
      const l = Math.hypot(bx - ax, by - ay) || 1;
      const r = Math.max(1.5, radius(dst[e]) * k) + 2;
      const ex = bx - ((bx - ax) / l) * r;
      const ey = by - ((by - ay) / l) * r;
      ctx.beginPath();
      ctx.moveTo(ax, ay);
      ctx.lineTo(ex, ey);
      ctx.stroke();
      if (l > 24) {
        const ux = (bx - ax) / l;
        const uy = (by - ay) / l;
        ctx.setLineDash([]);
        ctx.beginPath();
        ctx.moveTo(ex, ey);
        ctx.lineTo(ex - ux * 7 - uy * 3.5, ey - uy * 7 + ux * 3.5);
        ctx.lineTo(ex - ux * 7 + uy * 3.5, ey - uy * 7 - ux * 3.5);
        ctx.closePath();
        ctx.fill();
      }
    }
    ctx.setLineDash([]);
    if (any) {
      // Their ends again, so the links do not cross them.
      for (let i = 0; i < N; i++) {
        if (!shown[i] || nodeA[i] < 0.5 || dimA < 0.01) continue;
        ctx.globalAlpha = nodeA[i] * dimA;
        ctx.fillStyle = colors.groups[group[i]] || colors.groups[7];
        ctx.beginPath();
        ctx.arc(x[i] * k + tx, y[i] * k + ty, Math.max(2, radius(i) * k), 0, 2 * Math.PI);
        ctx.fill();
      }
    }
    ctx.globalAlpha = 1;
    if (selected >= 0 && shown[selected]) {
      ctx.strokeStyle = colors.text;
      ctx.lineWidth = 2;
      ctx.beginPath();
      ctx.arc(x[selected] * k + tx, y[selected] * k + ty, Math.max(2, radius(selected) * k) + 3, 0, 2 * Math.PI);
      ctx.stroke();
    }
    labels();
    ctx.globalAlpha = 1;
  }

  // Labels where they fit: the node in focus and its neighbors first, then
  // the most linked, none over another. A label that wins or loses its
  // place fades rather than blinks.
  function labels() {
    const focus = focusNode();
    const dimming = focus >= 0 || groupLit >= 0;
    ctx.font = font;
    ctx.textBaseline = "middle";
    ctx.lineJoin = "round";
    const cellW = 64;
    const cellH = 16;
    const taken = new Map();
    const boxes = [];
    const free = (bx, by, bw, bh) => {
      const c0 = Math.floor(bx / cellW);
      const c1 = Math.floor((bx + bw) / cellW);
      const r0 = Math.floor(by / cellH);
      const r1 = Math.floor((by + bh) / cellH);
      for (let c = c0; c <= c1; c++) {
        for (let r = r0; r <= r1; r++) {
          for (const b of taken.get(c * 100003 + r) || []) {
            const o = boxes[b];
            if (bx < o[0] + o[2] && o[0] < bx + bw && by < o[1] + o[3] && o[1] < by + bh) return false;
          }
        }
      }
      const id = boxes.push([bx, by, bw, bh]) - 1;
      for (let c = c0; c <= c1; c++) {
        for (let r = r0; r <= r1; r++) {
          const key = c * 100003 + r;
          if (!taken.has(key)) taken.set(key, []);
          taken.get(key).push(id);
        }
      }
      return true;
    };
    const order = [];
    if (focus >= 0) order.push(focus);
    for (const n of neighbors) order.push(n);
    for (const i of byDegree) order.push(i);
    labelWanted.fill(0);
    let placedCount = 0;
    let rank = 0;
    const done = new Uint8Array(N);
    for (const i of order) {
      if (done[i] || !shown[i] || placedCount > 400) continue;
      done[i] = 1;
      rank++;
      const r = Math.max(1.5, radius(i) * k);
      const important = i === focus || neighbors.has(i);
      // The most linked are named at any zoom: the overview reads by them.
      if (!important && ((r < 4 && rank > 24) || (dimming && !lit(i)))) continue;
      const sx = x[i] * k + tx;
      const sy = y[i] * k + ty;
      if (sx < -50 || sy < -20 || sx > width + 50 || sy > height + 20) continue;
      const text = label[i].length > 48 ? label[i].slice(0, 47) + "…" : label[i];
      const w = ctx.measureText(text).width;
      if (!free(sx - w / 2 - 2, sy + r + 1, w + 4, 16)) continue;
      placedCount++;
      labelWanted[i] = 1;
    }
    for (let i = 0; i < N; i++) {
      if (labelA[i] < 0.02 || !shown[i]) continue;
      const r = Math.max(1.5, radius(i) * k);
      const sx = x[i] * k + tx;
      const sy = y[i] * k + ty;
      const text = label[i].length > 48 ? label[i].slice(0, 47) + "…" : label[i];
      const w = ctx.measureText(text).width;
      const important = i === focus || neighbors.has(i);
      ctx.globalAlpha = labelA[i];
      ctx.lineWidth = 3;
      ctx.strokeStyle = colors.halo;
      ctx.strokeText(text, sx - w / 2, sy + r + 9);
      ctx.fillStyle = important || !dimming ? colors.text : colors.text2;
      ctx.fillText(text, sx - w / 2, sy + r + 9);
    }
  }

  // ---- the camera ----
  function fit(animate) {
    let x0 = Infinity;
    let y0 = Infinity;
    let x1 = -Infinity;
    let y1 = -Infinity;
    for (let i = 0; i < N; i++) {
      if (!shown[i]) continue;
      x0 = Math.min(x0, x[i]);
      y0 = Math.min(y0, y[i]);
      x1 = Math.max(x1, x[i]);
      y1 = Math.max(y1, y[i]);
    }
    if (x0 === Infinity) return;
    const pad = 48;
    const nk = Math.min(4, Math.max(0.02, Math.min((width - 2 * pad) / (x1 - x0 || 1), (height - 2 * pad) / (y1 - y0 || 1))));
    camera(nk, width / 2 - ((x0 + x1) / 2) * nk, height / 2 - ((y0 + y1) / 2) * nk, animate);
  }

  // The middle of what the panels over the canvas leave free: beside a
  // panel at a side, above a sheet across the bottom.
  function middle() {
    const own = canvas.getBoundingClientRect();
    let x0 = 0;
    let x1 = width;
    let y1 = height;
    for (const el of [details, document.getElementById("lg-card")]) {
      if (el.hidden || !el.getClientRects().length) continue;
      const box = el.getBoundingClientRect();
      if (box.width >= width - 48) y1 = Math.min(y1, box.top - own.top);
      else if (box.left - own.left > width / 2) x1 = Math.min(x1, box.left - own.left);
      else x0 = Math.max(x0, box.right - own.left);
    }
    return [(x0 + x1) / 2, y1 / 2];
  }

  function centerOn(i) {
    follow = i;
    const nk = Math.max(k, 1.2);
    if (reduced.matches) {
      const [mx, my] = middle();
      camera(nk, mx - x[i] * nk, my - y[i] * nk, false);
      return;
    }
    flight = { from: [k, tx, ty], node: i, k: nk, at: performance.now() };
  }

  let flight = null;
  // The node the camera keeps in the middle while the layout still moves,
  // until the reader moves the view.
  let follow = -1;
  function camera(nk, ntx, nty, animate) {
    if (!animate || reduced.matches) {
      k = nk;
      tx = ntx;
      ty = nty;
      dirty = true;
      return;
    }
    flight = { from: [k, tx, ty], to: [nk, ntx, nty], at: performance.now() };
  }

  function fly(now) {
    const t = Math.min(1, (now - flight.at) / 240);
    const e = 1 - Math.pow(1 - t, 3);
    const [k0, x0, y0] = flight.from;
    let [k1, x1, y1] = flight.to || [];
    if (flight.node !== undefined) {
      // The node may still be moving: aim at where it is now.
      const [mx, my] = middle();
      k1 = flight.k;
      x1 = mx - x[flight.node] * k1;
      y1 = my - y[flight.node] * k1;
    }
    k = k0 + (k1 - k0) * e;
    tx = x0 + (x1 - x0) * e;
    ty = y0 + (y1 - y0) * e;
    if (t >= 1) flight = null;
    dirty = true;
  }

  function zoomAt(factor, px, py) {
    const nk = Math.min(8, Math.max(0.02, k * factor));
    tx = px - ((px - tx) * nk) / k;
    ty = py - ((py - ty) * nk) / k;
    k = nk;
    touched = true;
    follow = -1;
    dirty = true;
  }

  // ---- the loop ----
  let fitted = false;
  function frame(now) {
    if (flight) fly(now);
    if (alpha > alphaMin || alphaTarget > 0) {
      tick();
      dirty = true;
      if (follow >= 0 && !flight && shown[follow]) {
        const [mx, my] = middle();
        tx = mx - x[follow] * k;
        ty = my - y[follow] * k;
      }
      if (!fitted && !touched && alpha < 0.3) {
        fit(true);
        fitted = true;
      }
    }
    hoverIntent(now);
    if (fade(now)) dirty = true;
    if (dirty) draw();
    requestAnimationFrame(frame);
  }

  function reheat(to) {
    if (reduced.matches) {
      // No motion: settle at once.
      alpha = Math.max(alpha, to);
      for (let n = 0; n < 300 && alpha > alphaMin; n++) tick();
      dirty = true;
      return;
    }
    alpha = Math.max(alpha, to);
  }

  // ---- picking ----
  function nodeAt(px, py) {
    let best = -1;
    let bestD = Infinity;
    for (let i = 0; i < N; i++) {
      if (!shown[i]) continue;
      const dx = x[i] * k + tx - px;
      const dy = y[i] * k + ty - py;
      const d = dx * dx + dy * dy;
      const r = Math.max(1.5, radius(i) * k) + 4;
      if (d < r * r && d < bestD) {
        best = i;
        bestD = d;
      }
    }
    return best;
  }

  // A pointer passing over nodes on its way lights none of them: a node
  // lights after the pointer rests on it, and goes out a little later.
  let pending = { node: -1, at: 0 };
  function hoverIntent(now) {
    if (pending.node === hovered || drag) return;
    if (now - pending.at < (pending.node >= 0 ? 70 : 120)) return;
    hovered = pending.node;
    setNeighbors();
  }

  const pointers = new Map();
  let drag = null;
  let pinch = null;

  function local(ev) {
    const box = canvas.getBoundingClientRect();
    return [ev.clientX - box.left, ev.clientY - box.top];
  }

  canvas.addEventListener("pointerdown", (ev) => {
    canvas.setPointerCapture(ev.pointerId);
    follow = -1;
    const [px, py] = local(ev);
    pointers.set(ev.pointerId, [px, py]);
    if (pointers.size === 2) {
      const [a, b] = [...pointers.values()];
      pinch = { d: Math.hypot(a[0] - b[0], a[1] - b[1]), k };
      drag = null;
      return;
    }
    const i = nodeAt(px, py);
    drag = { node: i, px, py, tx, ty, moved: false };
    if (i >= 0) {
      fixed[i] = 1;
      alphaTarget = 0.3;
      reheat(0.3);
    }
    canvas.classList.add("lg-dragging");
  });

  canvas.addEventListener("pointermove", (ev) => {
    const [px, py] = local(ev);
    if (pointers.has(ev.pointerId)) pointers.set(ev.pointerId, [px, py]);
    if (pinch && pointers.size === 2) {
      const [a, b] = [...pointers.values()];
      const d = Math.hypot(a[0] - b[0], a[1] - b[1]);
      zoomAt((pinch.k * d) / pinch.d / k, (a[0] + b[0]) / 2, (a[1] + b[1]) / 2);
      return;
    }
    if (drag) {
      if (Math.hypot(px - drag.px, py - drag.py) > 4) drag.moved = true;
      if (drag.node >= 0) {
        x[drag.node] = (px - tx) / k;
        y[drag.node] = (py - ty) / k;
      } else if (drag.moved) {
        tx = drag.tx + px - drag.px;
        ty = drag.ty + py - drag.py;
        touched = true;
      }
      dirty = true;
      return;
    }
    const i = nodeAt(px, py);
    canvas.classList.toggle("lg-pointing", i >= 0);
    if (i !== pending.node) pending = { node: i, at: performance.now() };
  });

  function release(ev) {
    pointers.delete(ev.pointerId);
    if (pointers.size < 2) pinch = null;
    if (!drag) return;
    const d = drag;
    drag = null;
    canvas.classList.remove("lg-dragging");
    if (d.node >= 0) {
      fixed[d.node] = 0;
      alphaTarget = 0;
    }
    if (!d.moved && ev.type === "pointerup") select(d.node >= 0 ? d.node : -1, false);
  }
  canvas.addEventListener("pointerup", release);
  canvas.addEventListener("pointercancel", release);
  canvas.addEventListener("pointerleave", () => {
    if (!drag) pending = { node: -1, at: performance.now() };
  });

  canvas.addEventListener(
    "wheel",
    (ev) => {
      ev.preventDefault();
      const [px, py] = local(ev);
      const step = ev.deltaMode === 1 ? 40 : 1;
      zoomAt(Math.exp(-ev.deltaY * step * 0.0015), px, py);
    },
    { passive: false },
  );

  canvas.addEventListener("keydown", (ev) => {
    const pan = 64;
    switch (ev.code) {
      case "ArrowLeft":
        tx += pan;
        break;
      case "ArrowRight":
        tx -= pan;
        break;
      case "ArrowUp":
        ty += pan;
        break;
      case "ArrowDown":
        ty -= pan;
        break;
      case "Equal":
      case "NumpadAdd":
        zoomAt(1.25, width / 2, height / 2);
        break;
      case "Minus":
      case "NumpadSubtract":
        zoomAt(0.8, width / 2, height / 2);
        break;
      case "Digit0":
      case "Numpad0":
        fit(true);
        break;
      case "Escape":
        select(-1, false);
        break;
      default:
        return;
    }
    ev.preventDefault();
    touched = true;
    follow = -1;
    dirty = true;
  });

  document.addEventListener("keydown", (ev) => {
    const typing = ev.target instanceof HTMLInputElement && ev.target.type !== "radio" && ev.target.type !== "checkbox";
    if (ev.code === "Slash" && !typing && !ev.ctrlKey && !ev.metaKey && !ev.altKey) {
      ev.preventDefault();
      input.focus();
      input.select();
    }
  });

  // ---- the details panel ----
  const details = document.getElementById("lg-details");
  const nodeName = document.getElementById("lg-node");
  const where = document.getElementById("lg-where");
  const linksBox = document.getElementById("lg-links");
  const onlyBox = document.getElementById("lg-only");
  const names = {
    calls: ["Calls", "Called by"],
    contains: ["Contains", "Contained in"],
    imports: ["Imports", "Imported by"],
    references: ["Reads", "Read by"],
    inherits: ["Inherits", "Inherited by"],
    implements: ["Implements", "Implemented by"],
    links: ["Links to", "Linked from"],
    mentions: ["Mentions", "Mentioned in"],
  };

  function place(i) {
    if (!fileOf[i]) return data.nodes[i][1] === "module" ? "outside the tree" : "";
    return lineOf[i] > 0 ? `${fileOf[i]}:${lineOf[i]}` : fileOf[i];
  }

  function select(i, center) {
    selected = i;
    if (i < 0) follow = -1;
    if (i < 0 && only >= 0) {
      only = -1;
      onlyBox.checked = false;
      refresh();
      reheat(0.2);
    }
    setNeighbors();
    dirty = true;
    if (i < 0) {
      details.hidden = true;
      status.textContent = "";
      return;
    }
    nodeName.textContent = label[i];
    where.textContent = [kind[i], place(i)].filter(Boolean).join(" in ");
    onlyBox.checked = only === i;
    const lists = new Map();
    for (let q = start[i]; q < start[i + 1]; q++) {
      const e = incident[q];
      if (!relationOn[rel[e]]) continue;
      const out = src[e] === i;
      const r = data.relations[rel[e]];
      const title = (names[r] || [r, `${r} (to here)`])[out ? 0 : 1];
      if (!lists.has(title)) lists.set(title, []);
      lists.get(title).push([out ? dst[e] : src[e], via[e]]);
    }
    linksBox.replaceChildren();
    for (const [title, items] of lists) {
      const h = document.createElement("h3");
      h.className = "lg-rel";
      h.textContent = `${title} (${items.length})`;
      const ul = document.createElement("ul");
      ul.className = "lg-links";
      items.sort((a, b) => label[a[0]].localeCompare(label[b[0]]));
      for (const [n, v] of items.slice(0, 300)) {
        const li = document.createElement("li");
        const b = document.createElement("button");
        b.type = "button";
        b.className = "lg-link";
        const dot = document.createElement("span");
        dot.className = "lg-dot";
        dot.style.background = colors.groups[group[n]] || colors.groups[7];
        const name = document.createElement("span");
        name.className = "lg-link-name";
        name.textContent = label[n];
        b.append(dot, name);
        if (v >= 0) {
          const m = document.createElement("span");
          m.className = "lg-meta";
          m.textContent = `via ${data.vias[v]}`;
          b.append(m);
        }
        b.addEventListener("click", () => select(n, true));
        li.append(b);
        ul.append(li);
      }
      if (items.length > 300) {
        const li = document.createElement("li");
        li.className = "lg-meta";
        li.textContent = `and ${items.length - 300} more`;
        ul.append(li);
      }
      linksBox.append(h, ul);
    }
    details.hidden = false;
    status.textContent = `${label[i]} selected`;
    if (center) {
      if (!shown[i]) {
        kindOn[kindIndex[i]] = true;
        syncChecks();
        refresh();
      }
      centerOn(i);
    }
  }

  document.getElementById("lg-close").addEventListener("click", () => {
    select(-1, false);
    canvas.focus();
  });

  onlyBox.addEventListener("change", () => {
    only = onlyBox.checked ? selected : -1;
    refresh();
    setNeighbors();
    reheat(0.3);
    if (!reduced.matches) fitted = false;
    touched = false;
    if (reduced.matches) fit(false);
  });

  // ---- search ----
  const form = document.getElementById("lg-search");
  const input = document.getElementById("lg-q");
  const results = document.getElementById("lg-results");
  const lower = data.nodes.map((n) => n[0].toLowerCase());
  let found = [];
  let active = -1;

  function search() {
    const q = input.value.trim().toLowerCase();
    found = [];
    if (q) {
      const scored = [];
      for (let i = 0; i < N; i++) {
        const at = lower[i].indexOf(q);
        if (at < 0) continue;
        // A name that starts with the words ranks first, then a short one.
        const end = lower[i].lastIndexOf(q) + q.length === lower[i].length;
        scored.push([i, (at === 0 ? 0 : 2) + (end ? 0 : 1), lower[i].length]);
      }
      scored.sort((a, b) => a[1] - b[1] || a[2] - b[2] || degree[b[0]] - degree[a[0]]);
      found = scored.slice(0, 40).map((s) => s[0]);
    }
    results.replaceChildren();
    for (const [n, i] of found.entries()) {
      const li = document.createElement("li");
      li.className = "lg-option";
      li.id = `lg-opt-${n}`;
      li.setAttribute("role", "option");
      li.setAttribute("aria-selected", "false");
      const dot = document.createElement("span");
      dot.className = "lg-dot";
      dot.style.background = colors.groups[group[i]] || colors.groups[7];
      dot.style.alignSelf = "center";
      const name = document.createElement("span");
      name.className = "lg-option-name";
      name.textContent = label[i];
      const meta = document.createElement("span");
      meta.className = "lg-meta";
      meta.textContent = kind[i];
      li.append(dot, name, meta);
      li.addEventListener("pointerdown", (ev) => ev.preventDefault());
      li.addEventListener("click", () => choose(n));
      results.append(li);
    }
    if (q && found.length === 0) {
      const li = document.createElement("li");
      li.className = "lg-option lg-meta";
      li.textContent = "No node by that name";
      results.append(li);
    }
    results.hidden = !q;
    input.setAttribute("aria-expanded", String(!!q));
    setActive(found.length ? 0 : -1);
  }

  function setActive(n) {
    active = n;
    for (const li of results.children) li.setAttribute("aria-selected", String(li.id === `lg-opt-${n}`));
    if (n >= 0) {
      input.setAttribute("aria-activedescendant", `lg-opt-${n}`);
      document.getElementById(`lg-opt-${n}`).scrollIntoView({ block: "nearest" });
    } else {
      input.removeAttribute("aria-activedescendant");
    }
  }

  function close() {
    results.hidden = true;
    input.setAttribute("aria-expanded", "false");
    input.removeAttribute("aria-activedescendant");
  }

  function choose(n) {
    const i = found[n];
    if (i === undefined) return;
    close();
    select(i, true);
    touched = true;
  }

  input.addEventListener("input", search);
  input.addEventListener("focus", () => {
    if (input.value.trim()) search();
  });
  input.addEventListener("blur", close);
  input.addEventListener("keydown", (ev) => {
    if (ev.code === "ArrowDown" && found.length) {
      setActive((active + 1) % found.length);
    } else if (ev.code === "ArrowUp" && found.length) {
      setActive((active - 1 + found.length) % found.length);
    } else if (ev.code === "Escape") {
      if (results.hidden) input.value = "";
      close();
    } else {
      return;
    }
    ev.preventDefault();
  });
  form.addEventListener("submit", (ev) => {
    ev.preventDefault();
    if (active >= 0) choose(active);
  });

  // ---- filters and the legend ----
  const relationBox = document.getElementById("lg-relations");
  const kindBox = document.getElementById("lg-kinds");
  const relationCount = new Uint32Array(data.relations.length);
  for (let e = 0; e < E; e++) relationCount[rel[e]]++;
  const kindCount = new Uint32Array(kinds.length);
  for (let i = 0; i < N; i++) kindCount[kindIndex[i]]++;
  const checks = [];

  function check(box, text, n, get, set) {
    const l = document.createElement("label");
    l.className = "lg-check";
    const c = document.createElement("input");
    c.type = "checkbox";
    c.checked = get();
    const t = document.createElement("span");
    t.textContent = text;
    const m = document.createElement("span");
    m.className = "lg-meta";
    m.textContent = n.toLocaleString("en-US");
    l.append(c, t, m);
    c.addEventListener("change", () => {
      set(c.checked);
      sectionMeta();
      refresh();
      setNeighbors();
      if (selected >= 0) select(selected, false);
      reheat(0.3);
    });
    checks.push([c, get]);
    box.append(l);
  }

  function syncChecks() {
    for (const [c, get] of checks) c.checked = get();
    sectionMeta();
  }

  // A section's head says how much of it is on, so a closed one still tells.
  function sectionMeta() {
    const part = (on) => {
      const n = on.filter(Boolean).length;
      return n === on.length ? "All" : `${n} of ${on.length}`;
    };
    document.getElementById("lg-meta-links").textContent = part(relationOn);
    document.getElementById("lg-meta-nodes").textContent = part(kindOn);
    document.getElementById("lg-meta-folders").textContent = data.groups.length.toLocaleString("en-US");
  }

  data.relations.forEach((r, n) =>
    check(relationBox, r, relationCount[n], () => relationOn[n], (v) => (relationOn[n] = v)),
  );
  kinds.forEach((kd, n) => check(kindBox, kd, kindCount[n], () => kindOn[n], (v) => (kindOn[n] = v)));
  sectionMeta();

  const groupList = document.getElementById("lg-groups");
  const groupSize = new Uint32Array(data.groups.length);
  for (let i = 0; i < N; i++) groupSize[group[i]]++;
  const groupButtons = [];
  function legend() {
    groupList.replaceChildren();
    groupButtons.length = 0;
    data.groups.forEach((g, n) => {
      const li = document.createElement("li");
      const b = document.createElement("button");
      b.type = "button";
      b.className = "lg-group";
      b.setAttribute("aria-pressed", String(groupLit === n));
      const dot = document.createElement("span");
      dot.className = "lg-dot";
      dot.style.background = colors.groups[n];
      const name = document.createElement("span");
      name.className = "lg-group-name";
      name.textContent = g;
      const m = document.createElement("span");
      m.className = "lg-meta";
      m.textContent = groupSize[n].toLocaleString("en-US");
      b.append(dot, name, m);
      b.addEventListener("click", () => {
        groupLit = groupLit === n ? -1 : n;
        groupButtons.forEach((x, j) => x.setAttribute("aria-pressed", String(groupLit === j)));
        dirty = true;
      });
      groupButtons.push(b);
      li.append(b);
      groupList.append(li);
    });
  }

  // ---- theme ----
  const themeInputs = [...document.querySelectorAll('input[name="lg-theme"]')];
  const system = matchMedia("(prefers-color-scheme: dark)");
  let choice = "system";
  try {
    choice = localStorage.getItem("loomgraph-theme") || "system";
  } catch (e) {
    choice = "system";
  }

  function applyTheme() {
    const dark = choice === "dark" || (choice === "system" && system.matches);
    document.documentElement.dataset.theme = dark ? "dark" : "light";
    readColors();
    legend();
    if (selected >= 0) select(selected, false);
  }

  for (const t of themeInputs) {
    t.checked = t.value === choice;
    t.addEventListener("change", () => {
      choice = t.value;
      try {
        if (choice === "system") localStorage.removeItem("loomgraph-theme");
        else localStorage.setItem("loomgraph-theme", choice);
      } catch (e) {
        // A file opened with storage turned off keeps the choice until it closes.
      }
      applyTheme();
    });
  }
  system.addEventListener("change", () => {
    if (choice === "system") applyTheme();
  });

  document.getElementById("lg-fit").addEventListener("click", () => {
    touched = true;
    follow = -1;
    fit(true);
  });

  // Close the filters sheet on Escape or a click outside it.
  const filters = document.getElementById("lg-filters");
  document.addEventListener("pointerdown", (ev) => {
    if (filters.open && !filters.contains(ev.target)) filters.open = false;
  });
  filters.addEventListener("keydown", (ev) => {
    if (ev.code === "Escape" && filters.open) {
      filters.open = false;
      filters.querySelector("summary").focus();
    }
  });

  // ---- the layouts to try ----
  // One set of controls, put in place for layout A (a card at the top
  // right), B (a column at the left) or C (a bar at the top); below 768 px
  // all three are the same. The owner picks one and the rest go.
  const el = (id) => document.getElementById(id);
  const parked = el("lg-parts");
  const part = {
    title: el("lg-title"),
    search: form,
    toggle: el("lg-toggle"),
    filters,
    links: el("lg-sec-links"),
    nodes: el("lg-sec-nodes"),
    folders: el("lg-sec-folders"),
    view: el("lg-sec-view"),
    theme: el("lg-theme"),
    fit: el("lg-fit"),
  };
  const sections = [part.links, part.nodes, part.folders, part.view];
  const card = el("lg-card");
  const cardBody = el("lg-card-body");
  const narrow = matchMedia("(max-width: 767px)");
  let variant = "a";
  try {
    variant = localStorage.getItem("loomgraph-layout") || "a";
  } catch (e) {
    variant = "a";
  }
  let cardOpen = true; // layout A: the card shows its sections
  let sheetOpen = false; // below 768 px: the settings sheet is up

  // A section the reader opened or closed keeps that when it can fold again.
  for (const sec of sections) {
    sec.dataset.open = sec.open ? "1" : "";
    sec.addEventListener("toggle", () => {
      if (!sec.classList.contains("lg-fixed")) sec.dataset.open = sec.open ? "1" : "";
    });
  }

  function fixOpen(sec, on) {
    sec.classList.toggle("lg-fixed", on);
    sec.open = on || sec.dataset.open === "1";
    sec.querySelector("summary").tabIndex = on ? -1 : 0;
  }

  function showToggle() {
    const m = narrow.matches;
    part.toggle.setAttribute("aria-expanded", String(m ? sheetOpen : cardOpen));
    part.toggle.setAttribute("aria-controls", m ? "lg-card" : "lg-card-body");
    card.toggleAttribute("data-open", sheetOpen);
    cardBody.hidden = !m && !cardOpen;
  }

  function arrange() {
    const layout = narrow.matches ? "m" : variant;
    document.documentElement.dataset.layout = layout;
    for (const p of Object.values(part)) parked.append(p);
    filters.open = false;
    for (const sec of sections) fixOpen(sec, false);
    const put = (box, ...items) => el(box).append(...items);
    if (layout === "a") {
      put("lg-left", part.title, details);
      put("lg-card-top", part.search, part.toggle);
      put("lg-card-body", part.links, part.nodes, part.folders, part.view);
      put("lg-view-body", part.theme);
      put("lg-float", part.fit);
    } else {
      el("lg-main").insertBefore(details, status);
    }
    if (layout === "b") {
      put("lg-column-head", part.title, part.search);
      put("lg-column-body", part.links, part.nodes, part.folders);
      put("lg-column-foot", part.theme, part.fit);
      [part.links, part.nodes, part.folders].forEach((sec) => fixOpen(sec, true));
    } else if (layout === "c") {
      put("lg-bar-start", part.title);
      put("lg-bar-mid", part.search);
      put("lg-bar-end", part.filters, part.theme, part.fit);
      put("lg-sheet", part.links, part.nodes);
      put("lg-legend-box", part.folders);
      [part.links, part.nodes, part.folders].forEach((sec) => fixOpen(sec, true));
    } else if (layout === "m") {
      put("lg-bar-start", part.title);
      put("lg-bar-mid", part.search);
      put("lg-bar-end", part.toggle, part.fit);
      put("lg-card-body", part.links, part.nodes, part.folders, part.view);
      put("lg-view-body", part.theme);
    }
    showToggle();
    dirty = true;
  }

  function setSheet(open) {
    sheetOpen = open;
    showToggle();
  }

  part.toggle.addEventListener("click", () => {
    if (narrow.matches) {
      setSheet(!sheetOpen);
    } else {
      cardOpen = !cardOpen;
      showToggle();
    }
  });
  el("lg-card-close").addEventListener("click", () => {
    setSheet(false);
    part.toggle.focus();
  });
  card.addEventListener("keydown", (ev) => {
    if (ev.code === "Escape" && narrow.matches && sheetOpen) {
      setSheet(false);
      part.toggle.focus();
    }
  });
  narrow.addEventListener("change", arrange);
  for (const r of document.querySelectorAll('input[name="lg-layout"]')) {
    r.checked = r.value === variant;
    r.addEventListener("change", () => {
      variant = r.value;
      try {
        localStorage.setItem("loomgraph-layout", variant);
      } catch (e) {
        // Storage off: the choice holds until the page closes.
      }
      arrange();
    });
  }
  arrange();

  // ---- start ----
  new ResizeObserver(() => {
    const [w, h] = [width, height];
    resize();
    if (selected >= 0 && shown[selected]) {
      const [mx, my] = middle();
      camera(k, mx - x[selected] * k, my - y[selected] * k, false);
    } else {
      // Keep what was in the middle there.
      tx += (width - w) / 2;
      ty += (height - h) / 2;
    }
  }).observe(canvas);
  resize();
  applyTheme();
  refresh();
  seed();
  if (reduced.matches) {
    for (let n = 0; n < 300 && alpha > alphaMin; n++) tick();
    fit(false);
    fitted = true;
  } else {
    fit(false);
  }
  requestAnimationFrame(frame);
})();
