//! Timeline sampling, text layout and compositing shared by all scene types.
use super::*;
use std::{ops::Range, path::PathBuf};

pub(super) struct SceneFrame {
    pub local: u32,
    pub fps: u32,
    pub duration: f64,
    pub movie_seconds: f64,
    pub output: [f64; 2],
    pub design: [f64; 2],
}

/// Unit step of a spring with unit mass, stiffness 100 and no initial
/// velocity. Damping at or above critical uses the critical curve.
pub(super) fn spring(seconds: f64, damping: f64) -> f64 {
    let t = seconds.max(0.);
    let d = damping * 0.5;
    if d >= 10. {
        1. - (1. + 10. * t) * (-10. * t).exp()
    } else {
        let w = (100. - d * d).sqrt();
        1. - (-d * t).exp() * ((w * t).cos() + d / w * (w * t).sin())
    }
}

/// Mark each highlighted word separately so a wrap never loses the
/// current colour. Unmatched asterisks stay literal. The internal delimiter
/// cannot be introduced through scene copy.
pub(super) fn rich(text: &str) -> String {
    let clean = text.replace('\u{1f}', "");
    let mut rest = clean.as_str();
    let mut out = String::with_capacity(rest.len());
    while let Some((before, after)) = rest.split_once('*') {
        out.push_str(before);
        rest = after;
        if let Some((span, tail)) = after.split_once('*')
            && !span.is_empty()
            && span.trim() == span
        {
            for part in span.split_inclusive(char::is_whitespace) {
                let word = part.trim_end();
                if !word.is_empty() {
                    out.push('\u{1f}');
                    out.push_str(word);
                    out.push('\u{1f}');
                }
                out.push_str(&part[word.len()..]);
            }
            rest = tail;
        } else {
            out.push('*');
        }
    }
    out.push_str(rest);
    out
}

/// Match balanced word wrapping by finding the shortest line length that
/// preserves the number of greedy lines. Keep explicit newlines.
pub(super) fn wrap(c: &Canvas, text: &str, style: Text, width: f64) -> Vec<String> {
    c.wrapped(text, style, width, || wrap_uncached(c, text, style, width))
}

pub(super) fn greedy(c: &Canvas, s: &str, t: Text, width: f64) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in s.split_whitespace() {
        let candidate = if line.is_empty() {
            word.to_owned()
        } else {
            format!("{line} {word}")
        };
        if !line.is_empty() && c.measure(&candidate, t) > width {
            lines.push(line);
            line = word.to_owned();
        } else {
            line = candidate;
        }
    }
    lines.push(line);
    lines
}
fn wrap_uncached(c: &Canvas, text: &str, style: Text, width: f64) -> Vec<String> {
    let text = rich(text).replace('\'', "’");
    let mut result = vec![];
    for paragraph in text.split('\n') {
        let mut best = greedy(c, paragraph, style, width);
        if best.len() > 1 {
            let (mut lo, mut hi) = (0., width);
            while hi - lo > 0.5 {
                let mid = (lo + hi) * 0.5;
                let candidate = greedy(c, paragraph, style, mid);
                if candidate.len() > best.len() {
                    lo = mid
                } else {
                    best = candidate;
                    hi = mid
                }
            }
        }
        result.extend(best);
    }
    result
}

/// A composition holds one bitmap, loaded assets, text caches and a decoder
/// per video layer. No rendered frame sequence is retained or written to disk.
pub struct Renderer {
    canvas: Canvas,
    assets: PathBuf,
    active: Range<usize>,
    painted_local: Option<u32>,
    spans: Vec<Range<u32>>,
    scenes: Vec<Template>,
    width: f64,
    height: f64,
    design: [f64; 2],
    fps: u32,
    theme: Theme,
}

impl Renderer {
    pub fn validate(comp: &Composition) -> Result<(), String> {
        comp.timeline()?;
        Canvas::check_size(comp.width, comp.height)?;
        Theme::get(&comp.theme)?;
        Self::parse(comp).map(|_| ())
    }

    fn parse(comp: &Composition) -> Result<Vec<Template>, String> {
        comp.scenes
            .iter()
            .enumerate()
            .map(|(i, s)| Template::parse(s).map_err(|e| format!("scene {i} ({}): {e}", s.kind)))
            .collect()
    }

    pub fn new(comp: &Composition, assets: &Path) -> Result<Self, String> {
        let spans = comp.timeline()?;
        let theme = Theme::get(&comp.theme)?;
        let scenes = Self::parse(comp)?;
        let mut canvas = Canvas::new(comp.width, comp.height)?;
        if scenes.iter().any(Template::needs_inter) {
            canvas.load_inter(assets)?;
        }
        Ok(Self {
            canvas,
            assets: assets.to_path_buf(),
            active: 0..0,
            painted_local: None,
            spans,
            scenes,
            design: comp.design_size().map(f64::from),
            width: comp.width as f64,
            height: comp.height as f64,
            fps: comp.fps,
            theme,
        })
    }
    pub(crate) fn inputs(comp: &Composition, assets: &Path) -> Result<Vec<PathBuf>, String> {
        let scenes = Self::parse(comp)?;
        let mut files: Vec<_> = scenes
            .iter()
            .flat_map(Template::files)
            .map(|p| assets.join(p))
            .collect();
        if scenes.iter().any(Template::needs_inter) {
            files.extend(
                [400, 500, 600, 700, 800].map(|w| assets.join(format!("fonts/inter-{w}.woff2"))),
            );
        }
        Ok(files)
    }

    /// The batch planner checks timing and output geometry before reusing a tail.
    pub(crate) fn set_opening(&mut self, scene: &crate::Scene) -> Result<(), String> {
        let opening = Template::parse(scene)?;
        self.deactivate_except(0..0);
        self.scenes[0] = opening;
        Ok(())
    }

    fn deactivate_except(&mut self, keep: Range<usize>) {
        self.painted_local = None;
        for index in std::mem::take(&mut self.active) {
            if !keep.contains(&index) {
                self.scenes[index].release_decoders();
            }
        }
    }

    fn activate(&mut self, next: Range<usize>) -> Result<(), String> {
        if self.active == next {
            return Ok(());
        }
        self.deactivate_except(next.clone());
        let result = self.canvas.update_images(|canvas| {
            for i in next.clone() {
                self.scenes[i]
                    .prepare(canvas, &self.assets, self.theme)
                    .map_err(|e| format!("scene {i}: {e}"))?;
            }
            Ok(())
        });
        self.active = next;
        if result.is_err() {
            self.deactivate_except(0..0);
        }
        result
    }

    pub fn frames(&self) -> u32 {
        self.spans.last().unwrap().end
    }

    pub fn draw(&mut self, frame: u32) -> Result<&[u8], String> {
        if frame >= self.frames() {
            return Err(format!("frame {frame} outside 0..{}", self.frames()));
        }
        let (w, h) = (self.width, self.height);
        let t = self.theme;
        let movie_seconds = self.frames() as f64 / self.fps as f64;

        let first = self.spans.partition_point(|s| s.end <= frame);
        let end = self.spans.partition_point(|s| s.start <= frame);
        self.activate(first..end)?;
        // Only a successful, single-scene paint can be reused. Activation
        // changes (including a new batch opening), fades and errors invalidate it.
        let local = frame - self.spans[first].start;
        if let Some(previous) = self.painted_local
            && self.scenes[first].unchanged(previous, local, self.fps)
        {
            return Ok(self.canvas.pixels());
        }
        self.painted_local = None;
        for i in first..end {
            let span = &self.spans[i];
            let local = frame - span.start;
            let opacity = if i == first {
                1.
            } else {
                local as f64 / (self.spans[i - 1].end - span.start) as f64
            };
            let timing = SceneFrame {
                local,
                fps: self.fps,
                duration: span.len() as f64 / self.fps as f64,
                movie_seconds,
                output: [w, h],
                design: self.design,
            };
            debug_assert!(timing.duration <= timing.movie_seconds);
            self.canvas
                .layer(opacity, |c| self.scenes[i].paint(c, t, timing))?;
        }
        self.painted_local = (end == first + 1).then_some(local);
        Ok(self.canvas.pixels())
    }
    pub fn still(&mut self, frame: u32, out: &Path) -> Result<(), String> {
        self.draw(frame)?;
        self.canvas.png(out)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rich_spans_survive_whitespace_and_preserve_unpaired_stars() {
        assert_eq!(
            rich("2 * 3 and *two\nwords* or *"),
            "2 * 3 and \u{1f}two\u{1f}\n\u{1f}words\u{1f} or *"
        );
    }
    #[test]
    fn springs_start_at_rest_and_settle() {
        for damping in [14., 16., 18., 20., 200.] {
            assert_eq!(spring(-0.2, damping), 0.);
            assert_eq!(spring(0., damping), 0.);
            assert!((spring(3., damping) - 1.).abs() < 1e-8);
        }
        assert!(spring(0.42, 14.) > 1.);
        assert!(spring(0.42, 200.) < 1.);
    }

    #[test]
    fn bitmap_uses_top_down_bgra_and_restores_state() {
        let mut c = Canvas::new(4, 4).unwrap();
        c.fill([0., 0., 4., 4.], 0., 0xabcdef);
        c.group(|c| {
            c.clip([0., 0., 4., 1.]);
            c.fill([0., 0., 4., 4.], 0., 0x882211);
        });
        c.fill([0., 3., 4., 1.], 0., 0x334455);
        let b = c.pixels();
        assert_eq!(&b[..4], &[0x11, 0x22, 0x88, 255]);
        assert_eq!(&b[16..20], &[0xef, 0xcd, 0xab, 255]);
        assert_eq!(&b[48..52], &[0x55, 0x44, 0x33, 255]);
        assert!(Canvas::new(u32::MAX, u32::MAX).is_err());
    }
}

#[cfg(test)]
mod native_tests {
    use super::*;
    #[test]
    fn held_frames_reuse_the_bitmap_until_a_cut_or_fade() {
        use serde_json::json;
        let comp: Composition = serde_json::from_value(json!({
            "id":"holds","width":8,"height":8,"fps":10,
            "theme":"dark","transitionFrames":3,"scenes":[
                {"kind":"layers","duration":1,"layers":[
                    {"type":"rect","x":4,"y":4,"width":8,"height":8,"colour":"#0000ff"},
                    {"type":"rect","x":2,"y":2,"width":4,"height":4,"colour":"#ff0000",
                     "keys":[{"at":0},{"at":0.4,"ease":"hold","dx":4}]}
                ]},
                {"kind":"layers","duration":1,"layers":[
                    {"type":"rect","x":4,"y":4,"width":8,"height":8,"colour":"#00ff00"}
                ]}
            ]
        }))
        .unwrap();
        let make = || Renderer::new(&comp, Path::new("build")).unwrap();
        let mut renderer = make();
        for (n, painted) in [
            (0, Some(0)),
            (3, Some(0)),
            (4, Some(4)),
            (6, Some(4)),
            (7, None),
            (8, None),
            (9, None),
            (10, Some(3)),
            (16, Some(3)),
            (8, None),
            (3, Some(3)),
            (0, Some(3)),
        ] {
            assert_eq!(
                renderer.draw(n).unwrap(),
                make().draw(n).unwrap(),
                "frame {n}"
            );
            assert_eq!(renderer.painted_local, painted, "frame {n}");
        }
        renderer.set_opening(&comp.scenes[1]).unwrap();
        assert_eq!(&renderer.draw(0).unwrap()[..4], &[0, 255, 0, 255]);
    }

    #[test]
    fn file_images_follow_the_active_scenes_and_seek_backwards() {
        use serde_json::json;
        std::fs::create_dir_all("build").unwrap();
        let temp = crate::movie::Scratch::new(Path::new("build/test.png")).unwrap();
        let mut canvas = Canvas::new(8, 8).unwrap();
        let mut scenes = Vec::new();
        for (i, colour) in [0xff0000, 0x00ff00, 0x0000ff].into_iter().enumerate() {
            let file = format!("source-{i}.png");
            canvas.fill([0., 0., 8., 8.], 0., colour);
            canvas.png(&temp.path().join(&file)).unwrap();
            scenes.push(json!({"kind":"layers","duration":1,"layers":[
                {"type":"image","x":4,"y":4,"width":8,"height":8,"file":file}
            ]}));
        }
        let comp: Composition = serde_json::from_value(json!({
            "id":"image-sequence","width":8,"height":8,"fps":10,
            "theme":"dark","transitionFrames":2,"scenes":scenes
        }))
        .unwrap();
        let mut renderer = Renderer::new(&comp, temp.path()).unwrap();
        let mut frames = vec![];
        for n in 0..renderer.frames() {
            frames.push(renderer.draw(n).unwrap()[..4].to_vec());
            let expected = if (8..10).contains(&n) || (16..18).contains(&n) {
                2
            } else {
                1
            };
            assert_eq!(renderer.canvas.active_image_count(), expected);
        }
        assert_eq!(frames[0], [0, 0, 255, 255]);
        assert_eq!(frames[10], [0, 255, 0, 255]);
        assert_eq!(frames[25], [255, 0, 0, 255]);
        for n in (0..renderer.frames()).rev() {
            assert_eq!(renderer.draw(n).unwrap()[..4], frames[n as usize]);
        }
        renderer.set_opening(&comp.scenes[2]).unwrap();
        assert_eq!(renderer.draw(0).unwrap()[..4], frames[25]);
        assert_eq!(renderer.canvas.active_image_count(), 1);
    }

    #[test]
    fn composites_whole_fade_before_blending() {
        let mut c = Canvas::new(4, 4).unwrap();
        c.fill([0., 0., 4., 4.], 0., 0x0000ff);
        c.layer(0.5, |c| {
            c.fill([0., 0., 4., 4.], 0., 0x00ff00);
            c.fill([0., 0., 4., 4.], 0., 0xff0000);
            Ok(())
        })
        .unwrap();
        let p = c.pixels();
        assert_eq!(p[1], 0);
        assert!(p[0].abs_diff(128) <= 1 && p[2].abs_diff(128) <= 1 && p[3] == 255);
    }
}
