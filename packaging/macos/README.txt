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

To remove the renderer, delete ~/.local/bin/tideframe. Your clips stay
where you saved them.

Examples, agent instructions and the source code are at
https://github.com/matious89pl/tideframe-renderer
