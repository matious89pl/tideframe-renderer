// CSS functions shared by the box model. Keep lengths in local pixels until
// the native backend applies the containing group's transform.
function boxStyles({check, px, scalar}) {
  function emLengths(s, parentSize) {
    const em = /([-+]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?)em\b/gi;
    const resolve = (v, size) => v.replace(em, (_, n) => scalar(n) * size + "px");
    if (typeof s.fontSize === "string" && /em$/i.test(s.fontSize)) {
      s.fontSize = resolve(s.fontSize, px(parentSize));
    }
    for (const key of Object.keys(s)) {
      // Font names and colours are not length expressions.
      if (typeof s[key] === "string" && /\dem\b/i.test(s[key]) && key !== "fontFamily") {
        s[key] = resolve(s[key], px(s.fontSize ?? parentSize));
      }
    }
  }

  function four(value) {
    const values = typeof value === "number" ? [value] : String(value).trim().split(/\s+/);
    check(values.length <= 4, "box shorthand");
    const [a, b = a, c = a, d = b] = values;
    return [a, b, c, d];
  }

  function radii(value, w, h) {
    const r = four(value).map((v) => {
      const radius = px(v, Math.min(w, h));
      check(radius >= 0 && (!String(v).endsWith("%") || w === h), "corner radii");
      return radius;
    });
    // CSS shrinks every corner by the same factor if any pair overlaps.
    const [a, b, c, d] = r;
    const scale = Math.min(
      1,
      w / (Math.max(a + b, c + d) || Infinity),
      h / (Math.max(a + d, b + c) || Infinity),
    );
    return r.map((v) => v * scale);
  }

  function rounded(w, h, corners, stroke, ink) {
    const inset = stroke / 2;
    const r = corners.map((v) => Math.max(0, v - inset));
    const rect = [inset, inset, w - stroke, h - stroke];
    if (r.every((v) => v === r[0])) return {op: "rect", rect, radius: r[0], stroke, ...ink};
    // Circular quarter-arcs, clockwise from the top edge. Nonuniform
    // corners share the existing native path primitive with SVG.
    const k = 1 - (4 / 3) * Math.tan(Math.PI / 8);
    const [a, b, c, d] = r;
    const l = inset,
      t = inset,
      right = w - inset,
      bottom = h - inset;
    const segments = [0, l + a, t];
    segments.push(1, right - b, t, 2, right - k * b, t, right, t + k * b, right, t + b);
    segments.push(1, right, bottom - c, 2, right, bottom - k * c, right - k * c, bottom, right - c, bottom);
    segments.push(1, l + d, bottom, 2, l + k * d, bottom, l, bottom - k * d, l, bottom - d);
    segments.push(1, l, t + a, 2, l, t + k * a, l + k * a, t, l + a, t, 4);
    return {op: "path", segments, cap: 0, join: 0, evenodd: false, stroke, ...ink};
  }

  function shadows(value, w, h, corners) {
    const outer = [],
      inner = [];
    if (!value || value === "none") return {outer, inner};
    check(typeof value === "string" && value.length <= 4096, "box shadow");
    const parts = value.split(/,(?![^()]*\))/);
    check(parts.length <= 16, "shadow count");
    // The first shadow is on top. Outer shadows paint behind the background
    // and inset rings paint immediately above it, below borders and children.
    for (const part of parts.reverse()) {
      const m = /^(inset\s+)?(\S+)\s+(\S+)\s+(\S+)\s+(?:(\S+)\s+)?((?:rgba?\(.+\)|\S+))$/i.exec(part.trim());
      check(m, "box shadow");
      const x = px(m[2]),
        y = px(m[3]),
        blur = px(m[4]),
        spread = px(m[5] ?? 0);
      const ink = colour(m[6]);
      if (m[1]) {
        check(!x && !y && !blur && spread >= 0 && spread <= Math.min(w, h) / 2, "inset shadow");
        if (spread && ink.opacity) inner.push(rounded(w, h, corners, spread, ink));
      } else {
        check(!spread && blur >= 0 && corners.every((v) => v === corners[0]), "outer shadow geometry");
        if (ink.opacity)
          outer.push({op: "shadow", rect: [0, 0, w, h], radius: corners[0], offset: [x, y], blur, ...ink});
      }
    }
    return {outer, inner};
  }

  function clipPath(value, w, h) {
    if (!value || value === "none") return null;
    const inset = /^inset\(([^()]+?)(?:\s+round\s+(\S+))?\)$/.exec(value);
    if (inset) {
      const [t, r, b, l] = four(inset[1]).map((v, i) => px(v, i % 2 ? w : h));
      const width = Math.max(0, w - l - r),
        height = Math.max(0, h - t - b);
      const radius = px(inset[2] ?? 0);
      check(radius >= 0, "inset clip radius");
      return [l, t, width, height, Math.min(radius, width / 2, height / 2)];
    }
    const circle = /^circle\((\S+)(?:\s+at\s+(\S+)\s+(\S+))?\)$/.exec(value);
    check(circle, "clip-path");
    const r = px(circle[1], Math.hypot(w, h) / Math.SQRT2);
    check(r >= 0, "circle radius");
    return [px(circle[2] ?? "50%", w) - r, px(circle[3] ?? "50%", h) - r, 2 * r, 2 * r, r];
  }

  function filter(value) {
    if (!value || value === "none") return null;
    const m = /^(?:blur\(([^()]+)\)\s*)?(?:brightness\(([^()]+)\))?$/.exec(value);
    check(m, "CSS filter");
    const sigma = px(m[1] ?? 0);
    const brightness = m[2]?.endsWith("%") ? px(m[2], 1) : scalar(m[2] ?? 1);
    check(sigma >= 0 && sigma <= 512 && brightness >= 0 && brightness <= 256, "filter range");
    return sigma || brightness !== 1 ? {sigma, brightness} : null;
  }

  return {emLengths, rounded, radii, shadows, clipPath, filter};
}
