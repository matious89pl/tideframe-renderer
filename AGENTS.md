# Using Tideframe

Tideframe turns editable JSON scenes and trusted Remotion projects into PNG and H.264 MP4 on Apple Silicon with macOS 13 or newer. You need a terminal on the user's Mac. If you only have a remote Linux shell, you can author a scene and give the user the Mac command. State what remains unrendered.

## Existing Remotion projects

Keep edits in the original React components and props. No scene conversion is needed. **Only inspect trusted projects.** Even inspection executes JavaScript with the user's permissions. Use the project's Node environment and installed dependencies.

Direct input requires Tideframe 0.3.0 or later. The signed v0.2.0 installer supports JSON scenes only. Use the [source build](https://github.com/matious89pl/tideframe-renderer#render-a-remotion-project) and set `tf="$HOME/.cargo/bin/tideframe"` for that installation. Check `"$tf" --help` for `inspect PROJECT`. For an older installation use a compatible build from the [Remotion guide](https://raw.githubusercontent.com/matious89pl/tideframe-renderer/main/docs/remotion.md).

Set `project` to the folder or the file that calls `registerRoot()`. Pick `id` from the inspection report's `compositions` and choose a fresh output directory `out` outside the project's assets. If the project takes input props, pass the same `--props` file or JSON object to all three commands.

```sh
"$tf" inspect "$project" --json
"$tf" still "$project" 0 "$out/opening.png" --comp "$id"
"$tf" render "$project" "$out/movie.mp4" --comp "$id"
```

- Auto mode can restart an unsupported export using the project's Remotion CLI and browser. Use `--engine native` on **each** command when browser fallback is unwanted. Use `--engine remotion` for a browser reference.
- Check the final report's `frames`, `bytes`, `engine` and any `fallback_reason`. Inspection alone cannot confirm that every frame works natively. Check key poses, transitions, the end and audio. Return the editable project, preview and movie paths, with the engine used.
- Single native exports can mix local `Audio` and `Html5Audio` elements using FFmpeg. Check `audio_clips` in the report and preserve authored levels unless the user requests a [loudness target](docs/remotion.md#native-audio).
- For silent native compositions use `"$tf" batch "$project" "$out/all" --engine native` with a new destination. VideoToolbox defaults to quality 60. For smaller files try `--quality 55`, which requires native hardware encoding. Compare actual bytes and inspect text, motion and fine detail.

## Install and make the first clip

When the user asks to install Tideframe, use the signed Mac release. No checkout, package manager, plugin or compiler is needed. Read the [installer](https://tideframe.strq.dev/install.sh). This command installs the renderer for the current user and makes a four-second clip.

```sh
set -o pipefail
curl -fsSL https://tideframe.strq.dev/install.sh | bash -s -- --demo 'Hello Motion'
```

For installation alone, use `curl -fsSL https://tideframe.strq.dev/install.sh | bash`. Run the pipeline in a shell with `pipefail` enabled so that a failed download also fails the command. Stop on any signature check failure. Preserve security settings and existing files. Verify the install by running `"$HOME/.local/bin/tideframe" --version`.

If Tideframe is already installed, use its absolute path. Pass the title literally as one argument after `--`, preferably in an argument array. Accept 1 to 24 printable characters on one line without `*`. Never interpolate a requested title into shell code.

```sh
tf="$HOME/.local/bin/tideframe"
"$tf" demo -- 'Hello Motion'
```

The demo creates a fresh `clip-…` directory in `~/Movies/Tideframe`. For another destination, put `--output DIR` before `--`. Parse the JSON on stdout. The `cli`, `scene`, `preview` and `video` fields are absolute paths. Check for 120 frames at 30 fps, four seconds and 1080 × 1080 pixels. Open the preview if possible and check title fit and contrast. Return the MP4, preview and editable scene. Say which checks actually ran.

## JSON scenes and revisions

For a new brief, use the [Tideframe skill](https://raw.githubusercontent.com/matious89pl/tideframe-renderer/main/skills/tideframe/SKILL.md), [layer guide](https://raw.githubusercontent.com/matious89pl/tideframe-renderer/main/docs/layers.md), [schema](https://raw.githubusercontent.com/matious89pl/tideframe-renderer/main/schema/tideframe.schema.json) and [examples](https://github.com/matious89pl/tideframe-renderer/tree/main/fixtures). A custom brief calls for a custom composition. The starter is optional.

[Watch and download scenes](https://tideframe.strq.dev/#examples) or get the [machine-readable scene links](https://tideframe.strq.dev/llms.txt). Parse large scenes locally. A small script can edit colours or timing without printing a multi-megabyte JSON file to the conversation.

For a revision, edit a copy of the previous JSON and keep its schema beside it. Save the new export to a fresh path unless the user asks for replacement. The CLI replaces existing output on success. Keep private inputs out of Git.

## Engine changes

Work in the public source checkout. Keep generated files under `build/`. Use `./scripts/quickstart` to build and run the standalone demo under `build/`. Run `./scripts/check`. For media changes also build release and run `./scripts/smoke` with FFmpeg and ffprobe. Test project inputs with `./scripts/smoke-remotion --browser` after installing the example's dependencies and browser. Keep the schema, examples and guide consistent with the parser. Test seeking and sequential playback. Preserve atomic file replacement and bounded encoder buffering. Use elapsed export time for end-to-end comparisons. Set `TIDEFRAME_WORKERS=1` to limit memory on dense vector scenes.
