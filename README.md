# Tideframe

Turn editable JSON into motion graphics on an Apple Silicon Mac. A coding agent can write and revise the scene. Tideframe renders PNGs and H.264 MP4s locally with Apple’s graphics and media frameworks.

[**Watch the examples**](https://tideframe.strq.dev/#examples) · [Download for Mac](https://github.com/matious89pl/tideframe-renderer/releases/latest/download/Tideframe-macos-arm64.dmg) · [Terminal installer](#install-from-terminal) · [18-second demo](#render-the-full-18-second-demo) · [Benchmarks](docs/benchmarks.md)

**Apple Silicon · macOS 13 or later · MIT.** The signed, notarized download includes the renderer and starter scene. The first clip needs no Rust, Git, Xcode, Python, Node, Chromium or FFmpeg.

![Two renders of one editable scene, Hello Motion on the left and the Blue Hour revision on the right](docs/first-edit.gif)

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

Install or update the CLI for your user account.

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

On one 10-core Apple M4, Tideframe exported the film above in **1.46 seconds** with VideoToolbox. Remotion 4.0.548 took **9.18 seconds** to render the same scene data with four tabs and x264. With both workflows set to x264 at CRF 16 and the medium preset, Tideframe took **1.96 seconds**. These are medians of five warm exports, including startup and writing the file.

![Median export times and MP4 sizes for the 18-second Tidal Forces benchmark](docs/benchmark.svg)

The default hardware settings produce the largest file here. For a similar file size, try `--bitrate 600000` on this fixture. For the closest visual match to the reference, use `--encoder x264`. The [benchmark report](docs/benchmarks.md) includes the raw measurements, fresh-start results, and image comparisons across all 540 frames.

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
- H.264 uses even dimensions and VideoToolbox hardware acceleration. `--bitrate` sets the target in bits per second. It defaults to 8,000,000.
- Audio and software H.264 need FFmpeg on PATH. The software encoder uses libx264 at CRF 16 with the medium preset. The native batch path supports shared tails without FFmpeg. To skip reuse, pass `--no-reuse` immediately after the output directory.
- Exports print JSON to stdout and errors to stderr. A successful export replaces an existing output at the same path. Each movie is installed atomically. Use a new path to keep earlier versions.

## Scope

Tideframe reads its own structured scene format. It does not execute React components, JavaScript expressions or CSS. It currently targets SDR video on macOS, with integer frame rates, one optional soundtrack and no built-in editor. Pick the font files and source dimensions explicitly for repeatable results across machines. System fonts and hardware encoders can vary by OS and chip.

The optional [Remotion reference](benchmarks/remotion) uses the same scene data for measurement. Only this benchmark needs Node and a browser. Its dependencies have their own licences.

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

See [Mac packaging and verification](docs/macos-release.md) for the signed release process.

```sh
./scripts/check
./scripts/cargo build --locked --release
./scripts/cargo test --locked -- --ignored
./scripts/smoke
```

The first command checks formatting, Clippy, tests and fixture inspection. The last two also require VideoToolbox and ffprobe. The smoke test needs FFmpeg with libx264. It generates short local inputs, checks decoded frames and packet timestamps, and tests audio, shared batch segments and failure recovery.

Rust handles scheduling, validation, easing and layout. The [native bridge](native) uses Core Text and Core Graphics for drawing, AVFoundation for local video input and MP4 writing, and VideoToolbox for compression. [Renderer::draw](src/render/shared.rs) returns the selected frame as borrowed, top-down BGRA pixels. The CLI streams frames directly to the encoder without a directory of intermediate stills.

[MIT License](LICENSE)
