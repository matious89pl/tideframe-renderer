//! SVG geometry in compact, absolute user-space records. The reader checks
//! the size of each record before handing its coordinates to Core Graphics.
use super::{Canvas, Handle};

unsafe extern "C" {
    fn tf_path(
        c: Handle,
        data: *const f64,
        count: usize,
        rgb: u32,
        stroke: f64,
        cap: u8,
        join: u8,
        evenodd: bool,
    ) -> bool;
}

impl Canvas {
    pub(crate) fn svg_path(
        &mut self,
        segments: &[f64],
        rgb: u32,
        stroke: f64,
        cap: u8,
        join: u8,
        evenodd: bool,
    ) -> Result<(), String> {
        if cap > 2
            || join > 2
            || !(0. ..=1e6).contains(&stroke)
            || segments.first() != Some(&0.)
            || segments.len() > 262_144
            || !segments.iter().all(|x| x.abs() <= 1e6)
        {
            return Err("invalid SVG path geometry".into());
        }
        // SAFETY: The native call reads at most segments.len() doubles and
        // borrows this canvas only for the duration of the call.
        if !unsafe {
            tf_path(
                self.raw(),
                segments.as_ptr(),
                segments.len(),
                rgb,
                stroke,
                cap,
                join,
                evenodd,
            )
        } {
            return Err("invalid SVG path record".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_validates_records_and_draws_caps_and_holes() {
        let mut c = Canvas::new(32, 32).unwrap();
        for data in [
            &[0., 0.][..],
            &[0., 1., 1., 2., 2., 3.],
            &[0., 0., 0., 6.],
            &[0., 0., f64::NAN],
            &[1., 0., 0.],
        ] {
            assert!(c.svg_path(data, 0, 0., 0, 0, false).is_err());
        }
        let line = [0., 8., 4., 1., 24., 4.];
        c.svg_path(&line, 0xff0000, 6., 0, 0, false).unwrap();
        assert_eq!(c.pixels()[(4 * 32 + 6) * 4 + 2], 0);
        c.svg_path(&line, 0xff0000, 6., 1, 1, false).unwrap();
        assert_eq!(c.pixels()[(4 * 32 + 6) * 4 + 2], 255);

        let rings = [
            0., 2., 10., 1., 30., 10., 1., 30., 30., 1., 2., 30., 4., 0., 8., 15., 1., 24., 15.,
            1., 24., 25., 1., 8., 25., 4.,
        ];
        c.svg_path(&rings, 0x00ff00, 0., 0, 0, true).unwrap();
        assert_eq!(c.pixels()[(19 * 32 + 4) * 4 + 1], 255);
        assert_eq!(c.pixels()[(19 * 32 + 16) * 4 + 1], 0);
        c.svg_path(&rings, 0x00ff00, 0., 0, 0, false).unwrap();
        assert_eq!(c.pixels()[(19 * 32 + 16) * 4 + 1], 255);
    }
}
