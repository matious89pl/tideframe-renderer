//! Frame-local drawing operations. Affine transforms, clipping and group
//! opacity are applied in DOM order. No keyframes or intermediate scene files.
use super::typography::Font;
use crate::canvas::{Canvas, Rect};
use serde::Deserialize;
use std::path::{Component, Path};

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Fit {
    Fill,
    Cover,
    Contain,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
pub(super) enum Op {
    Group {
        matrix: [f64; 6],
        opacity: f64,
        clip: Option<[f64; 5]>,
        fade: Option<[f64; 2]>,
        children: Vec<Op>,
    },
    Filter {
        sigma: f64,
        brightness: f64,
        children: Vec<Op>,
    },
    Plane {
        size: [f64; 2],
        angle: f64,
        distance: f64,
        children: Vec<Op>,
    },
    Rect {
        rect: Rect,
        radius: f64,
        stroke: f64,
        rgb: u32,
        opacity: f64,
    },
    Blur {
        rect: Rect,
        radius: f64,
        sigma: f64,
        rgb: u32,
        opacity: f64,
    },
    Shadow {
        rect: Rect,
        radius: f64,
        offset: [f64; 2],
        blur: f64,
        rgb: u32,
        opacity: f64,
    },
    Ellipse {
        rect: Rect,
        stroke: f64,
        rgb: u32,
        opacity: f64,
    },
    Path {
        segments: Vec<f64>,
        cap: u8,
        join: u8,
        evenodd: bool,
        stroke: f64,
        rgb: u32,
        opacity: f64,
    },
    Image {
        file: String,
        rect: Rect,
        radius: f64,
        fit: Fit,
        opacity: f64,
    },
    Video {
        file: String,
        time: f64,
        rect: Rect,
        radius: f64,
        fit: Fit,
        opacity: f64,
    },
    Gradient {
        rect: Rect,
        radius: f64,
        line: [f64; 4],
        stops: Vec<(f64, u32)>,
    },
    Text {
        text: String,
        x: f64,
        y: f64,
        font: Font,
        anchor: f64,
        rgb: u32,
        opacity: f64,
    },
}

fn bounds([x, y, w, h]: Rect, r: f64, stroke: f64) -> Result<(), String> {
    if [x, y, w, h, r, stroke].into_iter().any(|v| v.abs() > 1e6)
        || w < 0.
        || h < 0.
        || r < 0.
        || stroke < 0.
    {
        Err("invalid native shape dimensions".into())
    } else {
        Ok(())
    }
}

pub(super) fn asset(public: &Path, file: &str) -> Result<std::path::PathBuf, String> {
    let path = Path::new(file);
    if file.is_empty()
        || file.contains(['\0', ':', '\\'])
        || !path
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
    {
        return Err("expected a local asset in public/".into());
    }
    let root = public
        .canonicalize()
        .map_err(|_| "cannot find project public/ directory")?;
    let resolved = root
        .join(path)
        .canonicalize()
        .map_err(|_| format!("cannot find public/{file}"))?;
    if !resolved.starts_with(&root) || !resolved.is_file() {
        return Err("asset path escapes the project public/ directory".into());
    }
    Ok(resolved)
}

fn load(c: &mut Canvas, public: &Path, file: &str) -> Result<String, String> {
    let resolved = asset(public, file)?;
    let key = format!("react:{file}");
    c.load(&key, &resolved)?;
    Ok(key)
}

impl Fit {
    // Match CSS object-position: center. Clip the element box before
    // fitting the source so the rounded corners stay on the outer box.
    fn place(&self, c: &mut Canvas, rect: Rect, radius: f64, source: [f64; 2]) -> (Rect, f64) {
        if matches!(self, Self::Fill) {
            return (rect, radius);
        }
        let [x, y, w, h] = rect;
        let [iw, ih] = source;
        let scale = if matches!(self, Self::Cover) {
            (w / iw).max(h / ih)
        } else {
            (w / iw).min(h / ih)
        };
        let (dw, dh) = (iw * scale, ih * scale);
        c.rounded_clip([x, y, w, h, radius]);
        ([x + (w - dw) * 0.5, y + (h - dh) * 0.5, dw, dh], 0.)
    }
}

impl Op {
    // Applying opacity to one paint is equivalent to compositing its group.
    // Avoid allocating a canvas-sized transparency layer for each particle.
    // Glyph runs and overlapping siblings still need isolated compositing.
    fn single_paint(&self) -> bool {
        match self {
            Self::Group { children, .. } => {
                matches!(children.as_slice(), [one] if one.single_paint())
            }
            Self::Text { .. } => false,
            _ => true,
        }
    }

    fn has_plane(&self) -> bool {
        match self {
            Self::Plane { .. } => true,
            Self::Group { children, .. } | Self::Filter { children, .. } => {
                children.iter().any(Self::has_plane)
            }
            _ => false,
        }
    }

    // Grow an offscreen plane around the same transform origin. Visible
    // overflow (including shadows) must move with the card, not disappear
    // at its border box. The projector still enforces its bitmap/pole limits.
    fn plane_surface(
        [w, h]: [f64; 2],
        children: &[Self],
        c: &mut Canvas,
        public: &Path,
    ) -> Option<Rect> {
        let [x, y, width, height] = Self::union(children, c, public)?;
        let dx = 0_f64.max(-x).max(x + width - w);
        let dy = 0_f64.max(-y).max(y + height - h);
        Some([-dx, -dy, w + 2. * dx, h + 2. * dy])
    }

    // A tiny label or icon with group opacity would otherwise allocate
    // and composite a full movie-sized bitmap on every frame. Include ink
    // overhangs and shadow tails, falling back to the full clip when unsure.
    fn extent(&self, c: &mut Canvas, public: &Path) -> Option<Rect> {
        fn expand([x, y, w, h]: Rect, by: f64) -> Rect {
            [x - by, y - by, w + by * 2., h + by * 2.]
        }
        Some(match self {
            Self::Group {
                matrix: [a, b, d, e, tx, ty],
                clip,
                children,
                ..
            } => {
                let [x, y, w, h] = if let Some([x, y, w, h, _]) = *clip {
                    [x, y, w, h]
                } else {
                    Self::union(children, c, public)?
                };
                let ox = a * x + d * y + tx;
                let oy = b * x + e * y + ty;
                [
                    ox + (a * w).min(0.) + (d * h).min(0.),
                    oy + (b * w).min(0.) + (e * h).min(0.),
                    (a * w).abs() + (d * h).abs(),
                    (b * w).abs() + (e * h).abs(),
                ]
            }
            Self::Filter {
                sigma, children, ..
            } => expand(Self::union(children, c, public)?, (3. * sigma).ceil() + 4.),
            Self::Plane {
                size,
                angle,
                distance,
                children,
            } => {
                let [x, y, w, h] = Self::plane_surface(*size, children, c, public)?;
                let [l, t, width, height] =
                    Canvas::projected_bounds([w, h], *angle, *distance).ok()?;
                [x + l, y + t, width, height]
            }
            Self::Rect { rect, stroke, .. } | Self::Ellipse { rect, stroke, .. } => {
                expand(*rect, *stroke * 0.5)
            }
            Self::Image { rect, .. } | Self::Video { rect, .. } | Self::Gradient { rect, .. } => {
                *rect
            }
            Self::Blur { rect, sigma, .. } => expand(*rect, 3. * sigma + 4.),
            Self::Shadow {
                rect: [x, y, w, h],
                offset: [dx, dy],
                blur,
                ..
            } => expand([x + dx, y + dy, *w, *h], 1.5 * blur + 4.),
            Self::Text {
                text,
                x,
                y,
                font,
                anchor,
                rgb,
                ..
            } => {
                let style = font.style(c, public, *rgb).ok()?;
                let [l, t, w, h] = c.text_bounds(text, style, *anchor)?;
                [x + l, y + t, w, h]
            }
            // Control points bound the entire curve. The path primitive
            // uses SVG's default miter limit of four for acute joins.
            Self::Path {
                segments, stroke, ..
            } => {
                let mut data = segments.as_slice();
                let (mut l, mut t) = (f64::INFINITY, f64::INFINITY);
                let (mut r, mut b) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
                while let Some((&verb, rest)) = data.split_first() {
                    let count = match verb {
                        0. | 1. => 2,
                        2. => 6,
                        3. => 4,
                        4. => 0,
                        _ => return None,
                    };
                    let (coords, next) = rest.split_at_checked(count)?;
                    for [x, y] in coords.as_chunks::<2>().0 {
                        l = l.min(*x);
                        t = t.min(*y);
                        r = r.max(*x);
                        b = b.max(*y);
                    }
                    data = next;
                }
                if !l.is_finite() {
                    return None;
                }
                expand([l, t, r - l, b - t], 2. * stroke)
            }
        })
    }

    fn union(children: &[Self], c: &mut Canvas, public: &Path) -> Option<Rect> {
        let Some((first, rest)) = children.split_first() else {
            return Some([0.; 4]);
        };
        let [mut left, mut top, w, h] = first.extent(c, public)?;
        let (mut right, mut bottom) = (left + w, top + h);
        for item in rest {
            let [x, y, w, h] = item.extent(c, public)?;
            left = left.min(x);
            top = top.min(y);
            right = right.max(x + w);
            bottom = bottom.max(y + h);
        }
        Some([left, top, right - left, bottom - top])
    }

    pub(super) fn paint(
        &self,
        c: &mut Canvas,
        public: &Path,
        [width, height]: [u32; 2],
        scale: f64,
        opaque: bool,
    ) -> Result<(), String> {
        if opaque {
            c.fill([0., 0., width.into(), height.into()], 0., 0);
        }
        c.update_images(|c| {
            c.group(|c| {
                if scale != 1. {
                    c.transform(0., 0., scale, 0.);
                }
                self.draw(c, public)
            })
        })
    }

    fn draw(&self, c: &mut Canvas, public: &Path) -> Result<(), String> {
        let opacity = match self {
            Self::Gradient { .. } | Self::Filter { .. } | Self::Plane { .. } => 1.,
            Self::Group { opacity, .. }
            | Self::Rect { opacity, .. }
            | Self::Blur { opacity, .. }
            | Self::Shadow { opacity, .. }
            | Self::Ellipse { opacity, .. }
            | Self::Path { opacity, .. }
            | Self::Image { opacity, .. }
            | Self::Video { opacity, .. }
            | Self::Text { opacity, .. } => *opacity,
        };
        if !(0. ..=1.).contains(&opacity) {
            return Err("invalid opacity".into());
        }
        if opacity == 0. {
            return Ok(());
        }
        c.group(|c| {
            if let Self::Group {
                matrix,
                clip,
                fade,
                children,
                ..
            } = self
            {
                let [a, b, d, e, _, _] = *matrix;
                if a * e - b * d == 0. {
                    return Ok(());
                }
                if *matrix != [1., 0., 0., 1., 0., 0.] && !c.concat(*matrix) {
                    return Err("transform outside the native range".into());
                }
                if let Some([x, y, w, h, r]) = *clip {
                    bounds([x, y, w, h], r, 0.)?;
                    if w == 0. || h == 0. {
                        return Ok(());
                    }
                    c.rounded_clip([x, y, w, h, r]);
                }
                let draw = |c: &mut Canvas| children.iter().try_for_each(|op| op.draw(c, public));
                return if let Some([top, bottom]) = *fade {
                    let [x, y, w, h, _] = clip.ok_or("fade needs a clipping box")?;
                    c.fade_layer([x, y, w, h], top, bottom, opacity, draw)
                } else if opacity == 1. {
                    draw(c)
                } else if self.single_paint() {
                    c.alpha(opacity);
                    draw(c)
                } else {
                    if clip.is_none()
                        && let Some(rect) = Self::union(children, c, public)
                    {
                        c.clip_surface(rect);
                    }
                    c.layer(opacity, draw)
                };
            }
            if opacity < 1. {
                c.alpha(opacity);
            }
            match self {
                Self::Filter {
                    sigma,
                    brightness,
                    children,
                } => {
                    let bounds = Self::union(children, c, public);
                    c.filtered(bounds, *sigma, *brightness, |c| {
                        children.iter().try_for_each(|op| op.draw(c, public))
                    })?;
                }
                Self::Plane {
                    size,
                    angle,
                    distance,
                    children,
                } => {
                    if children.iter().any(Self::has_plane) {
                        return Err("nested 3D projections are unsupported".into());
                    }
                    let [x, y, w, h] = Self::plane_surface(*size, children, c, public)
                        .ok_or("cannot bound perspective content")?;
                    if w == 0. || h == 0. {
                        return Ok(());
                    }
                    c.transform(x, y, 1., 0.);
                    c.project_x([w, h], *angle, *distance, |c| {
                        c.transform(-x, -y, 1., 0.);
                        children.iter().try_for_each(|op| op.draw(c, public))
                    })?;
                }
                Self::Rect {
                    rect,
                    radius,
                    rgb,
                    stroke,
                    ..
                } => {
                    bounds(*rect, *radius, *stroke)?;
                    if *stroke > 0. {
                        c.stroke(*rect, *radius, *rgb, *stroke);
                    } else {
                        c.fill(*rect, *radius, *rgb);
                    }
                }
                Self::Blur {
                    rect,
                    radius,
                    sigma,
                    rgb,
                    ..
                } => c.blurred(*rect, *radius, *sigma, *rgb)?,
                Self::Shadow {
                    rect,
                    radius,
                    offset,
                    blur,
                    rgb,
                    ..
                } => c.box_shadow(*rect, *radius, *offset, *blur, *rgb, 1.)?,
                Self::Ellipse {
                    rect, rgb, stroke, ..
                } => {
                    bounds(*rect, 0., *stroke)?;
                    c.ellipse(*rect, *rgb, *stroke);
                }
                Self::Path {
                    segments,
                    cap,
                    join,
                    evenodd,
                    rgb,
                    stroke,
                    ..
                } => c.svg_path(segments, *rgb, *stroke, *cap, *join, *evenodd)?,
                Self::Gradient {
                    rect,
                    radius,
                    line,
                    stops,
                } => {
                    bounds(*rect, *radius, 0.)?;
                    let [x, y, w, h] = *rect;
                    c.rounded_clip([x, y, w, h, *radius]);
                    c.gradient(*line, stops)?;
                }
                Self::Image {
                    rect,
                    radius,
                    file,
                    fit,
                    ..
                } => {
                    bounds(*rect, *radius, 0.)?;
                    let key = load(c, public, file)?;
                    let size = c.image_size(&key)?;
                    let (box_rect, r) = fit.place(c, *rect, *radius, size);
                    c.image(&key, box_rect, r);
                }
                Self::Video {
                    file,
                    time,
                    rect,
                    radius,
                    fit,
                    ..
                } => {
                    bounds(*rect, *radius, 0.)?;
                    let frame = c
                        .sample_clip(&asset(public, file)?, *time)
                        .map_err(|e| format!("{file} at {time:.6}s: {e}"))?;
                    let (box_rect, r) = fit.place(c, *rect, *radius, frame.size());
                    c.video_frame(&frame, box_rect, r);
                }
                Self::Text {
                    text,
                    x,
                    y,
                    font,
                    anchor,
                    rgb,
                    ..
                } => {
                    if x.abs() > 1e6
                        || y.abs() > 1e6
                        || !(0. ..=1.).contains(anchor)
                        || text.contains('\x1f')
                    {
                        return Err("unsupported text geometry".into());
                    }
                    let style = font.style(c, public, *rgb)?;
                    let left = if *anchor == 0. {
                        *x
                    } else {
                        x - anchor * c.measure(text, style)
                    };
                    c.text_baseline(text, style, left, *y);
                }
                Self::Group { .. } => unreachable!(),
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(opacity: f64, children: Vec<Op>) -> Op {
        Op::Group {
            matrix: [1., 0., 0., 1., 0., 0.],
            clip: None,
            fade: None,
            opacity,
            children,
        }
    }

    fn rect(x: f64, rgb: u32) -> Op {
        Op::Rect {
            rect: [x, 0., 4., 4.],
            radius: 0.,
            stroke: 0.,
            rgb,
            opacity: 1.,
        }
    }

    #[test]
    fn projected_faces_keep_orientation_and_group_opacity() {
        for (degrees, scale, y) in [(60_f64, 1, 0), (-120., -1, 40)] {
            let scene: Op = serde_json::from_value(serde_json::json!({
                "op":"group", "matrix":[1,0,0,1,20,20], "opacity":0.5, "children":[{
                    "op":"plane", "size":[40,40], "angle":degrees.to_radians(), "distance":40,
                    "children":[{
                        "op":"group", "matrix":[1,0,0,scale,0,y], "opacity":1, "children":[
                            {"op":"rect", "rect":[0,0,40,40], "radius":0, "stroke":0,
                             "rgb":255, "opacity":1},
                            {"op":"path", "segments":[0,0,0,1,40,0,1,40,20,1,0,20,4],
                             "cap":0, "join":0, "evenodd":false, "stroke":0,
                             "rgb":0xff0000, "opacity":1}
                        ]
                    }]
                }]
            }))
            .unwrap();
            let mut canvas = Canvas::new(80, 80).unwrap();
            scene
                .paint(&mut canvas, Path::new("."), [80, 80], 1., true)
                .unwrap();
            let pixels = canvas.pixels();
            let at = |x: usize, y: usize| &pixels[(y * 80 + x) * 4..][..4];
            // A near edge wider than the unrotated box, a far edge narrower.
            assert_eq!(at(22, 35), &[0, 0, 0, 255]);
            assert!((127..=128).contains(&at(40, 35)[2]));
            assert_eq!(at(40, 35)[0], 0);
            assert!((127..=128).contains(&at(15, 53)[0]));
            assert_eq!(at(15, 53)[2], 0);
            assert_eq!(at(40, 60), &[0, 0, 0, 255]);
        }
    }

    #[test]
    fn projected_children_can_paint_outside_a_small_or_empty_parent() {
        for size in [[4., 4.], [0., 0.]] {
            let mut c = Canvas::new(20, 20).unwrap();
            let plane = Op::Plane {
                size,
                angle: 0.3,
                distance: 300.,
                children: vec![group(1., vec![]), rect(10., 0xff0000)],
            };
            plane
                .paint(&mut c, Path::new("."), [20, 20], 1., true)
                .unwrap();
            assert_eq!(c.pixels()[(2 * 20 + 12) * 4 + 2], 255);
        }
    }

    #[test]
    fn projected_paints_reject_poles_and_nested_surfaces() {
        let mut canvas = Canvas::new(8, 8).unwrap();
        for (size, distance) in [([20., 20.], 5.), ([30_000., 20.], 600.)] {
            assert!(canvas.project_x(size, 1., distance, |_| panic!()).is_err());
        }
        canvas
            .project_x([4., 4.], std::f64::consts::FRAC_PI_2, 600., |_| panic!())
            .unwrap();
        let plane = |children| Op::Plane {
            size: [4., 4.],
            angle: 1.,
            distance: 600.,
            children,
        };
        let scene = plane(vec![group(1., vec![plane(vec![rect(0., 255)])])]);
        assert!(scene.draw(&mut canvas, Path::new(".")).is_err());
    }

    #[test]
    fn overlapping_siblings_fade_as_one_paint() {
        let scene = group(
            0.5,
            vec![rect(0., 0xff0000), group(1., vec![rect(2., 0x0000ff)])],
        );
        assert!(!scene.single_paint());
        let mut canvas = Canvas::new(6, 4).unwrap();
        scene
            .paint(&mut canvas, Path::new("."), [6, 4], 1., true)
            .unwrap();
        let pixels = canvas.pixels();
        assert!((127..=128).contains(&pixels[2]));
        // The opaque blue sibling has completely covered red before fading.
        assert_eq!(pixels[10], 0);
        assert_eq!(&pixels[8..12], &pixels[16..20]);
        assert!((127..=128).contains(&pixels[8]));
    }

    #[test]
    fn nested_single_paints_multiply_alpha_without_leaking_it() {
        let nested = group(0.5, vec![group(0.5, vec![rect(0., 0xff0000)])]);
        assert!(nested.single_paint());
        let mut canvas = Canvas::new(8, 4).unwrap();
        group(1., vec![nested, rect(4., 0x0000ff)])
            .paint(&mut canvas, Path::new("."), [8, 4], 1., true)
            .unwrap();
        let pixels = canvas.pixels();
        assert!((63..=65).contains(&pixels[2]));
        assert_eq!(&pixels[16..20], &[255, 0, 0, 255]);
    }
}
