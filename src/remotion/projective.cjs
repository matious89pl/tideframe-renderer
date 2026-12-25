// A flat card can carry coplanar front and back faces. A half turn of a
// face is a local Y reflection. Cull against the combined rotation before
// flattening, then project the painted card once, including its lettering.
function projectiveGroup(s, parent, w, h, op, {transform, multiply, check, px, scalar}) {
  if (s.transformStyle == null && s.backfaceVisibility == null && !/rotateX\(/i.test(s.transform ?? "")) {
    op.matrix = multiply(op.matrix, transform(s, w, h));
    return op;
  }
  const preserve = s.transformStyle === "preserve-3d";
  const inherited = parent.transformStyle === "preserve-3d";
  check(s.transformStyle == null || preserve || s.transformStyle === "flat", "transform-style");
  check(
    s.backfaceVisibility == null || ["hidden", "visible"].includes(s.backfaceVisibility),
    "backface visibility",
  );
  function rotation(style) {
    const text = String(style.transform ?? "").trim();
    if (!/rotateX\(/i.test(text)) return null;
    const m = /^(?:perspective\(\s*([^\s()]+)\s*\)\s*)?rotateX\(\s*([-+\d.e]+)(deg|rad|turn)\s*\)$/i.exec(
      text,
    );
    check(
      m &&
        ![style.translate, style.rotate, style.scale].some((v) => v != null && v !== "none") &&
        /^(?:center|50%)(?:\s+(?:center|50%))?$/.test(String(style.transformOrigin ?? "center").trim()),
      "centred X rotation",
    );
    const distance = m[1] == null ? null : px(m[1]);
    check(distance == null || distance >= 1, "perspective distance");
    const angle = scalar(m[2]) * {deg: Math.PI / 180, rad: 1, turn: 2 * Math.PI}[m[3].toLowerCase()];
    return {angle, distance};
  }
  const tilt = rotation(s);
  if (preserve) {
    check(
      !inherited &&
        op.opacity === 1 &&
        !op.fade &&
        !op.clip &&
        s.overflow !== "hidden" &&
        (!s.filter || s.filter === "none"),
      "non-flat 3D group",
    );
  }
  if (inherited && tilt) {
    check(!tilt.distance && Math.abs(Math.sin(tilt.angle)) < 1e-9, "non-coplanar 3D face");
  }
  if (s.backfaceVisibility === "hidden") {
    const outer = inherited ? (rotation(parent)?.angle ?? 0) : 0;
    if (Math.cos(outer + (tilt?.angle ?? 0)) <= 0) return {...op, children: []};
  }
  if (!tilt) {
    op.matrix = multiply(op.matrix, transform(s, w, h));
    return op;
  }
  const {angle, distance} = tilt;
  const cos = Math.cos(angle);
  if (Math.abs(cos) < 1e-9) return {...op, children: []};
  // No raster pass at either resting angle, or for orthographic rotation.
  if (!distance || Math.abs(Math.sin(angle)) < 1e-9) {
    op.matrix = multiply(op.matrix, [1, 0, 0, cos, 0, (h * (1 - cos)) / 2]);
    return op;
  }
  check(w <= 2048 && h <= 2048 && Math.abs(Math.sin(angle)) * h <= 1.5 * distance, "perspective bounds");
  const children = op.clip || op.fade ? [{...op, matrix: [1, 0, 0, 1, 0, 0], opacity: 1}] : op.children;
  return {
    op: "group",
    matrix: op.matrix,
    opacity: op.opacity,
    children: [{op: "plane", size: [w, h], angle, distance, children}],
  };
}
