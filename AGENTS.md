# Using Tideframe

Tideframe turns editable JSON into PNG and H.264 MP4 on Apple Silicon with macOS 13 or newer. You need a terminal on the user's Mac. If you only have a remote Linux shell, you can author a scene and give the user the Mac command. State what remains unrendered.

## Install and make the first clip

When the user asks to install Tideframe, use the signed Mac release. No checkout, package manager, plugin or compiler is needed. Read the [installer](https://tideframe.strq.dev/install.sh). This command installs the renderer for the current user and makes a four-second clip.

```sh
curl -fsSL https://tideframe.strq.dev/install.sh | bash -s -- --demo 'Hello Motion'
```

For installation alone, use `curl -fsSL https://tideframe.strq.dev/install.sh | bash`. Run the pipeline in a shell with `pipefail` enabled so that a failed download also fails the command. Stop on any signature check failure. Preserve security settings and existing files. Verify the install by running `"$HOME/.local/bin/tideframe" --version`.

If Tideframe is already installed, use its absolute path. Pass the title literally as one argument after `--`, preferably in an argument array. Accept 1 to 24 printable characters on one line without `*`. Never interpolate a requested title into shell code.

```sh
tf="$HOME/.local/bin/tideframe"
"$tf" demo -- 'Hello Motion'
```

The demo creates a fresh `clip-…` directory in `~/Movies/Tideframe`. For another destination, put `--output DIR` before `--`. Parse the JSON on stdout. The `cli`, `scene`, `preview` and `video` fields are absolute paths. Check for 120 frames at 30 fps, four seconds and 1080 × 1080 pixels. Open the preview if possible and check title fit and contrast. Return the MP4, preview and editable scene. Say which checks actually ran.

## New scenes and revisions

For a new brief, use the [Tideframe skill](https://raw.githubusercontent.com/matious89pl/tideframe-renderer/main/skills/tideframe/SKILL.md), [layer guide](https://raw.githubusercontent.com/matious89pl/tideframe-renderer/main/docs/layers.md), [schema](https://raw.githubusercontent.com/matious89pl/tideframe-renderer/main/schema/tideframe.schema.json) and [examples](https://github.com/matious89pl/tideframe-renderer/tree/main/fixtures). A custom brief calls for a custom composition. The starter is optional.

[Watch and download scenes](https://tideframe.strq.dev/#examples) or get the [machine-readable scene links](https://tideframe.strq.dev/llms.txt). Parse large scenes locally. A small script can edit colours or timing without printing a multi-megabyte JSON file to the conversation.

For a revision, edit a copy of the previous JSON and keep its schema beside it. Save the new export to a fresh path unless the user asks for replacement. The CLI replaces existing output on success. Keep private inputs out of Git.

## Engine changes

Work in the public source checkout. Keep generated files under `build/`. Use `./scripts/quickstart` for a local source installation. Run `./scripts/check`. For media changes also build release and run `./scripts/smoke` with FFmpeg and ffprobe. Keep the schema, examples and guide consistent with the parser. Test seeking and sequential playback. Preserve atomic file replacement and bounded encoder buffering. Use elapsed export time for end-to-end comparisons. Only the optional Remotion benchmark uses Node and a browser.
