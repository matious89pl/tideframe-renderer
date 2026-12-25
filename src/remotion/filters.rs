//! Isolated paints for CSS filters. Keep fonts, images and video decoders on
//! the original canvas, changing only the bitmap while drawing a subtree.
use super::{Canvas, Handle, Rect};
use std::{cell::Cell, mem::swap, ptr};

unsafe extern "C" {
    fn tf_swap_context(c: Handle, tile: Handle);
    fn tf_filter_region(
        c: Handle,
        bounds: *const f64,
        sigma: f64,
        rect: *mut f64,
        size: *mut u32,
    ) -> bool;
    fn tf_filter_apply(tile: Handle, sx: f64, sy: f64, brightness: f64) -> bool;
    fn tf_paint_tile(c: Handle, tile: Handle, rect: *const f64) -> bool;
}

// Limit simultaneous nested bitmaps per render thread to 64 MiB. Only one
// isolated paint at a time needs the additional convolution scratch buffer.
thread_local! {
    static ACTIVE_PIXELS: Cell<usize> = const { Cell::new(0) };
}

struct Target<'a> {
    canvas: &'a mut Canvas,
    tile: &'a mut Canvas,
    pixels: usize,
}

impl Target<'_> {
    fn switch(&mut self) {
        // Both contexts have the same BGRA format. Each remains uniquely
        // owned, and its slice length and alpha must travel with it.
        unsafe { tf_swap_context(self.canvas.raw(), self.tile.raw()) }
        swap(&mut self.canvas.bytes, &mut self.tile.bytes);
        swap(&mut self.canvas.opacity, &mut self.tile.opacity);
    }
}

impl Drop for Target<'_> {
    fn drop(&mut self) {
        self.switch();
        ACTIVE_PIXELS.set(ACTIVE_PIXELS.get() - self.pixels);
    }
}

impl Canvas {
    pub(crate) fn offscreen(
        &mut self,
        w: u32,
        h: u32,
        draw: impl FnOnce(&mut Self) -> Result<(), String>,
    ) -> Result<Self, String> {
        Self::check_size(w, h)?;
        let pixels = w as usize * h as usize;
        let active = ACTIVE_PIXELS.get() + pixels;
        if active > 16_777_216 {
            return Err("offscreen bitmap budget exceeded".into());
        }
        let mut tile = Self::new(w, h)?;
        ACTIVE_PIXELS.set(active);
        let mut target = Target {
            canvas: self,
            tile: &mut tile,
            pixels,
        };
        target.switch();
        draw(target.canvas)?;
        drop(target);
        Ok(tile)
    }

    /// Composite a top-down bitmap under this canvas's current clip and transform.
    pub(crate) fn paint_tile(&mut self, tile: &mut Canvas, rect: Rect) -> Result<(), String> {
        if rect[2] <= 0. || rect[3] <= 0. || rect.iter().any(|v| !v.is_finite()) {
            return Err("invalid tile dimensions".into());
        }
        // The bridge draws and releases the image before either borrow ends.
        if unsafe { tf_paint_tile(self.raw(), tile.raw(), rect.as_ptr()) } {
            Ok(())
        } else {
            Err("could not composite native bitmap".into())
        }
    }

    pub(crate) fn filtered(
        &mut self,
        bounds: Option<Rect>,
        sigma: f64,
        brightness: f64,
        draw: impl FnOnce(&mut Self) -> Result<(), String>,
    ) -> Result<(), String> {
        if !(0. ..=512.).contains(&sigma)
            || !(0. ..=256.).contains(&brightness)
            || bounds.is_some_and(|b| b[2] < 0. || b[3] < 0. || b.iter().any(|v| !v.is_finite()))
        {
            return Err("invalid filter parameters".into());
        }
        let mut rect = [0.; 4];
        let mut size = [0; 2];
        let source = bounds.as_ref().map_or(ptr::null(), |b| b.as_ptr());
        // The bridge borrows both rectangles and the size only for this call.
        if !unsafe {
            tf_filter_region(
                self.raw(),
                source,
                sigma,
                rect.as_mut_ptr(),
                size.as_mut_ptr(),
            )
        } {
            return Err("unsupported filter dimensions".into());
        }
        let [w, h] = size;
        if w == 0 || h == 0 {
            return Ok(());
        }
        let [x, y, width, height] = rect;
        let (sx, sy) = (f64::from(w) / width, f64::from(h) / height);
        let mut tile = self.offscreen(w, h, |c| {
            if !c.concat([sx, 0., 0., sy, -x * sx, -y * sy]) {
                return Err("unsupported filter transform".into());
            }
            draw(c)
        })?;
        if !unsafe { tf_filter_apply(tile.raw(), sigma * sx, sigma * sy, brightness) } {
            return Err("could not apply native filter".into());
        }
        // The parent still has its original transform, clip and group alpha.
        self.paint_tile(&mut tile, rect)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::Text;

    #[test]
    fn brightness_preserves_coverage_and_composites_overlaps_once() {
        let mut c = Canvas::new(80, 64).unwrap();
        c.group(|c| {
            c.transform(8., 4., 2., 0.);
            c.alpha(0.5);
            c.filtered(Some([2., 3., 20., 12.]), 0., 2., |c| {
                c.fill([2., 3., 12., 12.], 0., 0x008040);
                c.alpha(0.5);
                c.fill([6., 3., 16., 6.], 0., 0xff2000);
                Ok(())
            })
            .unwrap();
        });
        let p = c.pixels();
        let pixel = |x, y| &p[4 * (80 * y + x)..][..4];
        assert_eq!(pixel(10usize, 16usize), [0; 4]);
        let solid = pixel(14, 12);
        assert!((63..=65).contains(&solid[0]));
        assert!((127..=128).contains(&solid[1]) && solid[1] == solid[3]);
        assert_eq!(solid[2], 0);
        assert_eq!(pixel(22, 12)[3], solid[3]);
        let translucent = pixel(46, 12);
        assert!((63..=65).contains(&translucent[3]));
        assert_eq!(translucent[2], translucent[3]);
        assert!((15..=17).contains(&translucent[1]));
        assert_eq!(pixel(46, 28), [0; 4]);
    }

    #[test]
    fn blur_uses_pixels_from_outside_the_final_clip_at_device_scale() {
        for sigma in [0.5, 1.25, 4., 12.] {
            let mut c = Canvas::new(256, 192).unwrap();
            c.clip([128., 0., 128., 192.]);
            c.transform(0., 0., 2., 0.);
            let source = [0., 0., 64., 96.];
            c.filtered(Some(source), sigma, 1., |c| {
                c.fill(source, 0., 0xff0000);
                Ok(())
            })
            .unwrap();
            let p = c.pixels();
            let alpha = |x: usize| p[4 * (96 * 256 + x) + 3];
            assert_eq!(alpha(127), 0);
            assert!((70..=130).contains(&alpha(128)), "{sigma} {}", alpha(128));
            let dx = (2. * sigma) as usize;
            assert!((10..=55).contains(&alpha(128 + dx)));
            assert_eq!(alpha(128 + 4 * dx), 0);
            assert!(
                p.chunks_exact(4)
                    .all(|p| p[0] == 0 && p[1] == 0 && p[2] == p[3])
            );
        }
    }

    #[test]
    fn identity_filter_keeps_scaled_rounded_edges_on_the_parent_pixel_grid() {
        let bounds = [7., 11., 90., 80.];
        let render = |filtered| {
            let mut c = Canvas::new(160, 108).unwrap();
            c.concat([1.287, 0., 0., 0.837, 2.929, 12.19]);
            let draw = |c: &mut Canvas| {
                c.fill(bounds, 18., 0x33ccaa);
                Ok(())
            };
            if filtered {
                c.filtered(Some(bounds), 0., 1., draw).unwrap();
            } else {
                draw(&mut c).unwrap();
            }
            c
        };
        let (mut direct, mut tile) = (render(false), render(true));
        assert!(
            direct
                .pixels()
                .iter()
                .zip(tile.pixels())
                .all(|(a, b)| a.abs_diff(*b) < 5)
        );
    }

    #[test]
    fn isolated_text_uses_loaded_faces_and_parent_rotation() {
        let mut c = Canvas::new(120, 120).unwrap();
        let font = Text::new(40., c.browser_face("arial", 400).unwrap(), 0xffffff);
        c.transform(100., 12., 1., std::f64::consts::FRAC_PI_2);
        c.filtered(None, 2., 1., |c| {
            c.text_baseline("A", font, 0., 40.);
            Ok(())
        })
        .unwrap();
        let p = c.pixels();
        let rows = |a: usize, b: usize| &p[4 * 120 * a..4 * 120 * b];
        assert!(rows(10, 42).chunks_exact(4).any(|p| p[3] > 64));
        assert!(rows(50, 120).iter().all(|&v| v == 0));
    }

    #[test]
    fn failed_nested_draw_restores_target_length_alpha_and_budget() {
        let mut c = Canvas::new(80, 64).unwrap();
        c.alpha(0.5);
        let result = c.offscreen(20, 30, |c| {
            assert_eq!(c.pixels().len(), 20 * 30 * 4);
            assert!(c.offscreen(4096, 4096, |_| Ok(())).is_err());
            c.filtered(None, 1., 1., |c| {
                c.fill([0., 0., 12., 16.], 0., 0x0000ff);
                Err("stop".into())
            })
        });
        assert_eq!(result.err().as_deref(), Some("stop"));
        assert_eq!(ACTIVE_PIXELS.get(), 0);
        assert_eq!(c.pixels().len(), 80 * 64 * 4);
        assert!(c.pixels().iter().all(|&v| v == 0));
        c.fill([0., 0., 80., 64.], 0., 0xff0000);
        assert!((127..=128).contains(&c.pixels()[3]));
    }

    #[test]
    fn invalid_filters_fail_before_drawing() {
        let mut c = Canvas::new(30, 30).unwrap();
        for (sigma, brightness) in [
            (f64::NAN, 1.),
            (0., f64::INFINITY),
            (-1., 0.),
            (513., 1.),
            (1., -1.),
        ] {
            assert!(c.filtered(None, sigma, brightness, |_| panic!()).is_err());
        }
        c.transform(0., 0., 2., 0.);
        assert!(c.filtered(None, 256.1, 1., |_| panic!()).is_err());
    }
}
