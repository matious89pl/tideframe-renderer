// Resolve a deliberately small, explicit box model. Disallow unrecognised
// paint and layout properties rather than losing a layer during export.
function multiply([a, b, c, d, x, y], [e, f, g, h, u, v]) {
  return [a * e + c * f, b * e + d * f, a * g + c * h, b * g + d * h, a * u + c * v + x, b * u + d * v + y];
}

function colour(value) {
  const names = {
    transparent: "#0000",
    white: "#fff",
    black: "#000",
    red: "#f00",
    green: "#008000",
    lime: "#0f0",
    blue: "#00f",
    yellow: "#ff0",
    cyan: "#0ff",
    magenta: "#f0f",
    gray: "#808080",
    grey: "#808080",
    orange: "#ffa500",
    purple: "#800080",
  };
  const css = String(value).trim().toLowerCase();
  let hex = Object.hasOwn(names, css) ? names[css] : css;
  if (/^#[\da-f]{3,4}$/.test(hex)) hex = "#" + [...hex.slice(1)].map((x) => x + x).join("");
  if (/^#[\da-f]{6}([\da-f]{2})?$/.test(hex)) {
    return {rgb: parseInt(hex.slice(1, 7), 16), opacity: parseInt(hex.slice(7) || "ff", 16) / 255};
  }
  const match = /^rgba?\(\s*([\d.]+)\s*,\s*([\d.]+)\s*,\s*([\d.]+)(?:\s*,\s*([\d.]+))?\s*\)$/.exec(css);
  if (match) {
    const channels = match.slice(1, 4).map(Number);
    const opacity = Number(match[4] ?? 1);
    if (channels.every((v) => v >= 0 && v <= 255) && opacity >= 0 && opacity <= 1) {
      return {rgb: channels.reduce((n, v) => n * 256 + Math.round(v), 0), opacity};
    }
  }
  throw new TideframeError("Unsupported CSS colour or background");
}

// The macOS browser defaults to Times New Roman, and uses Arial for the
// generic sans-serif family. An unknown first choice may be a loaded web font.
function fontFamily(value = "serif") {
  if (typeof value !== "string") return null;
  const first = value
    .split(",")
    .map((name) =>
      name
        .trim()
        .toLowerCase()
        .replace(/^(['"])(.*)\1$/, "$2"),
    )
    .find((name) => name !== "-apple-system");
  if (["system-ui", "blinkmacsystemfont"].includes(first)) return "system";
  if (["arial", "sans-serif"].includes(first)) return "arial";
  if (["times new roman", "serif"].includes(first)) return "times";
  if (first === "courier new") return "courier";
  return null;
}

// Preparation collects text queries in one pass. Resolve boxes only after
// the caller has supplied the matching Core Text metrics for this frame.
function layout(nodes, width, height, fonts, measure) {
  const clipIds = new Map();
  const identity = [1, 0, 0, 1, 0, 0];
  const move = (x, y) => [1, 0, 0, 1, x, y];
  function check(ok, what) {
    if (!ok) throw new TideframeError("Unsupported layout: " + what);
  }
  function scalar(value) {
    check(
      (typeof value === "number" || (typeof value === "string" && value.trim())) &&
        Number.isFinite(+value) &&
        Math.abs(+value) <= 1e6,
      "non-numeric value",
    );
    return +value;
  }
  function px(value, total, attribute = false) {
    if (typeof value !== "string") return scalar(value);
    const match = /^([-+]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?)(px|%)?$/i.exec(value.trim());
    check(match, "length");
    const n = scalar(match[1]);
    if (match[2] === "%") {
      check(total != null, "percentage");
      return (n * total) / 100;
    }
    check(!n || match[2] || attribute, "length without units");
    return n;
  }
  const cssBox = boxStyles({check, px, scalar});
  function backgroundOp(value, w, h, radius) {
    const rect = [0, 0, w, h];
    const css = String(value).trim().toLowerCase();
    if (!css.startsWith("linear-gradient(")) {
      return {op: "rect", rect, radius, stroke: 0, ...colour(css)};
    }
    check(css.endsWith(")") && css.length < 2048, "linear gradient");
    const parts = css
      .slice(16, -1)
      .split(/,(?![^()]*\))/)
      .map((v) => v.trim());
    let dx = 0,
      dy = 1;
    const angle = /^([-+.\d]+)(deg|turn|rad)$/.exec(parts[0]);
    if (angle) {
      const radians = scalar(angle[1]) * {deg: Math.PI / 180, turn: 2 * Math.PI, rad: 1}[angle[2]];
      dx = Math.sin(radians);
      dy = -Math.cos(radians);
      parts.shift();
    } else if (parts[0].startsWith("to ")) {
      const sides = parts.shift().slice(3).trim().split(/\s+/);
      const x = Number(sides.includes("right")) - Number(sides.includes("left"));
      const y = Number(sides.includes("bottom")) - Number(sides.includes("top"));
      check(Math.abs(x) + Math.abs(y) === sides.length, "gradient direction");
      // To a corner, the gradient line is perpendicular to the diagonal
      // joining the two adjacent corners, even on a non-square box.
      const length = Math.hypot(x * h, y * w);
      dx = (x * h) / length;
      dy = (y * w) / length;
    }
    const extent = (Math.abs(w * dx) + Math.abs(h * dy)) / 2;
    const line = [w / 2 - dx * extent, h / 2 - dy * extent, w / 2 + dx * extent, h / 2 + dy * extent];
    check(parts.length >= 2 && parts.length <= 16, "gradient stop count");
    const stops = parts.map((part) => {
      const offset = /\s+([.\d]+)%$/.exec(part);
      const ink = colour(offset ? part.slice(0, offset.index) : part);
      check(ink.opacity === 1, "translucent gradient");
      return [offset ? scalar(offset[1]) / 100 : null, ink.rgb];
    });
    stops[0][0] ??= 0;
    stops.at(-1)[0] ??= 1;
    for (let i = 1, start = 0; i < stops.length; i++) {
      if (stops[i][0] == null) continue;
      const [lo, hi] = [stops[start][0], stops[i][0]];
      check(lo < hi && hi <= 1, "gradient stop order");
      for (let j = start + 1; j < i; j++) stops[j][0] = lo + ((hi - lo) * (j - start)) / (i - start);
      start = i;
    }
    return {op: "gradient", rect, radius, line, stops};
  }
  function transform(s, w, h) {
    const transforms = [];
    for (const name of ["translate", "rotate", "scale"]) {
      if (s[name] != null && s[name] !== "none") {
        const value = name === "translate" && typeof s[name] === "number" ? s[name] + "px" : s[name];
        transforms.push(name + "(" + value + ")");
      }
    }
    if (s.transform && s.transform !== "none") transforms.push(s.transform);
    if (!transforms.length) return identity;
    const parts = String(s.transformOrigin ?? "50% 50%")
      .trim()
      .split(/\s+/);
    check(parts.length <= 2, "transform origin");
    const origin = (value, size, low, high) =>
      px(value === "center" ? "50%" : value === low ? 0 : value === high ? "100%" : value, size);
    const x = origin(parts[0], w, "left", "right"),
      y = origin(parts[1] ?? "50%", h, "top", "bottom");
    let matrix = move(x, y);
    const text = transforms.join(" ").trim();
    const pattern = /([A-Za-z]+)\(([^()]*)\)\s*/y;
    while (pattern.lastIndex < text.length) {
      const match = pattern.exec(text);
      check(match, "CSS transform");
      const [, name, body] = match;
      const args = body.trim().split(/\s*,\s*|\s+/);
      const [a, b] = args;
      check(args.length <= (["scale", "translate"].includes(name) ? 2 : 1), name);
      let next;
      if (name === "translate") next = move(px(a, w), px(b ?? 0, h));
      else if (name === "translateX") next = move(px(a, w), 0);
      else if (name === "translateY") next = move(0, px(a, h));
      else if (name === "scale") next = [scalar(a), 0, 0, scalar(b ?? a), 0, 0];
      else if (name === "scaleX") next = [scalar(a), 0, 0, 1, 0, 0];
      else if (name === "scaleY") next = [1, 0, 0, scalar(a), 0, 0];
      else if (name === "rotate") {
        const angle = /^([-+\d.e]+)(deg|rad|turn)$/.exec(a);
        check(angle, "angle");
        const t = scalar(angle[1]) * {deg: Math.PI / 180, rad: 1, turn: 2 * Math.PI}[angle[2]];
        next = [Math.cos(t), Math.sin(t), -Math.sin(t), Math.cos(t), 0, 0];
      } else throw new TideframeError("Unsupported transform: " + name);
      matrix = multiply(matrix, next);
    }
    return multiply(matrix, move(-x, -y));
  }
  const inherited = [
    "fontFamily",
    "fontWeight",
    "fontSize",
    "lineHeight",
    "letterSpacing",
    "textAlign",
    "whiteSpace",
    "textWrap",
    "fontVariantNumeric",
    "color",
  ];
  const styles = new Set([
    ...inherited,
    "display",
    "position",
    "width",
    "height",
    "left",
    "right",
    "top",
    "bottom",
    "inset",
    "background",
    "backgroundImage",
    "backgroundColor",
    "borderRadius",
    "opacity",
    "transform",
    "transformOrigin",
    "translate",
    "rotate",
    "scale",
    "overflow",
    "flexDirection",
    "justifyContent",
    "alignItems",
    "gap",
    "objectFit",
    "flex",
    "flexWrap",
    "padding",
    "paddingLeft",
    "paddingRight",
    "paddingTop",
    "paddingBottom",
    "margin",
    "marginLeft",
    "marginRight",
    "marginTop",
    "marginBottom",
    "boxSizing",
    "border",
    "borderBottom",
    "boxShadow",
    "filter",
    "maskImage",
    "clipPath",
    "maxWidth",
    "visibility",
    "transformStyle",
    "backfaceVisibility",
  ]);
  const alignment = (value) => {
    const key = value ?? "start";
    const result = {
      left: 0,
      start: 0,
      "flex-start": 0,
      center: 0.5,
      right: 1,
      end: 1,
      "flex-end": 1,
      stretch: 0,
    }[key];
    check(typeof result === "number", "alignment " + key);
    return result;
  };
  function prepare(node, parentFont, depth, hidden = false) {
    const {tag, props, children} = node;
    check(depth < 32, "nesting depth");
    const video = tag === "OffthreadVideo";
    check(video || ["AbsoluteFill", "div", "span", "img", "svg"].includes(tag), "<" + tag + ">");
    const s =
      tag === "AbsoluteFill"
        ? {
            position: "absolute",
            inset: 0,
            width: "100%",
            height: "100%",
            display: "flex",
            flexDirection: "column",
            ...props.style,
          }
        : {...props.style};
    check(
      props.style?.inset == null || ["left", "right", "top", "bottom"].every((k) => props.style[k] == null),
      "mixed inset and directional offsets",
    );
    for (const key of Object.keys(s)) {
      if (s[key] == null) delete s[key];
      else
        check(
          (styles.has(key) ||
            (tag === "svg" &&
              ["fill", "fillRule", "stroke", "strokeWidth", "strokeLinecap", "strokeLinejoin"].includes(
                key,
              ))) &&
            (key !== "objectFit" ||
              ((tag === "img" || video) && ["fill", "cover", "contain"].includes(s[key]))),
          key,
        );
    }
    if (tag !== "svg") {
      for (const key of Object.keys(props)) {
        check(
          ["style", "id", "title", "role"].includes(key) ||
            /^(aria-|data-)/.test(key) ||
            (tag === "img" && ["src", "alt", "width", "height"].includes(key)) ||
            (video && ["src", "time"].includes(key)),
          tag + "." + key,
        );
      }
    }
    if (s.display === "none") return null;
    check(s.maxWidth == null || s.maxWidth === "none", "maxWidth");
    check(s.visibility == null || ["hidden", "visible"].includes(s.visibility), "visibility");
    check(!hidden || s.visibility !== "visible", "overriding inherited visibility");
    cssBox.emLengths(s, parentFont.fontSize ?? 16);
    const flex = s.display === "flex";
    check(s.display == null || flex || ["block", "inline-block"].includes(s.display), "display");
    check([undefined, "absolute", "relative", "static"].includes(s.position), "position");
    check([undefined, "hidden", "visible"].includes(s.overflow), "overflow");
    check([undefined, "row", "column"].includes(s.flexDirection), "flex direction");
    const font = {...parentFont};
    for (const k of inherited) if (s[k] != null) font[k] = s[k];
    if (typeof s.lineHeight === "string" && s.lineHeight.endsWith("%")) {
      font.lineHeight = px(s.lineHeight, px(font.fontSize ?? 16)) + "px";
    }
    check(!s.boxSizing || s.boxSizing === "border-box", "box-sizing");
    check([undefined, "none", 1, "1"].includes(s.flex), "flex basis");
    const row = flex && s.flexDirection !== "column";
    check(!s.flexWrap || s.flexWrap === "nowrap" || (row && s.flexWrap === "wrap"), "flexWrap");
    const media = tag === "svg" || tag === "img" || video;
    const inline =
      !media &&
      children.length &&
      children.every(
        (child) =>
          typeof child === "string" ||
          (child.tag === "span" && !child.props.style?.display && !child.props.style?.position && !flex),
      );
    const text = inline ? paragraph(children, font, fonts, measure, {check, scalar, px}) : null;
    let items = [];
    // An inline-block is an atomic box. In a single line of animated
    // words its transforms affect paint, while its measured advance and
    // the literal spaces between siblings still participate in layout.
    const inlineBoxes =
      !flex &&
      !inline &&
      !media &&
      children.length > 0 &&
      children.every(
        (child) =>
          typeof child === "string" ||
          (child.props.style?.display === "inline-block" && child.props.style.position !== "absolute"),
      );
    let strut;
    if (inlineBoxes) {
      const face = textFont(font, fonts, {check, px, scalar});
      const metrics = measure({font: face, strings: [" "]});
      strut = () => lineMetrics(font, face.size, metrics.vertical, {check, px, scalar});
    }
    if (!media && !inline) {
      // Direct text amongst flex children occupies an anonymous flex item.
      // Adjacent React strings still belong to a single run.
      const blocks = [];
      let plain = "";
      for (const child of [...children, null]) {
        if (typeof child === "string") {
          plain += child;
          continue;
        }
        if (plain && inlineBoxes) {
          check(!plain.trim() && !/[\r\n]/.test(plain), "mixed inline text");
          if (font.whiteSpace === "pre" || (blocks.length && child)) {
            blocks.push({
              tag: "span",
              props: {style: {display: "inline-block", whiteSpace: "pre"}},
              children: [font.whiteSpace === "pre" ? plain : " "],
            });
          }
        } else if (plain.trim()) {
          check(flex, "mixed inline content");
          blocks.push({tag: "div", props: {}, children: [plain]});
        }
        plain = "";
        if (child) blocks.push(child);
      }
      items = blocks
        .map((c) => prepare(c, font, depth + 1, hidden || s.visibility === "hidden"))
        .filter(Boolean);
    }
    const abs = s.position === "absolute";
    const positioned =
      abs ||
      s.position === "relative" ||
      ["transform", "rotate", "translate", "scale", "filter"].some(
        (key) => s[key] != null && s[key] !== "none",
      );
    return {
      node,
      s,
      font,
      row,
      flex,
      inlineBoxes,
      strut,
      text,
      items,
      media,
      abs,
      positioned,
      root: depth === 0,
    };
  }

  function spacing(s, key, total) {
    const values = String(s[key] ?? 0)
      .trim()
      .split(/\s+/);
    check(values.length <= 4, key);
    const [a, b = a, c = a, d = b] = typeof s[key] === "number" ? [s[key]] : values;
    return [s[key + "Top"] ?? a, s[key + "Right"] ?? b, s[key + "Bottom"] ?? c, s[key + "Left"] ?? d].map(
      (v, i) => {
        if (key === "margin" && v === "auto" && i === 3) return 0;
        const n = px(v, total);
        check(key === "margin" || n >= 0, "negative padding");
        return n;
      },
    );
  }

  function border(value) {
    if (value == null || value === "none" || value === 0) return null;
    const match = /^(\S+)\s+solid\s+(.+)$/.exec(value);
    check(match, "solid border");
    const width = px(match[1]);
    check(width >= 0, "border width");
    return {width, ink: colour(match[2])};
  }

  // Shadow and background cover the border box. An overflow clip applies
  // to descendants and must not cut off the outer shadow.
  function decoration(s, w, h, corners, edge, bottom) {
    const {outer, inner} = cssBox.shadows(s.boxShadow, w, h, corners);
    const result = outer;
    check(
      s.background == null || (s.backgroundColor == null && s.backgroundImage == null),
      "conflicting backgrounds",
    );
    if (s.backgroundColor != null) result.push(cssBox.rounded(w, h, corners, 0, colour(s.backgroundColor)));
    if (s.backgroundImage != null) check(/^linear-gradient\(/i.test(s.backgroundImage), "background image");
    const background = s.backgroundImage ?? s.background;
    if (background != null) {
      if (corners.every((v) => v === corners[0])) result.push(backgroundOp(background, w, h, corners[0]));
      else result.push(cssBox.rounded(w, h, corners, 0, colour(background)));
    }
    check(!inner.length || (!edge && !bottom), "inset shadow with border");
    result.push(...inner);
    if (edge?.width) {
      check(edge.width <= Math.min(w, h) / 2, "border width");
      result.push(cssBox.rounded(w, h, corners, edge.width, edge.ink));
    }
    if (bottom?.width) {
      check(!corners.some(Boolean), "rounded bottom border");
      result.push({
        op: "rect",
        rect: [0, h - bottom.width, w, bottom.width],
        radius: 0,
        stroke: 0,
        ...bottom.ink,
      });
    }
    return result;
  }

  function mask(s) {
    if (!s.maskImage || s.maskImage === "none") return null;
    const m =
      /^linear-gradient\(\s*to bottom,\s*transparent 0(?:%|px)?,\s*black ([\d.]+px),\s*black calc\(100% - ([\d.]+px)\),\s*transparent 100%\s*\)$/.exec(
        s.maskImage,
      );
    check(m && s.overflow === "hidden", "vertical fade mask");
    return [px(m[1]), px(m[2])];
  }

  function flow(container, available, height, shrink) {
    const {s, flex, row, items} = container;
    const align = flex ? (s.alignItems ?? "stretch") : "stretch";
    const gap = flex ? px(s.gap ?? 0) : 0;
    check(gap >= 0, "negative gap");
    const normal = items.filter((item) => !item.abs);
    const grow = normal.filter((item) => Number(item.s.flex) === 1);
    check(!grow.length || (row && !shrink && s.flexWrap !== "wrap"), "flex growth");
    const boxes = new Map();
    const arrange = (item, width, stretchHeight) => {
      const result = box(item, [available, height], container, width, stretchHeight);
      boxes.set(item, result);
      return result;
    };
    const outer = (b) => b.w + b.margin[1] + b.margin[3];
    if (container.inlineBoxes) {
      const {leading, baseline} = container.strut();
      let used = 0,
        above = baseline,
        below = leading - baseline;
      for (const item of normal) {
        const child = arrange(item);
        const [mt, , mb, ml] = child.margin;
        child.x = used + ml;
        // If no line contributes a baseline, the bottom margin edge
        // participates instead. Absolute children are out of flow.
        const base = child.baseline ?? child.h + mb;
        child.y = -base;
        used += outer(child);
        above = Math.max(above, mt + base);
        below = Math.max(below, child.h + mb - base);
      }
      const nowrap =
        ["pre", "nowrap"].includes(container.font.whiteSpace) || container.font.textWrap === "nowrap";
      check(normal.length <= 1 || nowrap || used <= available + 0.01, "wrapped inline boxes");
      const w = shrink ? used : available;
      const dx = alignment(container.font.textAlign) * (w - used);
      for (const child of boxes.values()) {
        child.x += dx;
        child.y += above;
      }
      return {w, h: height ?? above + below, baseline: above, boxes};
    }
    let fixed = Math.max(0, normal.length - 1) * gap;
    for (const item of normal) {
      if (Number(item.s.flex) === 1) {
        // Growing items share only the space left after gaps and margins.
        const [, right, , left] = spacing(item.s, "margin", available);
        fixed += left + right;
        continue;
      }
      const child = arrange(item);
      fixed += outer(child) + (row && s.flexWrap !== "wrap" ? child.basis - child.w : 0);
    }
    if (grow.length) {
      check(fixed <= available, "flex growth overflow");
      for (const item of grow) arrange(item, (available - fixed) / grow.length);
    } else if (row && fixed > available + 0.01 && s.flexWrap !== "wrap") {
      // Distribute negative space by flex base size. Freeze items which
      // hit their minimum and redistribute the remaining space.
      let candidates = normal.filter((i) => i.s.flex !== "none" && (i.text || i.media));
      let deficit = fixed - available;
      check(candidates.length > 0, "flex shrinking");
      while (candidates.length && deficit > 0.01) {
        const total = candidates.reduce((sum, i) => sum + boxes.get(i).basis, 0);
        if (total <= 0) break;
        const clamped = candidates.filter((i) => {
          const {min, basis} = boxes.get(i);
          return basis * (1 - deficit / total) < min;
        });
        if (!clamped.length) {
          for (const i of candidates) arrange(i, boxes.get(i).basis * (1 - deficit / total));
          break;
        }
        for (const i of clamped) {
          const {min, basis} = boxes.get(i);
          deficit -= basis - min;
          arrange(i, min);
        }
        candidates = candidates.filter((i) => !clamped.includes(i));
      }
    }
    const lines = [];
    let line,
      previousBottom = 0;
    for (const item of normal) {
      const child = boxes.get(item);
      // Adjacent block margins collapse to the largest positive margin
      // plus the most negative one. Flex items keep both margins.
      if (!flex) {
        const top = child.margin[0];
        if (item.s.display !== "inline-block") {
          child.margin[0] =
            Math.max(0, top, previousBottom) + Math.min(0, top, previousBottom) - previousBottom;
        }
        previousBottom = item.s.display === "inline-block" ? 0 : child.margin[2];
      }
      const horizontal = outer(child),
        vertical = child.h + child.margin[0] + child.margin[2];
      if (!line || (s.flexWrap === "wrap" && line.main + gap + horizontal > available + 0.01)) {
        line = {children: [], main: 0, cross: 0, autos: 0};
        lines.push(line);
      }
      if (item.s.marginLeft === "auto") {
        check(row, "automatic margin on a non-row item");
        line.autos++;
      }
      line.main += (line.children.length ? gap : 0) + (row ? horizontal : vertical);
      line.cross = Math.max(line.cross, row ? vertical : horizontal);
      line.children.push(item);
    }
    const main = lines.reduce((v, l) => Math.max(v, l.main), 0);
    const cross = lines.reduce((sum, l, i) => sum + l.cross + (i ? gap : 0), 0);
    const naturalWidth = row ? main : cross;
    const naturalHeight = row ? cross : main;
    const w = shrink ? naturalWidth : available,
      h = height ?? naturalHeight;
    if (flex && !row && height != null)
      check(main <= h + 0.01 || normal.every((item) => item.s.flex === "none"), "flex shrinking");
    // Wrapped rows default to align-content: stretch, distributing extra
    // cross-axis space evenly over their lines (in addition to any gap).
    const wrapping = row && s.flexWrap === "wrap";
    const extra = wrapping && lines.length ? Math.max(0, h - cross) / lines.length : 0;
    let crossStart = 0;
    for (const l of lines) {
      const spare = (row ? w : h) - l.main;
      const extent = wrapping ? l.cross + extra : row ? h : w;
      const auto = l.autos ? Math.max(0, spare) / l.autos : 0;
      let cursor = flex && !auto ? alignment(s.justifyContent) * spare : 0;
      for (const item of l.children) {
        let b = boxes.get(item);
        const [mt, mr, mb, ml] = b.margin;
        if (row && align === "stretch" && item.s.height == null && !item.media && b.h + mt + mb < extent) {
          b = arrange(item, b.w, extent - mt - mb);
        }
        if (b.auto) cursor += auto;
        const offset = crossStart + (extent - (row ? b.h + mt + mb : b.w + ml + mr)) * alignment(align);
        b.x = ml + (row ? cursor : offset);
        b.y = mt + (row ? offset : cursor);
        cursor += (row ? b.w + ml + mr : b.h + mt + mb) + gap;
      }
      crossStart += extent + gap;
    }
    return {w, h, boxes};
  }

  function box(item, [cw, ch], parent, forcedWidth, stretchHeight) {
    const {s, node, flex, row, abs, positioned, media, font} = item;
    const {tag, props} = node;
    check(!abs || parent.positioned || parent.root, "absolute child of a static container");
    const video = tag === "OffthreadVideo";
    const singleClip = video && parent.items.length === 1 && s.width === "100%" && s.height === "100%";
    check(abs || parent.flex || s.display || singleClip || (!media && tag !== "span"), "inline flow");
    const edge = border(s.border),
      bottom = border(s.borderBottom);
    check(!edge || s.borderBottom == null, "conflicting borders");
    const borderWidth = edge?.width ?? 0;
    const borderBottom = bottom?.width ?? 0;
    const margin = spacing(s, "margin", cw);
    const [pt, pr, pb, pl] = spacing(s, "padding", cw);
    const dx = pl + borderWidth,
      dy = pt + borderWidth;
    const ex = pl + pr + 2 * borderWidth,
      ey = pt + pb + 2 * borderWidth + borderBottom;
    function offsets(a, b, total) {
      const low = s[a] ?? s.inset,
        high = s[b] ?? s.inset;
      check(abs || s.position === "relative" || (low == null && high == null), "offset on a static element");
      return [low == null ? null : px(low, total), high == null ? null : px(high, total)];
    }
    const [l, r] = offsets("left", "right", cw),
      [t, b] = offsets("top", "bottom", ch);
    let w = s.width ?? (media ? props.width : null),
      h = s.height ?? (media ? props.height : null);
    check(!media || (w != null && h != null), "intrinsic media size");
    if (w != null) w = px(w, cw, s.width == null);
    if (h != null) h = px(h, ch, s.height == null);
    const horizontalMargins = margin[1] + margin[3],
      verticalMargins = margin[0] + margin[2];
    const room = cw - horizontalMargins - (abs ? (l ?? 0) + (r ?? 0) : 0);
    const stretch = !parent.flex || (parent.s.alignItems ?? "stretch") === "stretch";
    if (forcedWidth != null) w = forcedWidth;
    if (stretchHeight != null) h = stretchHeight;
    if (abs && w == null && l != null && r != null) w = room;
    if (abs && h == null && t != null && b != null) h = ch - t - b - verticalMargins;
    if (!abs && w == null && !parent.row && stretch && s.display !== "inline-block") w = room;
    if (!abs && h == null && parent.row && stretch && ch != null && parent.s.flexWrap !== "wrap")
      h = ch - verticalMargins;
    check((w == null || w >= 0) && (h == null || h >= 0), "negative dimensions");
    const width = Math.max(0, (w ?? room) - ex);
    const height = h == null ? null : Math.max(0, h - ey);
    let content = [],
      basis,
      baseline,
      min = ex;
    if (item.text) {
      const text = item.text();
      min += text.minimum;
      if (s.width == null) basis = text.preferred + ex;
      else min = Math.min(min, w);
      const innerW = w == null ? Math.max(text.minimum, Math.min(text.preferred, width)) : width;
      const lines = text.arrange(innerW);
      const innerH = height ?? lines.height;
      const xAlign = flex
        ? row
          ? s.justifyContent
          : s.alignItems === "stretch"
            ? font.textAlign
            : (s.alignItems ?? font.textAlign)
        : font.textAlign;
      const yAlign = flex ? (row ? s.alignItems : s.justifyContent) : "start";
      const textY = dy + (innerH - lines.height) * alignment(yAlign);
      if (lines.baseline != null) baseline = textY + lines.baseline;
      content = lines.paint(dx, textY, alignment(xAlign));
      w = innerW + ex;
      h = innerH + ey;
    } else if (!media) {
      const {w: innerW, h: innerH, boxes, baseline: inlineBaseline} = flow(item, width, height, w == null);
      if (inlineBaseline != null) baseline = dy + inlineBaseline;
      w = innerW + ex;
      h = innerH + ey;
      let cursor = 0,
        hasPositioned = false;
      for (const child of item.items) {
        const result = child.abs
          ? box(child, [w - 2 * borderWidth, h - 2 * borderWidth - borderBottom], item)
          : boxes.get(child);
        // Mixing positioned and normal siblings changes paint order in CSS.
        check(item.inlineBoxes || result.positioned || !hasPositioned, "mixed stacking order");
        hasPositioned ||= result.positioned;
        const x = child.abs ? borderWidth : dx + result.x;
        const y = child.abs ? (result.staticY ? dy + cursor : borderWidth) : dy + result.y;
        if (!child.abs) {
          cursor = result.y + result.h + result.margin[2];
          if (!item.inlineBoxes && result.baseline != null) baseline = y + result.baseline;
        }
        result.op.matrix = multiply(move(x, y), result.op.matrix);
        content.push(result.op);
      }
    }
    check(Number.isFinite(w) && Number.isFinite(h) && w <= 1e6 && h <= 1e6, "invalid box dimensions");
    const corners = cssBox.radii(s.borderRadius ?? 0, w, h);
    const radius = corners[0];
    check((!media && s.overflow !== "hidden") || corners.every((v) => v === radius), "nonuniform clip radii");
    if (media && w && h) {
      check(!ex && !ey, "padding or border on media");
      if (tag === "svg") {
        check(
          !radius && s.overflow !== "visible" && (s.opacity == null || props.opacity == null),
          "SVG viewport",
        );
        content.push(svgGroup(node, w, h, font, {fonts, clipIds, owner: item}));
      } else {
        check(
          typeof props.src === "string" &&
            (video ? /\.(?:mp4|mov)$/i : /\.(?:png|jpe?g)$/i).test(props.src) &&
            !props.src.includes(":") &&
            !props.src.startsWith("/"),
          video ? "local MP4 or MOV via staticFile()" : "local PNG or JPEG via staticFile()",
        );
        if (video) check(Number.isFinite(props.time) && props.time >= 0, "video time");
        content.push({
          op: video ? "video" : "image",
          file: props.src,
          ...(video ? {time: props.time} : {}),
          rect: [0, 0, w, h],
          radius,
          opacity: 1,
          fit: s.objectFit ?? (video ? "contain" : "fill"),
        });
      }
    }
    let paint = w && h ? decoration(s, w, h, corners, edge, bottom) : [];
    const fade = mask(s);
    let clip =
      s.overflow === "hidden"
        ? [
            borderWidth,
            borderWidth,
            w - borderWidth * 2,
            h - borderWidth * 2 - borderBottom,
            Math.max(0, radius - borderWidth),
          ]
        : null;
    if (clip && paint.length && !fade) {
      // Isolate the content clip so the full frame and shadow stay visible.
      if (content.length) paint.push({op: "group", matrix: identity, opacity: 1, clip, children: content});
      clip = null;
    } else paint.push(...content);
    // Overflow clips descendants before filtering. A clip-path cuts the
    // final result, including backgrounds, shadows and filtered pixels.
    const effect = cssBox.filter(s.filter);
    const cut = cssBox.clipPath(s.clipPath, w, h);
    if (effect || cut) {
      check(!fade, "combined mask and filter or clip-path");
      if (clip) {
        paint = [{op: "group", matrix: identity, opacity: 1, clip, children: paint}];
        clip = null;
      }
      if (effect && paint.length) {
        const single = paint[0];
        if (effect.brightness === 1 && paint.length === 1 && single.op === "rect" && !single.stroke) {
          const {rect, radius, rgb, opacity} = single;
          paint = [{op: "blur", rect, radius, sigma: effect.sigma, rgb, opacity}];
        } else {
          paint = [{op: "filter", ...effect, children: paint}];
        }
      }
      if (cut) clip = cut;
    }
    const horizontal = parent.row ? parent.s.justifyContent : parent.s.alignItems;
    const vertical = parent.row ? parent.s.alignItems : parent.s.justifyContent;
    const x = abs
      ? l != null
        ? l + margin[3]
        : r != null
          ? cw - r - w - margin[1]
          : parent.flex
            ? (cw - w) * alignment(horizontal)
            : 0
      : (l ?? -(r ?? 0));
    const y = abs
      ? t != null
        ? t + margin[0]
        : b != null
          ? ch - b - h - margin[2]
          : parent.flex
            ? (ch - h) * alignment(vertical)
            : 0
      : (t ?? -(b ?? 0));
    const opacity = Math.max(0, Math.min(1, scalar(s.opacity ?? 1)));
    return {
      w,
      h,
      min,
      basis: basis ?? w,
      baseline: s.overflow === "hidden" ? null : baseline,
      margin,
      auto: s.marginLeft === "auto",
      staticY: abs && !parent.flex && t == null && b == null,
      positioned: positioned || opacity < 1,
      op: projectiveGroup(
        s,
        parent.s,
        w,
        h,
        {
          op: "group",
          matrix: move(x, y),
          opacity,
          clip,
          fade,
          children: s.visibility === "hidden" ? [] : paint,
        },
        {transform, multiply, check, px, scalar},
      ),
    };
  }
  const root = prepare({tag: "div", props: {style: {width, height}}, children: nodes}, {}, 0);
  return () => box(root, [width, height], {s: {}}).op;
}
