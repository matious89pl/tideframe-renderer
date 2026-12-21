# Reproducing the Cinema benchmark

[Cinema](../fixtures/cinema.json) is an original 18-second motion study with six scenes, each 90 frames long. The input file is shared by the native renderer and an [SVG composition for Remotion](../benchmarks/remotion/index.jsx). Both animate the same geometry, colours, copy, masks and keyframes. This fixture uses system type, rectangles, circular masks and transforms. It has no recorded video, external fonts, audio or transitions. The results describe this workload.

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

The choice of still resolutions, runtime footprint, frame throughput and export measurements was inspired by [ZeroChrome’s published benchmarks](https://github.com/codejunkie99/zerochrome#verified-benchmarks-linux-x86-64-4-cores). That project measured a different workload on four-core x86-64 Linux. Its published numbers cannot establish a relative speedup on this Mac. This benchmark uses original scenes and implementations and requires no ZeroChrome code.
