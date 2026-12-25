Tideframe for Apple Silicon
macOS 13 or later

Double-click Install Tideframe. Give your clip a short title and choose
Install & Make Clip. Show in Finder takes you to the MP4, preview, editable
scene.json and its schema in a new folder under ~/Movies/Tideframe.

Install Only copies just the renderer to ~/.local/bin/tideframe. You can
eject the disk image after installation. No administrator access, compiler
or changes to your shell profile are needed.

From Terminal, try

    ~/.local/bin/tideframe demo -- 'Blue Hour'
    ~/.local/bin/tideframe --help

Already have a Remotion project? From its root, with Node and the
project's dependencies installed, run these commands in Terminal.
Only use projects you trust. Inspection runs the project's code.
Replace MyVideo with a composition ID from the first command. Use a
fresh output path to avoid replacing an existing movie.

    ~/.local/bin/tideframe inspect . --json
    ~/.local/bin/tideframe render . movie.mp4 --comp MyVideo

Check the reported engine. Some projects use their Remotion CLI and
browser. Add --engine native to require native rendering. See the
project guide for audio and limits.
https://github.com/matious89pl/tideframe-renderer/blob/main/docs/remotion.md

To remove the renderer, delete ~/.local/bin/tideframe. Your clips stay
where you saved them.

Examples, agent instructions and the source code are at
https://github.com/matious89pl/tideframe-renderer
