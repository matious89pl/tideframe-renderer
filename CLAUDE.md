# Tideframe

Read [AGENTS.md](https://raw.githubusercontent.com/matious89pl/tideframe-renderer/main/AGENTS.md) before starting. Use the signed Mac installer when the user asks to install. For a first clip with an installed renderer, run `"$HOME/.local/bin/tideframe" demo -- 'Hello Motion'` with the user's short title as a literal argument. Read the JSON paths, check the preview and return the video and editable scene.

For an existing Remotion project, keep the original React source editable and follow the [direct project guide](https://raw.githubusercontent.com/matious89pl/tideframe-renderer/main/docs/remotion.md). Even inspection runs code, so use trusted projects only. With Tideframe 0.3.0 or later, inspect the project folder or registration entry, select an ID with `--comp` and render with the same props. Use `--engine native` on every command to disallow browser fallback. Report the engine used and any fallback reason. Skip scene conversion.

For custom JSON projects and revisions use the [Tideframe skill](https://raw.githubusercontent.com/matious89pl/tideframe-renderer/main/skills/tideframe/SKILL.md) and [layer guide](https://raw.githubusercontent.com/matious89pl/tideframe-renderer/main/docs/layers.md). This project uses the standard [MIT License](LICENSE).
