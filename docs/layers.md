# Composing with layers

Start with [the square motion study](../fixtures/studio.json). Its four-second loop uses only text and shapes. From the repository root, render the opening, the midpoint and the full 120 frames with these commands.

```sh
./scripts/cargo build --locked --release
tf=./target/release/tideframe
"$tf" still fixtures/studio.json 0 build/studio-cover.png --assets build
"$tf" still fixtures/studio.json 60 build/studio-mid.png --assets build
"$tf" render fixtures/studio.json build/studio.mp4 --assets build
"$tf" render fixtures/showreel.json build/showreel.mp4 --assets build
```

[Showreel](../fixtures/showreel.json) uses the exported square video as a rotating tile in a 1920×1080 composition. [Cinema](../fixtures/cinema.json) shows six more animated scenes without any external assets. Point your editor at the [JSON Schema](../schema/tideframe.schema.json) for completion, or put `"$schema": "../schema/tideframe.schema.json"` in a file under `fixtures/`.

A `layers` scene draws its array from back to front over the theme background. The following complete composition fades a title in while a circle passes behind it.

```json
{
  "id": "Orbit",
  "width": 1280, "height": 720, "fps": 30,
  "theme": "dark", "transitionFrames": 0,
  "scenes": [{
    "kind": "layers", "duration": 3,
    "layers": [
      {
        "type": "rect", "x": 640, "y": 360,
        "width": 360, "height": 360, "radius": 180, "colour": "#264CB2",
        "keys": [{"at": 0, "dx": -380}, {"at": 3, "dx": 380}]
      },
      {
        "type": "text", "x": 640, "y": 360,
        "text": "Orbit", "size": 160, "weight": 700, "tracking": -5,
        "keys": [{"at": 0, "dy": 70, "opacity": 0}, {"at": 0.6, "ease": "spring"}]
      }
    ]
  }]
}
```

## Coordinates and timing

Use the composition's actual pixels, measured right and down from its top left. Changing the aspect ratio requires positioning the layers for that canvas. Every layer takes an anchor `x` and `y`. Shapes, images and videos use their centre. Text uses the vertical centre of the text block and the chosen horizontal alignment.

- `start` is inclusive and defaults to zero. `end` is exclusive and defaults to the end of the scene. Both use seconds from the start of the scene.
- `clip` optionally masks a layer to a fixed rectangle `[left, top, width, height]` in canvas pixels. The layer can move underneath it.
- `keys` is optional. Give each key an `at` time in seconds from the start of the scene, in strictly increasing order. Time is independent of the visibility window. Poses hold before the first and after the last key.
- Each key describes a complete pose. Omitted values return to their defaults. `dx`, `dy` and clockwise `rotate` in degrees default to zero. Uniform `scale` and `opacity` default to one. Rotation and scaling pivot around the anchor. A zero scale or opacity hides the layer.
- `ease` on the **destination** key determines how the layer arrives. The default `smooth` eases in and out. `linear` maintains constant speed, `spring` overshoots slightly and `hold` jumps at the key. Use a single key for a static transform.

## Scenes and fades

Each scene runs for `round(duration × fps)` frames. The first frame has index zero. With `transitionFrames` set to 9, the last nine frames of a scene overlap the first nine of the next. The incoming scene starts at opacity 0 and reaches 1 exactly when the outgoing scene ends. Layers composite within each scene before blending. Each middle scene needs room for both fades. Set the value to zero for a cut.

Run `tideframe inspect FILE.json --json` to validate the structure and see the frame ranges. Inspection does not load external files. Use `still` to check real assets. To sample the whole animation without encoding, use `profile`. The output is JSON and includes the per-scene frame counts and drawing time. An overlap is counted once with the outgoing scene.

## Content

| Type | Required fields besides the anchor and type | Options |
| --- | --- | --- |
| `rect` | `width`, `height`, `colour` | `radius` rounds corners. Use half the side of a square for a circle. A positive `stroke` draws an outline in place of the fill. |
| `image` | `file`, `width`, `height` | `radius` clips corners. The image stretches to fit the rectangle, so use the source aspect ratio to preserve proportions. |
| `video` | `file`, `width`, `height` | Local MOV or MP4. `radius`, `offset`, `speed` and `loop` are optional. The image stretches to fit the rectangle. |
| `text` | `text`, `size` | `weight` accepts 400, 500, 600, 700 or 800 and defaults to 600. `align` accepts `left`, `centre` (default) or `right`. `tracking` sets extra letter spacing. `leading` sets the distance between lines. `width` enables balanced word wrapping. Explicit newlines work with or without wrapping. |

Use `#RRGGBB` colours. Text defaults to the theme ink and accent. Override them with `colour` and `accent`. Surround a word with asterisks to highlight it, as in `"In *motion*"`.

## Type and media

To use a particular weight from a brand font, set `"font": "fonts/Display-Bold.ttf"` on the text layer and omit `weight`. Core Text loads the face from local data for that canvas. Use a single static face in a supported format, such as TTF, OTF or WOFF2. For system text, choose a numeric weight and omit `font`. The renderer selects local faces only when referenced in the JSON.

Images, videos and fonts resolve relative to the asset directory. For example, `"file": "art/cover.png"` uses the image inside its `art` subdirectory. Absolute paths, parent traversal and symlinks pointing outside the directory are rejected. Assets stay local. Keep generated files under `build/`.


Video uses the first video track, its actual presentation timestamps and the recorded orientation. A layer starts playing when it becomes visible according to `start`. The optional source `offset` is in seconds relative to the start of the video track. Use `speed` for the playback multiplier. The default is 1. After reaching the end it holds the last sample, or repeats from the offset when `loop` is true. Seeking backwards can require a decoder restart. Decoded images and video readers are retained for the current scenes, including both sides of any crossfade. Fonts and text layout caches persist for the composition. Embedded audio is ignored. Add one explicit soundtrack with `--audio`.

For example, this layer enters one second into its scene, plays from two seconds into a local clip and runs at half speed. Its rounded corners stay attached to the video. The fixed clip masks the moving tile.

```json
{
  "type": "video", "file": "clips/intro.mov",
  "x": 640, "y": 360, "width": 960, "height": 540, "radius": 32,
  "clip": [160, 90, 960, 540],
  "start": 1, "offset": 2, "speed": 0.5, "loop": true,
  "keys": [{"at": 1, "dx": -960}, {"at": 1.7}]
}
```

Source media and canvas sizes are limited to 8192 pixels on either side and 33,554,432 pixels overall. A hardware encoder may impose smaller limits. Author on an even-sized canvas for H.264. `--size` fits and centres the original design, filling any margins with the theme background. A single layer can extend outside the canvas.

## Batch variants

Put one JSON composition per file in a directory. Choose distinct IDs using only letters, digits, hyphens and underscores. IDs are case-insensitive for collision checks. Batch output names are `ID.mp4`.

```sh
"$tf" batch build/variants build/exports --assets assets > build/exports.json
```

When only the opening differs, matching jobs can share compressed frames after the first scene ends. The overlap belongs to the opening so each version keeps its own fade. The render report includes `output_frames`, `rendered_frames` and `reused_frames`. The default hardware path reads compressed H.264 from one temporary segment and appends it to each opening without FFmpeg. It validates decoder settings, the first keyframe and the timestamps. Keep all source files unchanged throughout a job. There is no persistent cache. For independent exports use `--no-reuse` immediately after the output directory. Audio and software H.264 always use independent exports. Replacement is atomic for each movie. If a later movie fails, earlier completed movies remain.
