# Rendering the same React project on Apple M4

**4.72× faster with matching x264 settings** on this 18-second film. Tideframe 0.3.0 took 1.90 s from launch to finished MP4, against 8.98 s with Remotion 4.0.548. That saved 7.08 s per export. Tideframe’s default hardware path took 1.42 s and produced a file 13.2% smaller than the Remotion export.

Both CLIs execute the original [Cinema JSX entry](../benchmarks/remotion/index.jsx). It uses React, Remotion, SVG and [JSON scene data](../fixtures/cinema.json) for six 90-frame studies of shapes, masks and system type. Tideframe evaluates the components in Node and draws with its native renderer. The benchmark requires `--engine native` and rejects browser fallback. A separate [standalone TSX example](remotion.md#example-with-no-scene-file) shows a project that uses no JSON scene data.

[Raw runs and settings](../benchmarks/results/apple-m4.json) · [Frame comparisons](../benchmarks/results/quality.json) · [Startup runs](../benchmarks/results/startup.json) · [Measured code](https://github.com/matious89pl/tideframe-renderer/tree/d6ff8d857520b99118cbd07d49a7a93e6df1927b)

## Complete MP4 exports

![Time and file size for four exports from the same JSX](benchmark.svg)

Each output is 540 silent frames, 1280 × 720 at 30 fps, H.264 4:2:0. The wall clock includes startup, project loading, drawing, encoding, muxing and exit. We timed one first invocation and five additional runs per workflow. Each command starts a fresh process and the order rotates. The comparisons use medians of all five warm runs. Ratios use unrounded times, and sizes use decimal MB.

| Same JSX entry | First | Warm median | Warm range | Speedup | Time saved | MP4 | Size vs Remotion |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Remotion · x264 | 15.31 s | 8.98 s | 8.62–9.10 s | 1.00× | — | 1.36 MB | — |
| Tideframe · x264 | 2.03 s | 1.90 s | 1.64–2.08 s | **4.72×** | 78.8% | 1.45 MB | 6.3% larger |
| Tideframe · VideoToolbox, default | 1.61 s | 1.42 s | 1.39–1.48 s | **6.34×** | 84.2% | 1.18 MB | 13.2% smaller |
| Tideframe · VideoToolbox, compact | 1.40 s | 1.37 s | 1.36–1.51 s | **6.55×** | 84.7% | 1.04 MB | 23.2% smaller |

**Matched software.** Both CLIs use libx264 at CRF 16 with the medium preset. Remotion runs four Chromium tabs. Tideframe uses local FFmpeg. Encoder builds, colour conversion and text rendering can still differ.

**Hardware.** VideoToolbox uses quality 60 by default. `--quality 55` reduced output by another 11.6% compared with the Tideframe default on this clip. These two rows include the benefit of switching encoders. Check text edges, gradients and moving detail before choosing a lower quality setting.

**Scope.** This is one Mac running one public motion study, with no recorded footage, audio, fonts to download or complex page layout. Other projects can have different bottlenecks. Projects that use the browser fallback can pay for both the native attempt and the browser render. First invocations can share OS or tool caches. We did not reboot the Mac or clear shared caches.

### Image agreement

We paired each first warm MP4 with the first warm Remotion export. FFmpeg converted each decoded stream to planar RGB before calculating structural similarity (SSIM) for every frame. The comparison includes both rendering and compression differences. A score of 1 indicates exact agreement on this metric.

| Tideframe input | Mean RGB SSIM | Lowest frame score | Frame index |
| --- | ---: | ---: | ---: |
| JSX · x264 | 0.99575 | 0.99048 | 10 |
| JSX · VideoToolbox quality 60 | 0.98597 | 0.97133 | 355 |
| JSX · VideoToolbox quality 55 | 0.98457 | 0.96828 | 355 |

[View all six scene midpoints](comparison.webp) with Remotion on the left and default Tideframe on the right. Small differences appear around glyphs and coloured edges. The [quality report](../benchmarks/results/quality.json) includes per-scene scores, both MP4 hashes and the separate JSON comparisons.

### PNG stills

All stills use frame 45 of the same JSX entry. The main run starts with video exports, so later stills can benefit from a populated project cache.

| Frame size | Tideframe first | Tideframe warm | Remotion first | Remotion warm |
| --- | ---: | ---: | ---: | ---: |
| 1280 × 720 | 198.4 ms | 225.1 ms | 2,274.2 ms | 2,194.8 ms |
| 1920 × 1080 | 174.9 ms | 157.9 ms | 2,345.0 ms | 1,824.0 ms |
| 3840 × 2160 | 193.7 ms | 202.7 ms | 1,969.4 ms | 2,012.0 ms |

A [separate startup test](../scripts/bench-startup) used a fresh APFS copy for each of five rounds. Each copy included installed dependencies and Chrome Headless Shell, with the project’s bundler cache removed. Median time to a 1080p PNG was 419.7 ms from JSX in Tideframe and 8,112.2 ms in Remotion. Only the temporary copy’s cache is removed. OS caches remain available.

### Direct JSON input

Tideframe can also render the underlying [Cinema scene](../fixtures/cinema.json) directly, without Node. These measurements are separate from the same-JSX speedups above.

| JSON path | Warm median | MP4 |
| --- | ---: | ---: |
| x264 · CRF 16, medium | 1.89 s | 1.45 MB |
| VideoToolbox · quality 60 | 1.26 s | 1.18 MB |
| VideoToolbox · quality 55 | 1.25 s | 1.04 MB |

### What the timer covers

The [harness](../scripts/bench) wraps each command in macOS `/usr/bin/time -lp`. It checks the result outside the timer. Every movie must decode with exactly one silent H.264 stream and a presentation timestamp of `frame / 30` at each frame. The report records arguments as settings, input hashes, output hashes, tool versions, system load, elapsed time and peak resident memory. The reported memory is a single high-water reading and omits the total across child processes.

The separate `profile` command skips encoding. For JSX, the median outer time to evaluate and draw all frames was 574 ms. The median internal draw timer alone was 421 ms. Drawing, producer work and encoding can overlap. Adding these timers would misstate elapsed time. The speedups above use the external wall clock for complete exports.

## Reproduce the measurements

The measured machine was a 10-core Apple M4 with 32 GB of memory on macOS 27.3. The release build used stable Rust. Other versions were Node 22.23.4, React 19.3.1, Remotion 4.0.548, Chrome Headless Shell 158.0.8127.2 and FFmpeg / ffprobe 8.1.1.

Use an Apple Silicon Mac with Apple command line tools, stable Rust, Python 3, a compatible Node installation, FFmpeg with libx264 and ffprobe. Start with a clean checkout and default worker settings. The demo and benchmark dependencies have their own licences.

```sh
./scripts/cargo build --release --locked
(
  cd benchmarks/remotion &&
  npm ci --no-audit --no-fund &&
  node node_modules/.bin/remotion browser ensure
)
./scripts/bench --warm 5 --react --remotion --x264 --compact
```

The benchmark prints a new directory under `build/bench/`. It contains logs, PNGs, MP4s and `summary.json`. To run just the movie commands, append `--video-only`. The files in `benchmarks/results/` are the recorded run, separate from local output.

Use the directory printed by the main benchmark in place of `DIR` below. `--run` checks the first warm movie hashes against the timed results, verifies every timestamp and writes `quality.json`, per-frame scores and contact sheets under `build/comparisons/`. The two-file form compares any other pair of Cinema exports. The supplementary startup test requires APFS.

```sh
./scripts/compare --run DIR
./scripts/compare DIR/remotion-video-2.mp4 DIR/tideframe-react-video-2.mp4
./scripts/bench-startup
```
