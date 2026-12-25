// Only accept the generated Fontsource face declarations. This is deliberately
// narrower than a CSS loader. Resolve the package through the project so pnpm
// installations work too, and never follow a stylesheet URL outside its files.
function fontsourceModule(name, project, fonts) {
  const fs = require("node:fs");
  const path = require("node:path");
  const unsupported = () => {
    throw new TideframeError("Unsupported local Fontsource stylesheet: " + name);
  };
  const spec = /^@fontsource-variable\/([a-z0-9-]+)(?:\/(index|(?:wght|opsz)(?:-italic)?)\.css)?$/.exec(name);
  if (!spec) unsupported();
  const [, slug, sheet = "index"] = spec;
  const axis = sheet.startsWith("opsz") ? "opsz" : "wght";
  const style = sheet.endsWith("-italic") ? "italic" : "normal";
  let file, css;
  try {
    file = fs.realpathSync(project.resolve(name));
    if (!file.endsWith("/node_modules/@fontsource-variable/" + slug + "/" + sheet + ".css")) unsupported();
    css = fs.readFileSync(file, "utf8");
  } catch {
    unsupported();
  }
  let latin;
  const rest = css.replace(/\/\*[\s\S]*?\*\//g, "").replace(/@font-face\s*\{([^{}]*)\}/g, (_, body) => {
    const fields = body
      .split(";")
      .map((s) => s.trim())
      .filter(Boolean);
    const family = /^font-family: '([A-Za-z0-9 -]+)'$/.exec(fields[0]);
    const weights = /^font-weight: (\d+) (\d+)$/.exec(fields[3]);
    const src = /^src: url\(\.\/files\/([a-z0-9-]+\.woff2)\) format\('woff2-variations'\)$/.exec(fields[4]);
    if (
      fields.length !== 6 ||
      !family ||
      fields[1] !== "font-style: " + style ||
      fields[2] !== "font-display: swap" ||
      !weights ||
      !src ||
      !/^unicode-range: U\+[0-9A-FU+?, -]+$/i.test(fields[5])
    )
      unsupported();
    if (src[1] === [slug, "latin", axis, style].join("-") + ".woff2") {
      const min = Number(weights[1]),
        max = Number(weights[2]);
      if (latin || min < 1 || min > max || max > 1000) unsupported();
      const fontsource = path.join(path.dirname(file), "files", src[1]);
      try {
        if (fs.realpathSync(fontsource) !== fontsource || !fs.statSync(fontsource).isFile()) unsupported();
      } catch {
        unsupported();
      }
      // A family may supply Greek, Cyrillic and Latin as separate files.
      // Never let a missing subset turn into a silent system-font fallback.
      const ranges = fields[5]
        .slice("unicode-range: ".length)
        .split(",")
        .map((range) => {
          const m = /^U\+([0-9a-f]{1,6})(?:-([0-9a-f]{1,6}))?$/i.exec(range.trim());
          if (!m) unsupported();
          const lo = parseInt(m[1], 16),
            hi = parseInt(m[2] ?? m[1], 16);
          if (lo > hi || hi > 0x10ffff) unsupported();
          return [lo, hi];
        });
      latin = {family: family[1], min, max, fontsource, ranges};
    }
    return "";
  });
  if (!latin || rest.trim()) unsupported();
  // An italic companion import must never supply the default upright face.
  if (style === "normal") {
    const registered = fonts.find((f) => f.family.toLowerCase() === latin.family.toLowerCase());
    if (registered && registered.fontsource !== latin.fontsource) unsupported();
    if (!registered) fonts.push(latin);
  }
  return Object.freeze({});
}
