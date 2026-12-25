// HTML and SVG text share the same registered face and weight. SVG also
// permits unitless lengths, so each caller supplies its own length parser.
function textFont(style, fonts, {check, scalar, px}, strings = []) {
  const weight =
    style.fontWeight === "bold" ? 700 : style.fontWeight === "normal" ? 400 : scalar(style.fontWeight ?? 400);
  const first = String(style.fontFamily ?? "")
    .split(",")[0]
    .trim()
    .replace(/^(['"])(.*)\1$/, "$2")
    .toLowerCase();
  const faces = fonts.filter((f) => f.family.toLowerCase() === first);
  const face = faces.find((f) => f.weight === weight || (f.fontsource && weight >= f.min && weight <= f.max));
  check(
    face?.fontsource ? Number.isInteger(weight) : [400, 500, 600, 700, 800].includes(weight),
    "font weight",
  );
  check(!faces.length || face, "missing font weight");
  const family = face?.family ?? fontFamily(style.fontFamily);
  check(family, "fontFamily");
  const size = px(style.fontSize ?? 16);
  check(size >= 1 && size <= 8192, "fontSize");
  const spacing = style.letterSpacing ?? 0;
  const tracking =
    typeof spacing === "string" && /^[-+]?(?:\d+\.?\d*|\.\d+)em$/i.test(spacing.trim())
      ? scalar(spacing.trim().slice(0, -2)) * size
      : px(spacing);
  check(["normal", "tabular-nums"].includes(style.fontVariantNumeric ?? "normal"), "fontVariantNumeric");
  const font = {family, weight, size, tracking};
  if (face?.fontsource) {
    for (const text of strings) {
      for (const ch of text) {
        const code = ch.codePointAt(0);
        check(
          face.ranges.some(([lo, hi]) => code >= lo && code <= hi),
          "Fontsource character outside the Latin subset",
        );
      }
    }
    font.fontsource = face.fontsource;
  } else if (face) font.src = face.src;
  if (style.fontVariantNumeric === "tabular-nums") font.tabular = true;
  return font;
}

// A line includes an invisible zero-width character in the containing
// font. Its ascent/descent also define the minimum inline-block line box.
function lineMetrics(style, size, [ascent, descent, gap], {check, px, scalar}) {
  const lh = style.lineHeight ?? "normal";
  const leading =
    lh === "normal" ? ascent + descent + gap : /px$|%$/.test(lh) ? px(lh, size) : size * scalar(lh);
  check(leading >= 0, "line height");
  return {leading, baseline: Math.floor((leading + ascent - descent) / 2)};
}

// Resolve a paragraph once. Core Text returns real advances for the font
// that will be drawn, so wrapping, flex sizing and painting share a face.
function paragraph(nodes, style, fonts, measure, {check, scalar, px}) {
  const space = style.whiteSpace ?? "normal";
  check(["normal", "nowrap", "pre", "pre-line"].includes(space), "whiteSpace");
  check(["wrap", "balance", "nowrap"].includes(style.textWrap ?? "wrap"), "textWrap");
  const wrap = !["pre", "nowrap"].includes(space) && style.textWrap !== "nowrap";
  const balance = style.textWrap === "balance";
  const strings = [" "];
  const paragraphs = [[]];
  let spacer = false;
  let tail = "";
  for (const node of nodes) {
    const span = typeof node !== "string";
    if (span) {
      check(
        node.tag === "span" &&
          node.children.every((v) => typeof v === "string") &&
          Object.keys(node.props).every((key) => key === "style") &&
          Object.keys(node.props.style ?? {}).every((key) => key === "color"),
        "inline span",
      );
    }
    const ink = colour((span && node.props.style?.color) || style.color || "black");
    const raw = (span ? node.children.join("") : node).replace(/\r\n?/g, "\n");
    check(!/[\x00-\x08\x0b-\x1f]/.test(raw) && (space !== "pre" || !raw.includes("\t")), "text controls");
    for (const part of raw.match(/[ \t]+|\n|[^ \t\n]+/g) ?? []) {
      if (part === "\n" && (space === "pre" || space === "pre-line")) {
        paragraphs.push([]);
        spacer = false;
      } else if (space !== "pre" && /^[ \n\t]/.test(part)) {
        spacer = true;
      } else {
        const words = paragraphs.at(-1);
        // A visible hyphen between letters permits a line break, without
        // inserting a space on a line that fits both parts. Leave U+2011,
        // number ranges, leading signs and non-wrapping runs intact.
        if (!words.length || spacer) {
          words.push({pieces: [], spaced: spacer});
          tail = "";
        }
        spacer = false;
        // A colour change may occur on either side of the hyphen. Keep
        // enough context for a letter (up to two UTF-16 units) and a dash.
        const joined = tail + part;
        let start = tail.length;
        if (wrap && /[-\u2010]/.test(joined)) {
          for (const {index} of joined.matchAll(/(?<=\p{L}[-\u2010])(?=\p{L})/gu)) {
            if (index < start) continue;
            if (index > start)
              words.at(-1).pieces.push({index: strings.push(joined.slice(start, index)) - 1, ink});
            words.push({pieces: [], spaced: false});
            start = index;
          }
        }
        words.at(-1).pieces.push({index: strings.push(joined.slice(start)) - 1, ink});
        tail = joined.slice(-3);
      }
    }
  }
  if (!paragraphs.at(-1).length) paragraphs.pop();
  const font = textFont(style, fonts, {check, scalar, px}, strings);
  const {size} = font;
  const metrics = measure({font, strings});

  return () => {
    const {widths, vertical} = metrics;
    const {leading, baseline} = lineMetrics(style, size, vertical, {check, px, scalar});
    const gapWidth = widths[0];
    const parts = paragraphs.map((words) =>
      words.map(({pieces, spaced}) => ({
        pieces,
        spaced,
        width: pieces.reduce((sum, p) => sum + widths[p.index], 0),
      })),
    );
    const natural = (words) =>
      words.reduce((n, word, i) => n + word.width + (i && word.spaced ? gapWidth : 0), 0);
    const preferred = Math.max(0, ...parts.map(natural));
    const minimum = wrap
      ? parts.reduce((min, words) => words.reduce((m, word) => Math.max(m, word.width), min), 0)
      : preferred;
    function lines(words, limit) {
      const result = [];
      let line = [],
        used = 0;
      for (const word of words) {
        const gap = word.spaced ? gapWidth : 0;
        if (line.length && used + gap + word.width > limit + 1 / 64) {
          result.push({line, used});
          line = [];
          used = 0;
        }
        used += (line.length ? gap : 0) + word.width;
        line.push(word);
      }
      result.push({line, used});
      return result;
    }
    function arrange(width) {
      const rows = parts.flatMap((words) => {
        let best = lines(words, wrap ? width : Infinity);
        // Preserve explicit breaks. Among greeds with the same line count,
        // find the narrowest width so the last line isn't left as an orphan.
        if (balance && best.length > 1 && best.length <= 6) {
          let lo = 0,
            hi = width;
          while (hi - lo > 0.5) {
            const mid = (lo + hi) / 2;
            const attempt = lines(words, mid);
            if (attempt.length > best.length) lo = mid;
            else {
              best = attempt;
              hi = mid;
            }
          }
        }
        return best;
      });
      function paint(x, y, anchor) {
        const result = [];
        for (const [i, {line, used}] of rows.entries()) {
          let cursor = x + (width - used) * anchor;
          let run;
          for (const [j, word] of line.entries()) {
            if (j && word.spaced) cursor += gapWidth;
            for (const [k, {ink, index}] of word.pieces.entries()) {
              if (!run || run.rgb !== ink.rgb || run.opacity !== ink.opacity) {
                run = {
                  op: "text",
                  x: cursor,
                  y: y + i * leading + baseline,
                  font,
                  anchor: 0,
                  text: "",
                  ...ink,
                };
                result.push(run);
              } else if (j && word.spaced && !k) run.text += " ";
              run.text += strings[index];
              cursor += widths[index];
            }
          }
        }
        return result;
      }
      return {
        height: rows.length * leading,
        baseline: rows.length ? (rows.length - 1) * leading + baseline : null,
        paint,
      };
    }
    return {preferred, minimum, arrange};
  };
}
