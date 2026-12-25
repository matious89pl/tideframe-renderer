# Render a Remotion project directly

Keep the React components, props and assets as the editable project. Give Tideframe the project directory or the file that calls [registerRoot](https://www.remotion.dev/docs/register-root). No scene conversion is needed.

**Only open trusted projects.** Even inspecting a project executes its JavaScript and installed dependencies with your account's permissions. The native evaluator has no sandbox. Project code and the Remotion CLI may access local files, the environment and the network.

## Choose a build

Direct project input requires Tideframe 0.3.0 or later on an Apple Silicon Mac with macOS 13 or newer. If you used the [Mac installer](https://tideframe.strq.dev/install.sh), check your installed binary.

```sh
tf="$HOME/.local/bin/tideframe"
"$tf" --version
"$tf" --help
```

Look for `inspect PROJECT`. The signed v0.2.0 download accepts JSON scenes only. Follow the [source installation](../README.md#render-a-remotion-project) and use `tf="$HOME/.cargo/bin/tideframe"` for that build.

To use this checkout with stable Rust and Apple command line tools, run the following from the repository root. This leaves your installed CLI untouched.

```sh
./scripts/cargo build --locked --release
tf="$PWD/target/release/tideframe"
```

## First export

Use your project's Node environment and installed dependencies. Native evaluation uses React, React DOM, Remotion 4 and esbuild. A browser retry needs the project's matching `@remotion/cli` and browser. Native audio and software x264 encoding need FFmpeg. Tideframe never runs a package manager.

Start by listing the registered compositions. Replace the example path with your project folder or entry file.

```sh
project=/path/to/remotion-project
"$tf" inspect "$project" --json
```

Pick an ID from `compositions` and replace `MyVideo` below. For a single composition, you can omit `--comp`. Use the same `--props` file or JSON object for inspection, stills and export. Props can change the duration, dimensions and frame rate.

```sh
id=MyVideo
out="$PWD/build/cut"
"$tf" still "$project" 0 "$out/opening.png" --comp "$id"
"$tf" render "$project" "$out/movie.mp4" --comp "$id"
```

- **Require native rendering** by adding `--engine native` to each command, including inspection. Auto mode can restart the export in a browser, even if inspection and the first frame both worked natively. Check the movie report's `engine`, `frames`, `bytes` and any `fallback_reason`. See [engine options](#choose-an-engine).
- **Select the entry** explicitly if the folder is ambiguous, for example `"$project/src/index.ts"`. Directory discovery checks `src/index`, `src/remotion/index`, `remotion/index` and `index` with JS, JSX, TS, TSX and module extensions. The nearest containing `package.json` sets the project root.
- **Protect inputs.** Prefer a private props file over inline shell arguments that may appear in history and process listings. Choose a fresh output path outside the project's asset and `node_modules` directories. A successful single export replaces an existing regular output file atomically. A project batch needs a new directory.
- **Check the result.** Preview important poses, transitions and the end. Frames run from zero to `frames - 1`. Revise the original components or props. Return the project entry, movie and preview paths with the engine used and any fallback reason.

`compositions` is an alias for `inspect`. Both `--comp MyVideo` and `--comp=MyVideo` work. All project commands print one JSON report to standard output. Errors and retry notices go to standard error.

## Example with no scene file

The [TitleCard entry](../benchmarks/remotion/title.tsx) uses a spring, sequence, SVG shapes and text. The demo lockfile pins Remotion 4.0.548 and React 19.3.1. It has been tested with Node 22.23.4. From the repository root with `tf` set above, install the demo dependencies and render the six-second title. The result should report `engine: "native"`, 180 frames and 1280 × 720 at 30 fps.

```sh
(cd benchmarks/remotion && npm ci --no-audit --no-fund)
entry=benchmarks/remotion/title.tsx
props='{"title":"Echo"}'
"$tf" inspect "$entry" --json --props "$props" --engine native
"$tf" still "$entry" 52 build/title.png --size 640x360 --props "$props" --engine native
"$tf" render "$entry" build/title.mp4 --props "$props" --engine native
"$tf" profile "$entry" --props "$props" --engine native
```

## Choose an engine

| Option | Behaviour |
| --- | --- |
| `--engine auto` (default) | Try native first. If a component, asset or layout is unsupported, discard the partial export and rerun the whole composition using the project's Remotion CLI. Read `engine` and `fallback_reason`. Validation errors and encoder failures stop the job. |
| `--engine native` | Run React with Node, then draw with Core Graphics and Core Text. Fail with a diagnostic on unsupported features. This mode never launches the Remotion CLI. |
| `--engine remotion` | Use the project's installed Remotion CLI and browser for the reference appearance or browser-specific features. This also skips the initial native evaluation. |

The native evaluator resolves React, React DOM, Remotion 4 and esbuild from the project. It can use esbuild installed under the Remotion bundler. It bundles the entry in memory, uses the project's React server renderer and Remotion timing contexts, and streams one frame's drawing instructions at a time to Rust. No intermediate scene files or frame sequence are written. It uses Remotion 4 internals, so test against the installed version before depending on the native path.

- **Timing** includes `Composition`, `Still`, `Sequence`, `Series`, `Loop`, `Freeze`, frame and config hooks, interpolation, springs, `@remotion/noise`, input/default props and asynchronous `calculateMetadata`. Native movies require positive integer dimensions, frame counts and fps.
- **Transitions** use the project's installed `@remotion/transitions` timing and progress hooks. Supported `TransitionSeries` presentations include fade, slide and none. Overlays and motion blur require the browser.
- **Layout** covers absolute positioning, measured boxes, flex rows and columns, row wrapping, gaps, margins, padding, rounded corners, overflow clipping, opacity and 2D transforms. The renderer handles single-line inline blocks, relative `em` lengths, solid fills with separate corner radii, opaque linear gradients, layered outer shadows, sharp inset rings, rounded `inset()` and `circle()` clip paths, blur, brightness and vertical fade masks. It implements a subset of CSS. Check line breaks and clipping on the exported frames.
- **Card flips** can use centred `rotateX()` with optional `perspective()`, coplanar front and back elements, `transformStyle: "preserve-3d"` and `backfaceVisibility: "hidden"`. The native renderer flattens and projects one plane. It rejects nested perspective, unsupported origins and projections beyond the bitmap or camera limits. An entry can register other compositions that import Three.js or Lucide. Using those rendering APIs still needs the browser.
- **Text** uses Core Text for measurement and painting, including wrapped paragraphs, balanced lines, inline colours, tracking and tabular figures. System UI, Arial, Times New Roman and Courier New are built in. For local fonts register the exact face and weight at module scope with `loadFont` from `@remotion/fonts` and a `staticFile()` URL. Selected `@fontsource-variable` package imports can load an upright Latin face and its installed weights, including the `wght` and `opsz` sheets. Characters outside the declared Latin range need the browser. The two renderers can differ in glyph positioning and antialiasing.
- **Measured lettering** can use `delayRender` and `continueRender` in a layout effect to measure hidden, single-line text. Supported probes include width, character ranges, baseline and x-height. The evaluator repeats the component with Core Text metrics, bounded to eight passes per frame. It has no live DOM, canvas drawing or canvas ink metrics.
- **Graphics** include explicitly sized local PNG and JPEG images with centred fill, cover or contain sizing. SVG supports viewports, groups, basic shapes, polygons, text, rectangular clips, path commands including curves and arcs, fill rules, strokes, caps, joins and affine transforms.
- **Video clips** can use a muted `OffthreadVideo` with a local MP4 or MOV from `staticFile()`. Give it an explicit CSS width and height. The native reader supports centred `objectFit` values of `contain` (default), `fill` or `cover`, positive `playbackRate`, and `trimBefore` and `trimAfter` in composition frames. Keep the entire sampled interval inside the source track. Unmuted clips require browser rendering.
- **Embedded sound** supports local `Audio` and `Html5Audio` in a single render. FFmpeg mixes music and effects in stereo at 48 kHz and copies the compressed video into the final MP4. See [audio options](#native-audio) for supported timing and limits.
- **Project assets** default to `public/`. For a custom directory, use a literal `Config.setPublicDir("../../assets")` in the root `remotion.config.ts` or `.js`. The native path reads that setting with `@babel/parser` from the project or its CLI dependencies. It never runs the config. A project that supplies esbuild and the parser directly can render natively without installing the CLI. It resolves paths from the package root. Dynamic configs and custom bundler logic can require the browser. Choose an output outside all configured asset directories.
- **Browser features** include remote audio, unmuted or remote video, general CSS imports, remote fonts, general DOM effects, unsupported packages, complex gradients, asynchronous media and fractional frame rates. Choose `--engine remotion` up front for exact browser layout or features outside the native subset. Automatic checks cannot detect every visual difference.

Browser mode needs the matching `@remotion/cli` installed locally or in the workspace and a working [Remotion browser](https://www.remotion.dev/docs/cli/browser/ensure). Remotion may download a missing browser and cache bundles. Follow the project's Remotion licence and asset requirements. The CLI reads the project's config. Tideframe pins the requested frame or full frame range, scale, declared composition geometry and H.264 settings. When Tideframe has already resolved metadata it can retry that selection directly. Otherwise it reads the [Remotion 4 composition table](https://www.remotion.dev/docs/cli/compositions), which evaluates all compositions. The table omits fps on single-frame entries, reported as `null`. A changed table format, missing dependency or failed metadata function can prevent this step. Run the project's CLI directly for full project diagnostics.

## Export and timing

- `still` produces a PNG. `render` produces an H.264 4:2:0 MP4. Use `--size WIDTHxHEIGHT` with the same aspect ratio. Video dimensions must be even.
- Native video uses VideoToolbox quality 60 by default. Use `--quality 55` for smaller files or `--quality 70` for more detail. The range is 1–100. The output report gives `quality` as a fraction and `bytes` as the actual file length. Quality mode allows up to six seconds between keyframes. File size depends on the motion and detail in the project.
- For a target average rate, use `--bitrate BPS`. For example, `--bitrate 8000000` selects the previous 8 Mbps target and two-second keyframe interval. A bitrate target is approximate. Use only one rate control option. Setting either one or specifying `--encoder videotoolbox` requires native hardware rendering and disables browser retry.
- Use `--encoder x264` with local FFmpeg for CRF 16, medium preset. The browser route uses the project's H.264 encoder with CRF 16, medium and four concurrent tabs.
- Large native React exports can paint in up to four processes automatically. The producer submits bitmaps to the encoder in frame order. Use `TIDEFRAME_WORKERS=1` to lower memory use. The report lists the active `workers`.
- `profile` evaluates and draws every native frame without encoding. `setup_ms` includes project loading. `input_ms` includes reading frame descriptions and measuring text. `draw_ms` measures serial painting or the producer's time submitting display lists and waiting for workers. Rendering and compression overlap. `wall_ms` includes any retry. Compare whole commands from launch to exit.
- After installing the demo dependencies, run `./scripts/check` and `./scripts/smoke-remotion`. With Chrome Headless Shell installed, add `--browser` to the smoke test. See the [benchmark report](benchmarks.md) for the Cinema comparison. Run `./scripts/bench --video-only --react --remotion --x264 --compact` to include the same JSX entry, matched software settings and a quality 55 export. These verification tools require FFmpeg and ffprobe for video checks.

## Native audio

A trusted React timeline can keep its local music and effects in JSX. For example, inside a composition at 30 fps the following plays from one second into a file, starting at frame 45. The volume callback uses the local sequence clock.

```tsx
<Sequence from={45} durationInFrames={90} layout="none">
  <Audio src={staticFile("music.wav")} trimBefore={30} volume={(frame) => Math.min(1, frame / 12)} />
</Sequence>
```

- Run `render PROJECT OUT.mp4 --comp ID --engine native` to keep authored levels. FFmpeg is needed when the selected timeline contains sound. Check `audio_clips`, `audio_ms` and the final `bytes`. Stills and drawing profiles omit the mix. React batches support silent timelines only.
- Use `--audio-lufs -16` to master the full embedded mix. An EBU R128 pass measures integrated loudness. The renderer applies one gain capped at ±20 dB and an oversampled peak limiter before AAC encoding at 192 kbps. The target is approximate after limiting and compression. The report includes `audio_lufs_input`, `audio_lufs_target` and `audio_gain_db`. Choose a target between −36 and −5 LUFS. Measurement needs at least 400 ms of audio above the loudness gate.
- Use `staticFile()` with local MP3, WAV, Ogg, Opus, FLAC, AAC or M4A files. Native audio supports sequence offsets, `trimBefore` / `trimAfter`, legacy `startFrom` / `endAt`, `muted`, playback rates of 0.5–2×, pitch preservation and constant or frame-dependent volume from 0 to 1. Limits are 64 clips and one million clip-frame samples. The `loop` prop, live sources and more complex processing require the browser.
- To add an external soundtrack to a silent timeline, use `--audio MUSIC`. FFmpeg normalises the track, trims or pads it to the timeline and fades it out. Both audio flags require native rendering. They are mutually exclusive, and `--audio` cannot replace embedded sound.

## Export every composition

Use a fresh output directory and explicitly request the native engine. This executes the project's JavaScript once and evaluates every frame of every registered composition. It never invokes the browser.

```sh
"$tf" batch "$project" build/all-cuts --engine native
```

Each file is named `ID.mp4`. IDs must be unique ignoring case and use only letters A–Z or a–z, digits, underscores and hyphens. Keep dependencies and assets unchanged throughout the run. The directory appears only after all movies succeed. Use individual `render --comp` calls for different props, unsupported features or a mix of native and browser exports.

With hardware H.264, the batch compares the actual drawing instructions of compositions with the same geometry, fps and frame count. It shares an ending only when every instruction in that ending matches, starting a new keyframe at the join. It always checks the whole opening and transition. Comparison uses a 48 MiB budget per group plus the last record. If that budget is exhausted, rendering continues independently. Use `--no-reuse` to force independent encoding, or `--encoder x264` for software video. The report includes output, rendered and reused frame counts, actual total bytes and the zero-based `shared_from` frame for each group. Group `capture_ms` measures reading and comparing buffered instructions, including text measurements. Segment `input_ms` includes any remaining streamed frames. Use batch `wall_ms` for the complete operation.
