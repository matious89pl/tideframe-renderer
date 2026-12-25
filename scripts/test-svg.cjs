// Run with node scripts/test-svg.cjs. No React project required.
const assert = require("node:assert/strict");
const source = ["react", "styles", "projective", "text", "layout", "svg"]
  .map((file) => require("node:fs").readFileSync(`${__dirname}/../src/remotion/${file}.cjs`, "utf8"))
  .join("\n");
const {svgGroup, layout} = new Function(source + "\nreturn {svgGroup, layout};")();
const el = (tag, props, ...children) => ({tag, props, children});
const scene = (props, ...children) => svgGroup(el("svg", props, ...children), 200, 100);
const shape = el("rect", {width: 30, height: 10, rx: 3});
const clip = el("defs", {}, el("clipPath", {id: "window"}, shape));
const layer = el(
  "g",
  {clipPath: "url(#window)", fill: "#2211ff"},
  el("g", {transform: "translate(20,30) rotate(90) scale(2)", opacity: 0.25}, shape),
  clip,
);
const viewport = scene({viewBox: "-5 0 20 20"}, layer);
assert.deepEqual(viewport.clip, [0, 0, 200, 100, 0]);
const [root] = viewport.children;
assert.deepEqual(root.matrix, [5, 0, 0, 5, 75, 0]);
assert.deepEqual(root.children[0].clip, [0, 0, 30, 10, 3]);
const [moved] = root.children[0].children;
assert.deepEqual(moved.matrix.map(Math.round), [0, 2, -2, 0, 20, 30]);
assert.deepEqual(moved.children, [
  {
    op: "rect",
    rect: [0, 0, 30, 10],
    radius: 3,
    stroke: 0,
    rgb: 0x2211ff,
    opacity: 0.25,
  },
]);
const [stretch] = scene(
  {viewBox: "10 20 100 100", preserveAspectRatio: "none"},
  el("ellipse", {cx: 4, cy: 10, rx: 2, ry: 4, fill: "none", stroke: "#ff0000", strokeWidth: 2}),
  el("circle", {r: 3, stroke: "#00ff00", opacity: 0.6}),
  el(
    "text",
    {
      x: 1,
      y: 2,
      fontWeight: 700,
      fontSize: "36px",
      textAnchor: "middle",
      style: {whiteSpace: "pre", letterSpacing: -1},
    },
    "A  ",
    "B",
  ),
).children;
assert.deepEqual(stretch.matrix, [2, 0, 0, 1, -20, -20]);
assert.deepEqual(stretch.children[0], {
  op: "ellipse",
  rect: [2, 6, 4, 8],
  stroke: 2,
  rgb: 0xff0000,
  opacity: 1,
});
const circle = stretch.children[1];
assert.equal(circle.opacity, 0.6);
assert.deepEqual(
  circle.children.map((op) => op.stroke),
  [0, 1],
);
assert.deepEqual(stretch.children[2], {
  op: "text",
  x: 1,
  y: 2,
  text: "A  B",
  font: {family: "times", size: 36, weight: 700, tracking: -1},
  anchor: 0.5,
  rgb: 0,
  opacity: 1,
});
const [override] = scene(
  {opacity: 0.2, style: {opacity: 0.4, fill: "#abcdef"}},
  el("g", {transform: "rotate(180, 5, 7)", fillOpacity: 0.5}, shape),
).children;
assert.equal(override.opacity, 1);
assert.deepEqual(override.children[0].matrix.slice(4).map(Math.round), [10, 14]);
assert.equal(override.children[0].children[0].opacity, 0.5);
assert.equal(override.children[0].children[0].rgb, 0xabcdef);
const pathOp = (d, props = {}) =>
  scene({fill: "none", stroke: "red", strokeLinecap: "round"}, el("path", {d, ...props})).children[0]
    .children[0];
assert.deepEqual(pathOp("M1 2 4 5h-2v-.5z m1 2", {style: {strokeLinejoin: "bevel"}}), {
  op: "path",
  segments: [0, 1, 2, 1, 4, 5, 1, 2, 5, 1, 2, 4.5, 4, 0, 2, 4],
  cap: 1,
  join: 2,
  evenodd: false,
  stroke: 1,
  rgb: 0xff0000,
  opacity: 1,
});
assert.deepEqual(
  pathOp("M1 2C1 4 5 6 7 8s5 6 8 8Q1 1 4 4t6 6").segments,
  [0, 1, 2, 2, 1, 4, 5, 6, 7, 8, 2, 9, 10, 12, 14, 15, 16, 3, 1, 1, 4, 4, 3, 7, 7, 10, 10],
);
const ring = pathOp("M1,1H9V9H1Z M2 2h6v6h-6z", {fillRule: "evenodd", fill: "white", opacity: 0.5});
assert.deepEqual(
  ring.children.map((op) => op.stroke),
  [0, 1],
);
assert.equal(ring.children[0].evenodd, true);
assert.equal(ring.opacity, 0.5);
const polygon = (points) =>
  scene(
    {stroke: "blue", strokeLinejoin: "round", fillRule: "evenodd"},
    el("polygon", {points, transform: "translate(5 7)"}),
  ).children[0].children[0];
const triangle = polygon("0,-2.5 2.5e-2,3 -1 4");
assert.deepEqual(triangle.matrix, [1, 0, 0, 1, 5, 7]);
assert.deepEqual(
  triangle.children.map((p) => p.stroke),
  [0, 1],
);
assert.deepEqual(triangle.children[0].segments, [0, 0, -2.5, 1, 0.025, 3, 1, -1, 4, 4]);
assert.equal(triangle.children[0].evenodd, true);
assert.equal(triangle.children[1].join, 1);
assert.deepEqual(polygon("").children, []);
for (const invalid of ["1,2 3", "1,2 3,,4", "1,2 L3,4", "0,0 Infinity,5", "0,0 2e8,2"]) {
  assert.throws(() => polygon(invalid), /unsupported SVG/);
}
// Compact flags, radii correction, opposite sweeps and rotated ellipses.
for (const sweep of [0, 1]) {
  const arc = pathOp(`M0 0a1 1 0 0${sweep}10 0`).segments;
  assert.equal(arc.length, 3 + 4 * 7);
  assert.deepEqual(arc.slice(15, 17).map(Math.round), [5, sweep ? -5 : 5]);
  assert.deepEqual(arc.slice(-2), [10, 0]);
}
const ellipse = pathOp("M10 4zA8 3 90 1 1 10 20").segments;
assert.deepEqual(ellipse.slice(16, 18).map(Math.round), [13, 12]);
assert.deepEqual(pathOp("M2 3a0 5 0 0 1 4 1a4 2 0 1 0 0 0").segments, [0, 2, 3, 1, 6, 4, 1, 6, 4]);
for (const d of [
  "1 2",
  "Z",
  "M1",
  "M1,2,",
  "M0 0Z1 2",
  "L1 2",
  "M1,2A5 5 0 3 1 0 0",
  "M0 0R1 2",
  "M1e309 0",
]) {
  assert.throws(() => pathOp(d), /unsupported SVG path data/);
}
for (const invalid of [
  el("rect", {width: 2, height: Infinity}),
  el("circle", {r: -2}),
  el("g", {opacity: NaN}),
  el("g", {transform: "scale(2) junk"}),
  el("g", {transform: "translate(1e999)"}),
  el("g", {clipPath: "url(#missing)"}),
  el("text", {fontFamily: "Custom"}, "Hi"),
  el("text", {}, el("tspan", {}, "Hi")),
  el("g", {style: {filter: "blur(1px)"}}),
  el("path", {d: "M0,0", strokeLinecap: "bad"}),
  el("path", {d: "M0,0", strokeDasharray: "1 3"}),
  el("path", {d: "M0,0", fillRule: "bad"}),
  el("defs", {}, el("clipPath", {id: "empty"})),
  el("g", {}, clip, clip),
]) {
  assert.throws(() => scene({}, invalid), /unsupported SVG/);
}
assert.throws(() => scene({viewBox: "0 0 100 0"}), /viewBox/);
console.log("Passed SVG geometry, transforms, clipping, paint, text and unsupported element checks.");

const div = (style, ...children) => el("div", {style}, ...children);
const fill = (style, ...children) => el("AbsoluteFill", {style}, ...children);
// Uniform advances keep these geometry tests independent of installed fonts.
const measure = ({font, strings}) => ({
  vertical: [font.size * 0.75, font.size * 0.25, 0],
  widths: strings.map((s) => s.length * font.size * 0.5),
});
const render = (...nodes) => layout(nodes, 200, 120, [], measure)().children[0];
const marker = {width: 20, height: 20, background: "red"};
const offset = render(fill({top: 60, justifyContent: "center"}, div(marker)));
assert.equal(offset.matrix[5], 60);
assert.equal(offset.children[0].matrix[5], 50);
const right = render(fill({}, div({position: "absolute", right: 12, top: 10}, "Hi"))).children[0];
assert.equal(right.matrix[4] + right.children[0].x + 16, 188);
assert.equal(right.children[0].anchor, 0);
const centred = render(
  fill({alignItems: "center", justifyContent: "center"}, div({...marker, position: "absolute"})),
).children[0];
assert.deepEqual(centred.matrix.slice(4), [90, 50]);
const inherited = render(
  fill({fontSize: 64}, el("svg", {width: 200, height: 120}, el("text", {y: 70}, "Hi"))),
);
assert.equal(inherited.children[0].children[0].children[0].children[0].font.size, 64);
for (const child of [
  div({width: 80, height: 80}, div({...marker, position: "absolute", left: 10, top: 10})),
  div({...marker, height: 200, transform: "translateY(-50%)"}),
  div({width: 200, height: 120}, el("span", {style: {fontSize: 32}}, "Hi"), el("span", {}, "Hi")),
  div({...marker, background: "radial-gradient(red,blue)"}),
  div({...marker, boxShadow: "inset 0 4px 6px black"}),
  div({position: "absolute", right: 12, top: 10, background: "blue", fontFamily: "unknown"}, "Hi"),
])
  assert.throws(() => render(fill({}, child)), /Unsupported/);
assert.throws(() => render(fill({}, div({...marker, position: "absolute"}), div(marker))), /stacking/);
console.log("Passed box geometry, inherited styles and layout fallback checks.");

const stack = render(
  fill({alignItems: "center", justifyContent: "center", gap: 8}, div({width: 0, height: 20}), div(marker)),
);
assert.deepEqual(stack.children[1].matrix.slice(4), [90, 64]);
const nested = render(
  div(
    {position: "relative", width: 180, height: 100},
    div(marker),
    div({...marker, position: "absolute", left: 10}),
  ),
);
assert.deepEqual(nested.children[1].matrix.slice(4), [10, 20]);
const percent = render(fill({fontSize: 28, lineHeight: "150%"}, div({fontSize: 44}, "Hi"), div(marker)));
assert.equal(percent.children[1].matrix[5], 42);
const row = render(fill({textAlign: "right", flexDirection: "row"}, "Hello"));
assert.equal(row.children[0].anchor, 0);
const animated = render(
  fill(
    {alignItems: "center", justifyContent: "center"},
    div({fontSize: 24, lineHeight: "40px", transform: "scale(2) translateY(1px)"}, "Hi"),
  ),
);
assert.deepEqual(animated.children[0].matrix, [2, 0, 0, 2, 76, 22]);
for (const child of [
  el("img", {src: "a.png", style: {position: "absolute", inset: 0}}),
  el("svg", {width: 32, style: {position: "absolute", top: 0, bottom: 0}}),
  div({...marker, width: "24"}),
  div({...marker, left: 30, inset: 0, position: "absolute"}),
  fill({left: 30, inset: 0, width: 30, height: 30}),
  div({transform: "translateZ(-50%)"}, "Hi"),
])
  assert.throws(() => render(fill({alignItems: "center"}, child)), /Unsupported/);
console.log("Passed intrinsic media, flex gap, text anchoring, percentage leading and offset checks.");
const clipped = () => el("svg", {width: 40, height: 50}, clip, shape);
assert.throws(() => render(fill({}, clipped(), clipped())), /unsupported SVG definition/);
assert.throws(() => render(fill({}, div({...marker, transform: "translateX(40)"}))), /units/);
assert.equal(render(fill({}, div({...marker, translate: 40}))).children[0].matrix[4], 40);

const gradient = (background) => render(fill({background})).children[0];
const stops = gradient("linear-gradient(to right, #000 10%, rgb(255,0,0), white 90%)");
assert.deepEqual(stops.line, [0, 60, 200, 60]);
assert.deepEqual(stops.stops, [
  [0.1, 0],
  [0.5, 0xff0000],
  [0.9, 0xffffff],
]);
assert.deepEqual(gradient("linear-gradient(red, blue)").line, [100, 0, 100, 120]);
assert.deepEqual(gradient("linear-gradient(90deg, red, blue)").line.map(Math.round), [0, 60, 200, 60]);
for (const invalid of [
  "linear-gradient(to center,red,blue)",
  "linear-gradient(red)",
  "linear-gradient(red 40%, blue 10%)",
  "linear-gradient(red,transparent)",
  "linear-gradient(red 50%,blue 50%)",
  "linear-gradient(0deg,red 3px,blue)",
]) {
  assert.throws(() => gradient(invalid), /Unsupported/);
}
for (const objectFit of ["cover", "contain", "fill"]) {
  const img = el("img", {src: "pic.jpg", width: "48", height: "30", style: {objectFit}});
  assert.equal(render(fill({}, img)).children[0].children[0].fit, objectFit);
}
for (const objectFit of [undefined, "cover", "contain", "fill"]) {
  const clip = el("OffthreadVideo", {src: "clip.mov", time: 1, style: {width: 48, height: 30, objectFit}});
  assert.equal(render(fill({}, clip)).children[0].children[0].fit, objectFit ?? "contain");
}
console.log("Passed linear gradient and image fit checks.");

// Recomputing the final viewport of a shrinking SVG must not register its
// clip path as a second element. The same node in two positions is different.
const icon = clipped();
const [shrunk, caption] = render(fill({flexDirection: "row"}, icon, "word ".repeat(8) + "words")).children;
assert.deepEqual(shrunk.children[0].clip, [0, 0, 20, 50, 0]);
assert.equal(caption.matrix[4], 20);
assert.throws(() => render(fill({}, icon, icon)), /unsupported SVG definition/);

const faces = [{family: "Demo Face", weight: 700, src: "fonts/face.woff2"}];
const local = (weight) =>
  layout(
    [
      fill(
        {fontFamily: "'demo face', serif", fontWeight: 700},
        div({}, "Title"),
        el("svg", {width: 100, height: 40}, el("text", {fontWeight: weight, y: 30}, "Title")),
      ),
    ],
    200,
    120,
    faces,
    measure,
  )().children[0].children;
const [html, vector] = local("bold");
assert.deepEqual(vector.children[0].children[0].children[0].font, html.children[0].font);
assert.equal(html.children[0].font.src, faces[0].src);
assert.throws(() => local(400), /missing font weight/);
console.log("Passed SVG flex resizing, clip ownership and local font checks.");

const [label, growA, growB] = render(
  fill(
    {flexDirection: "row", gap: 4},
    "A",
    "B",
    div({flex: 1, marginLeft: 8, background: "red"}),
    div({flex: 1, marginRight: 4, background: "blue"}),
  ),
).children;
assert.equal(label.children[0].text, "AB");
assert.deepEqual(
  [growA, growB].map((g) => [g.matrix[4], g.children[0].rect[2]]),
  [
    [28, 82],
    [114, 82],
  ],
);
const wrapped = render(
  fill(
    {flexDirection: "row", flexWrap: "wrap", gap: 10},
    div({...marker, width: 120}),
    div({...marker, width: 120}),
    div({width: 32, background: "blue"}),
  ),
);
assert.deepEqual(
  wrapped.children.map((g) => g.matrix.slice(4)),
  [
    [0, 0],
    [0, 65],
    [130, 65],
  ],
);
assert.equal(wrapped.children[2].children[0].rect[3], 55);

const card = render(
  div(
    {
      width: 190,
      height: 100,
      padding: "4px 8px 6px 10px",
      border: "2px solid #010203",
      boxShadow: "-1px 3px 4px rgba(0,0,0,0.25)",
    },
    div({...marker, marginBottom: 20}),
    div({...marker, marginTop: 12}),
  ),
);
const [shadow, border, a, b] = card.children;
assert.deepEqual(shadow, {
  op: "shadow",
  rect: [0, 0, 190, 100],
  radius: 0,
  offset: [-1, 3],
  blur: 4,
  rgb: 0,
  opacity: 0.25,
});
assert.deepEqual(border, {
  op: "rect",
  rect: [1, 1, 188, 98],
  radius: 0,
  stroke: 2,
  rgb: 0x010203,
  opacity: 1,
});
assert.deepEqual(a.matrix.slice(4), [12, 6]);
assert.deepEqual(b.matrix.slice(4), [12, 46]);
const marginY = (display, marginBottom, marginTop) =>
  render(div({display, flexDirection: "column"}, div({...marker, marginBottom}), div({...marker, marginTop})))
    .children[1].matrix[5];
assert.equal(marginY("block", -4, -6), 14);
assert.equal(marginY("block", 20, -4), 36);
assert.equal(marginY("flex", 20, 12), 52);
console.log("Passed flex growth, anonymous text, wrapped rows, box edges and adjacent margins.");

const rich = render(
  div(
    {width: 112, fontSize: 16, lineHeight: "20px", textWrap: "balance", whiteSpace: "pre-line"},
    "one    ",
    el("span", {style: {color: "red"}}, "two"),
    " three four\nEnd",
  ),
);
assert.deepEqual(
  rich.children.map(({text, x, y, rgb}) => [text, x, y, rgb]),
  [
    ["one", 0, 14, 0],
    ["two", 32, 14, 0xff0000],
    ["three four", 0, 34, 0],
    ["End", 0, 54, 0],
  ],
);
const textRows = (width, text, style = {}) =>
  render(div({width, fontSize: 16, ...style}, text)).children.map((row) => row.text);
assert.deepEqual(textRows(64, "a heads-up now", {textWrap: "balance"}), ["a heads-", "up now"]);
assert.deepEqual(textRows(112, "a heads-up now"), ["a heads-up now"]);
assert.deepEqual(textRows(40, "one‐two-three"), ["one‐", "two-", "three"]);
assert.deepEqual(textRows(40, "non‑break 1-2"), ["non‑break", "1-2"]);
assert.deepEqual(textRows(40, "one-two", {whiteSpace: "nowrap"}), ["one-two"]);
assert.deepEqual(textRows(16, "-5 30-60"), ["-5", "30-60"]);
const accent = (s) => el("span", {style: {color: "red"}}, s);
const splitWord = (...runs) => render(div({width: 40, lineHeight: "20px"}, ...runs)).children;
assert.deepEqual(
  splitWord("one-", accent("two")).map(({text, x, y, rgb}) => [text, x, y, rgb]),
  [
    ["one-", 0, 14, 0],
    ["two", 0, 34, 0xff0000],
  ],
);
assert.equal(splitWord("one", accent("-"), "two").at(-1).y, 34);
assert.equal(splitWord("one", accent("-two")).at(-1).y, 34);
const maskImage =
  "linear-gradient(to bottom, transparent 0%, black 6px, black calc(100% - 10px), transparent 100%)";
const masked = render(
  div(
    {width: 80, height: 100, overflow: "hidden", maskImage},
    div({...marker, borderRadius: 10, filter: "blur(4px)"}),
  ),
);
assert.deepEqual(masked.fade, [6, 10]);
assert.deepEqual(masked.clip, [0, 0, 80, 100, 0]);
assert.deepEqual(masked.children[0].children[0], {
  op: "blur",
  rect: [0, 0, 20, 20],
  radius: 10,
  sigma: 4,
  rgb: 0xff0000,
  opacity: 1,
});
for (const unsupported of [
  div({...marker, filter: "contrast(2)"}, "Label"),
  div({...marker, maskImage}),
  div({...marker, overflow: "hidden", maskImage: "url(mask.svg)"}),
  div({...marker, padding: -1}),
  div({...marker, border: "1px dashed blue"}),
  div({...marker, flexWrap: "wrap", display: "flex", flexDirection: "column"}),
  div({whiteSpace: "pre-wrap"}, "Label"),
])
  assert.throws(() => render(unsupported), /Unsupported/);
console.log("Passed balanced rich text, line breaks, soft shapes, fade masks and unsupported styles.");

const word = (text, style) =>
  el("span", {style: {display: "inline-block", whiteSpace: "pre", ...style}}, text);
const line = render(
  div(
    {textAlign: "center", fontSize: 20, whiteSpace: "nowrap"},
    word("One", {visibility: "hidden"}),
    " ",
    word("Two", {transform: "translateY(-0.5em)"}),
  ),
);
assert.equal(line.children[0].matrix[4], 65);
assert.equal(line.children[0].children.length, 0);
assert.equal(line.children[2].matrix[4], 105);
assert.equal(line.children[2].matrix[5], -10);
const inset = render(div({...marker, clipPath: "inset(1px 2px 3px 4px round 5px)"}));
assert.deepEqual(inset.clip, [4, 1, 14, 16, 5]);
const roundWindow = render(div({...marker, clipPath: "circle(4px at 25% 75%)", filter: "brightness(120%)"}));
assert.deepEqual(roundWindow.clip, [1, 11, 8, 8, 4]);
assert.equal(roundWindow.children[0].op, "filter");
assert.equal(roundWindow.children[0].brightness, 1.2);
const letters = render(div({filter: "blur(3px)"}, "Label")).children[0];
assert.equal(letters.sigma, 3);
assert.equal(letters.children[0].op, "text");
const split = render(div({...marker, borderRadius: "5px 1px 2px 4px", boxShadow: "inset 0 0 0 1px #fff4"}));
assert.deepEqual(
  split.children.map((v) => [v.op, v.stroke]),
  [
    ["path", 0],
    ["path", 1],
  ],
);
assert.deepEqual(split.children[0].segments.slice(0, 6), [0, 5, 0, 1, 19, 0]);
const shadows = render(div({...marker, boxShadow: "0 1px 4px rgba(10, 20, 30, 0.25), 0 4px 6px blue"}));
assert.deepEqual(
  shadows.children.map((v) => v.op),
  ["shadow", "shadow", "rect"],
);
assert.equal(shadows.children[0].blur, 6);
assert.equal(shadows.children[1].opacity, 0.25);
const flip = (angle) =>
  render(
    div(
      {
        ...marker,
        background: undefined,
        transformStyle: "preserve-3d",
        transform: `perspective(300px) rotateX(${angle}deg)`,
      },
      ...[0, 180].map((deg) =>
        div({
          ...marker,
          position: "absolute",
          inset: 0,
          backfaceVisibility: "hidden",
          transform: `rotateX(${deg}deg)`,
        }),
      ),
    ),
  );
assert.deepEqual(
  flip(0).children.map((v) => v.children.length),
  [1, 0],
);
assert.deepEqual(
  flip(-180).children.map((v) => v.children.length),
  [0, 1],
);
assert.deepEqual(flip(90).children, []);
const plane = flip(120).children[0];
assert.equal(plane.op, "plane");
assert.equal(plane.distance, 300);
assert.deepEqual(
  plane.children.map((v) => v.children.length),
  [0, 1],
);
for (const unsupported of [
  {filter: "brightness(-1)"},
  {clipPath: "url(#unknown)"},
  {clipPath: "circle(-2px)"},
  {transform: "rotateY(5deg)"},
  {transform: "perspective(2px) rotateX(45deg)"},
  {borderRadius: "3px 0 0 2px", overflow: "hidden"},
  {boxShadow: "inset 0 1px 1px red"},
  {maxWidth: 60},
])
  assert.throws(() => render(div({...marker, ...unsupported})), /Unsupported/);
console.log("Passed inline word, clipping, filter, shadow and projected face checks.");

// A positioned child does not define the baseline. The empty inline block
// sits on the baseline and the parent's five-pixel descender remains below it.
const slot = render(
  fill(
    {justifyContent: "center", fontSize: 20, lineHeight: 1},
    div(
      {},
      el(
        "span",
        {style: {display: "inline-block", position: "relative", width: 80, height: "1em"}},
        div({position: "absolute", inset: 0}, "Word"),
      ),
    ),
  ),
);
assert.equal(slot.children[0].matrix[5], (120 - 25) / 2);
assert.equal(slot.children[0].children[0].matrix[5], 0);
assert.throws(
  () => render(div({visibility: "hidden"}, div({...marker, visibility: "visible"}))),
  /inherited visibility/,
);
const zero = render(div({width: 0, height: 0, transform: "rotateX(45deg)"}, div(marker)));
assert.equal(zero.children[0].children[0].op, "rect");
