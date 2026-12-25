// Test exactly the embedded helper against the benchmark's installed dependencies.
const {test, after, beforeEach} = require("node:test");
const assert = require("node:assert/strict");
const path = require("node:path");
const fs = require("node:fs");

const repo = path.resolve(__dirname, "..");
const source = ["react", "config"]
  .map((name) => fs.readFileSync(path.join(repo, "src/remotion", name + ".cjs"), "utf8"))
  .join("\n");
const helper = new Function("require", source + "\nreturn projectPublicDir;");
const projectPublicDir = helper(require);
const scratch = path.join(repo, "build");
fs.mkdirSync(scratch, {recursive: true});
const root = fs.mkdtempSync(path.join(scratch, "test config "));
after(() => fs.rmSync(root, {recursive: true, force: true}));
const js = path.join(root, "remotion.config.js");
const ts = path.join(root, "remotion.config.ts");
const load = () => projectPublicDir({root});
const head = "import {Config} from '@remotion/cli/config';\n";
fs.symlinkSync(path.join(repo, "benchmarks/remotion/node_modules"), path.join(root, "node_modules"));
beforeEach(() => {
  fs.rmSync(ts, {force: true});
  fs.rmSync(js, {force: true});
});

test("projects without config need no CLI, parser or public directory", async () => {
  const withoutDeps = helper((name) =>
    name === "node:module"
      ? {
          createRequire() {
            throw Error("not installed");
          },
        }
      : require(name),
  );
  assert.equal(await withoutDeps({root}), path.join(root, "public"));
  fs.writeFileSync(js, head + 'Config.setPublicDir("files");');
  await assert.rejects(withoutDeps({root}), /requires @babel\/parser/);
});

test("read a config with a standalone parser or a nested copy without executing the CLI", async () => {
  const standalone = fs.mkdtempSync(path.join(scratch, "native config "));
  after(() => fs.rmSync(standalone, {recursive: true, force: true}));
  const modules = path.join(standalone, "node_modules");
  const babel = path.join(modules, "@babel");
  fs.mkdirSync(babel, {recursive: true});
  const {createRequire} = require("node:module");
  const installed = createRequire(path.join(repo, "benchmarks/remotion/package.json"));
  const fromCLI = createRequire(installed.resolve("@remotion/cli/config"));
  const parser = path.dirname(fromCLI.resolve("@babel/parser/package.json"));
  fs.symlinkSync(parser, path.join(babel, "parser"));
  fs.writeFileSync(path.join(standalone, "remotion.config.ts"), head + 'Config.setPublicDir("images");');
  const expected = path.join(standalone, "images");
  assert.equal(await projectPublicDir({root: standalone}), expected);
  const cli = path.join(modules, "@remotion", "cli");
  fs.mkdirSync(path.join(cli, "node_modules"), {recursive: true});
  fs.writeFileSync(path.join(cli, "config.js"), 'throw Error("CLI executed");');
  fs.renameSync(babel, path.join(cli, "node_modules", "@babel"));
  assert.equal(await projectPublicDir({root: standalone}), expected);
});

test("prefer TypeScript, use the final setter relative to the project, and ignore comments", async () => {
  fs.writeFileSync(js, head + 'Config.setPublicDir("files");');
  fs.writeFileSync(
    ts,
    `
    import {Config as C} from '@remotion/cli/config';
    const directory: string = "../shared assets" as const;
    C.setPublicDir("discarded");
    C.setVideoImageFormat("jpeg");
    C.setJpegQuality(90);
    C.setRspack(true);
    C.overrideWidth(100);
    C.overrideHeight(100);
    C.overrideDuration(5);
    C.overrideFps(24);
    C.setPublicDir(directory);
    // C.setPublicDir("wrong");
  `,
  );
  assert.equal(await load(), path.resolve(root, "../shared assets"));
  fs.unlinkSync(ts);
  assert.equal(await load(), path.join(root, "files"));
});

test("CommonJS, absolute paths, static templates and the default directory", async () => {
  const other = path.resolve(scratch, "assets");
  fs.writeFileSync(
    js,
    'const {Config: C} = require("@remotion/cli/config"); C.setPublicDir(' + JSON.stringify(other) + ");",
  );
  assert.equal(await load(), other);
  fs.writeFileSync(js, head + "Config.setPublicDir(`static assets`);");
  assert.equal(await load(), path.join(root, "static assets"));
  for (const reset of ["null", '""']) {
    fs.writeFileSync(js, head + 'Config.setPublicDir("override"); Config.setPublicDir(' + reset + ");");
    assert.equal(await load(), path.join(root, "public"));
  }
});

test("dynamic and ambiguous configs never execute or silently fall through to public", async () => {
  const sentinel = path.join(root, "side-effect");
  for (const stmt of [
    "Config.setPublicDir(process.env.SECRET);",
    "Config.setPublicDir(`assets/${process.env.SECRET}`);",
    'if (true) Config.setPublicDir("a");',
    'Config["setPublicDir"]("a");',
    "Config.setPublicDir(42);",
    'Config.setPublicDir("a\\0b");',
    "Config.setPublicDir();",
    'Config.setJpegQuality(Config.setPublicDir("a"));',
    'import "./extra";',
    'const {setPublicDir} = Config; setPublicDir("a");',
    'require("node:fs").writeFileSync(' + JSON.stringify(sentinel) + ', "x");',
  ]) {
    fs.writeFileSync(js, head + stmt);
    await assert.rejects(load(), /^Error: Unsupported dynamic Remotion config/);
  }
  assert.equal(fs.existsSync(sentinel), false);
  fs.writeFileSync(js, head + "Config.setPublicDir('PRIVATE");
  await assert.rejects(load(), {message: "Could not parse the Remotion config"});
});
