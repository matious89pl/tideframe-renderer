//! Perspective projection of a flat local paint through a centred X rotation.
use super::{Canvas, Handle, Rect};

unsafe extern "C" {
    fn tf_projection_scale(c: Handle) -> f64;
}

// Supersample small moving faces. Cap both bitmaps independently at 16 MiB.
fn raster(w: f64, h: f64, scale: f64) -> Result<(u32, u32), String> {
    let (x, y) = ((w * scale).ceil() as u32, (h * scale).ceil() as u32);
    if x == 0 || y == 0 || x > 8192 || y > 8192 || x * y > 4_194_304 {
        return Err("unsupported perspective bitmap size".into());
    }
    Ok((x, y))
}

impl Canvas {
    pub(crate) fn projected_bounds(
        [w, h]: [f64; 2],
        angle: f64,
        distance: f64,
    ) -> Result<Rect, String> {
        let (sin, cos) = angle.sin_cos();
        let half = h * 0.5;
        let z = half * sin / distance;
        if !(w > 0.
            && w <= 2048.
            && h > 0.
            && h <= 2048.
            && (1. ..=1e6).contains(&distance)
            && z.abs() <= 0.75)
        {
            return Err("unsupported perspective bounds".into());
        }
        // For centred point (x,y), W = 1 - y*sin(angle)/distance.
        // Both extremes have positive W, so the four corners bound the paint.
        let width = w / (1. - z.abs());
        let top = -half * cos / (1. + z);
        let bottom = half * cos / (1. - z);
        Ok([
            (w - width) * 0.5,
            half + top.min(bottom),
            width,
            (bottom - top).abs(),
        ])
    }

    pub(crate) fn project_x(
        &mut self,
        size: [f64; 2],
        angle: f64,
        distance: f64,
        draw: impl FnOnce(&mut Self) -> Result<(), String>,
    ) -> Result<(), String> {
        let [w, h] = size;
        let rect = Self::projected_bounds(size, angle, distance)?;
        let [_, top, width, height] = rect;
        let (sin, cos) = angle.sin_cos();
        if cos.abs() < 1e-9 {
            return Ok(());
        }
        // Shrink supersampling first on large faces, keeping the output bounded.
        let scale = (2. * unsafe { tf_projection_scale(self.raw()) })
            .clamp(1., 4.)
            .min((4_000_000. / (w * h).max(width * height)).sqrt().max(1.));
        let (sw, sh) = raster(w, h, scale)?;
        let (dw, dh) = raster(width, height, scale)?;
        let (sx, sy) = (f64::from(sw) / w, f64::from(sh) / h);
        let mut source = self.offscreen(sw, sh, |c| {
            if !c.concat([sx, 0., 0., sy, 0., 0.]) {
                return Err("invalid perspective transform".into());
            }
            draw(c)
        })?;
        let pixels = source.pixels().as_chunks::<4>().0;
        let mut projected = vec![0u32; (dw * dh) as usize];
        let k = sin / distance;
        // Invert the perspective divide once per scanline. Centred destination
        // (u,v) samples y=v/(cos+k*v), x=u*(1-k*y). Outside the trapezoid
        // stays transparent. Interpolation uses premultiplied BGRA throughout.
        for (j, row) in projected.chunks_exact_mut(dw as usize).enumerate() {
            let v = top - h * 0.5 + (j as f64 + 0.5) * height / f64::from(dh);
            let y = v / (cos + k * v);
            let step = width * (1. - k * y) * sx / f64::from(dw);
            let (a, b, fy) = taps((y + h * 0.5) * sy, sh);
            let first = &pixels[a * sw as usize..];
            let second = &pixels[b * sw as usize..];
            // Intersect each pixel with the projected span. A centre-only
            // test creates a staircase along the nearly vertical sides.
            let span = f64::from(sw) / step;
            let left = (f64::from(dw) - span) * 0.5;
            let right = left + span;
            for (i, pixel) in row.iter_mut().enumerate() {
                let start = (i as f64).max(left);
                let end = (i as f64 + 1.).min(right);
                if start >= end {
                    continue;
                }
                let coverage = ((end - start) * 256.).round() as u32;
                let x = ((start + end) * 0.5 - left) * step;
                let (l, r, fx) = taps(x, sw);
                *pixel = u32::from_ne_bytes(std::array::from_fn(|ch| {
                    let mix = |line: &[[u8; 4]]| {
                        u32::from(line[l][ch]) * (256 - fx) + u32::from(line[r][ch]) * fx
                    };
                    // The two sample weights and coverage have 8 fractional bits each.
                    let value = mix(first) * (256 - fy) + mix(second) * fy;
                    ((value * coverage + (1 << 23)) >> 24) as u8
                }));
            }
        }
        // SAFETY: the u32 buffer is aligned, contains exactly dw*dh BGRA pixels
        // and stays exclusively borrowed by the bitmap until the tile drops.
        let mut tile = unsafe { Self::with_pixels(dw, dh, projected.as_mut_ptr().cast()) }?;
        self.paint_tile(&mut tile, rect)
    }
}

// Bilinear sample indices and 8-bit fractional weight, clamped at the edges.
fn taps(position: f64, count: u32) -> (usize, usize, u32) {
    let x = (position - 0.5).clamp(0., f64::from(count - 1));
    let left = x as usize;
    (
        left,
        (left + 1).min(count as usize - 1),
        ((x - left as f64) * 256.).round() as u32,
    )
}
