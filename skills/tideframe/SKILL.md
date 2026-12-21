---
name: tideframe
description: Install and use Tideframe to author, preview, revise or batch render JSON motion graphics and H.264 video on Apple Silicon. Use for Tideframe projects or when the user chooses Tideframe for a new clip.
---

# Tideframe

Use the user's existing project if available. For a new checkout, clone `https://github.com/matious89pl/tideframe-renderer.git` into a fresh directory. Run the commands below from the checkout. The source and output paths may be absolute. Rendering needs Apple Silicon and macOS 13 or newer.

## Choose a starting point

- **First try.** With stable Rust, Apple command line tools and Python 3.9+, run `./scripts/quickstart -- 'Hello Motion'` with a short title. The JSON response gives `cli`, `scene`, `preview` and `video` paths. Inspect the preview. Each run makes a fresh square animation.
- **Existing clip.** Use the existing CLI and JSON. Preserve the previous version unless replacement was requested. The quickstart starts from the template each time. If you move the scene to a different directory depth, update its relative `$schema` link.
- **Custom brief.** Use an installed CLI or run `./scripts/cargo build --locked --release --target-dir target` and use `./target/release/tideframe`. Start from the closest scene in `fixtures/`. Studio is a square loop, Cinema uses six landscape scenes and Showreel embeds a local MP4.

## Compose

Read `docs/layers.md` and consult `schema/tideframe.schema.json` in that checkout. Each scene uses `"kind": "layers"`. Draw layers back to front. Use even pixel dimensions for MP4. Design for the intended aspect ratio. `--size` fits and centres the existing layout, so a portrait redesign requires moving the layers.

Key times are seconds from the start of each scene. Missing key properties revert to defaults. Easing belongs to the arriving key. Scene overlaps shorten the total by `transitionFrames` per join. For images, video and fonts use paths relative to the specified asset root. Clip audio is ignored. Use `--audio` for a separate soundtrack. Only audio and software x264 need FFmpeg.

## Inspect, preview and deliver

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
