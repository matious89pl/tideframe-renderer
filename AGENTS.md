# Working with Tideframe

For a new video, start with [the layer guide](docs/layers.md) and [the composition schema](schema/tideframe.schema.json). Use a JSON composition and local assets. The renderer runs on Apple Silicon macOS with a stable Rust toolchain and Apple command line tools.

1. Run `./scripts/cargo build --locked --release` from the repository root.
2. Run `./target/release/tideframe inspect fixtures/studio.json --json` to see the timeline. Replace the fixture with your composition. Frames are zero-based. The end of each scene is exclusive.
3. Render a PNG before encoding. The command `./target/release/tideframe still fixtures/studio.json 60 build/preview.png --size 540x540` samples the middle of the square example. Use a matching aspect ratio and check the first frame, key poses, text, cut points and last frame.
4. Render with `./target/release/tideframe render fixtures/studio.json build/example.mp4`. Read the JSON printed on stdout. Errors go to stderr with nonzero status. For local images and video pass `--assets DIR`. Keep source paths relative to that directory. Use an unused output path unless replacement is intended.
5. Check the encoded movie and frame count. Use `profile` for draw-only measurements. Compare complete workflows using wall time for the same frames, dimensions, codec and machine.

Keep generated outputs, local media and private material out of Git. The default renderer needs no browser, network service or JavaScript runtime. FFmpeg is optional for audio and software H.264. Node and Chrome are only for the optional Remotion benchmark.

For engine changes run `./scripts/check`. For media changes also build release and run `./scripts/smoke` with FFmpeg and ffprobe. Keep the JSON schema, examples and guide consistent with the parser. Test seeking and sequential playback. Preserve atomic output replacement and bounded encoder buffering.
