// Run with node --test scripts/test-react.cjs after npm ci in benchmarks/remotion.
const {test, after} = require("node:test");
const assert = require("node:assert/strict");
const path = require("node:path");
const fs = require("node:fs");

process.env.NODE_ENV = "production";
const repo = path.resolve(__dirname, "..");
const benchmark = path.join(repo, "benchmarks/remotion");
const source = ["react", "audio", "fonts", "measurement", "styles", "projective", "text", "layout", "svg"]
  .map((file) => fs.readFileSync(path.join(repo, "src/remotion", file + ".cjs"), "utf8"))
  .join("\n");
const loadProject = new Function("require", `${source}\nreturn loadProject;`)(require);
const scratch = path.join(repo, "build");
fs.mkdirSync(scratch, {recursive: true});
const root = fs.mkdtempSync(path.join(scratch, "test-react's project "));
after(() => fs.rmSync(root, {recursive: true, force: true}));
fs.symlinkSync(path.join(benchmark, "node_modules"), path.join(root, "node_modules"));
fs.writeFileSync(path.join(root, "package.json"), '{"type":"module"}');
const entry = path.join(root, "index.tsx");
function load(code, options = {}) {
  fs.writeFileSync(entry, code);
  return loadProject({entry, root, ...options});
}

test("the existing registered JSX benchmark runs in full, including all cuts", async () => {
  const [{sample, ...config}] = await loadProject({
    entry: path.join(benchmark, "index.jsx"),
    root: benchmark,
  });
  assert.deepEqual(config, {id: "Cinema", width: 1280, height: 720, fps: 30, frames: 540, fonts: []});
  const fixture = require("../fixtures/cinema.json");
  let frame = 0;
  for (const scene of fixture.scenes) {
    for (let n = 0; n < Math.round(scene.duration * config.fps); ++n) {
      const [outer] = sample(frame++);
      assert.equal(outer.tag, "AbsoluteFill");
      const [svg] = outer.children;
      assert.equal(svg.tag, "svg");
      assert.equal(svg.children[1].children[0].props.fill, scene.layers[0].colour);
    }
  }
  assert.equal(frame, config.frames);
  assert.deepEqual(sample(12), sample(12));
  assert.throws(() => sample(frame), {invalid: true});
});

test("TSX, folders, stills, props, async metadata, hooks, native nodes and escaping", async () => {
  fs.writeFileSync(path.join(root, "clock.ts"), "export const fps: number = 25;");
  const code = `
    import React, {useMemo} from 'react';
    import {registerRoot, Folder, Composition, Still, AbsoluteFill, Img, staticFile,
      Sequence, Freeze, useCurrentFrame, useVideoConfig, getInputProps, interpolate,
      useRemotionEnvironment} from 'remotion';
    import {fps} from './clock';
    const Text = ({title}) => useMemo(() => title, [title]);
    function Stamp({title}) {
      const t = useCurrentFrame();
      const config = useVideoConfig();
      if (!useRemotionEnvironment().isRendering) throw Error('expected render environment');
      return <span style={{opacity:interpolate(t, [0,2], [0,1])}}>
        <Text title={title}/>{t}:{config.durationInFrames}:{config.width}:{config.fps}
      </span>;
    }
    const Clip = props => <AbsoluteFill>
      <Sequence from={2} durationInFrames={3} layout="none"><Stamp {...props}/></Sequence>
      <Freeze frame={4}><Stamp title={getInputProps().title}/></Freeze>
      <Img src={staticFile('folder/a & b.png')}/>
    </AbsoluteFill>;
    function Cover() {return React.createElement("div", null, 123);}
    registerRoot(() => <Folder name="Demos">
      <Composition id="Clip" width={320} height={120} fps={fps} component={Clip}
        defaultProps={{title:'default', frames:6}}
        calculateMetadata={async ({props,defaultProps,isRendering,compositionId,abortSignal}) => {
          if (!isRendering || abortSignal.aborted || compositionId!=='Clip') throw Error('metadata');
          return {width:640, durationInFrames:props.frames, props:{title:defaultProps.title + props.title}};
        }}/>
      <Still id="Cover" component={Cover} width={12} height={24}/>
    </Folder>);
  `;
  const title = "<tf-node>&amp;</tf-node>'\"";
  const [clip, cover] = await load(code, {inputProps: {title}});
  assert.deepEqual([clip.fps, clip.frames, clip.width, clip.height], [25, 6, 640, 120]);
  assert.deepEqual([cover.id, cover.fps, cover.frames], ["Cover", 1, 1]);
  assert.deepEqual(cover.sample(0), [{tag: "div", props: {}, children: ["123"]}]);
  const children = (frame) => clip.sample(frame)[0].children;
  assert.deepEqual(children(3), [
    {tag: "span", props: {style: {opacity: 0.5}}, children: ["default" + title + "1:3:640:25"]},
    {tag: "span", props: {style: {opacity: 2}}, children: [title + "4:6:640:25"]},
    {tag: "img", props: {src: "folder/a & b.png"}, children: []},
  ]);
  assert.equal(children(5).length, 2);
  assert.equal(children(1).length, 2);
  assert.equal(children(2)[0].props.style.opacity, 0);
  assert.deepEqual(
    (await load(code, {composition: "Cover"})).map((c) => c.id),
    ["Cover"],
  );
  await assert.rejects(load(code, {composition: "Missing"}), {invalid: true});
});

const prelude = `
  import React from 'react';
  import {registerRoot, Still, Composition, Sequence, Series, Loop, AbsoluteFill, Img,
    staticFile, useCurrentFrame, Audio} from 'remotion';
  const Label = () => <div>{useCurrentFrame()}</div>;
`;
const project = (expression) =>
  prelude +
  `
  const Clip = () => ${expression};
  registerRoot(() => <Composition id="Test" component={Clip}
    width={100} height={100} durationInFrames={6} fps={30}/>);
`;

test("React context around the registered composition survives metadata and seeking", async () => {
  fs.writeFileSync(
    path.join(root, "Root.tsx"),
    `
    import * as React from "react";
    import * as R from "remotion";
    const Context = React.createContext("missing");
    const Label = React.memo(({title}: {title: string}) => {
      const context = React.useContext(Context);
      const {props, defaultProps, fps, width} = R.useVideoConfig();
      const n = R.useCurrentFrame();
      return <div>{context}/{title}/{props.title}/{defaultProps.title}/{fps}/{width}/{n}</div>;
    });
    export const Root: React.FC = () => (
      <Context.Provider value={R.getInputProps().prefix}>
        <R.Composition id="Title" width={120} height={80} fps={30} durationInFrames={8}
          defaultProps={{title: "base"}}
          calculateMetadata={({props}) => ({fps: 24, props: {title: props.title.toUpperCase()}})}
          component={props => <R.Sequence layout="none" from={2} width={40}><Label {...props}/></R.Sequence>}/>
        <R.Still id="Other" component={() => <div>Other</div>} width={48} height={48}/>
      </Context.Provider>
    );
  `,
  );
  const ts = path.join(root, "index.ts");
  fs.writeFileSync(
    ts,
    'import {registerRoot} from "remotion"; import {Root} from "./Root"; registerRoot(Root);',
  );
  const [title, other] = await loadProject({entry: ts, root, inputProps: {title: "custom", prefix: "ctx"}});
  assert.deepEqual(title.sample(3)[0].children, ["ctx/CUSTOM/CUSTOM/base/24/40/1"]);
  assert.deepEqual(other.sample(0)[0].children, ["Other"]);
  assert.deepEqual(title.sample(0), []);
  assert.deepEqual(title.sample(2)[0].children, ["ctx/CUSTOM/CUSTOM/base/24/40/0"]);
});

test("Series offsets, overlapping sequences, empty frames and random seeks", async () => {
  const [{sample}] = await load(
    project(`
    <Series>
      <Series.Sequence offset={1} durationInFrames={3} style={{opacity: 0.6}}><Label/></Series.Sequence>
      <Series.Sequence offset={-1} durationInFrames={2} layout="none"><Label/></Series.Sequence>
    </Series>`),
  );
  assert.deepEqual(sample(5), []);
  assert.deepEqual(sample(3), [
    {
      tag: "AbsoluteFill",
      props: {style: {flexDirection: "row", opacity: 0.6}},
      children: [{tag: "div", props: {}, children: ["2"]}],
    },
    {tag: "div", props: {}, children: ["0"]},
  ]);
  assert.deepEqual(sample(0), []);
  assert.equal(sample(1)[0].children[0].children[0], "0");
});

const transitions = `
  import {TransitionSeries as Track, linearTiming, useTransitionProgress} from "@remotion/transitions";
  import {fade} from "@remotion/transitions/fade";
  function Scene({name}) {
    const {entering, exiting} = useTransitionProgress();
    return <div>{name}:{useCurrentFrame()}:{entering}:{exiting}</div>;
  }
`;
const series = (transition) => `
  <Sequence layout="none" from={1} durationInFrames={5}>
    <Track>
      <Track.Sequence durationInFrames={3} style={{opacity:0.8}}><Scene name="a"/></Track.Sequence>
      <Track.Transition ${transition} timing={linearTiming({durationInFrames:2})}/>
      <Track.Sequence durationInFrames={4}><Scene name="b"/></Track.Sequence>
    </Track>
  </Sequence>
`;

test("TransitionSeries keeps native sequence layout, fade progress and nested frame clocks", async () => {
  const [{sample}] = await load(transitions + project(series("presentation={fade()}")));
  const scenes = (frame) =>
    sample(frame)[0].children.map(({children: [fade]}) => [
      fade.props.style.opacity,
      fade.children[0].children[0],
    ]);
  assert.deepEqual(sample(0), []);
  assert.deepEqual(sample(3)[0].children[0].props.style, {flexDirection: "row", opacity: 0.8});
  assert.deepEqual(scenes(3), [
    [1, "a:2:1:0.5"],
    [0.5, "b:1:0.5:0"],
  ]);
  assert.deepEqual(scenes(1), [[1, "a:0:1:0"]]);
  assert.deepEqual(scenes(2), [
    [1, "a:1:1:0"],
    [0, "b:0:0:0"],
  ]);
  assert.deepEqual(scenes(4), [[1, "b:2:1:0"]]);
  assert.deepEqual(scenes(5), [[1, "b:3:1:0"]]);
  const [cross] = await load(
    transitions + project(series("presentation={fade({shouldFadeOutExitingScene:true})}")),
  );
  assert.equal(cross.sample(3)[0].children[0].children[0].props.style.opacity, 0.5);
});

test("TransitionSeries uses the installed presentations and rejects DOM-only effects", async () => {
  for (const [props, property, expected] of [
    ["", "transform", "translateX(-50%)"],
    ["presentation={slide({direction:'from-top'})}", "transform", "translateY(-50%)"],
    ["presentation={none({enterStyle:{color:'red'}})}", "color", "red"],
  ]) {
    const [{sample}] = await load(
      transitions +
        `
      import {slide} from "@remotion/transitions/slide";
      import {none} from "@remotion/transitions/none";` +
        project(series(props)),
    );
    const incoming = sample(3)[0].children[1].children[0];
    assert.equal(incoming.tag, "AbsoluteFill");
    assert.equal(incoming.props.style[property], expected);
  }
  const [blur] = await load(transitions + project(series("presentation={fade()} motionBlur={{}}")));
  assert.throws(() => blur.sample(3), /motion blur/);
  const [overlay] = await load(transitions + project("<Track><Track.Overlay durationInFrames={3}/></Track>"));
  assert.throws(() => overlay.sample(0), /overlays/);
});

test("register public font files once per face and allow erased local TypeScript imports", async () => {
  fs.writeFileSync(path.join(root, "face.ts"), "export type Face = string;");
  const [{fonts, sample}] = await load(
    `
    import { Face } from "./face";
    import { loadFont } from "@remotion/fonts";
    const family: Face = "Test Font";
    loadFont({family, url: staticFile("fonts/Test Regular.woff2")});
    loadFont({family, url: staticFile("fonts/Test Regular.woff2"), weight: "400"});
    loadFont({family, url: staticFile("fonts/Test Bold.ttf"), weight: "bold"});
  ` + project("<span style={{fontFamily:family}}>Test</span>"),
  );
  assert.deepEqual(fonts, [
    {family: "Test Font", weight: 400, src: "fonts/Test Regular.woff2"},
    {family: "Test Font", weight: 700, src: "fonts/Test Bold.ttf"},
  ]);
  assert.equal(sample(0)[0].props.style.fontFamily, "Test Font");
});

test("installed Fontsource CSS provides bounded variable weights and relative tracking", async () => {
  // Keep the fake package in a nested project, away from the benchmark's dependencies.
  const dir = path.join(root, "variable");
  const pkg = path.join(dir, "node_modules/@fontsource-variable/demo");
  const entry = path.join(dir, "index.tsx");
  fs.mkdirSync(path.join(pkg, "files"), {recursive: true});
  const face = (style) => path.join(pkg, "files", "demo-latin-opsz-" + style + ".woff2");
  const css = (style) => `/* demo-latin */
    @font-face {
      font-family: 'Demo Variable';
      font-style: ${style};
      font-display: swap;
      font-weight: 200 800;
      src: url(./files/${path.basename(face(style))}) format('woff2-variations');
      unicode-range: U+0000-00FF;
    }`;
  const sheet = path.join(pkg, "opsz.css");
  fs.writeFileSync(sheet, css("normal"));
  fs.writeFileSync(path.join(pkg, "opsz-italic.css"), css("italic"));
  for (const style of ["normal", "italic"]) fs.writeFileSync(face(style), "");
  const run = () => loadProject({entry, root: dir});
  fs.writeFileSync(
    entry,
    'import "@fontsource-variable/demo/opsz-italic.css"; import "@fontsource-variable/demo/opsz.css";' +
      project(
        '<div style={{fontFamily:"Demo Variable", fontSize:40, fontWeight:520, letterSpacing:"-0.025em"}}>A</div>',
      ),
  );
  const [{sample, fonts}] = await run();
  const fontsource = fs.realpathSync(face("normal"));
  assert.deepEqual(fonts, [{family: "Demo Variable", min: 200, max: 800, fontsource, ranges: [[0, 255]]}]);
  const layout = new Function("require", source + "\nreturn layout;")(require);
  const tree = sample(0);
  let measured;
  layout(tree, 100, 100, fonts, ({font}) => {
    measured = font;
    return {};
  });
  assert.deepEqual(measured, {family: "Demo Variable", weight: 520, size: 40, tracking: -1, fontsource});
  tree[0].children = ["Ελλάδα"];
  assert.throws(() => layout(tree, 100, 100, fonts, () => ({})), /outside the Latin subset/);
  tree[0].children = ["A"];
  tree[0].props.style.fontWeight = 810;
  assert.throws(() => layout(tree, 100, 100, fonts, () => ({})), /font weight/);
  for (const invalid of [css("normal") + "body {color: red}", css("normal").replace("./files", "../files")]) {
    fs.writeFileSync(sheet, invalid);
    await assert.rejects(run(), /Fontsource/);
  }
  fs.writeFileSync(sheet, css("normal"));
  fs.unlinkSync(face("normal"));
  fs.symlinkSync(entry, face("normal"));
  await assert.rejects(run(), /Fontsource/);
});

test("unsupported font sources, descriptors, conflicts and late registrations fail explicitly", async () => {
  const prefix = 'import {loadFont} from "@remotion/fonts";';
  const face = '{family:"Test",url:"one.ttf"}';
  for (const descriptor of [
    'url:"https://example.com/test.woff2"',
    'url:"fonts/../other/test.ttf"',
    'url:"/tmp/example.ttf"',
    'url:"file.mp4"',
    'url:"test.ttf",weight:"100 900"',
    'url:"test.ttf",style:"italic"',
    'url:"test.ttf",ascentOverride:"85%"',
  ]) {
    await assert.rejects(
      load(prefix + `loadFont({family:"Test",${descriptor}});` + project("<Label/>")),
      /font/,
    );
  }
  await assert.rejects(
    load(prefix + `loadFont(${face});loadFont({family:"test",url:"two.ttf"});` + project("<Label/>")),
    /Conflicting/,
  );
  const [{sample}] = await load(prefix + project(`(loadFont(${face}), <Label/>)`));
  assert.throws(() => sample(0), /late font/);
});

test("nested AbsoluteFill uses Remotion's duration and preserves the parent clock", async () => {
  const [{sample}] = await load(
    `
    import {useVideoConfig} from "remotion";
    function Clock() {
      const {width, durationInFrames} = useVideoConfig();
      return <span>{useCurrentFrame()}:{durationInFrames}:{width}</span>;
    }
  ` +
      project(`
    <Sequence {...{key: "clock", from: 1, durationInFrames: 3, width: 20}}>
      <Clock/><AbsoluteFill><Clock/></AbsoluteFill>
    </Sequence>`),
  );
  const [outer, inner] = sample(2)[0].children;
  assert.deepEqual(outer.children, ["1:3:20"]);
  assert.deepEqual(inner.children[0].children, ["1:6:20"]);
});

test("JS entries, timed fills, images, nested loops and hidden content", async () => {
  const js = path.join(root, "index.js");
  fs.writeFileSync(
    js,
    project(`
    <AbsoluteFill from={1} durationInFrames={4}>
      <Loop durationInFrames={2} times={2} layout="none"><Label/></Loop>
      <Img from={2} src={staticFile("picture.png")}/>
      <AbsoluteFill hidden><Label/></AbsoluteFill>
    </AbsoluteFill>`),
  );
  const [{sample}] = await loadProject({entry: js, root});
  const label = (n) => ({tag: "div", props: {}, children: [String(n)]});
  assert.deepEqual(sample(0), []);
  assert.deepEqual(sample(2)[0].children, [label(1)]);
  assert.deepEqual(sample(3)[0].children, [
    label(0),
    {tag: "img", props: {src: "picture.png"}, children: []},
  ]);
  assert.deepEqual(sample(5), []);
});

const videoProject = (body) => 'import {OffthreadVideo, Freeze} from "remotion";' + project(body);

test("OffthreadVideo samples local source seconds after nested offsets, freezes and trim", async () => {
  const [{sample}] = await load(
    videoProject(`
    <Sequence from={1} layout="none">
      <OffthreadVideo muted src={staticFile("clips/A B.mp4")} trimBefore={60} trimAfter={65}
        playbackRate={2} style={{width:"100%", height:"100%", objectFit:"cover"}} />
    </Sequence>
  `),
  );
  assert.deepEqual(sample(0), []);
  assert.deepEqual(sample(1), [
    {
      tag: "OffthreadVideo",
      props: {src: "clips/A B.mp4", style: {width: "100%", height: "100%", objectFit: "cover"}, time: 2},
      children: [],
    },
  ]);
  assert.equal(sample(3)[0].props.time, 64 / 30);
  assert.equal(sample(2)[0].props.time, 62 / 30);
  assert.deepEqual(sample(4), []);
  const [frozen] = await load(
    videoProject(`
    <Freeze frame={2}><OffthreadVideo muted src={staticFile("clip.mov")} playbackRate={0.5}/></Freeze>
  `),
  );
  assert.equal(frozen.sample(0)[0].props.time, 1 / 30);
  assert.equal(frozen.sample(5)[0].props.time, 1 / 30);
});

test("OffthreadVideo rejects unmuted media, unsafe files and unsupported props", async () => {
  for (const [props, reason] of [
    ['src="clip.mp4"', /muted/],
    ['muted="false" src="clip.mp4"', /muted/],
    ['muted src="https://example.com/clip.mp4"', /local/],
    ['muted src="clips/../clip.mp4"', /local/],
    ['muted src="/clip.mp4"', /local/],
    ['muted src="clip.webm"', /local/],
    ['muted src="clip.mp4" playbackRate={0}', /playbackRate/],
    ['muted src="clip.mp4" trimBefore={6} trimAfter={6}', /trim/],
    ['muted src="clip.mp4" trimBefore={-1}', /trim/],
    ['muted src="clip.mp4" loop', /loop/],
    ['muted src="clip.mp4" onVideoFrame={() => {}}', /onVideoFrame/],
  ]) {
    const [{sample}] = await load(videoProject(`<OffthreadVideo ${props}/>`));
    assert.throws(() => sample(0), reason);
  }
});

test("reject invalid registration and never silently drop DOM, effects, CSS or media", async () => {
  const still = (id) => `<Still id="${id}" component={Label} width={100} height={100}/>`;
  for (const body of [still("bad id"), still("Foo") + still("Foo")]) {
    await assert.rejects(load(prelude + `registerRoot(() => <>${body}</>);`), {invalid: true});
  }
  fs.writeFileSync(path.join(root, "style.css"), "div { color: red; }");
  await assert.rejects(load('import "./style.css";' + project("<div/>")), /style\.css/);
  await assert.rejects(
    load('import "@remotion/google-fonts";' + project("<div/>")),
    /@remotion\/google-fonts/,
  );
  await assert.rejects(load('import "@remotion/media";' + project("<div/>")), /@remotion\/media/);
  await assert.rejects(load('import "react-dom";' + project("<div/>")), /react-dom/);
  await assert.rejects(load('const fn = () => import("react-dom");' + project("<div/>")), /react-dom/);
  await assert.rejects(load(project("<div>{import.meta.env?.title}</div>")), /import\.meta/);
  for (const [expression, reason] of [
    ['<Audio src="https://example.com/alarm.mp3"/>', /Audio/],
    ['<Audio src="alarm.mp3" loop/>', /Audio property: loop/],
    ['<video src="movie.mp4"/>', /video/],
    ["<Img src={{}}/>", /img/],
    ['<Img src={staticFile("a.png")}><Label/></Img>', /img/],
    ['<Img src={staticFile("a.png")} effects={[{}]}/>', /effects/],
    ['<div dangerouslySetInnerHTML={{__html:"X"}}/>', /DOM/],
    ['<div className="hero"/>', /DOM/],
    ["<Sequence cropLeft={20}><Label/></Sequence>", /cropLeft/],
    ["(React.useEffect(() => {}), <div/>)", /useEffect/],
    ["(React.useInsertionEffect(() => {}), <div/>)", /useInsertionEffect/],
    ["(React.useLayoutEffect(() => {}), <div/>)", /useLayoutEffect/],
    ['typeof window === "undefined" ? null : <Label/>', /window/],
    ['typeof self === "undefined" ? null : <Label/>', /self/],
    ["document.title", /document/],
  ]) {
    await assert.rejects(async () => (await load(project(expression)))[0].sample(0), reason);
  }
});

test("nested Audio and Html5Audio retain sequence offsets, source trims and frame-local gain", async () => {
  const code =
    'import {Html5Audio} from "remotion";' +
    project(`<Sequence from={1}>
      <Audio src={staticFile("note.wav")} startFrom={20} endAt={22} volume={f => f / 4}/>
      <Sequence from={1}>
        <Html5Audio src={staticFile("bed.mp3")} trimBefore={3} playbackRate={1.5} volume={0.8}/>
      </Sequence>
    </Sequence>`);
  const [{sample}] = await load(code, {render: true});
  const events = (frame) => {
    sample(frame);
    return sample.audio.end();
  };
  assert.equal(events(0), null);
  assert.deepEqual(events(2), [
    {src: "note.wav", source: 21, volume: 0.25, rate: 1, preservePitch: true},
    {src: "bed.mp3", source: 3, volume: 0.8, rate: 1.5, preservePitch: true},
  ]);
  assert.equal(events(3).length, 1);
  assert.equal(events(4)[0].source, 6);
  assert.equal(events(1)[0].source, 20);
  for (const options of [{batch: true}, {externalAudio: true}]) {
    const [item] = await load(code, {render: true, ...options});
    assert.throws(() => item.sample(2), /Embedded Audio/);
  }
});

test("a shared registration may import 3D modules without drawing a WebGL film", async () => {
  const dir = path.join(root, "shared");
  for (const [name, code] of [
    ["three", "exports.WebGLRenderer = class {};"],
    ["@remotion/noise", "exports.noise2D = (seed, x, y) => x - y;"],
  ]) {
    const pkg = path.join(dir, "node_modules", name);
    fs.mkdirSync(pkg, {recursive: true});
    fs.writeFileSync(path.join(pkg, "index.js"), code);
  }
  const entry = path.join(dir, "index.tsx");
  fs.writeFileSync(
    entry,
    prelude +
      `
    import * as Three from 'three';
    import {noise2D} from '@remotion/noise';
    const Flat = () => <div>{noise2D('seed', 3, 1)}</div>;
    const WebGL = () => <div>{typeof Three.WebGLRenderer}</div>;
    registerRoot(() => <>
      <Still id="Flat" component={Flat} width={100} height={100}/>
      <Still id="WebGL" component={WebGL} width={100} height={100}/>
    </>);
  `,
  );
  const [flat, webgl] = await loadProject({entry, root: dir});
  assert.deepEqual(flat.sample(0)[0].children, ["2"]);
  assert.throws(() => webgl.sample(0), /Unsupported three API: WebGLRenderer/);
});
