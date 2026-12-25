// Turn SVG endpoint arcs into cubic curves. In the rotated unit circle the
// endpoints are opposite one another about their midpoint. Their distance
// determines the missing centre and arc angle, even for undersized radii.
function svgArc(out, [x, y], [endX, endY], rx, ry, rotation, large, sweep) {
  // Preserve zero-length segments for round caps, as Chromium does.
  if ((x === endX && y === endY) || !rx || !ry) return out.push(1, endX, endY);
  const angle = (rotation * Math.PI) / 180;
  const c = Math.cos(angle),
    s = Math.sin(angle);
  const dx = (x - endX) / 2,
    dy = (y - endY) / 2;
  const u = (c * dx + s * dy) / rx,
    v = (-s * dx + c * dy) / ry;
  const distance = Math.hypot(u, v);
  if (!Number.isFinite(distance) || !distance) throw new TideframeError("unsupported SVG arc radius");
  const radius = Math.max(1, distance);
  rx *= radius;
  ry *= radius;
  const chord = Math.min(1, distance);
  const offset = (large === sweep ? -1 : 1) * Math.sqrt(1 - chord * chord);
  const cx = (offset * v) / distance,
    cy = (-offset * u) / distance;
  const start = Math.atan2(v / radius - cy, u / radius - cx);
  const short = 2 * Math.asin(chord);
  const delta = (sweep ? 1 : -1) * (large ? 2 * Math.PI - short : short);
  // Keep each piece at most 45 degrees and pin the authored endpoint.
  const pieces = Math.max(1, Math.ceil(Math.abs(delta) / (Math.PI / 4)));
  const step = delta / pieces,
    k = (4 / 3) * Math.tan(step / 4);
  const tx = (a) => -k * (c * rx * Math.sin(a) + s * ry * Math.cos(a));
  const ty = (a) => k * (c * ry * Math.cos(a) - s * rx * Math.sin(a));
  let lastX = x,
    lastY = y;
  for (let i = 1; i <= pieces; i++) {
    const a = start + (i - 1) * step,
      b = start + i * step;
    const xx = rx * (cx + Math.cos(b)),
      yy = ry * (cy + Math.sin(b));
    const px = i === pieces ? endX : (x + endX) / 2 + c * xx - s * yy;
    const py = i === pieces ? endY : (y + endY) / 2 + s * xx + c * yy;
    out.push(2, lastX + tx(a), lastY + ty(a), px - tx(b), py - ty(b), px, py);
    lastX = px;
    lastY = py;
  }
}

// Flat records match native/path.h. Parse flags one character at a time:
// adjacent arc flags, signed values and omitted command letters are legal.
function svgPath(d) {
  const bad = () => {
    throw new TideframeError("unsupported SVG path data");
  };
  if (typeof d !== "string" || d.length > 1e6) bad();
  if (d === "none") return [];
  let i = 0,
    command = "",
    canComma = false;
  const space = () => {
    while (i < d.length && /[ \n\t\r]/.test(d[i])) i++;
  };
  const numeric = /[+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?/y;
  const flag = /[01]/y;
  function next(pattern = numeric) {
    space();
    if (canComma && d[i] === ",") {
      i++;
      space();
    }
    canComma = true;
    pattern.lastIndex = i;
    const found = pattern.exec(d);
    if (!found || Math.abs(Number(found[0])) > 1e6) bad();
    i = pattern.lastIndex;
    return Number(found[0]);
  }
  const out = [];
  let current = [0, 0],
    origin = current,
    previous;
  for (;;) {
    space();
    if (out.length > 262144) bad();
    if (i === d.length) break;
    if (/[a-zA-Z]/.test(d[i])) {
      command = d[i++];
      canComma = false;
    }
    const op = command.toUpperCase(),
      relative = op !== command;
    if (!out.length && op !== "M") bad();
    const [x, y] = current;
    const point = () => [next() + (relative ? x : 0), next() + (relative ? y : 0)];
    const reflect = (kind) =>
      previous?.kind === kind ? [2 * x - previous.point[0], 2 * y - previous.point[1]] : current;
    let control;
    switch (op) {
      case "M":
        origin = current = point();
        out.push(0, ...current);
        command = relative ? "l" : "L";
        break;
      case "L":
      case "H":
      case "V":
        if (op === "H") current = [next() + (relative ? x : 0), y];
        else if (op === "V") current = [x, next() + (relative ? y : 0)];
        else current = point();
        out.push(1, ...current);
        break;
      case "C":
      case "S": {
        const first = op === "C" ? point() : reflect("C");
        control = {kind: "C", point: point()};
        current = point();
        out.push(2, ...first, ...control.point, ...current);
        break;
      }
      case "Q":
      case "T":
        control = {kind: "Q", point: op === "Q" ? point() : reflect("Q")};
        current = point();
        out.push(3, ...control.point, ...current);
        break;
      case "A": {
        const rx = next(),
          ry = next(),
          rotation = next(),
          large = next(flag),
          sweep = next(flag);
        if (rx < 0 || ry < 0) bad();
        const end = point();
        svgArc(out, current, end, rx, ry, rotation, large, sweep);
        current = end;
        break;
      }
      case "Z":
        current = origin;
        out.push(4);
        command = "";
        break;
      default:
        bad();
    }
    previous = control;
  }
  if (out.some((x) => !(Math.abs(x) <= 1e6))) bad();
  return out;
}

// Resolve SVG presentation attributes and transforms in local user space.
// Anything outside this subset must reach the browser fallback intact.
function svgGroup(
  node,
  width,
  height,
  inheritedFont = {},
  {fonts = [], clipIds = new Map(), owner = node} = {},
) {
  const identity = [1, 0, 0, 1, 0, 0];
  const clips = new Map();
  const paint = [
    "fill",
    "fillOpacity",
    "stroke",
    "strokeOpacity",
    "strokeWidth",
    "strokeLinecap",
    "strokeLinejoin",
    "fillRule",
    "fontFamily",
    "fontSize",
    "fontWeight",
    "fontVariantNumeric",
    "letterSpacing",
    "textAnchor",
    "whiteSpace",
  ];
  const geometry = {
    svg: ["width", "height", "viewBox", "preserveAspectRatio", "xmlns"],
    g: [],
    path: ["d"],
    polygon: ["points"],
    rect: ["x", "y", "width", "height", "rx", "ry"],
    circle: ["cx", "cy", "r"],
    ellipse: ["cx", "cy", "rx", "ry"],
    text: ["x", "y"],
  };
  function check(ok, label) {
    if (!ok) throw new TideframeError(`unsupported SVG ${label}`);
  }
  function number(value, px = false) {
    if (typeof value === "string") {
      value = value.trim();
      if (px) value = value.replace(/px$/, "");
      check(/^[+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?$/.test(value), "number");
      value = Number(value);
    }
    check(Number.isFinite(value) && Math.abs(value) <= 1e6, "number");
    return value;
  }
  function length(value) {
    const n = number(value, true);
    check(n >= 0, "negative length");
    return n;
  }
  function alpha(value) {
    const n = number(value ?? 1);
    check(n >= 0 && n <= 1, "opacity");
    return n;
  }
  function numbers(value) {
    check(typeof value === "string", "number list");
    return value
      .trim()
      .split(/\s*,\s*|\s+/)
      .map((x) => number(x));
  }
  function transform(value) {
    if (value == null || value === "none") return identity;
    check(typeof value === "string", "transform");
    let result = identity;
    const pattern = /([a-zA-Z]+)\s*\(([^()]*)\)\s*(?:,\s*(?=[a-zA-Z]))?/y;
    const s = value.trim();
    while (pattern.lastIndex < s.length) {
      const m = pattern.exec(s);
      check(m, "transform syntax");
      const args = numbers(m[2]);
      const [x, y, z] = args;
      let matrix;
      if (m[1] === "matrix" && args.length === 6) matrix = args;
      else if (m[1] === "translate" && args.length <= 2) matrix = [1, 0, 0, 1, x, y ?? 0];
      else if (m[1] === "scale" && args.length <= 2) matrix = [x, 0, 0, y ?? x, 0, 0];
      else if (m[1] === "rotate" && (args.length === 1 || args.length === 3)) {
        const c = Math.cos((x * Math.PI) / 180),
          s = Math.sin((x * Math.PI) / 180);
        matrix = [c, s, -s, c, 0, 0];
        if (args.length === 3) {
          matrix[4] = y - c * y + s * z;
          matrix[5] = z - s * y - c * z;
        }
      } else throw new TideframeError(`unsupported SVG transform ${m[1]}`);
      result = multiply(result, matrix).map((x) => number(x));
    }
    return result;
  }
  function attributes(props, names, tag) {
    for (const key of Object.keys(props)) {
      if (props[key] != null) check(names.includes(key), `<${tag}> attribute ${key}`);
    }
  }
  function elements(children) {
    return children.filter((child) => {
      if (typeof child !== "string") return true;
      check(!child.trim(), "text outside <text>");
      return false;
    });
  }
  function rect(p) {
    const w = length(p.width),
      h = length(p.height);
    const rx = Math.min(length(p.rx ?? p.ry ?? 0), w / 2);
    const ry = Math.min(length(p.ry ?? p.rx ?? 0), h / 2);
    check(rx === ry, "unequal corner radii");
    return [number(p.x ?? 0, true), number(p.y ?? 0, true), w, h, rx];
  }
  // Resolve references before painting so a definition can follow its use.
  function collect(n) {
    if (n.tag === "defs") {
      attributes(n.props, ["id"], "defs");
      for (const def of elements(n.children)) {
        const {id, clipPathUnits} = def.props;
        // Intrinsic sizing and final flex placement can visit one SVG
        // more than once. Only its own definitions may be seen again.
        check(
          def.tag === "clipPath" &&
            typeof id === "string" &&
            id &&
            !clips.has(id) &&
            (!clipIds.has(id) || clipIds.get(id) === owner),
          "definition",
        );
        clipIds.set(id, owner);
        attributes(def.props, ["id", "clipPathUnits"], "clipPath");
        check(clipPathUnits == null || clipPathUnits === "userSpaceOnUse", "clipPathUnits");
        const shapes = elements(def.children);
        check(
          shapes.length === 1 && shapes[0].tag === "rect" && !elements(shapes[0].children).length,
          "clipPath geometry",
        );
        attributes(shapes[0].props, geometry.rect, "clipPath rect");
        clips.set(id, rect(shapes[0].props));
      }
    } else if (n.tag === "svg" || n.tag === "g") {
      for (const child of elements(n.children)) collect(child);
    }
  }
  function group(matrix, opacity, clip, children) {
    // A single primitive can receive group alpha without a full-size layer.
    if (children.length === 1 && children[0].op !== "group") {
      children[0].opacity *= opacity;
      opacity = 1;
    }
    return {op: "group", matrix, opacity, clip, children};
  }
  function textOp(p, children) {
    check(
      children.every((c) => typeof c === "string"),
      "<text> child",
    );
    check(["normal", "pre"].includes(p.whiteSpace ?? "normal"), "whiteSpace");
    const raw = children.join("");
    const text = p.whiteSpace === "pre" ? raw : raw.replace(/[ \r\n\t]+/g, " ").replace(/^ | $/g, "");
    check(!/[\x00-\x1f]/.test(text), "control character in text");
    const anchor = ["start", "middle", "end"].indexOf(p.textAnchor ?? "start") / 2;
    check(anchor >= 0, "textAnchor");
    return {
      op: "text",
      text,
      font: textFont(p, fonts, {check, scalar: number, px: (v) => number(v, true)}, [text]),
      anchor,
      x: number(p.x ?? 0, true),
      y: number(p.y ?? 0, true),
    };
  }
  function polygon(points = "") {
    check(typeof points === "string" && points.length <= 1e6, "polygon points");
    if (!points.trim()) return [];
    const xy = numbers(points);
    check(xy.length % 2 === 0 && (xy.length / 2) * 3 + 1 <= 262144, "polygon points");
    // Use the path close command so strokes join at the first vertex.
    const segments = [0, xy[0], xy[1]];
    for (let i = 2; i < xy.length; i += 2) segments.push(1, xy[i], xy[i + 1]);
    segments.push(4);
    return segments;
  }
  function shape(tag, p, children) {
    if (tag === "text") return textOp(p, children);
    check(!elements(children).length, `<${tag}> children`);
    if (tag === "path" || tag === "polygon") {
      const cap = ["butt", "round", "square"].indexOf(p.strokeLinecap ?? "butt");
      const join = ["miter", "round", "bevel"].indexOf(p.strokeLinejoin ?? "miter");
      const rule = p.fillRule ?? "nonzero";
      check(cap >= 0 && join >= 0, "stroke style");
      check(rule === "nonzero" || rule === "evenodd", "fill rule");
      const segments = tag === "polygon" ? polygon(p.points) : svgPath(p.d ?? "");
      return {op: "path", segments, cap, join, evenodd: rule === "evenodd"};
    }
    if (tag === "rect") {
      const [x, y, w, h, radius] = rect(p);
      return {op: "rect", rect: [x, y, w, h], radius};
    }
    const rx = length(tag === "circle" ? p.r : p.rx);
    const ry = tag === "circle" ? rx : length(p.ry);
    return {
      op: "ellipse",
      rect: [number(p.cx ?? 0, true) - rx, number(p.cy ?? 0, true) - ry, 2 * rx, 2 * ry],
    };
  }
  function lower(n, inherited) {
    const {tag, props, children} = n;
    check(Object.hasOwn(geometry, tag) && (tag !== "svg" || n === node), `element <${tag}>`);
    attributes(props, ["id", "style", "opacity", "clipPath", "transform", ...paint, ...geometry[tag]], tag);
    const style = props.style ?? {};
    check(typeof style === "object", "style");
    if (n !== node) attributes(style, [...paint, "opacity", "clipPath"], `${tag} style`);
    const p = {...props};
    for (const key of paint) p[key] = style[key] ?? props[key] ?? inherited[key];
    // The outer CSS box already applies style.opacity. Its value overrides
    // the SVG presentation attribute, so never multiply those two alphas.
    const opacity = n === node && style.opacity != null ? 1 : alpha(style.opacity ?? p.opacity);
    const ref = style.clipPath ?? p.clipPath;
    let clip = null;
    if (ref != null && ref !== "none") {
      const match = /^url\(#([^()\s]+)\)$/.exec(ref);
      check(match && clips.has(match[1]), "clipPath reference");
      clip = clips.get(match[1]);
    }
    const matrix = transform(p.transform);
    if (tag === "svg" || tag === "g") {
      const ops = elements(children)
        .filter((c) => c.tag !== "defs")
        .map((c) => lower(c, p));
      return group(matrix, opacity, clip, ops);
    }
    const primitive = shape(tag, p, children);
    const ops = [];
    if (
      primitive.rect ? primitive.rect[2] && primitive.rect[3] : primitive.text || primitive.segments?.length
    ) {
      for (const kind of ["fill", "stroke"]) {
        const value = p[kind] ?? (kind === "fill" ? "#000000" : "none");
        if (value === "none") continue;
        const ink = colour(value);
        const op = {...primitive, rgb: ink.rgb, opacity: ink.opacity * alpha(p[kind + "Opacity"])};
        if (tag === "text") check(kind === "fill", "text stroke");
        else {
          op.stroke = kind === "fill" ? 0 : length(p.strokeWidth ?? 1);
          if (kind === "stroke" && !op.stroke) continue;
          if (op.stroke && tag === "rect" && !op.radius)
            check((p.strokeLinejoin ?? "miter") === "miter", "rectangle stroke join");
        }
        ops.push(op);
      }
    }
    if (ops.length === 1 && !clip && matrix === identity) {
      ops[0].opacity *= opacity;
      return ops[0];
    }
    return group(matrix, opacity, clip, ops);
  }
  function viewport({viewBox, preserveAspectRatio = "xMidYMid meet"}) {
    if (viewBox == null) return identity;
    const values = numbers(viewBox);
    const [x, y, w, h] = values;
    check(values.length === 4 && w > 0 && h > 0, "viewBox");
    const sx = width / w,
      sy = height / h;
    if (preserveAspectRatio === "none") return [sx, 0, 0, sy, -x * sx, -y * sy];
    const match = /^x(Min|Mid|Max)Y(Min|Mid|Max)(?:\s+(meet|slice))?$/.exec(preserveAspectRatio);
    check(match, "preserveAspectRatio");
    const scale = match[3] === "slice" ? Math.max(sx, sy) : Math.min(sx, sy);
    const align = (key) => ["Min", "Mid", "Max"].indexOf(key) / 2;
    return [
      scale,
      0,
      0,
      scale,
      (width - w * scale) * align(match[1]) - x * scale,
      (height - h * scale) * align(match[2]) - y * scale,
    ];
  }
  width = number(width);
  height = number(height);
  check(node.tag === "svg" && width > 0 && height > 0, "viewport");
  check(node.props.transform == null, "root transform");
  collect(node);
  const root = lower(node, inheritedFont);
  root.matrix = viewport(node.props).map((x) => number(x));
  return group(identity, 1, [0, 0, width, height, 0], [root]);
}
