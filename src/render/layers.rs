//! A small display list for original compositions. Animation is sampled at an
//! absolute scene time so random seeks and sequential playback agree.
use super::*;
use crate::media::Video;
use std::{cell::OnceCell, path::Component};

#[derive(Deserialize)]
pub(super) struct Layers {
    layers: Vec<Layer>,
}

#[derive(Deserialize)]
struct Layer {
    x: f64,
    y: f64,
    #[serde(default)]
    start: f64,
    end: Option<f64>,
    clip: Option<[f64; 4]>,
    #[serde(default)]
    keys: Vec<Key>,
    #[serde(flatten)]
    content: Content,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
enum Content {
    Rect {
        width: f64,
        height: f64,
        #[serde(default)]
        radius: f64,
        colour: Colour,
        stroke: Option<f64>,
    },
    Image {
        file: String,
        width: f64,
        height: f64,
        #[serde(default)]
        radius: f64,
    },
    Video {
        file: String,
        width: f64,
        height: f64,
        #[serde(default)]
        radius: f64,
        #[serde(default)]
        offset: f64,
        #[serde(default = "one")]
        speed: f64,
        #[serde(default, rename = "loop")]
        looping: bool,
        #[serde(skip)]
        reader: OnceCell<Video>,
    },
    Text {
        text: String,
        size: f64,
        weight: Option<u32>,
        font: Option<String>,
        #[serde(skip)]
        face: OnceCell<u32>,
        #[serde(default)]
        tracking: f64,
        leading: Option<f64>,
        width: Option<f64>,
        colour: Option<Colour>,
        accent: Option<Colour>,
        #[serde(default)]
        align: Align,
        #[serde(skip)]
        lines: OnceCell<Vec<String>>,
    },
}

#[derive(Clone, Copy, Deserialize)]
#[serde(try_from = "String")]
struct Colour(u32);

impl TryFrom<String> for Colour {
    type Error = &'static str;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        let digits = s
            .strip_prefix('#')
            .filter(|v| v.len() == 6 && v.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or("expected colour #RRGGBB")?;
        Ok(Self(
            u32::from_str_radix(digits, 16).map_err(|_| "invalid colour")?,
        ))
    }
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Align {
    Left,
    #[default]
    Centre,
    Right,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Ease {
    Linear,
    #[default]
    Smooth,
    Spring,
    Hold,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Key {
    at: f64,
    #[serde(default)]
    ease: Ease,
    #[serde(default)]
    dx: f64,
    #[serde(default)]
    dy: f64,
    #[serde(default)]
    rotate: f64,
    #[serde(default = "one")]
    scale: f64,
    #[serde(default = "one")]
    opacity: f64,
}

fn one() -> f64 {
    1.
}

impl Content {
    fn file(&self) -> Option<&str> {
        match self {
            Self::Image { file, .. } | Self::Video { file, .. } => Some(file),
            Self::Text { font, .. } => font.as_deref(),
            Self::Rect { .. } => None,
        }
    }
}

impl Layer {
    fn validate(&self) -> Result<(), &'static str> {
        // Keep extreme coordinates and font sizes out of native raster APIs.
        let coordinate = |n: f64| n.abs() <= 1_000_000.;
        if !coordinate(self.x) || !coordinate(self.y) {
            return Err("invalid layer coordinates");
        }
        if self.start < 0. || self.end.is_some_and(|end| end <= self.start) {
            return Err("expected 0 <= start < end");
        }
        if self
            .clip
            .is_some_and(|r| !r.into_iter().all(coordinate) || r[2] <= 0. || r[3] <= 0.)
        {
            return Err("clip needs positive width and height");
        }
        if let Some(file) = self.content.file()
            && (file.is_empty()
                || file.contains(['\0', ':', '\\'])
                || !Path::new(file)
                    .components()
                    .all(|c| matches!(c, Component::Normal(_))))
        {
            return Err("expected a relative file inside the asset directory");
        }
        let mut last = -1.;
        for k in &self.keys {
            if k.at < 0. || k.at <= last {
                return Err("key times must be nonnegative and strictly increasing");
            }
            if ![k.dx, k.dy, k.rotate].into_iter().all(coordinate) {
                return Err("invalid key transform");
            }
            if !(0. ..=1.).contains(&k.opacity) || !(0. ..=1024.).contains(&k.scale) {
                return Err("expected opacity in 0..1 and scale in 0..1024");
            }
            last = k.at;
        }
        match &self.content {
            Content::Rect {
                width,
                height,
                radius,
                ..
            }
            | Content::Video {
                width,
                height,
                radius,
                ..
            }
            | Content::Image {
                width,
                height,
                radius,
                ..
            } if *width <= 0.
                || *height <= 0.
                || *radius < 0.
                || ![*width, *height, *radius].into_iter().all(coordinate) =>
            {
                Err("expected positive dimensions and nonnegative radius")
            }
            Content::Rect {
                stroke: Some(w), ..
            } if *w <= 0. || !coordinate(*w) => Err("invalid stroke width"),
            Content::Text {
                font: Some(_),
                weight: Some(_),
                ..
            } => Err("choose a font file or a weight, not both"),
            Content::Video { offset, speed, .. }
                if *offset < 0. || *speed <= 0. || *speed > 1024. =>
            {
                Err("video needs a nonnegative offset and speed in (0, 1024]")
            }
            Content::Text {
                text,
                size,
                weight,
                tracking,
                leading,
                width,
                ..
            } if text.trim().is_empty()
                || !(1. ..=8192.).contains(size)
                || !coordinate(*tracking)
                || width.is_some_and(|w| w <= 0. || !coordinate(w))
                || leading.is_some_and(|h| h <= 0. || !coordinate(h))
                || !matches!(weight, None | Some(400 | 500 | 600 | 700 | 800)) =>
            {
                Err("expected nonempty text, positive dimensions and a supported weight")
            }
            _ => Ok(()),
        }
    }

    fn pose(&self, seconds: f64) -> [f64; 5] {
        let i = self.keys.partition_point(|k| k.at <= seconds);
        if self.keys.is_empty() {
            return [0., 0., 0., 1., 1.];
        }
        let a = &self.keys[i.saturating_sub(1)];
        let b = self.keys.get(i).unwrap_or(a);
        let t = if b.at == a.at {
            0.
        } else {
            (seconds - a.at) / (b.at - a.at)
        };
        let p = match b.ease {
            Ease::Linear => t,
            Ease::Smooth => t * t * (3. - 2. * t),
            Ease::Spring => spring(t, 14.) / spring(1., 14.),
            Ease::Hold => 0.,
        };
        let mix = |a: f64, b: f64| a + (b - a) * p;
        [
            mix(a.dx, b.dx),
            mix(a.dy, b.dy),
            mix(a.rotate, b.rotate),
            mix(a.scale, b.scale),
            mix(a.opacity, b.opacity),
        ]
    }

    fn draw(&self, c: &mut Canvas, t: Theme, seconds: f64) -> Result<(), String> {
        if seconds < self.start || self.end.is_some_and(|end| seconds >= end) {
            return Ok(());
        }
        let [dx, dy, degrees, scale, opacity] = self.pose(seconds);
        if opacity <= 0. || scale <= 0. {
            return Ok(());
        }
        c.group(|c| {
            if let Some(clip) = self.clip {
                c.clip(clip);
            }
            c.alpha(opacity);
            c.transform(self.x + dx, self.y + dy, scale, degrees.to_radians());
            match &self.content {
                Content::Rect {
                    width,
                    height,
                    radius,
                    colour,
                    stroke,
                } => {
                    let rect = [-width / 2., -height / 2., *width, *height];
                    if let Some(w) = stroke {
                        c.stroke(rect, *radius, colour.0, *w)
                    } else {
                        c.fill(rect, *radius, colour.0)
                    }
                }
                Content::Image {
                    file,
                    width,
                    height,
                    radius,
                } => {
                    c.image(
                        &format!("layers:{file}"),
                        [-width / 2., -height / 2., *width, *height],
                        *radius,
                    );
                }
                Content::Video {
                    reader,
                    file,
                    width,
                    height,
                    radius,
                    offset,
                    speed,
                    looping,
                } => {
                    let source = reader.get().ok_or("video layer has not been loaded")?;
                    let elapsed = (seconds - self.start) * speed;
                    let at = source_time(elapsed, *offset, source.duration(), *looping);
                    let frame = source
                        .frame(at)
                        .map_err(|e| format!("{file} at {at:.6}s: {e}"))?;
                    c.video_frame(
                        &frame,
                        [-width / 2., -height / 2., *width, *height],
                        *radius,
                    );
                }
                Content::Text {
                    text,
                    size,
                    weight,
                    tracking,
                    leading,
                    width,
                    colour,
                    accent,
                    align,
                    lines,
                    face,
                    ..
                } => {
                    let style = Text::new(
                        *size,
                        face.get().copied().or(*weight).unwrap_or(600),
                        colour.map_or(t.text, |v| v.0),
                    )
                    .tracked(*tracking)
                    .accent(accent.map_or(t.accent, |v| v.0));
                    let lines = lines.get_or_init(|| match width {
                        Some(w) => wrap(c, text, style, *w),
                        None => rich(text).split('\n').map(str::to_owned).collect(),
                    });
                    let step = leading.unwrap_or_else(|| style.line_height());
                    for (i, line) in lines.iter().enumerate() {
                        let y = (i as f64 - (lines.len() as f64 - 1.) / 2.) * step;
                        match align {
                            Align::Left => c.text(line, style, 0., y),
                            Align::Centre => c.centred(line, style, 0., y),
                            Align::Right => c.text(line, style, -c.measure(line, style), y),
                        }
                    }
                }
            }
            Ok(())
        })
    }
}

// Loop the selected portion of the source. Snap floating-point remainders
// within one nanosecond of the next cycle to the first frame of that cycle.
fn source_time(elapsed: f64, offset: f64, duration: f64, looping: bool) -> f64 {
    if !looping {
        return (offset + elapsed).min(duration);
    }
    let period = duration - offset;
    let position = elapsed % period;
    if period - position <= 1e-9 {
        offset
    } else {
        offset + position
    }
}

impl Layers {
    pub(super) fn validate(&self) -> Result<(), String> {
        if self.layers.is_empty() {
            return Err("expected at least one layer".into());
        }
        for (i, layer) in self.layers.iter().enumerate() {
            layer.validate().map_err(|s| format!("layer {i}: {s}"))?;
        }
        Ok(())
    }

    pub(super) fn inputs(&self) -> impl Iterator<Item = &str> {
        self.layers.iter().filter_map(|l| l.content.file())
    }

    pub(super) fn release_decoders(&mut self) {
        for layer in &mut self.layers {
            if let Content::Video { reader, .. } = &mut layer.content {
                reader.take();
            }
        }
    }

    pub(super) fn load(&self, c: &mut Canvas, assets: &Path) -> Result<(), String> {
        for layer in &self.layers {
            let Some(file) = layer.content.file() else {
                continue;
            };
            let root = assets
                .canonicalize()
                .map_err(|e| format!("{}: {e}", assets.display()))?;
            let path = root
                .join(file)
                .canonicalize()
                .map_err(|e| format!("{file}: {e}"))?;
            if !path.starts_with(&root) || !path.is_file() {
                return Err(format!("invalid local media {file}"));
            }
            if let Content::Video { reader, offset, .. } = &layer.content {
                if reader.get().is_some() {
                    continue;
                }
                let source = Video::open(&path).map_err(|e| format!("{file}: {e}"))?;
                if *offset >= source.duration() {
                    return Err(format!(
                        "{file}: video offset must be less than {:.6}s",
                        source.duration()
                    ));
                }
                reader.set(source).map_err(|_| "duplicate video reader")?;
            } else if let Content::Text { face, .. } = &layer.content {
                if face.get().is_none() {
                    face.set(c.load_face(&path)?)
                        .map_err(|_| "duplicate font registration")?;
                }
            } else {
                c.load(&format!("layers:{file}"), &path)?;
            }
        }
        Ok(())
    }

    pub(super) fn draw(
        &self,
        c: &mut Canvas,
        t: Theme,
        frame: u32,
        fps: u32,
    ) -> Result<(), String> {
        let seconds = frame as f64 / fps as f64;
        for layer in &self.layers {
            layer.draw(c, t, seconds)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn video_repeats_a_trimmed_range_and_holds_the_last_sample() {
        assert_eq!(source_time(0., 1., 3., false), 1.);
        assert_eq!(source_time(3., 1., 3., false), 3.);
        assert_eq!(source_time(2., 1., 3., true), 1.);
        assert_eq!(source_time(6.75, 1., 3., true), 1.75);
        assert_eq!(source_time(0.3, 0., 0.1, true), 0.);
        for (file, speed, offset) in [
            ("../input.mp4", 1., 0.),
            ("a.mov", 0., 0.),
            ("a.mov", 1., -0.5),
        ] {
            let layer: Layer = serde_json::from_value(json!({"type":"video", "file":file, "speed":speed, "offset":offset, "width":100, "height":100, "x":50, "y":50})).unwrap();
            assert!(layer.validate().is_err());
        }
    }

    fn sample(keys: Value) -> Layer {
        serde_json::from_value(json!({"type":"text","x":2,"y":1,"text":"Hi","size":12,"keys":keys}))
            .unwrap()
    }

    #[test]
    fn keys_clamp_at_both_ends_and_hold_until_the_cut() {
        let layer = sample(json!([
            {"at":1,"dx":10,"opacity":0},
            {"at":2,"dx":50,"ease":"linear","scale":2},
            {"at":3,"dy":7,"ease":"hold"}
        ]));
        layer.validate().unwrap();
        assert_eq!(layer.pose(0.), [10., 0., 0., 1., 0.]);
        assert_eq!(layer.pose(1.5), [30., 0., 0., 1.5, 0.5]);
        assert_eq!(layer.pose(2.9), [50., 0., 0., 2., 1.]);
        assert_eq!(layer.pose(3.), [0., 7., 0., 1., 1.]);
        assert_eq!(layer.pose(3.), layer.pose(30.));
    }

    #[test]
    fn studio_is_a_seamless_four_second_loop() {
        let fixture: Composition =
            serde_json::from_str(include_str!("../../fixtures/studio.json")).unwrap();
        assert_eq!(fixture.timeline().unwrap()[0], 0..120);
        let scene: Layers =
            serde_json::from_value(fixture.scenes[0].fields.clone().into()).unwrap();
        scene.validate().unwrap();
        assert!(scene.layers.iter().all(|l| l.pose(0.) == l.pose(4.)));
        assert!(scene.layers.iter().any(|l| l.pose(0.) != l.pose(2.)));
    }

    #[test]
    fn forbids_bad_timings_colours_and_image_paths() {
        for keys in [
            json!([{"at":-1}]),
            json!([{"at":1},{"at":1}]),
            json!([{"at":0,"opacity":1.1}]),
        ] {
            assert!(sample(keys).validate().is_err());
        }
        for file in [
            "../escape.png",
            "/absolute.png",
            "a/../b",
            "https://example.com/file.png",
        ] {
            let layer: Layer = serde_json::from_value(
                json!({"type":"image","x":0,"y":0,"file":file,"width":200,"height":120}),
            )
            .unwrap();
            assert!(layer.validate().is_err());
        }
        assert!(Colour::try_from("#+01234".to_owned()).is_err());
        assert!(Colour::try_from("#RRGGBB".to_owned()).is_err());
    }

    #[test]
    fn local_font_requires_a_single_source_and_a_safe_path() {
        for (file, weight, ok) in [
            ("../font.ttf", None, false),
            ("display.ttf", Some(600), false),
            ("fonts/display.ttf", None, true),
        ] {
            let layer: Layer = serde_json::from_value(json!({"type":"text","x":2,"y":1,"text":"Hi","size":12,"font":file,"weight":weight})).unwrap();
            assert_eq!(layer.validate().is_ok(), ok);
        }
    }

    #[test]
    fn canvas_obeys_z_order_fixed_clipping_and_half_open_intervals() {
        let scene: Layers = serde_json::from_value(json!({"layers":[
            {"type":"rect","x":4,"y":4,"width":8,"height":8,"colour":"#ffffff"},
            {"type":"rect","x":0,"y":4,"width":8,"height":8,"colour":"#ff0000",
             "start":0.5,"end":1.0,"clip":[0,0,4,8],"keys":[{"at":0,"dx":4}]}
        ]}))
        .unwrap();
        scene.validate().unwrap();
        let mut c = Canvas::new(8, 8).unwrap();
        let t = Theme::get("light").unwrap();
        for (frame, expected) in [(0, 255), (15, 0), (29, 0), (30, 255), (16, 0)] {
            scene.draw(&mut c, t, frame, 30).unwrap();
            let bgra = c.pixels();
            assert_eq!(bgra[4 * (8 * 4 + 2)], expected);
            assert_eq!(bgra[4 * (8 * 4 + 6)], 255);
        }
    }
}

#[test]
fn resized_layers_keep_their_authored_coordinates() {
    let mut comp: Composition = serde_json::from_str(
        r##"{
     "width":100,"height":100,"id":"resize","fps":30,"theme":"dark","transitionFrames":0,
     "scenes":[{"kind":"layers","duration":1,"layers":[
         {"type":"rect","x":50,"y":50,"width":200,"height":200,"colour":"#ffffff"},
         {"type":"rect","x":50,"y":50,"width":20,"height":20,"colour":"#ff0000"}]}]
    }"##,
    )
    .unwrap();
    comp.resize(80, 40);
    let mut r = Renderer::new(&comp, Path::new("build/no-assets")).unwrap();
    let data = r.draw(0).unwrap();
    let pixel = |x: usize| &data[4 * (20 * 80 + x)..4 * (20 * 80 + x + 1)];
    assert_eq!(pixel(19), &[19, 18, 20, 255]);
    assert_eq!(pixel(20), &[255; 4]);
    assert_eq!(pixel(40), &[0, 0, 255, 255]);
    assert_eq!(pixel(60), &[19, 18, 20, 255]);
}
