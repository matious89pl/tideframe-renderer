# Reproducing the Cinema benchmark

[Cinema](../fixtures/cinema.json) is an original 18-second motion study with six scenes, each 90 frames long. The input file is shared by the native renderer and an [SVG composition for Remotion](../benchmarks/remotion/index.jsx). Both animate the same geometry, colours, copy, masks and keyframes. This fixture uses system type, rectangles, circular masks and transforms. It has no recorded video, external fonts, audio or transitions. The results describe this workload.

## Measured on Apple M4

Tested on 21 December 2026 on a 10-core Apple M4 with 32 GiB of unified memory, macOS 27.3 arm64. The renderer and main benchmark came from [60a8b78](https://github.com/matious89pl/tideframe-renderer/commit/60a8b78d012163e9aae756dc56a261d0254fdd22). Both used the same Cinema file. The reference ran Remotion 4.0.548 with Node 22.23.4, Chrome Headless Shell 158.0.8127.2 and four concurrent tabs. The software export used FFmpeg 8.1.1.

### Silent MP4

Each row includes process startup, scene setup, drawing, encoding and writing the finished movie. A smaller time is better. File sizes use decimal MB. The speed ratio divides the Remotion median by each workflow's median.

| Workflow | First run | Warm median | Warm range | Frames/s | MP4 | Speed ratio |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Tideframe · VideoToolbox, 8 Mbps target | 1.41 s | **1.46 s** | 1.44–1.48 s | 369.0 | 7.19 MB | 6.27× |
| Tideframe · VideoToolbox, 600 kbps target | 1.39 s | **1.42 s** | 1.40–1.46 s | 380.3 | 1.35 MB | 6.47× |
| Tideframe · x264 | 1.35 s | **1.96 s** | 1.47–2.32 s | 276.1 | 1.45 MB | 4.69× |
| Remotion · x264 | 8.30 s | **9.18 s** | 8.10–9.40 s | 58.8 | 1.36 MB | 1.00× |

Use the last two rows to compare similar encoding settings. Both use medium at CRF 16. The FFmpeg builds and colour conversions can differ. The 600 kbps setting came within 1.1% of the reference file size for this motion study. Footage with fine detail or grain may need a higher bitrate. All five warm rounds are included, even when the first run was faster. The Mac also ran normal background services. Timing variation was most pronounced in the software exports.

### Image agreement

The first warm export of each workflow was paired with the first warm Remotion export. All 540 frames decoded and every presentation timestamp matched. Each score compares two compressed videos. It reflects differences in rendering and encoding. Remotion provides a compressed reference for this particular scene.

| Candidate | Mean RGB SSIM | Lowest RGB SSIM | Frame with lowest score |
| --- | ---: | ---: | ---: |
| Default hardware | 0.99179 | 0.98078 | 358 |
| Hardware at 600 kbps | 0.98725 | 0.96570 | 355 |
| Software x264 | 0.99575 | 0.99048 | 10 |

[Compare the six scene midpoints](comparison.webp) with Remotion on the left and Tideframe at the default settings on the right. Small differences remain around letterforms and coloured edges.

### PNG and startup

The main run measured a fresh CLI process at each resolution. The first 720p invocation populated the reference bundler cache, which later tasks could share. Each warm value is the median of five additional processes.

| PNG size | Tideframe first | Tideframe warm | Remotion first | Remotion warm |
| --- | ---: | ---: | ---: | ---: |
| 1280 × 720 | 24.9 ms | 27.4 ms | 7,117.2 ms | 2,672.0 ms |
| 1920 × 1080 | 27.2 ms | 38.5 ms | 1,966.4 ms | 2,557.4 ms |
| 3840 × 2160 | 62.6 ms | 83.9 ms | 1,895.8 ms | 2,794.3 ms |

**Fresh project test.** On five additional runs at 1920 × 1080, the median time was **368.6 ms** for Tideframe and **8,043.6 ms** for Remotion. Each pair used a new APFS copy of the binary, fixture, reference and installed dependencies including the browser, with an empty project bundler cache. This measures the first launch from a new path and includes any OS launch checks. Copying, compilation, package installation and verification are outside the timer. OS and filesystem caches stay intact. The installed Node executable is shared across runs. All five pairs count.

### Drawing and memory

- The isolated drawing test took **413.5 ms** for 540 frames, or **1,306 frames/s**. The complete default export averaged **369 frames/s** using its median wall time. These measure different work.
- During the default MP4 export, median time spent drawing was 387 ms. Median encoding time was 1,003 ms, including 758 ms of final drain. Median muxing time was 27 ms. The timers overlap.
- The release executable was **790,848 bytes** (772.3 KiB). The optional reference installation occupied 696.8 MiB on disk, including 459.2 MiB for its browser. The executable relies on Apple system frameworks. The reference also needs Node and its libraries. These are different kinds of footprint.
- Median peak RSS reported by macOS was **71.4 MiB** for the default hardware export, 67.8 MiB for hardware at 600 kbps, 415.2 MiB for the software export and 639.5 MiB for Remotion. The tool reports a high-water mark without summing concurrent processes, so these numbers cannot establish total memory savings across process trees.

[All 66 main measurements](../benchmarks/results/apple-m4.json) · [10 fresh-project measurements](../benchmarks/results/startup.json) · [Frame agreement and video hashes](../benchmarks/results/quality.json)

## Running it

Build on an Apple Silicon Mac with a stable Rust toolchain, Apple command line tools, Python 3 and ffprobe. Close other builds and renders. Use the same power mode and keep the machine on the same display and power setup throughout.

```sh
./scripts/cargo build --locked --release
./scripts/bench
```

The default run measures the native workflows only. For the complete comparison, install FFmpeg with libx264 and Node 22.13 or later in the 22.x series. The optional reference uses Remotion 4.0.548. Run these commands from the repository root.

```sh
(
  cd benchmarks/remotion
  npm ci --no-audit --no-fund
  node node_modules/.bin/remotion browser ensure
)
./scripts/bench --remotion --x264 --compact --warm 5
```

The benchmark writes a new directory under `build/bench/`. It contains the exact CLI logs, PNGs, MP4s and a machine-readable `summary.json`. Keep raw logs local, as they can contain absolute paths. Each output is decoded and checked with ffprobe outside the timer. A missing frame, wrong size, wrong format or failed invocation stops the run. The report includes fixture and binary fingerprints, host configuration, tool versions, per-run load averages, resident memory and first-run and warm timings.

The [supplementary startup test](../scripts/bench-startup) uses the same installed tools and requires an APFS checkout. Run `./scripts/bench-startup` separately. It alternates which renderer goes first, removes only the copied project's bundler cache and writes its own report under `build/bench/`. The startup harness is included alongside the results and its SHA-256 digest is recorded with them.

## Checking the pictures

Run the following on the result directory after the measurements have finished. Substitute the path printed by the benchmark for `DIR`. You can also compare a different round by replacing both indices. This comparison uses FFmpeg and ffprobe outside the timer.

```sh
./scripts/compare DIR/remotion-video-1.mp4 DIR/tideframe-video-1.mp4
./scripts/compare DIR/remotion-video-1.mp4 DIR/tideframe-compact-video-1.mp4
./scripts/compare DIR/remotion-video-1.mp4 DIR/tideframe-x264-video-1.mp4
```

The check verifies all 540 timestamps, decodes the pair in planar RGB and records mean and minimum structural similarity (SSIM) across the frames. One is an exact match. Each run also writes a side-by-side contact sheet of the six scene midpoints, a file with every score, and `quality.json` with both MP4 hashes. Inspect text edges, colour, geometry and motion as well as the scores. Different text rasterisers and lossy video encoders can produce visible differences.

## Interpreting the measurements

- **Stills** sample frame 45 at 1280×720, 1920×1080 and 3840×2160. The wall clock starts before spawning the CLI and stops after exit. It includes parsing, asset setup and PNG output.
- **Drawing** uses `profile`. This measures the actual calls to draw 540 frames into memory. It excludes process startup, scene setup, compression and file writing. Each scene's median measures 90 draws. There is no equivalent isolated browser draw measurement in this test.
- **MP4** covers a complete 540-frame, silent 1280×720 export. All paths produce H.264, 4:2:0, 30 fps with a duration of exactly 18 seconds. Remotion uses four concurrent tabs and libx264, preset medium, CRF 16. Tideframe offers the same software codec settings and a separate default hardware path with an 8 Mbps target. The additional `--compact` hardware run targets 600 kbps, chosen after an untimed export to approximate the browser output size for this particular fixture. Output size, colour conversion and encoder implementations differ. Compare wall time against wall time.
- **Sampling** starts a fresh process for every measurement and rotates the order of workflows. Round zero is the first invocation per task. It may already benefit from OS, browser or bundler caches. No cache purge or machine reboot is performed. Warm medians exclude round zero. End-to-end throughput is the frame count divided by median elapsed seconds. Speedup is the reference median divided by the corresponding Tideframe median.
- **Memory** is the high-water RSS from macOS `/usr/bin/time -lp`. It does not sum concurrent child processes. Browser and software encoder processes can use additional memory. The native executable size omits OS frameworks. The optional reference dependency directory includes its browser and excludes the bundler cache. Node itself is measured separately.
- **Stage timings** come from the Rust caller. `draw_ms` covers scene sampling. `submit_ms` includes frame submission and backpressure. Hardware `encode_ms` includes setup, pixel copies, submission and draining, with `copy_ms` and `drain_ms` as subsets. `mux_ms` covers writer setup, appends and finalisation. Software encoding includes FFmpeg muxing. These timers can overlap. Use external wall time for comparisons.

## Comparison with other projects

For context, [ZeroChrome](https://github.com/codejunkie99/zerochrome#verified-benchmarks-linux-x86-64-4-cores) reports 47.83 ms for a cold 1080p still and 22.35 frames/s for its 720p MP4, with drawing alone at 150.65 frames/s. Its published test uses a different scene, engine, startup procedure and four-core x86-64 Linux host. The values describe separate experiments. Only the local Remotion comparisons above support speed ratios.
