---
name: tideframe
description: Install and use Tideframe to render a trusted Remotion React project directly or author, preview, revise and batch render JSON motion graphics on Apple Silicon. Use when the user chooses Tideframe for Remotion exports, scene revisions or new clips.
---

# Tideframe

Use the user's existing project and renderer when available. Rendering needs Apple Silicon and macOS 13 or newer. A signed installation uses `tf="$HOME/.local/bin/tideframe"`. Check `"$tf" --version`. The standalone demo needs no checkout.

## Choose a starting point

- **Existing Remotion project.** Use the direct workflow below. Keep edits in the original JSX or TSX.
- **Install.** If the user requests installation, follow the [agent guide](https://raw.githubusercontent.com/matious89pl/tideframe-renderer/main/AGENTS.md) and review the [installer](https://tideframe.strq.dev/install.sh). Use the command below to install without rendering. Stop on any download or signature failure.
- **First clip.** Run `"$tf" demo -- 'Hello Motion'` with the user's title as one literal argument, up to 24 printable characters without asterisks. The JSON gives `cli`, `scene`, `preview` and `video` paths. Inspect the preview.
- **Existing JSON clip.** Edit the previous scene, preserving the original and its assets. The demo starts over each time. Keep `tideframe.schema.json` beside a moved scene.
- **Custom brief.** Start from [Studio](https://raw.githubusercontent.com/matious89pl/tideframe-renderer/main/fixtures/studio.json) for a square loop, [Cinema](https://raw.githubusercontent.com/matious89pl/tideframe-renderer/main/fixtures/cinema.json) for a six-scene landscape film or [Showreel](https://raw.githubusercontent.com/matious89pl/tideframe-renderer/main/fixtures/showreel.json) to embed a local MP4. Download the individual JSON files you need. The [website index](https://tideframe.strq.dev/llms.txt) pairs each film with its editable JSON. Parse large scenes locally and only read the relevant pieces into context.

```sh
set -o pipefail
curl -fsSL https://tideframe.strq.dev/install.sh | bash
```

## Render a Remotion project

Read the [project guide](https://raw.githubusercontent.com/matious89pl/tideframe-renderer/main/docs/remotion.md). Check that `"$tf" --help` includes `inspect PROJECT`. Direct input requires Tideframe 0.3.0 or later. The guide includes source build instructions for users with older installations. Even inspection executes JavaScript. Only run trusted projects with their Node dependencies installed.

Set `project` to the directory or the file that calls `registerRoot()`. Choose `id` from the inspection report's `compositions`. Set `out` to a fresh directory outside the project's assets and dependencies. Use the same `--props` object or file for all commands when applicable.

```sh
"$tf" inspect "$project" --json
"$tf" still "$project" 0 "$out/opening.png" --comp "$id"
"$tf" render "$project" "$out/movie.mp4" --comp "$id"
```

Check the result's `engine`, frame count and any `fallback_reason`. The default can retry an entire composition in Remotion, including audio. Choose `--engine remotion` when the original browser appearance is essential. Use `--engine native` on each command to require native rendering. Check the opening, key transitions and end. Return the editable project, preview and movie paths. No intermediate scene conversion is needed.

For a trusted project whose compositions are silent and all work natively, export them together with `"$tf" batch "$project" "$out/all" --engine native`. Choose a new directory. Keep the assets stable. Matching endings can share encoded frames. Inspect the batch frame counts and the transitions in each variant.

For local MP4 or MOV footage, use a muted `OffthreadVideo` with `staticFile()` and explicit dimensions. For a single native movie, keep local `Audio` or `Html5Audio` tracks in React. FFmpeg mixes them with sequence timing and volume changes. Check `audio_clips`. Omit loudness controls for authored levels or use `--audio-lufs -16` for a requested mastering target. Add `--audio MUSIC` only to a silent timeline for a separate soundtrack.

VideoToolbox defaults to quality 60. Try `--quality 55` for smaller files or `--quality 70` for more detail. Use `--bitrate BPS` for a target rate. These choices are mutually exclusive and require native hardware. Verify `bytes` in the output report and inspect the movie.

## Compose a JSON scene

Read the [layer guide](https://raw.githubusercontent.com/matious89pl/tideframe-renderer/main/docs/layers.md) and consult the [schema](https://raw.githubusercontent.com/matious89pl/tideframe-renderer/main/schema/tideframe.schema.json). Each scene uses `"kind": "layers"`. Draw layers back to front. Use even pixel dimensions for MP4. Design for the intended aspect ratio. `--size` fits and centres the existing layout, so a portrait redesign requires moving the layers.

Key times are seconds from the start of each scene. Missing key properties revert to defaults. Easing belongs to the arriving key. Scene overlaps shorten the total by `transitionFrames` per join. For images, video and fonts use paths relative to the specified asset root. Clip audio is ignored. Use `--audio` for a separate soundtrack. Only audio and software x264 need FFmpeg.

## Inspect, preview and deliver JSON scenes

For a revision, set `tf` to the CLI, `scene` to the new or edited JSON, `assets` to its asset directory and `out` to a fresh output directory. If the project has no external media, omit `--assets "$assets"`.

```sh
"$tf" inspect "$scene" --json
"$tf" still "$scene" 0 "$out/opening.png" --assets "$assets"
"$tf" render "$scene" "$out/movie.mp4" --assets "$assets"
```

1. Read the timeline. Frames start at zero, scene ends are exclusive and the final frame is `frames - 1`. Inspection validates structure without opening the media.
2. Preview the first frame, main poses, cuts and end as appropriate. Check wrapping, contrast and cropping. Adjust and rerender when needed. Use smaller previews of the same aspect ratio for iteration.
3. Compare the export's `frames` with the inspected count and check that the file exists. For an independent check, use `avmediainfo "$out/movie.mp4"` on macOS or decode with ffprobe if available. Report any failed or skipped verification. Return the video, relevant PNGs and editable JSON paths.

For variants use `"$tf" batch "$specs" "$out" --assets "$assets"` with one JSON per file and distinct IDs. Keep matching timelines and later scenes identical for shared-tail reuse. Use `profile` to measure drawing alone.
