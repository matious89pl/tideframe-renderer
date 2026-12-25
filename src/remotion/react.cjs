// Run only trusted source projects. The import list defines what we can draw,
// not a sandbox. Nothing is installed and the bundle never leaves memory.
class TideframeError extends Error {}

async function loadProject(request) {
  const {entry, root, inputProps = {}, composition} = request;
  const path = require("node:path");
  const project = require("node:module").createRequire(path.join(root, "package.json"));
  const React = project("react");
  const {renderToStaticMarkup} = project("react-dom/server");
  const remotion = project("remotion");
  // pnpm can keep the bundler's esbuild in a nested dependency tree.
  const esbuild = (() => {
    try {
      return project("esbuild");
    } catch (error) {
      if (error.code !== "MODULE_NOT_FOUND") throw error;
      const cli = require("node:module").createRequire(project.resolve("@remotion/cli"));
      const bundler = require("node:module").createRequire(cli.resolve("@remotion/bundler"));
      return bundler("esbuild");
    }
  })();
  const h = React.createElement;
  const I = remotion.Internals;
  // Use the project's own clock, sequence offsets, metadata and hooks. The
  // provider contract is internal to Remotion, so fail closed on incompatible versions.
  const providers = [
    "TimelineContext",
    "AbsoluteTimeContext",
    "CompositionManager",
    "RemotionEnvironmentContext",
  ];
  if (
    !/^4\./.test(remotion.VERSION) ||
    !I?.VideoProvider ||
    !I.resolveVideoConfig ||
    !I.isCompositionIdValid ||
    !I.CanUseRemotionHooks?.Provider ||
    providers.some((name) => !I[name]?.Provider)
  ) {
    throw new TideframeError(`Unsupported Remotion runtime ${remotion.VERSION}`);
  }
  const environment = Object.freeze({
    isRendering: true,
    isPlayer: false,
    isStudio: false,
    isReadOnlyStudio: false,
    isClientSideRendering: false,
  });
  function invalid(message) {
    throw Object.assign(new TideframeError(message), {invalid: true});
  }
  function checkProps(value, name) {
    if (!value || typeof value !== "object" || Array.isArray(value)) {
      invalid(`${name} must be an object`);
    }
  }
  checkProps(inputProps, "inputProps");

  let Root;
  let current;
  const registrations = new Map();
  function registerRoot(component) {
    if (Root || !component) invalid("Expected one registerRoot() call");
    Root = component;
  }
  function Composition(props) {
    if (React.useContext(I.CanUseRemotionHooks)) invalid("Nested <Composition> is invalid");
    const {id, component} = props;
    // Mount the selected component here, inside the registered React tree,
    // so it inherits the same providers as a Remotion portal.
    if (current) {
      if (id !== current.config.id) return null;
      if (current.rendered) invalid(`Duplicate composition ID: ${id}`);
      current.rendered = true;
      return h(I.CanUseRemotionHooks.Provider, {value: true}, h(component, current.config.props));
    }
    if (typeof id !== "string" || !I.isCompositionIdValid(id)) {
      invalid(`Invalid composition ID ${JSON.stringify(id)}`);
    }
    if (registrations.has(id)) invalid(`Duplicate composition ID: ${id}`);
    if ((!component && !props.lazyComponent) || props.children != null) {
      invalid(`${id} needs a component and no children`);
    }
    const defaultProps = props.defaultProps ?? {};
    checkProps(defaultProps, "defaultProps");
    registrations.set(id, {...props, defaultProps});
    return null;
  }

  // Keep raw props out of HTML so numbers, style objects, SVG attribute names
  // and asset paths survive intact. React only writes nested markers and escaped
  // text, including strings returned by components, fragments and arrays.
  const tags = new Map();
  function host(tag) {
    if (!tags.has(tag)) {
      tags.set(tag, ({children, ...props}) => {
        if (!React.useContext(I.CanUseRemotionHooks))
          throw new TideframeError(`Unexpected <${tag}> outside a composition`);
        if (props.effects != null) throw new TideframeError(`Unsupported effects on <${tag}>`);
        if (tag === "img" && (typeof props.src !== "string" || !props.src || children != null)) {
          throw new TideframeError("<img> needs a source path and no children");
        }
        if (
          ["audio", "video", "iframe", "canvas", "style", "script"].includes(tag) ||
          props.dangerouslySetInnerHTML != null ||
          props.className ||
          props.ref != null
        ) {
          throw new TideframeError(`Unsupported element or DOM properties on <${tag}>`);
        }
        const n = current.nodes.push({tag, props, children: []}) - 1;
        return h("tf-node", {n}, children);
      });
    }
    return tags.get(tag);
  }
  function sampleTree(element, config) {
    const nodes = [];
    current = {nodes, config, rendered: false};
    try {
      const markup = renderToStaticMarkup(element);
      if (!current.rendered) throw new TideframeError(`Composition ${config.id} disappeared while rendering`);
      const stack = [[]];
      const entities = {"&amp;": "&", "&quot;": '"', "&#x27;": "'", "&lt;": "<", "&gt;": ">"};
      for (const token of markup.match(/<[^>]*>|[^<]+/g) ?? []) {
        if (token === "</tf-node>" && stack.length > 1) {
          stack.pop();
        } else if (token.startsWith("<")) {
          const match = /^<tf-node n="(\d+)">$/.exec(token);
          if (!match || !nodes[match[1]]) throw new TideframeError("Unexpected DOM output from React");
          const node = nodes[match[1]];
          stack.at(-1).push(node);
          stack.push(node.children);
        } else {
          stack.at(-1).push(token.replace(/&(?:amp|quot|#x27|lt|gt);/g, (key) => entities[key]));
        }
      }
      if (stack.length !== 1) throw new TideframeError("Incomplete React output");
      return stack[0];
    } finally {
      current = null;
    }
  }

  // Timed components share the same Remotion clock. Keep visual attributes
  // on the native node and route timing props through a layout-free Sequence.
  const timedProps = [
    "name",
    "from",
    "durationInFrames",
    "showInTimeline",
    "hidden",
    "trimBefore",
    "playbackRate",
    "freeze",
    "loop",
  ];
  function timedHost(tag) {
    const Tag = host(tag);
    return (props) => {
      const timing = {},
        attrs = {};
      for (const [key, value] of Object.entries(props)) {
        if (timedProps.includes(key)) timing[key] = value;
        else attrs[key] = value;
      }
      // Even an untimed AbsoluteFill establishes a fresh duration context.
      return h(remotion.Sequence, {...timing, layout: "none"}, h(Tag, attrs));
    };
  }
  function publicFile(src) {
    return (
      typeof src === "string" &&
      !/[:?#\\\x00-\x1f]/.test(src) &&
      src.split("/").every((part) => !["", ".", ".."].includes(part))
    );
  }
  function VideoFrame({src, style, trimBefore}) {
    const frame = remotion.useCurrentFrame();
    const {fps} = remotion.useVideoConfig();
    const time = (trimBefore + frame) / fps;
    if (!Number.isFinite(time) || time < 0) throw new TideframeError("Invalid OffthreadVideo time");
    return h(host("OffthreadVideo"), {src, style, time});
  }
  function OffthreadVideo({src, style, muted, trimBefore = 0, trimAfter, playbackRate = 1, ...other}) {
    if (muted !== true) throw new TideframeError("Native OffthreadVideo requires muted audio");
    if (!publicFile(src) || !/\.(mp4|mov)$/i.test(src))
      throw new TideframeError("OffthreadVideo requires a local MP4 or MOV via staticFile()");
    const extra = Object.keys(other).find((name) => !["name", "showInTimeline"].includes(name));
    if (extra) throw new TideframeError("Unsupported OffthreadVideo property: " + extra);
    if (
      !Number.isSafeInteger(trimBefore) ||
      trimBefore < 0 ||
      (trimAfter !== undefined && (!Number.isSafeInteger(trimAfter) || trimAfter <= trimBefore)) ||
      !Number.isFinite(playbackRate) ||
      playbackRate <= 0
    )
      throw new TideframeError("Invalid OffthreadVideo trim or playbackRate");
    // The local sequence clock applies inherited offsets, freezes and rates.
    // A source trim is in composition frames and must not scale with playback.
    const durationInFrames = trimAfter === undefined ? undefined : trimAfter - trimBefore;
    return h(
      remotion.Sequence,
      {layout: "none", durationInFrames, playbackRate},
      h(VideoFrame, {src, style, trimBefore}),
    );
  }
  function sequence(type, props) {
    const {layout = type === remotion.Series ? "none" : "absolute-fill", style, children, ...timing} = props;
    const permitted = [...timedProps, "height", "width"];
    if (type === remotion.Series.Sequence) permitted.push("offset");
    if (type === remotion.Loop) permitted.push("times");
    const internal = type === I.SequenceWithoutSchema || type === I.TrackWithoutSchema;
    for (const key of Object.keys(timing)) {
      if (internal && (key.startsWith("_remotionInternal") || timing[key] == null)) continue;
      if (!permitted.includes(key)) throw new TideframeError(`Unsupported sequence property: ${key}`);
    }
    if (layout === "none" && style === undefined) return props;
    if (layout !== "absolute-fill")
      throw new TideframeError("Expected absolute-fill or unstyled layout=none");
    // A Sequence uses a flex row, unlike a regular AbsoluteFill's column.
    const wrapper = {flexDirection: "row"};
    if (timing.width != null) wrapper.width = timing.width;
    if (timing.height != null) wrapper.height = timing.height;
    return {
      ...timing,
      layout: "none",
      children: h(host("AbsoluteFill"), {style: {...wrapper, ...style}}, children),
    };
  }
  let TransitionSeries;
  function jsx(type, attrs = {}, key) {
    if (type === "OffthreadVideo") throw new TideframeError("Use OffthreadVideo from Remotion");
    if (typeof type === "string") {
      if (attrs.ref != null) attrs = measurement.host(type, attrs);
      type = host(type);
    }
    if (attrs.ref != null) throw new TideframeError("React refs need a DOM");
    if (Object.hasOwn(attrs, "key")) ({key, ...attrs} = attrs);
    if (
      type === remotion.Sequence ||
      type === remotion.Series ||
      type === remotion.Series.Sequence ||
      type === remotion.Loop
    ) {
      attrs = sequence(type, attrs);
    } else if (TransitionSeries && type === TransitionSeries.Transition && attrs.motionBlur) {
      throw new TideframeError("Transition motion blur needs a browser");
    } else if (TransitionSeries && type === TransitionSeries.Overlay) {
      throw new TideframeError("Transition overlays need a DOM");
    }
    return h(type, key === undefined ? attrs : {...attrs, key});
  }
  function createElement(type, props, ...children) {
    const {key, ...attrs} = props ?? {};
    if (children.length) attrs.children = children.length === 1 ? children[0] : children;
    return jsx(type, attrs, key);
  }

  // SSR silently skips effects. Make unavailable APIs explicit errors
  // instead of exporting partially rendered frames.
  function api(name, original, allowed, replacements) {
    const output = {...replacements};
    for (const key of Object.keys(original)) {
      if (Object.hasOwn(output, key)) continue;
      if (allowed.includes(key)) output[key] = original[key];
      else
        Object.defineProperty(output, key, {
          get() {
            throw new TideframeError(`Unsupported ${name} API: ${key}`);
          },
        });
    }
    return output;
  }
  const fonts = [];
  const measurement = createMeasurement(React, fonts);
  const audio = createAudio({React, remotion, publicFile, request});
  const modules = new Map([
    [
      "react",
      api(
        "React",
        React,
        [
          "Fragment",
          "Children",
          "isValidElement",
          "memo",
          "createContext",
          "useContext",
          "useMemo",
          "useCallback",
          "useState",
          "useReducer",
          "useRef",
          "useId",
          "version",
        ],
        {createElement, ...measurement.react},
      ),
    ],
    ["react/jsx-runtime", {jsx, jsxs: jsx, Fragment: React.Fragment}],
    [
      "remotion",
      api(
        "Remotion",
        remotion,
        [
          "Folder",
          "Series",
          "Sequence",
          "Freeze",
          "Loop",
          "useCurrentFrame",
          "useVideoConfig",
          "useRemotionEnvironment",
          "interpolate",
          "interpolateColors",
          "spring",
          "measureSpring",
          "Easing",
          "random",
          "VERSION",
        ],
        {
          registerRoot,
          Composition,
          AbsoluteFill: timedHost("AbsoluteFill"),
          Img: timedHost("img"),
          OffthreadVideo,
          Audio: audio.Audio,
          Html5Audio: audio.Audio,
          ...measurement.remotion,
          Still: (props) => h(Composition, {...props, fps: 1, durationInFrames: 1}),
          getInputProps: () => structuredClone(inputProps),
          getRemotionEnvironment: () => environment,
          staticFile: (file) => decodeURIComponent(remotion.staticFile(file).slice(1)),
        },
      ),
    ],
  ]);
  // Run the installed transition code with its own timing and hooks. Route
  // only the DOM-producing components through the native host. TransitionSeries
  // identifies its children by type and puts the sequence box outside the fade.
  async function transitionModule(name) {
    if (!I.SequenceWithoutSchema || !I.TrackWithoutSchema) {
      throw new TideframeError("Unsupported Remotion transition runtime");
    }
    const entry = project.resolve(name);
    const fromPackage = require("node:module").createRequire(entry);
    const {outputFiles} = await esbuild.build({
      entryPoints: [entry],
      bundle: true,
      write: false,
      platform: "node",
      format: "cjs",
      packages: "external",
      logLevel: "silent",
    });
    if (outputFiles.length !== 1) throw new TideframeError("Unsupported transition bundle");
    const wrap = (type) => (props) => h(type, sequence(type, props));
    const runtime = {
      ...remotion,
      AbsoluteFill: modules.get("remotion").AbsoluteFill,
      Internals: {
        ...I,
        SequenceWithoutSchema: wrap(I.SequenceWithoutSchema),
        TrackWithoutSchema: wrap(I.TrackWithoutSchema),
      },
    };
    const module = {exports: {}};
    new Function("require", "module", "exports", outputFiles[0].text)(
      (name) => (name === "remotion" ? runtime : fromPackage(name)),
      module,
      module.exports,
    );
    return module.exports;
  }
  // Registration is synchronous. The renderer loads the files before drawing.
  // Registrations first encountered in a frame would miss the metadata record.
  function loadFont({family, url, weight = 400, style = "normal", ...options}) {
    if (
      typeof family !== "string" ||
      !family.trim() ||
      /[,\x00-\x1f]/.test(family) ||
      !publicFile(url) ||
      !/\.(?:woff2?|[ot]tf)$/i.test(url)
    )
      throw new TideframeError("Expected a local font family and public font file");
    if (style !== "normal" || Object.keys(options).some((key) => !["format", "display"].includes(key))) {
      throw new TideframeError("Unsupported local font descriptor");
    }
    if (weight === "normal") weight = 400;
    if (weight === "bold") weight = 700;
    if (typeof weight === "string" && /^\d{1,4}$/.test(weight)) weight = Number(weight);
    if (!Number.isInteger(weight) || weight < 1 || weight > 1000)
      throw new TideframeError("Unsupported local font weight");
    family = family.trim();
    const match = fonts.find(
      (font) => font.family.toLowerCase() === family.toLowerCase() && font.weight === weight,
    );
    if (!match && !Object.isFrozen(fonts)) fonts.push({family, weight, src: url});
    else if (match?.src !== url) throw new TideframeError("Conflicting or late font registration");
    return Promise.resolve();
  }
  async function prepare(name) {
    if (name === "@remotion/transitions") {
      const transitions = await transitionModule(name);
      TransitionSeries = transitions.TransitionSeries;
      modules.set(
        name,
        api(
          name,
          transitions,
          ["TransitionSeries", "linearTiming", "springTiming", "useTransitionProgress"],
          {},
        ),
      );
    } else if (/^@remotion\/transitions\/(fade|none|slide)$/.test(name)) {
      modules.set(name, await transitionModule(name));
    } else if (name === "@remotion/fonts") {
      modules.set(name, api(name, project(name), [], {loadFont}));
    } else if (name.startsWith("@fontsource-variable/")) {
      modules.set(name, fontsourceModule(name, project, fonts));
    } else if (name === "@remotion/noise" || name === "simple-icons") {
      modules.set(name, project(name));
    } else if (
      name === "lucide-react" ||
      name === "three" ||
      /^three\/examples\/jsm\/(?:environments|geometries)\/[A-Za-z0-9]+\.js$/.test(name)
    ) {
      // A shared entry may also register WebGL / DOM-only films. Preserve
      // package resolution and namespace keys, but fail on use of any export.
      modules.set(name, api(name, project(name), [], {}));
    }
    load(name);
  }
  function load(name) {
    if (!modules.has(name)) throw new TideframeError(`Unsupported project import: ${name}`);
    return modules.get(name);
  }
  // A browser-specific branch (even a typeof check) could otherwise return a
  // different tree or an empty frame on Node. Let the browser handle it.
  const define = {"process.env.NODE_ENV": '"production"'};
  const browser = Object.defineProperties({}, Object.getOwnPropertyDescriptors(measurement.browser));
  for (const name of [
    "globalThis",
    "window",
    "self",
    "document",
    "getComputedStyle",
    "navigator",
    "location",
    "localStorage",
    "Image",
    "Audio",
    "requestAnimationFrame",
    "matchMedia",
    "fetch",
    "process",
  ]) {
    define[name] = `_tfBrowser.${name}`;
    if (Object.hasOwn(browser, name)) continue;
    Object.defineProperty(browser, name, {
      get() {
        throw new TideframeError(`Browser global ${name} needs Remotion`);
      },
    });
  }
  const bundle = await esbuild.build({
    absWorkingDir: root,
    entryPoints: [entry],
    bundle: true,
    write: false,
    format: "cjs",
    platform: "node",
    packages: "external",
    jsx: "automatic",
    loader: {".js": "jsx", ".mjs": "jsx", ".cjs": "jsx"},
    supported: {"dynamic-import": false},
    logLevel: "silent",
    metafile: true,
    define,
  });
  if (bundle.warnings.some((warning) => warning.id === "empty-import-meta")) {
    throw new TideframeError("import.meta needs the project's browser bundler");
  }
  const imports = new Set();
  for (const [file, input] of Object.entries(bundle.metafile.inputs)) {
    if (!/\.(?:[cm]?[jt]sx?|json)$/i.test(file)) throw new TideframeError(`Unsupported import: ${file}`);
    for (const imported of input.imports) {
      // esbuild can mark erased TS type references as external in its input
      // graph. Relative runtime imports are bundled or handled by load().
      if (imported.external && !/^\.{1,2}\//.test(imported.path)) imports.add(imported.path);
    }
  }
  if (bundle.outputFiles.length !== 1) throw new TideframeError("Expected one JavaScript bundle");
  await Promise.all([...imports].map(prepare));
  const run = new Function(
    "require",
    "module",
    "exports",
    "console",
    "_tfBrowser",
    bundle.outputFiles[0].text,
  );
  const module = {exports: {}};
  const silent = () => {};
  run(
    load,
    module,
    module.exports,
    {log: silent, warn: silent, info: silent, error: silent, debug: silent},
    browser,
  );
  if (!Root) throw new TideframeError("No Remotion registerRoot() call in entry");
  const registration = h(I.RemotionEnvironmentContext.Provider, {value: environment}, h(Root));
  if (renderToStaticMarkup(registration).trim()) throw new TideframeError("Unexpected root content");
  if (composition != null && !registrations.has(composition)) {
    invalid(`Unknown composition ${composition}. Available: ${[...registrations.keys()].join(", ")}`);
  }
  if (registrations.size === 0) invalid("No compositions registered");

  const result = [];
  for (const item of registrations.values()) {
    if (composition != null && composition !== item.id) continue;
    if (item.lazyComponent || item.schema)
      throw new TideframeError("Lazy compositions and schemas need Remotion");
    const {id, defaultProps, calculateMetadata} = item;
    const config = await I.resolveVideoConfig({
      compositionId: id,
      compositionFps: item.fps,
      compositionWidth: item.width,
      compositionHeight: item.height,
      compositionDurationInFrames: item.durationInFrames,
      signal: new AbortController().signal,
      defaultProps,
      inputProps: {...defaultProps, ...structuredClone(inputProps)},
      calculateMetadata: calculateMetadata && ((args) => calculateMetadata({...args, isRendering: true})),
    });
    const {width, height, fps, durationInFrames: frames, props} = config;
    checkProps(props, "Resolved props");
    if (![width, height, fps, frames].every((n) => Number.isSafeInteger(n) && n > 0)) {
      throw new TideframeError("Native rendering requires positive integer dimensions, fps and frame count");
    }
    const manager = {
      compositions: [item],
      canvasContent: {type: "composition", compositionId: id},
      currentCompositionMetadata: config,
    };
    function sample(frame, measure, flush) {
      if (!Number.isInteger(frame) || frame < 0 || frame >= frames) invalid(`Frame out of range: ${frame}`);
      const time = {frame: {[id]: frame}, playing: false, isInsideFreeze: false};
      const contexts = {
        TimelineContext: time,
        AbsoluteTimeContext: time,
        CompositionManager: manager,
        RemotionEnvironmentContext: environment,
      };
      let element = h(I.VideoProvider, null, h(Root));
      for (const name of providers) {
        element = h(I[name].Provider, {value: contexts[name]}, element);
      }
      return measurement.run(
        () => {
          audio.begin(frame);
          return sampleTree(element, config);
        },
        measure,
        flush,
      );
    }
    sample.audio = audio;
    result.push({id, width, height, fps, frames, fonts, sample});
  }
  Object.freeze(fonts);
  return result;
}
