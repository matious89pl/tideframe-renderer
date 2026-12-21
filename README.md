# Tideframe

Render motion graphics from JSON on an Apple Silicon Mac. A single Rust CLI turns text, shapes, images and video clips into PNGs or H.264 MP4s using Apple's graphics and media frameworks. The default export works offline without Node, Chromium or FFmpeg.

![Two renders of one editable scene, Hello Motion on the left and the Blue Hour revision on the right](docs/first-edit.gif)

## Make your first clip with a coding agent

Paste this into Codex, Claude Code or another agent with terminal access on your **Apple Silicon Mac**. Replace `Hello Motion` with your product name. The [starter](#setup) uses Apple command line tools and stable Rust.

```text
Clone https://github.com/matious89pl/tideframe-renderer into a new folder on my Mac, read AGENTS.md and run ./scripts/quickstart -- 'Hello Motion' to install locally. Check the preview and give me the MP4, PNG and editable JSON.
```

Prefer Terminal? From a directory that doesn't already contain `tideframe-renderer`, run this one line.

```sh
git clone --depth 1 https://github.com/matious89pl/tideframe-renderer.git && cd tideframe-renderer && ./scripts/quickstart -- 'Hello Motion'
```

The [script](scripts/quickstart) installs the CLI inside the checkout and renders a four-second clip at 1080 × 1080 and 30 fps. It prints full paths to `scene.json`, `preview.png` and `studio.mp4` in a new `build/clip-…/` folder. Each run preserves your earlier clips. Use up to 24 characters without asterisks.

To use the installed CLI in the examples below, run `tf=./build/tools/bin/tideframe` in the cloned directory. Once built, `"$tf" demo -- 'Hello Motion'` also works outside the checkout. It embeds the starter and its JSON Schema. By default it creates a new folder in `~/Movies/Tideframe`. Pass `--output DIR` before `--` to choose a different location.

**Make the second clip** by sending this follow-up in the same conversation.

```text
Use that same scene. Change the title to “Blue Hour”, turn the orange disc gold and make the stripes navy. Keep the original and give me the new MP4, preview and JSON.
```

The agent edits the JSON and Tideframe renders it locally. Agents can read the [project instructions](AGENTS.md), use the [standalone Tideframe skill](skills/tideframe/SKILL.md) in other projects or fetch the [LLM index](llms.txt). No plugin is required.

## Setup

Use macOS 13 or later on Apple Silicon with Git, [Apple command line tools](https://developer.apple.com/documentation/xcode/installing-the-command-line-tools) and [stable Rust](https://rustup.rs/). The first build downloads Rust dependencies. Rendering works offline.

- If the Apple tools are missing, run `xcode-select --install` and finish the macOS installer.
- If rustup is already installed without a stable toolchain, run `rustup toolchain install stable`.
- Already cloned? From the repository root, run `./scripts/quickstart -- 'Hello Motion'`. No changes to your shell profile are required.

## Render the full 18-second demo

![Tidal Forces, an animated six-scene typography and geometry study rendered by Tideframe](docs/tidal-forces.gif)

[Open the scene file](fixtures/cinema.json) · [Layer guide](docs/layers.md) · [JSON Schema](schema/tideframe.schema.json) · [Benchmarks](docs/benchmarks.md)

From the root of the checkout, use this standalone build to render the film above. If you already set `tf` after the quickstart, skip the first two lines.

```sh
./scripts/cargo build --locked --release --target-dir target
tf=./target/release/tideframe

"$tf" inspect fixtures/cinema.json --json
"$tf" still fixtures/cinema.json 45 build/poster.png
"$tf" render fixtures/cinema.json build/cinema.mp4
open build/cinema.mp4
```

This renders the 18-second film above at 1280×720 and 30 fps. The README preview runs at a lower resolution and frame rate. Try `--size 1920x1080` for a larger export, or `--size 640x360` for a draft. Still images and movies share the same frame sampler.

To install the CLI in your usual Cargo bin directory instead, run `./scripts/cargo install --locked --path .`. If that directory is on your path, use `tideframe` in place of `"$tf"`.

## How fast is it?

On one 10-core Apple M4, Tideframe exported the film above in **1.46 seconds** with VideoToolbox. Remotion 4.0.548 took **9.18 seconds** to render the same scene data with four tabs and x264. With both workflows set to x264 at CRF 16 and the medium preset, Tideframe took **1.96 seconds**. These are medians of five warm exports, including startup and writing the file.

![Median export times and MP4 sizes for the 18-second Tidal Forces benchmark](docs/benchmark.svg)

The default hardware settings produce the largest file here. For a similar file size, try `--bitrate 600000` on this fixture. For the closest visual match to the reference, use `--encoder x264`. The [benchmark report](docs/benchmarks.md) includes the raw measurements, fresh-start results, and image comparisons across all 540 frames.

## Make a composition

Save this as `orbit.json`. The orange disc crosses the frame behind the title. Change the keyframes, colour or text, then render with `"$tf" render orbit.json build/orbit.mp4`.

```json
{
  "$schema": "./schema/tideframe.schema.json",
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

| Task | Command after building |
| --- | --- |
| Make a square loop | `"$tf" render fixtures/studio.json build/studio.mp4` |
| Place that movie inside a landscape design | `"$tf" render fixtures/showreel.json build/showreel.mp4 --assets build` |
| Add one licensed soundtrack | `"$tf" render fixtures/studio.json build/music.mp4 --audio music.wav` |
| Render every JSON file in a directory | `"$tf" batch compositions build/videos --assets assets` |
| Measure drawing without encoding | `"$tf" profile fixtures/cinema.json` |
| Use software H.264 | `"$tf" render fixtures/cinema.json build/software.mp4 --encoder x264` |

- The default asset root is `assets/` under your current directory. System fonts work without any files. Local font faces are loaded without system registration.
- H.264 uses even dimensions and VideoToolbox hardware acceleration. `--bitrate` sets the target in bits per second. It defaults to 8,000,000.
- Audio and software H.264 need FFmpeg on PATH. The software encoder uses libx264 at CRF 16 with the medium preset. The native batch path supports shared tails without FFmpeg. To skip reuse, pass `--no-reuse` immediately after the output directory.
- Exports print JSON to stdout and errors to stderr. A successful export replaces an existing output at the same path. Each movie is installed atomically. Use a new path to keep earlier versions.

## Scope

Tideframe reads its own structured scene format. It does not execute React components, JavaScript expressions or CSS. It currently targets SDR video on macOS, with integer frame rates, one optional soundtrack and no built-in editor. Pick the font files and source dimensions explicitly for repeatable results across machines. System fonts and hardware encoders can vary by OS and chip.

The optional [Remotion reference](benchmarks/remotion) uses the same scene data for measurement. Only this benchmark needs Node and a browser. Its dependencies have their own licences.

## Feedback

[Share what you tried or where you got stuck](https://github.com/matious89pl/tideframe-renderer/issues). Which clip did you make, and what did you want to change next? Remove personal paths and private assets from examples before sharing.

## Development

```sh
./scripts/check
./scripts/cargo build --locked --release
./scripts/cargo test --locked -- --ignored
./scripts/smoke
```

The first command checks formatting, Clippy, tests and fixture inspection. The last two also require VideoToolbox and ffprobe. The smoke test needs FFmpeg with libx264. It generates short local inputs, checks decoded frames and packet timestamps, and tests audio, shared batch segments and failure recovery.

Rust handles scheduling, validation, easing and layout. The [native bridge](native) uses Core Text and Core Graphics for drawing, AVFoundation for local video input and MP4 writing, and VideoToolbox for compression. [Renderer::draw](src/render/shared.rs) returns the selected frame as borrowed, top-down BGRA pixels. The CLI streams frames directly to the encoder without a directory of intermediate stills.

[MIT License](LICENSE)
