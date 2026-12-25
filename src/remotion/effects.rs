//! Native CSS effects use local box coordinates and the caller's transforms.
use super::{Canvas, Handle, Rect, tf_begin, tf_end};

unsafe extern "C" {
    fn tf_soft_shape(
        c: Handle,
        rect: *const f64,
        radius: f64,
        sigma: f64,
        rgb: u32,
        alpha: f64,
        offset: *const f64,
    ) -> bool;
    fn tf_fade_edges(c: Handle, rect: *const f64, top: f64, bottom: f64) -> bool;
}

fn check_box([x, y, w, h]: Rect) -> Result<(), String> {
    if !(x.abs() <= 1e6 && y.abs() <= 1e6 && w > 0. && h > 0. && w <= 8192. && h <= 8192.) {
        return Err("unsupported effect dimensions".into());
    }
    Ok(())
}

impl Canvas {
    fn soft_shape(
        &mut self,
        rect: Rect,
        radius: f64,
        sigma: f64,
        rgb: u32,
        alpha: f64,
        offset: Option<[f64; 2]>,
    ) -> Result<(), String> {
        check_box(rect)?;
        if !(0. ..=1e6).contains(&radius) || !(0. ..=512.).contains(&sigma) {
            return Err("unsupported blur geometry".into());
        }
        let radius = radius.min(rect[2].min(rect[3]) / 2.);
        // Both arrays are borrowed only until the native call returns.
        let shift = offset.as_ref().map_or(std::ptr::null(), |p| p.as_ptr());
        if unsafe { tf_soft_shape(self.raw(), rect.as_ptr(), radius, sigma, rgb, alpha, shift) } {
            Ok(())
        } else {
            Err("could not create blur surface".into())
        }
    }

    pub(crate) fn blurred(
        &mut self,
        rect: Rect,
        radius: f64,
        sigma: f64,
        rgb: u32,
    ) -> Result<(), String> {
        self.soft_shape(rect, radius, sigma, rgb, self.opacity, None)
    }

    pub(crate) fn box_shadow(
        &mut self,
        rect: Rect,
        radius: f64,
        offset: [f64; 2],
        blur: f64,
        rgb: u32,
        opacity: f64,
    ) -> Result<(), String> {
        if !offset.iter().all(|v| v.abs() <= 1e6) || !(0. ..=1.).contains(&opacity) {
            return Err("invalid shadow offset or opacity".into());
        }
        self.soft_shape(
            rect,
            radius,
            blur / 2.,
            rgb,
            opacity * self.opacity,
            Some(offset),
        )
    }

    pub(crate) fn fade_layer(
        &mut self,
        rect: Rect,
        top: f64,
        bottom: f64,
        alpha: f64,
        draw: impl FnOnce(&mut Self) -> Result<(), String>,
    ) -> Result<(), String> {
        check_box(rect)?;
        if !(top >= 0. && bottom >= 0. && top + bottom <= rect[3]) {
            return Err("unsupported fade stops".into());
        }
        self.group(|c| {
            c.clip(rect);
            c.masked_layer(alpha, |c| {
                draw(c)?;
                if unsafe { tf_fade_edges(c.raw(), rect.as_ptr(), top, bottom) } {
                    Ok(())
                } else {
                    Err("could not create fade mask".into())
                }
            })
        })
    }

    /// Composite overlapping elements once, even when a mask is the only
    /// source of transparency.
    pub(crate) fn masked_layer(
        &mut self,
        alpha: f64,
        draw: impl FnOnce(&mut Self) -> Result<(), String>,
    ) -> Result<(), String> {
        if !(0. ..=1.).contains(&alpha) {
            return Err("invalid layer opacity".into());
        }
        let opacity = self.opacity;
        self.opacity = 1.;
        unsafe { tf_begin(self.raw(), opacity * alpha) }
        let result = draw(self);
        unsafe { tf_end(self.raw()) }
        self.opacity = opacity;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blur_edges_move_with_shape_and_retain_canvas_alpha() {
        let mut c = Canvas::new(96, 48).unwrap();
        for (x, alpha) in [(12., 1.), (60., 0.5)] {
            c.group(|c| {
                c.alpha(alpha);
                c.blurred([x, 12., 24., 24.], 12., 3., 0xff0000).unwrap();
            });
        }
        let pixels = c.pixels();
        let red = |x: usize, y: usize| pixels[4 * (96 * y + x) + 2];
        assert!(red(24, 24) > 248);
        assert!((122..=128).contains(&red(72, 24)));
        assert!((70..=145).contains(&red(11, 24)));
        assert!(red(9, 24) > 10 && red(9, 24) < red(11, 24));
        assert!(red(12, 12) < red(11, 24));
        assert_eq!(red(0, 0), 0);
    }

    #[test]
    fn outer_shadow_keeps_transparent_interior_and_honours_position() {
        let mut c = Canvas::new(64, 64).unwrap();
        c.box_shadow([12., 12., 36., 24.], 4., [3., 8.], 6., 0x0000ff, 0.5)
            .unwrap();
        let pixels = c.pixels();
        let blue = |x: usize, y: usize| pixels[4 * (64 * y + x)];
        assert_eq!(blue(30, 32), 0);
        assert_eq!(blue(30, 10), 0);
        assert!(blue(30, 37) > 110);
        assert!(blue(30, 37) > blue(30, 45));
        assert!(blue(50, 30) > blue(10, 30));
    }

    #[test]
    fn large_shadow_has_continuous_edges_and_a_clear_interior() {
        // Exercise both the baked and vector knockout at fractional positions.
        for scale in [0.75, 1.03] {
            let mut c = Canvas::new(768, 576).unwrap();
            c.transform(48.25, 40.002, scale, 0.);
            c.box_shadow([0., 0., 640., 480.], 32., [1., 2.], 16., 0xffffff, 0.5)
                .unwrap();
            let pixels = c.pixels();
            let alpha = |x: usize, y: usize| pixels[4 * (768 * y + x) + 3];
            let right = (48.25 + 640. * scale).ceil() as usize;
            let bottom = (40.002 + 480. * scale).ceil() as usize;
            let inset = (52. * scale).ceil() as usize;
            for x in 48 + inset..right - inset {
                for y in [39, bottom] {
                    assert!(alpha(x, y) > 15);
                    assert!(alpha(x, y).abs_diff(alpha(220, y)) <= 3);
                }
                assert!(alpha(x, 40) < 4);
                assert_eq!(alpha(x, 220), 0);
            }
            for y in 40 + inset..bottom - inset {
                for x in [47, right] {
                    assert!(alpha(x, y) > 15);
                    assert!(alpha(x, y).abs_diff(alpha(x, 220)) <= 3);
                }
            }
        }
    }

    #[test]
    fn oversized_shadow_fits_a_compact_tile() {
        // The uncompressed source exceeds the eight-megapixel tile limit.
        let mut c = Canvas::new(128, 96).unwrap();
        c.box_shadow([32., 24., 4096., 4096.], 12., [0., 2.], 8., 0x0000ff, 1.)
            .unwrap();
        let pixels = c.pixels();
        let blue = |x: usize, y: usize| pixels[4 * (128 * y + x)];
        assert!(blue(31, 72) > 64 && blue(100, 23) > 20);
        assert_eq!(blue(48, 72), 0);
    }

    #[test]
    fn asymmetric_mask_fades_composited_pixels_once() {
        let mut c = Canvas::new(32, 48).unwrap();
        c.fade_layer([4., 4., 24., 40.], 8., 16., 1., |c| {
            c.fill([0., 0., 32., 48.], 0., 0xff0000);
            c.fill([0., 0., 32., 48.], 0., 0x0000ff);
            Ok(())
        })
        .unwrap();
        let pixels = c.pixels();
        let blue = |x: usize, y: usize| pixels[4 * (32 * y + x)];
        assert_eq!(blue(3, 20), 0);
        assert_eq!(blue(15, 44), 0);
        assert!((6..=26).contains(&blue(15, 4)));
        assert!((133..=151).contains(&blue(15, 8)));
        assert_eq!(blue(15, 20), 255);
        assert!((56..=81).contains(&blue(15, 39)));
        assert_eq!(pixels[4 * (32 * 4 + 15) + 2], 0);
    }

    #[test]
    fn transformed_fade_preserves_group_alpha_and_restores_clip() {
        let mut c = Canvas::new(48, 64).unwrap();
        c.group(|c| {
            c.transform(8., 8., 2., 0.);
            c.alpha(0.5);
            c.fade_layer([0., 0., 16., 24.], 0., 8., 0.5, |c| {
                c.fill([0., 0., 16., 24.], 0., 0x00ff00);
                Ok(())
            })
            .unwrap();
            c.fill([0., 24., 16., 4.], 0., 0x00ff00);
        });
        let pixels = c.pixels();
        let green = |y: usize| pixels[4 * (48 * y + 24) + 1];
        assert_eq!(green(6), 0);
        assert!((63..=65).contains(&green(9)));
        assert!((24..=36).contains(&green(48)));
        assert!((127..=128).contains(&green(58)));
    }

    #[test]
    fn invalid_effects_reject_before_allocation() {
        let mut c = Canvas::new(32, 32).unwrap();
        let rect = [0., 0., 32., 32.];
        assert!(c.fade_layer(rect, 15., 18., 1., |_| Ok(())).is_err());
        assert!(c.blurred(rect, 0., -1., 0).is_err());
        assert!(c.blurred(rect, 0., f64::NAN, 0).is_err());
        assert!(c.blurred([0., 0., 99999., 40.], 0., 1., 0).is_err());
        assert!(c.box_shadow(rect, 1., [0., f64::NAN], 1., 0, 0.5).is_err());
    }

    #[test]
    fn offset_and_uncut_shape_do_not_share_a_knockout() {
        let mut c = Canvas::new(160, 56).unwrap();
        for (x, dx) in [(12., 8.), (68., -8.)] {
            c.box_shadow([x, 12., 24., 24.], 4., [dx, 0.], 6., 0x00ff00, 1.)
                .unwrap();
        }
        c.blurred([124., 12., 24., 24.], 4., 3., 0x00ff00).unwrap();
        let pixels = c.pixels();
        let green = |x: usize| pixels[4 * (160 * 24 + x) + 1];
        assert!(green(38) > 220 && green(65) > 220 && green(136) > 245);
        assert_eq!((green(28), green(76)), (0, 0));
    }

    #[test]
    fn transformed_shadow_honours_clip_and_opacity() {
        let mut c = Canvas::new(80, 80).unwrap();
        c.group(|c| {
            c.clip([0., 0., 60., 80.]);
            c.transform(10., 10., 2., 0.);
            c.alpha(0.5);
            c.box_shadow([4., 4., 16., 16.], 2., [9., 0.], 4., 0xff0000, 0.5)
                .unwrap();
        });
        let pixels = c.pixels();
        let red = |x: usize| pixels[4 * (80 * 34 + x) + 2];
        assert_eq!(red(47), 0);
        assert!((60..=65).contains(&red(54)));
        assert_eq!(red(61), 0);
    }
}
