# Using Tideframe

Tideframe renders editable JSON scenes to PNG and H.264 MP4 on an Apple Silicon Mac. Work in the public [tideframe-renderer](https://github.com/matious89pl/tideframe-renderer) checkout. Keep original media and user edits intact.

## First clip

For a request to install and try Tideframe, run this in the repository root. Use the requested short title in place of `Hello Motion`. Pass the title as a single literal argument after `--`. Use an argument array when available so that shell characters in titles stay literal.

```sh
./scripts/quickstart -- 'Hello Motion'
```

This installs the CLI at `build/tools/bin/tideframe` in this checkout, makes a fresh editable copy of the square animation, renders it and reads the movie back through a video layer. No shell profile changes or global package installation are needed.

Read the JSON on stdout. `cli`, `scene`, `preview` and `video` are absolute paths. Expect 120 frames at 30 fps, four seconds and 1080 × 1080 pixels. Open the preview if you can, check title fit and contrast, and return the MP4, preview and editable scene. Distinguish automated checks from anything you saw yourself.

The starter needs macOS 13 or later, an arm64 terminal, Apple command line tools, stable Rust and Python 3.9+ with no extra packages. If a prerequisite is missing, identify it and use the [setup notes](README.md#setup). On a host without Apple Silicon, you can still author JSON. Say which outputs remain unrendered.

## New scenes and revisions

Use the [Tideframe skill](skills/tideframe/SKILL.md) for the edit, inspect, preview and export loop. The [layer guide](docs/layers.md), [JSON Schema](schema/tideframe.schema.json) and [examples](fixtures) describe the supported format. For a custom brief, build the requested composition. The starter is optional.

Use the existing source and CLI for revisions. Save a new version unless the user asked to replace the previous one. The CLI replaces an existing output on success. Pass local assets with `--assets DIR`. Keep generated files under `build/` in this checkout. Keep private inputs out of Git.

## Engine changes

Run `./scripts/check`. For media changes also build release and run `./scripts/smoke` with FFmpeg and ffprobe. Keep the schema, examples and guide consistent with the parser. Test seeking and sequential playback. Preserve atomic file replacement and bounded encoder buffering. Use elapsed export time for end-to-end comparisons. Only the optional Remotion benchmark uses Node and a browser.
