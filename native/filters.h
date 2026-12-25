// Offscreen paints reuse the canvas's fonts, image cache and Core Text lines.
#import <Accelerate/Accelerate.h>

void tf_swap_context(void *ptr, void *tile) {
    TFCanvas *a = canvas(ptr), *b = canvas(tile);
    CGContextRef tmp = a->ctx;
    a->ctx = b->ctx;
    b->ctx = tmp;
}

// Rasterize in local axes at device resolution. Leave room for the blur tail
// and for source pixels outside the final clip which can contribute to it.
bool tf_filter_region(void *ptr, const double *bounds, double sigma,
                      double *rect, uint32_t *size) {
    CGContextRef g = canvas(ptr)->ctx;
    CGAffineTransform t = CGContextGetCTM(g);
    double sx = hypot(t.a, t.b), sy = hypot(t.c, t.d);
    if (!(sx > 0 && sy > 0 && sigma * MAX(sx, sy) <= 512)) return false;
    CGRect clip = CGContextGetClipBoundingBox(g);
    if (CGRectIsEmpty(clip)) return true;
    double dx = 3 * sigma + 2 / sx, dy = 3 * sigma + 2 / sy;
    CGRect r = CGRectInset(clip, -dx, -dy);
    if (bounds) {
        CGRect source = CGRectMake(bounds[0], bounds[1], bounds[2], bounds[3]);
        r = CGRectIntersection(r, CGRectInset(source, -dx, -dy));
        if (CGRectIsEmpty(r)) return true;
    }
    // Align to the parent's pixel grid for axis-aligned transforms.
    double tx = t.a < 0 ? -t.tx : t.tx, ty = t.d < 0 ? -t.ty : t.ty;
    double x = floor(CGRectGetMinX(r) * sx + tx) - tx;
    double y = floor(CGRectGetMinY(r) * sy + ty) - ty;
    double w = ceil(CGRectGetMaxX(r) * sx - x);
    double h = ceil(CGRectGetMaxY(r) * sy - y);
    if (!(w > 0 && h > 0 && w <= 8192 && h <= 8192)) return false;
    rect[0] = x / sx;
    rect[1] = y / sy;
    rect[2] = w / sx;
    rect[3] = h / sy;
    size[0] = (uint32_t)w;
    size[1] = (uint32_t)h;
    return true;
}

// Small animated radii need continuous weights as they approach zero.
static bool tf_gaussian_axis(vImage_Buffer src, vImage_Buffer dst, double sigma, bool vertical) {
    int16_t weights[19];
    int r = sigma < 0.25 ? 0 : (int)ceil(3 * sigma);
    int32_t sum = 0;
    for (int i = -r; i <= r; i++) {
        weights[i + r] = i == 0 ? 16384 : (int16_t)lround(16384 * exp(-0.5 * i * i / (sigma * sigma)));
        sum += weights[i + r];
    }
    Pixel_8888 clear = {0};
    uint32_t n = 2 * r + 1;
    return vImageConvolve_ARGB8888(&src, &dst, NULL, 0, 0, weights, vertical ? n : 1,
        vertical ? 1 : n, sum, clear, kvImageBackgroundColorFill) == kvImageNoError;
}

// Three box passes approximate a Gaussian at constant cost per pixel. A box
// with radius r has variance r(r+1)/3. Distribute the two neighbouring odd
// widths across the passes to match the requested variance on each axis.
static uint32_t tf_box_width(double sigma, int pass) {
    double r = floor((sqrt(1 + 4 * sigma * sigma) - 1) * 0.5);
    double wider = round(3 * (sigma * sigma - r * (r + 1)) / (2 * (r + 1)));
    return 2 * ((uint32_t)r + (pass < wider)) + 1;
}

static bool tf_filter_blur(vImage_Buffer image, double sx, double sy) {
    if (MAX(sx, sy) < 0.25) return true;
    size_t bytes = image.height * image.rowBytes;
    vImage_Buffer temp = image;
    temp.data = malloc(bytes);
    if (!temp.data) return false;
    bool ok = true;
    if (MAX(sx, sy) <= 3) {
        ok = tf_gaussian_axis(image, temp, sx, false) && tf_gaussian_axis(temp, image, sy, true);
    } else {
        Pixel_8888 clear = {0};
        for (int i = 0; i < 3; i++) {
            const vImage_Buffer *src = i == 1 ? &temp : &image, *dst = i == 1 ? &image : &temp;
            if (vImageBoxConvolve_ARGB8888(src, dst, NULL, 0, 0, tf_box_width(sy, i),
                    tf_box_width(sx, i), clear, kvImageBackgroundColorFill) != kvImageNoError) {
                ok = false;
                break;
            }
        }
        if (ok) memcpy(image.data, temp.data, bytes);
    }
    free(temp.data);
    return ok;
}

bool tf_filter_apply(void *tile, double sx, double sy, double brightness) {
    CGContextRef g = canvas(tile)->ctx;
    CGContextFlush(g);
    vImage_Buffer image = {CGBitmapContextGetData(g), CGBitmapContextGetHeight(g),
                           CGBitmapContextGetWidth(g), CGBitmapContextGetBytesPerRow(g)};
    if (!tf_filter_blur(image, sx, sy)) return false;
    if (brightness != 1) {
        // CSS brightness scales sRGB, preserving coverage. In premultiplied
        // BGRA each channel must be clamped to alpha, even on antialiased edges.
        uint8_t table[256];
        for (int i = 0; i < 256; i++) table[i] = (uint8_t)MIN(255, lround(i * brightness));
        for (size_t y = 0; y < image.height; y++) {
            uint8_t *p = (uint8_t *)image.data + y * image.rowBytes;
            for (size_t x = 0; x < image.width; x++, p += 4) {
                for (int k = 0; k < 3; k++) p[k] = MIN(table[p[k]], p[3]);
            }
        }
    }
    return true;
}

bool tf_paint_tile(void *ptr, void *tile, const double *rect) {
    CGImageRef result = CGBitmapContextCreateImage(canvas(tile)->ctx);
    if (!result) return false;
    tf_draw_frame(ptr, result, rect[0], rect[1], rect[2], rect[3], 0);
    CGImageRelease(result);
    return true;
}
