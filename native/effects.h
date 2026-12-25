// Included by graphics.m. Cache the untransformed soft shape, so the same
// texture follows an animated box without rasterising a new blur per frame.
static id softShape(TFCanvas *c, double w, double h, double r, double sigma, double scale,
                    uint32_t rgb, double alpha, const double *cut, CGRect *bounds) {
    // At quarter opacity the Gaussian tail beyond 2.5 sigma rounds
    // to zero in 8-bit alpha. Skip that transparent outer margin.
    double tail = alpha <= 0.25 ? 2.5 : 3;
    double pad = ceil(tail * sigma * scale) + 1;
    size_t width = ceil(w * scale) + 2 * pad, height = ceil(h * scale) + 2 * pad;
    if (width * height > 8388608) return nil;
    *bounds = CGRectMake(-pad / scale, -pad / scale, width / scale, height / scale);
    NSArray *key = @[@(w), @(h), @(r), @(sigma), @(scale), @(rgb), @(alpha),
                     cut ? @[@(cut[0]), @(cut[1])] : NSNull.null];
    id cached = [c->effects objectForKey:key];
    if (cached) return cached;

    CGContextRef tile = CGBitmapContextCreate(NULL, width, height, 8, width * 4, c->rgb,
        kCGBitmapByteOrder32Little | kCGImageAlphaPremultipliedFirst);
    if (!tile) return nil;
    // Move the opaque source entirely off the tile and project only its
    // shadow back into it. The Quartz blur parameter is twice CSS sigma.
    double shift = 2. * width;
    CGColorRef ink = colour(c, rgb, alpha);
    CGContextSetShadowWithColor(tile, CGSizeMake(-shift, 0), 2 * sigma * scale, ink);
    CGColorRelease(ink);
    addRect(tile, CGRectMake(shift + pad, height - pad - h * scale, w * scale, h * scale),
            r * scale);
    CGContextFillPath(tile);
    if (cut) {
        // The texture is centred on the shifted shadow. Erase the
        // original border box in the bitmap's bottom-up coordinates.
        CGContextSetShadowWithColor(tile, CGSizeZero, 0, NULL);
        CGContextSetBlendMode(tile, kCGBlendModeClear);
        addRect(tile, CGRectMake(pad - cut[0], height - pad - h + cut[1], w, h), r);
        CGContextFillPath(tile);
    }
    cached = CFBridgingRelease(CGBitmapContextCreateImage(tile));
    CGContextRelease(tile);
    if (cached) [c->effects setObject:cached forKey:key cost:width * height * 4];
    return cached;
}

// For a large rounded rectangle, only the corners change along both axes.
// Render a compact box with the same subpixel end coordinates, then extend
// the flat parts of each edge. Keep blur tails off the stretch boundaries.
static void drawShadowBands(void *ptr, CGImageRef image, double x, double y, CGRect bounds,
                            double cap, double extraW, double extraH, CGRect clip) {
    CGContextRef g = canvas(ptr)->ctx;
    const double w = bounds.size.width, h = bounds.size.height;
    double dx[] = {x, x + cap, x + w + extraW - cap, x + w + extraW};
    double dy[] = {y, y + cap, y + h + extraH - cap, y + h + extraH};
    // Snap only the internal divisions. Preserve the exact subpixel silhouette.
    CGAffineTransform t = CGContextGetCTM(g);
    for (int i = 1; i <= 2; i++) {
        dx[i] = (round(dx[i] * t.a + t.tx) - t.tx) / t.a;
        dy[i] = (round(dy[i] * t.d + t.ty) - t.ty) / t.d;
    }
    // Use the whole texture under each rectangular clip so bilinear taps
    // at a seam can read the adjacent texels. Abutting clips must be hard.
    for (int row = 0; row < 3; ++row) {
        for (int col = 0; col < 3; ++col) {
            // The knockout completely contains the centre.
            if (row == 1 && col == 1) continue;
            CGRect region = CGRectMake(dx[col], dy[row], dx[col + 1] - dx[col], dy[row + 1] - dy[row]);
            if (!CGRectIntersectsRect(region, clip)) continue;
            double sx = col == 1 ? 1 + extraW / (w - 2 * cap) : 1;
            double sy = row == 1 ? 1 + extraH / (h - 2 * cap) : 1;
            double left = x + (col == 2 ? extraW : cap * (1 - sx));
            double top = y + (row == 2 ? extraH : cap * (1 - sy));
            CGContextSaveGState(g);
            CGContextClipToRect(g, region);
            tf_draw_frame(ptr, image, left, top, w * sx, h * sy, 0);
            CGContextRestoreGState(g);
        }
    }
}

// An outer shadow is the same blur with an offset and a hole punched out
// by the unshifted border box. A CSS filter blur has no such hole.
bool tf_soft_shape(void *ptr, const double *rect, double radius, double sigma,
                   uint32_t rgb, double alpha, const double *offset) {
    @autoreleasepool {
        TFCanvas *c = canvas(ptr);
        CGRect box = CGRectMake(rect[0], rect[1], rect[2], rect[3]);
        CGRect clip = CGContextGetClipBoundingBox(c->ctx);
        if (alpha == 0 || CGRectIsEmpty(clip)) return true;
        if (offset && (CGRectContainsRect(CGRectInset(box, radius, 0), clip) ||
                       CGRectContainsRect(CGRectInset(box, 0, radius), clip))) return true;
        double x = rect[0] + (offset ? offset[0] : 0);
        double y = rect[1] + (offset ? offset[1] : 0);
        CGAffineTransform t = CGContextGetCTM(c->ctx);
        bool aligned = t.a == 1 && t.d == -1 && t.b == 0 && t.c == 0;
        bool cut = false;
        double cap = 0, extraW = 0, extraH = 0;
        CGRect bounds;
        id tile = nil;
        if (sigma > 0) {
            // Prefer 1:1 cached blits. Oversized blurs keep at least eight
            // samples per standard deviation at a reduced resolution.
            double area = (rect[2] + 6 * sigma) * (rect[3] + 6 * sigma);
            double scale = area <= 2097152 ? 1 : fmin(1, 8 / sigma);
            // Cache the knockout when its texture has device resolution.
            // Keep a vector clip for magnification, rotation and when
            // rounding a translated shadow would also shift its hard edge.
            cut = offset && scale == 1 && t.b == 0 && t.c == 0 &&
                fabs(t.a) <= 1 && fabs(t.d) <= 1 &&
                (!aligned || (fabs(remainder(x + t.tx, 1)) < 1./64 &&
                              fabs(remainder(t.ty - y, 1)) < 1./64));
            if (offset && area >= 262144 && t.b == 0 && t.c == 0 &&
                fabs(t.a) >= 0.25 && fabs(t.a) <= 4 && fabs(t.d) >= 0.25 && fabs(t.d) <= 4) {
                // Include the displaced knockout and leave a guard for filtering.
                double edge = radius + fmax(fabs(offset[0]), fabs(offset[1])) + 3 * sigma;
                double inset = ceil(edge * scale) + 2;
                // Keep the stretch factor bounded even on very large boxes.
                double dw = floor(rect[2] * scale) - 2 * inset - fmax(8, ceil(rect[2] * scale / 64));
                double dh = floor(rect[3] * scale) - 2 * inset - fmax(8, ceil(rect[3] * scale / 64));
                if (dw > 0 && dh > 0) {
                    cap = inset / scale;
                    extraW = dw / scale;
                    extraH = dh / scale;
                }
            }
            tile = softShape(c, rect[2] - extraW, rect[3] - extraH, radius, sigma, scale, rgb, alpha,
                             cut ? offset : NULL, &bounds);
            if (!tile) return false;
        }
        CGContextSaveGState(c->ctx);
        if (offset && !cut) {
            CGContextAddRect(c->ctx, clip);
            if (cap) {
                // A clipped Quartz scanline can extend into the knockout
                // if its top/bottom edge is within 1/64 px of a row boundary.
                double a = box.origin.y * t.d + t.ty;
                double b = a + box.size.height * t.d;
                if (fabs(a - round(a)) < 1./64) a = round(a);
                if (fabs(b - round(b)) < 1./64) b = round(b);
                box.origin.y = (a - t.ty) / t.d;
                box.size.height = (b - a) / t.d;
            }
            addRect(c->ctx, box, radius);
            CGContextEOClip(c->ctx);
        }
        if (tile) {
            // Alpha is already baked into the tile. Snap only soft, 1:1
            // images in device space to avoid an expensive per-pixel resample.
            CGContextSetAlpha(c->ctx, 1);
            x += bounds.origin.x;
            y += bounds.origin.y;
            if (aligned && sigma >= 3 && bounds.size.width == CGImageGetWidth((__bridge CGImageRef)tile)) {
                x = round(x + t.tx) - t.tx;
                y = t.ty - round(t.ty - y);
            }
            if (cap) {
                drawShadowBands(ptr, (__bridge CGImageRef)tile, x, y, bounds, cap - bounds.origin.x,
                                extraW, extraH, clip);
            } else {
                tf_draw_frame(ptr, (__bridge CGImageRef)tile, x, y,
                              bounds.size.width, bounds.size.height, 0);
            }
        } else {
            CGContextSetAlpha(c->ctx, alpha);
            tf_rect(ptr, x, y, rect[2], rect[3], radius, rgb, 0);
        }
        CGContextRestoreGState(c->ctx);
        return true;
    }
}

// Multiply the composited layer by the CSS mask. Limit the gradient
// draws to its two edge bands, leaving the opaque centre untouched.
bool tf_fade_edges(void *ptr, const double *rect, double top, double bottom) {
    TFCanvas *c = canvas(ptr);
    CGFloat colors[] = {0,0,0,0, 0,0,0,1};
    CGGradientRef ramp = CGGradientCreateWithColorComponents(c->rgb, colors, NULL, 2);
    if (!ramp) return false;
    double start = rect[1], end = start + rect[3];
    CGContextSaveGState(c->ctx);
    CGContextSetAlpha(c->ctx, 1);
    CGContextSetBlendMode(c->ctx, kCGBlendModeDestinationIn);
    if (top > 0) CGContextDrawLinearGradient(c->ctx, ramp,
        CGPointMake(0, start), CGPointMake(0, start + top), 0);
    if (bottom > 0) CGContextDrawLinearGradient(c->ctx, ramp,
        CGPointMake(0, end), CGPointMake(0, end - bottom), 0);
    CGContextRestoreGState(c->ctx);
    CGGradientRelease(ramp);
    return true;
}
