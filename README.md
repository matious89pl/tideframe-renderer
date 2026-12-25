# Tideframe

Render **Remotion projects directly from React** or animate an editable JSON scene on an Apple Silicon Mac. Tideframe uses Apple’s graphics and media frameworks to produce PNG stills and H.264 MP4s locally. You and your coding agent keep working in the original source.

[**Render a Remotion project**](#render-a-remotion-project) · [Watch the examples](https://tideframe.strq.dev/#examples) · [Download for Mac · v0.2.0 JSON](https://github.com/matious89pl/tideframe-renderer/releases/download/v0.2.0/Tideframe-macos-arm64.dmg) · [Terminal installer](#install-from-terminal) · [18-second demo](#render-the-full-18-second-demo) · [Benchmarks](docs/benchmarks.md)

**Apple Silicon · macOS 13 or later · MIT.** The signed v0.2.0 download runs the standalone JSON demo. Direct Remotion input is available in the v0.3.0 source below.

![Two renders of one editable scene, Hello Motion on the left and the Blue Hour revision on the right](docs/first-edit.gif)

## Render a Remotion project

Build from source with [Apple command line tools](https://developer.apple.com/documentation/xcode/installing-the-command-line-tools) and [stable Rust](https://rustup.rs/). This installs v0.3.0 in Cargo’s bin directory and leaves the signed CLI in `~/.local/bin` untouched.

```sh
git clone https://github.com/matious89pl/tideframe-renderer.git
cd tideframe-renderer
./scripts/cargo install --locked --path . --root "$HOME/.cargo"
```

**Only open trusted projects.** Even inspection executes project JavaScript. Use the project’s normal Node environment with its dependencies installed. Start with a folder or the entry file that calls `registerRoot()`.

```sh
tf="$HOME/.cargo/bin/tideframe"
project=/path/to/my-remotion-project
"$tf" inspect "$project" --json
```

Replace `Main` with an ID from the list. Use a fresh output path for each revision.

```sh
"$tf" still "$project" 0 build/opening.png --comp Main --engine native
"$tf" render "$project" build/movie.mp4 --comp Main --engine native
```

The native engine evaluates supported React components in Node and draws on the Mac without a browser. There’s no intermediate scene file. Use the same `--props` for inspection, stills and video. Check a few frames, particularly text and transitions.

- **Require native rendering** with `--engine native`. Unsupported features stop the export.
- **Allow fallback** by omitting the engine flag. An unsupported feature can restart the entire export with the project’s Remotion CLI and browser. Check `engine` and any `fallback_reason` in the final report.
- **Get a browser reference** with `--engine remotion`. Use it to check layout, fonts and effects.
- **Preserve audio** with local `Audio` or `Html5Audio` in a single native export. FFmpeg mixes the tracks. For silent projects, use `"$tf" batch "$project" build/all --engine native` with a new directory.

Try the [six-second TSX example](docs/remotion.md#example-with-no-scene-file) with an animated SVG wave, a spring and a title prop. See the [Remotion guide](docs/remotion.md) for input props, supported CSS, local media and limits.

[![Overtone, a still rendered from the editable React title card](docs/title.webp)](benchmarks/remotion/title.tsx)

**For your coding agent** in a trusted project on your Mac.

```text
Read https://raw.githubusercontent.com/matious89pl/tideframe-renderer/main/AGENTS.md. Inspect this trusted Remotion project with Tideframe 0.3.0 or later. Keep the original React components and props. Preview key frames and export a new MP4 with --engine native. Verify the engine, frame count and audio. If it needs a browser, explain which feature requires it.
```

## Make your first clip with a coding agent

Paste this into Codex, Claude Code or another agent with terminal access on your Mac. Replace `Hello Motion` with your own title.

```text
Read https://raw.githubusercontent.com/matious89pl/tideframe-renderer/main/AGENTS.md, install the signed Tideframe CLI on my Mac, make a clip titled “Hello Motion”, check the preview and give me the MP4, PNG and editable JSON.
```

**Prefer a window?** Open the [disk image](https://github.com/matious89pl/tideframe-renderer/releases/latest/download/Tideframe-macos-arm64.dmg), double-click **Install Tideframe**, type a title and choose **Install & Make Clip**. Click **Show in Finder** when it finishes. You can then eject the disk image.

Each clip gets its own folder under `~/Movies/Tideframe` with `studio.mp4`, `preview.png`, `scene.json` and a local JSON Schema. The starter renders four seconds at 1080 × 1080 and 30 fps. Use a single line of up to 24 characters without asterisks.

**Try one edit** in the same conversation.

```text
Use that same scene. Change the title to “Blue Hour”, turn the orange disc gold and make the stripes navy. Keep the original and give me the new MP4, preview and JSON.
```

[Agent instructions](AGENTS.md) · [Tideframe skill](skills/tideframe/SKILL.md) · [LLM index](llms.txt)

## Install from Terminal

Install or update the signed v0.2.0 CLI for JSON scenes. For React, follow the [source instructions](#render-a-remotion-project). Review the script first and enable `pipefail` in your shell so a failed download stops the pipeline.

```sh
curl -fsSL https://tideframe.strq.dev/install.sh | bash
```

To install and make a four-second video in one step, use this command instead.

```sh
curl -fsSL https://tideframe.strq.dev/install.sh | bash -s -- --demo 'Hello Motion'
```

[Read the installer](https://tideframe.strq.dev/install.sh) before running it. You can compare it with [the source in this repo](install.sh). It downloads the [GitHub release](https://github.com/matious89pl/tideframe-renderer/releases/latest), checks SHA-256, the Apple Developer ID and Gatekeeper, then installs the verified CLI at `~/.local/bin/tideframe`. It never asks for sudo or changes a shell profile. The installer refuses to overwrite an unrelated file or symlink.

```sh
tf="$HOME/.local/bin/tideframe"
"$tf" --version
"$tf" demo -- 'Second Take'
```

The demo prints absolute paths as JSON. For a different destination use `"$tf" demo --output ./clips -- 'Second Take'`. Add `export PATH="$HOME/.local/bin:$PATH"` to your shell if you want to type just `tideframe`. To uninstall, remove `~/.local/bin/tideframe`. Your clips stay in place.

## Render the full 18-second demo

The [example player](https://tideframe.strq.dev/#examples) includes this film, a travelling wave, a night train and kinetic type. Choose **Scene JSON** for the editable file or **Copy remix prompt** to give a coding agent an edit to try.

![Tidal Forces, an animated six-scene typography and geometry study rendered by Tideframe](docs/tidal-forces.gif)

[Open the scene file](fixtures/cinema.json) · [Layer guide](docs/layers.md) · [JSON Schema](schema/tideframe.schema.json) · [Benchmarks](docs/benchmarks.md)

With the installed CLI, download just the scene and render it in a fresh directory.

```sh
tf="$HOME/.local/bin/tideframe"
mkdir -p "$HOME/Movies" &&
dir="$(mktemp -d "$HOME/Movies/Tidal-Forces.XXXXXXXX")" &&
curl -fsSL https://raw.githubusercontent.com/matious89pl/tideframe-renderer/main/fixtures/cinema.json -o "$dir/cinema.json" &&
"$tf" inspect "$dir/cinema.json" --json &&
"$tf" still "$dir/cinema.json" 45 "$dir/poster.png" &&
"$tf" render "$dir/cinema.json" "$dir/cinema.mp4" &&
open "$dir/cinema.mp4"
```

This renders the 18-second film above at 1280×720 and 30 fps. The README preview runs at a lower resolution and frame rate. Try `--size 1920x1080` for a larger export, or `--size 640x360` for a draft. Still images and movies share the same frame sampler.

## How fast is it?

On a 10-core Apple M4, both CLIs rendered the **same [Cinema JSX entry](benchmarks/remotion/index.jsx)**. Tideframe 0.3.0 took **1.90 s** and Remotion 4.0.548 took **8.98 s** with matched x264 settings, a **4.72× speedup**. Tideframe’s default VideoToolbox export took **1.42 s** and produced a **1.18 MB** MP4. Remotion’s file was **1.36 MB**.

![Median times and MP4 sizes for the same React entry, measured from launch to finished file](docs/benchmark.svg)

These are medians of five warm exports of one silent, 18-second motion study. Each command starts a fresh process. Ratios use the original timings. The [benchmark report](docs/benchmarks.md) includes first runs, comparisons across all 540 frames, smaller files with `--quality 55`, the separate JSON workflow and the exact reproduction commands.

## Make a composition

Save this as `orbit.json`. The orange disc crosses the frame behind the title. Change the keyframes, colour or text, then render with `"$tf" render orbit.json build/orbit.mp4`.

```json
{
  "$schema": "https://raw.githubusercontent.com/matious89pl/tideframe-renderer/main/schema/tideframe.schema.json",
  "id": "Orbit",
  "width": 1280, "height": 720, "fps": 30,
  "theme": "dark", "transitionFrames": 0,
  "scenes": [{
    "kind": "layers", "duration": 3,
    "layers": [
      {
        "type": "rect", "x": 640, "y": 360,
        "width": 360, "height": 360, "radius": 180, "colour": "#FA542C",
        "keys": [{"at": 0, "dx": -400}, {"at": 3, "dx": 400}]
      },
      {
        "type": "text", "x": 640, "y": 360, "text": "Orbit",
        "size": 170, "weight": 800, "tracking": -5,
        "keys": [{"at": 0, "dy": 48}, {"at": 0.7, "ease": "spring"}]
      }
    ]
  }]
}
```

Layer order is back to front. Positions use design pixels. Key times use seconds from the start of the scene. The [format guide](docs/layers.md) covers easing, masks, timing, fonts, media playback, transitions and batch variants.

## More workflows

The following examples use the [fixtures](fixtures) in a source checkout. Set `tf` to the path of your CLI.

| Task | Command |
| --- | --- |
| Make a square loop | `"$tf" render fixtures/studio.json build/studio.mp4` |
| Place that movie inside a landscape design | `"$tf" render fixtures/showreel.json build/showreel.mp4 --assets build` |
| Add one licensed soundtrack | `"$tf" render fixtures/studio.json build/music.mp4 --audio music.wav` |
| Render every JSON file in a directory | `"$tf" batch compositions build/videos --assets assets` |
| Measure drawing without encoding | `"$tf" profile fixtures/cinema.json` |
| Use software H.264 | `"$tf" render fixtures/cinema.json build/software.mp4 --encoder x264` |

- The default asset root is `assets/` under your current directory. System fonts work without any files. Local font faces are loaded without system registration.
- In v0.3.0, VideoToolbox defaults to quality 60 and requires even dimensions. Try `--quality 55` for a smaller file, or use `--bitrate 8000000` for the previous 8 Mbps target. Set one rate control at a time.
- Audio and software H.264 need FFmpeg on PATH. The software encoder uses libx264 at CRF 16 with the medium preset. The native batch path supports shared tails without FFmpeg. To skip reuse, pass `--no-reuse` immediately after the output directory.
- Exports print JSON to stdout and errors to stderr. A successful export replaces an existing output at the same path. Each movie is installed atomically. Use a new path to keep earlier versions.

## Scope

Tideframe targets SDR video with integer frame rates on the native path. JSON scenes use the built-in renderer alone. The [React adapter](src/remotion) uses the project’s installed Remotion 4, React, React DOM and esbuild. It implements a subset of browser layout and CSS. Fonts, antialiasing and hardware compression can vary. Choose the browser engine when the original browser layout is essential.

Tideframe’s MIT licence covers this project. Remotion, other dependencies, fonts and media have their own licences. Check the terms for your use.

## Feedback

[Share what you tried or where you got stuck](https://github.com/matious89pl/tideframe-renderer/issues). Which clip did you make, and what did you want to change next? Remove personal paths and private assets from examples before sharing.

## Build from source

Developers can build from this checkout with [Apple command line tools](https://developer.apple.com/documentation/xcode/installing-the-command-line-tools) and [stable Rust](https://rustup.rs/). The first build downloads the locked dependencies.

```sh
./scripts/quickstart -- 'Hello Motion'
tf=./build/tools/bin/tideframe
```

This source-only route keeps the CLI and clips in `build/`. To install into Cargo’s usual bin directory instead, use `./scripts/cargo install --locked --path .`.

## Development

See [Mac packaging and verification](docs/macos-release.md) for the signed release process. Rust callers upgrading from v0.2.0 should update `movie::Options` literals. The `bitrate` field is now optional and there is a new `quality` field for VideoToolbox.

```sh
./scripts/check
./scripts/cargo build --locked --release
./scripts/cargo test --locked -- --ignored
./scripts/smoke
```

For the React integration tests, install the example dependencies before running `./scripts/check`. The browser smoke test also checks automatic fallback, local audio, native batches and file safety.

```sh
(cd benchmarks/remotion && npm ci --no-audit --no-fund && node node_modules/.bin/remotion browser ensure)
./scripts/check
./scripts/smoke-remotion --browser
```

`./scripts/check` checks formatting, Clippy, tests and fixture inspection. The hardware test requires VideoToolbox. The smoke tests need ffprobe and FFmpeg with libx264. It generates short local inputs, checks decoded frames and packet timestamps, and tests audio, shared batch segments and failure recovery.

Rust handles scheduling, validation, easing and layout. The [native bridge](native) uses Core Text and Core Graphics for drawing, AVFoundation for local video input and MP4 writing, and VideoToolbox for compression. [Renderer::draw](src/render/shared.rs) returns the selected frame as borrowed, top-down BGRA pixels. The CLI streams frames directly to the encoder without a directory of intermediate stills.

[MIT License](LICENSE)
