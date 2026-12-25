// The bridge owns process-local fonts, images and Core Text lines. All layout,
// scene timing and animation are supplied by Rust in top-left coordinates.
#import <Foundation/Foundation.h>
#import <CoreGraphics/CoreGraphics.h>
#import <CoreText/CoreText.h>
#import <ImageIO/ImageIO.h>

@interface TFCanvas : NSObject {
@public
    CGContextRef ctx;
    CGColorSpaceRef rgb;
    NSCache *effects;
    NSMutableDictionary *faces, *lines, *images, *panels;
}
@end
@implementation TFCanvas
- (instancetype)init {
    if ((self = [super init])) {
        rgb = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        faces = [NSMutableDictionary dictionary];
        lines = [NSMutableDictionary dictionary];
        images = [NSMutableDictionary dictionary];
        panels = [NSMutableDictionary dictionary];
        effects = [NSCache new];
        effects.totalCostLimit = 32 * 1024 * 1024;
        effects.countLimit = 32;
    }
    return self;
}
- (void)dealloc {
    if (ctx) CGContextRelease(ctx);
    CGColorSpaceRelease(rgb);
}
@end

static inline TFCanvas *canvas(void *ptr) { return (__bridge TFCanvas *)ptr; }

void *tf_canvas(uint32_t w, uint32_t h, uint8_t *pixels) {
    @autoreleasepool {
        TFCanvas *c = [TFCanvas new];
        c->ctx = CGBitmapContextCreate(pixels, w, h, 8, (size_t)w * 4, c->rgb,
            kCGBitmapByteOrder32Little | kCGImageAlphaPremultipliedFirst);
        if (!c->ctx) return NULL;
        CGContextTranslateCTM(c->ctx, 0, h);
        CGContextScaleCTM(c->ctx, 1, -1);
        CGContextSetShouldSmoothFonts(c->ctx, true);
        CGContextSetShouldSubpixelPositionFonts(c->ctx, true);
        CGContextSetShouldSubpixelQuantizeFonts(c->ctx, false);
        CGContextSetInterpolationQuality(c->ctx, kCGInterpolationLow);
        return (__bridge_retained void *)c;
    }
}

void tf_release(void *ptr) { @autoreleasepool { (void)CFBridgingRelease(ptr); } }
const uint8_t *tf_pixels(void *ptr) {
    CGContextRef g = canvas(ptr)->ctx;
    CGContextFlush(g);
    return CGBitmapContextGetData(g);
}

bool tf_font(void *ptr, const char *path, uint32_t weight) {
    @autoreleasepool {
        NSData *bytes = [NSData dataWithContentsOfFile:@(path)];
        if (!bytes) return false;
        CTFontDescriptorRef desc = CTFontManagerCreateFontDescriptorFromData((__bridge CFDataRef)bytes);
        if (!desc) return false;
        CTFontRef face = CTFontCreateWithFontDescriptor(desc, 48, NULL);
        CFRelease(desc);
        if (!face) return false;
        // Keys above the reserved system weights are explicit local faces.
        if (weight >= 1000) {
            canvas(ptr)->faces[@(weight)] = (__bridge id)face;
            CFRelease(face);
            return true;
        }
        NSString *family = CFBridgingRelease(CTFontCopyFamilyName(face));
        NSData *os2 = CFBridgingRelease(CTFontCopyTable(face, kCTFontTableOS2, 0));
        const uint8_t *p = os2.bytes;
        bool valid = [family isEqualToString:@"Inter"] && os2.length >= 6 &&
                     (uint32_t)(p[4] * 256 + p[5]) == weight;
        if (valid) canvas(ptr)->faces[@(weight)] = (__bridge id)face;
        CFRelease(face);
        return valid;
    }
}
// Resolve local browser defaults by PostScript name. Core Text silently
// substitutes another face if a requested font isn't available.
bool tf_named_font(void *ptr, const char *name, uint32_t key) {
    @autoreleasepool {
        TFCanvas *c = canvas(ptr);
        if (c->faces[@(key)]) return true;
        NSString *wanted = @(name);
        CTFontRef face = CTFontCreateWithName((__bridge CFStringRef)wanted, 48, NULL);
        if (!face) return false;
        NSString *actual = CFBridgingRelease(CTFontCopyPostScriptName(face));
        bool valid = [wanted isEqualToString:actual];
        if (valid) c->faces[@(key)] = (__bridge id)face;
        CFRelease(face);
        return valid;
    }
}

// Keep the optical-size axis automatic when the line is resized. Core Text
// otherwise clamps or ignores an unsupported variation without an error.
bool tf_variable_face(void *ptr, uint32_t key, uint32_t weight, uint32_t target) {
    @autoreleasepool {
        TFCanvas *c = canvas(ptr);
        if (c->faces[@(target)]) return true;
        CTFontRef base = (__bridge CTFontRef)c->faces[@(key)];
        if (!base) return false;
        NSNumber *tag = @((uint32_t)'wght');
        NSArray *axes = CFBridgingRelease(CTFontCopyVariationAxes(base));
        for (NSDictionary *axis in axes) {
            if (![axis[(__bridge id)kCTFontVariationAxisIdentifierKey] isEqual:tag]) continue;
            if (weight < [axis[(__bridge id)kCTFontVariationAxisMinimumValueKey] doubleValue] ||
                weight > [axis[(__bridge id)kCTFontVariationAxisMaximumValueKey] doubleValue]) return false;
            NSDictionary *attrs = @{(__bridge id)kCTFontVariationAttribute: @{tag: @(weight)}};
            CTFontDescriptorRef desc = CTFontDescriptorCreateWithAttributes((__bridge CFDictionaryRef)attrs);
            CTFontRef face = CTFontCreateCopyWithAttributes(base, 48, NULL, desc);
            CFRelease(desc);
            if (!face) return false;
            c->faces[@(target)] = CFBridgingRelease(face);
            return true;
        }
        return false;
    }
}

// Keep digit variants local to this canvas. The derived face never replaces
// the proportional face used elsewhere in the same composition.
bool tf_tabular_face(void *ptr, uint32_t key, uint32_t target) {
    @autoreleasepool {
        TFCanvas *c = canvas(ptr);
        if (c->faces[@(target)]) return true;
        CTFontRef base = (__bridge CTFontRef)c->faces[@(key)];
        if (!base) return false;
        NSDictionary *feature = @{
            (__bridge id)kCTFontOpenTypeFeatureTag: @"tnum",
            (__bridge id)kCTFontOpenTypeFeatureValue: @1
        };
        NSDictionary *attrs = @{(__bridge id)kCTFontFeatureSettingsAttribute: @[feature]};
        CTFontDescriptorRef descriptor = CTFontDescriptorCreateWithAttributes((__bridge CFDictionaryRef)attrs);
        CTFontRef variant = CTFontCreateCopyWithAttributes(base, 48, NULL, descriptor);
        CFRelease(descriptor);
        if (!variant) return false;
        c->faces[@(target)] = CFBridgingRelease(variant);
        return true;
    }
}

static CGColorRef colour(TFCanvas *c, uint32_t rgb, double alpha) {
    CGFloat channels[] = { ((rgb >> 16) & 255) / 255., ((rgb >> 8) & 255) / 255., (rgb & 255) / 255., alpha };
    return CGColorCreate(c->rgb, channels);
}

// The cache retains each line until cleared. Callers use the returned pointer
// only for the duration of a single draw or measurement.
static CTLineRef lineFor(TFCanvas *c, NSString *s, double size, uint32_t weight,
                         double tracking, uint32_t ink, uint32_t accent) {
    NSArray *key = @[s, @(size), @(weight), @(tracking), @(ink), @(accent)];
    id hit = c->lines[key];
    if (hit) return (__bridge CTLineRef)hit;
    CTFontRef face = (__bridge CTFontRef)c->faces[@(weight)];
    CTFontRef font;
    if (face) {
        font = CTFontCreateCopyWithAttributes(face, size, NULL, NULL);
    } else {
        // A named system weight can map to a different numeric value, e.g.
        // Heavy may be 860. Request the actual OpenType wght coordinate.
        NSDictionary *traits = @{(__bridge id)kCTFontVariationAttribute:
            @{@((uint32_t)'wght'): @(weight)}};
        CTFontDescriptorRef descriptor = CTFontDescriptorCreateWithAttributes((__bridge CFDictionaryRef)traits);
        CTFontRef base = CTFontCreateUIFontForLanguage(kCTFontUIFontSystem, size, NULL);
        font = CTFontCreateCopyWithAttributes(base, size, NULL, descriptor);
        CFRelease(base);
        CFRelease(descriptor);
    }
    NSMutableDictionary *attrs = [@{
        (__bridge id)kCTFontAttributeName: (__bridge id)font,
        (__bridge id)kCTForegroundColorAttributeName: CFBridgingRelease(colour(c, ink, 1))
    } mutableCopy];
    if (tracking != 0) attrs[(__bridge id)kCTKernAttributeName] = @(tracking);
    CFRelease(font);
    NSMutableAttributedString *attributed = [[NSMutableAttributedString alloc] init];
    NSArray<NSString *> *parts = [s componentsSeparatedByString:@"\x1f"];
    for (NSUInteger i = 0; i < parts.count; ++i) {
        if (i) attrs[(__bridge id)kCTForegroundColorAttributeName] =
            CFBridgingRelease(colour(c, (i & 1) ? accent : ink, 1));
        [attributed appendAttributedString:[[NSAttributedString alloc] initWithString:parts[i] attributes:attrs]];
    }
    id line = CFBridgingRelease(CTLineCreateWithAttributedString((__bridge CFAttributedStringRef)attributed));
    if (c->lines.count >= 4096) [c->lines removeAllObjects];
    c->lines[key] = line;
    return (__bridge CTLineRef)line;
}

// The layout box need not enclose ink (negative tracking and overhangs
// are common). Use actual glyph bounds to limit transparency allocations.
bool tf_text_bounds(void *ptr, const uint8_t *bytes, size_t len, double size, uint32_t key,
                    double tracking, uint32_t ink, double anchor, double *out) {
    @autoreleasepool {
        NSString *s = [[NSString alloc] initWithBytes:bytes length:len encoding:NSUTF8StringEncoding];
        CTLineRef line = lineFor(canvas(ptr), s, size, key, tracking, ink, ink);
        CGRect rect = CTLineGetImageBounds(line, NULL);
        if (CGRectIsNull(rect) || CGRectIsInfinite(rect)) return false;
        out[0] = rect.origin.x - anchor * CTLineGetTypographicBounds(line, NULL, NULL, NULL);
        out[1] = -CGRectGetMaxY(rect);
        out[2] = rect.size.width;
        out[3] = rect.size.height;
        return true;
    }
}

// JS Range indices and Core Text string indices both count UTF-16 units.
bool tf_text_offsets(void *ptr, const uint8_t *bytes, size_t len, double size, uint32_t key,
                     double tracking, double *offsets, size_t count, double *xHeight) {
    @autoreleasepool {
        TFCanvas *c = canvas(ptr);
        NSString *s = [[NSString alloc] initWithBytes:bytes length:len encoding:NSUTF8StringEncoding];
        if (!s || count != s.length + 1) return false;
        CTLineRef line = lineFor(c, s, size, key, tracking, 0, 0);
        // Caret stops fall halfway through tracking and kerning. Use actual
        // run positions for advances, reserving caret stops for ligatures.
        for (NSUInteger i = 0; i < s.length; ++i) offsets[i] = NAN;
        CFArrayRef glyphs = CTLineGetGlyphRuns(line);
        for (CFIndex r = 0; r < CFArrayGetCount(glyphs); ++r) {
            CTRunRef run = CFArrayGetValueAtIndex(glyphs, r);
            for (CFIndex i = 0; i < CTRunGetGlyphCount(run); ++i) {
                CFIndex index;
                CGPoint position;
                CTRunGetStringIndices(run, CFRangeMake(i, 1), &index);
                CTRunGetPositions(run, CFRangeMake(i, 1), &position);
                if (index >= 0 && index < (CFIndex)s.length && isnan(offsets[index]))
                    offsets[index] = position.x;
            }
        }
        for (NSUInteger i = 0; i < s.length; ++i)
            if (isnan(offsets[i])) offsets[i] = CTLineGetOffsetForStringIndex(line, (CFIndex)i, NULL);
        offsets[s.length] = CTLineGetTypographicBounds(line, NULL, NULL, NULL);
        CTLineRef sample = lineFor(c, @"x", size, key, 0, 0, 0);
        CFArrayRef runs = CTLineGetGlyphRuns(sample);
        if (!CFArrayGetCount(runs)) return false;
        CTRunRef run = CFArrayGetValueAtIndex(runs, 0);
        CTFontRef font = CFDictionaryGetValue(CTRunGetAttributes(run), kCTFontAttributeName);
        if (!font) return false;
        *xHeight = CTFontGetXHeight(font);
        return true;
    }
}

void tf_font_metrics(void *ptr, double size, uint32_t key, double *metrics) {
    @autoreleasepool {
        CTLineRef line = lineFor(canvas(ptr), @"Hg", size, key, 0, 0, 0);
        CTLineGetTypographicBounds(line, &metrics[0], &metrics[1], &metrics[2]);
    }
}

double tf_text(void *ptr, const uint8_t *bytes, size_t len, double size, uint32_t weight,
               double tracking, uint32_t ink, uint32_t accent, double x, double baseline, bool draw) {
    @autoreleasepool {
        TFCanvas *c = canvas(ptr);
        NSString *s = [[NSString alloc] initWithBytes:bytes length:len encoding:NSUTF8StringEncoding];
        CTLineRef line = lineFor(c, s, size, weight, tracking, ink, accent);
        if (draw) {
            CGContextSetTextMatrix(c->ctx, CGAffineTransformMakeScale(1, -1));
            CGContextSetTextPosition(c->ctx, x, baseline);
            CTLineDraw(line, c->ctx);
        }
        return CTLineGetTypographicBounds(line, NULL, NULL, NULL);
    }
}

void tf_remove_image(void *ptr, const char *key) {
    @autoreleasepool { [canvas(ptr)->images removeObjectForKey:@(key)]; }
}

bool tf_image_size(void *ptr, const char *key, double *size) {
    @autoreleasepool {
        CGImageRef image = (__bridge CGImageRef)canvas(ptr)->images[@(key)];
        if (!image) return false;
        size[0] = CGImageGetWidth(image);
        size[1] = CGImageGetHeight(image);
        return size[0] > 0 && size[1] > 0;
    }
}

bool tf_load_image(void *ptr, const char *key, const char *path) {
    @autoreleasepool {
        TFCanvas *c = canvas(ptr);
        if (c->images[@(key)]) return true;
        NSURL *url = [NSURL fileURLWithPath:@(path)];
        CGImageSourceRef src = CGImageSourceCreateWithURL((__bridge CFURLRef)url, NULL);
        if (!src) return false;
        NSDictionary *info = CFBridgingRelease(CGImageSourceCopyPropertiesAtIndex(src, 0, NULL));
        // ImageIO's first raw frame ignores EXIF rotation and animation.
        // Let the project browser handle these on a Remotion export.
        if (strncmp(key, "react:", 6) == 0 &&
            (CGImageSourceGetCount(src) != 1 ||
             [info[(__bridge id)kCGImagePropertyOrientation] integerValue] > 1)) {
            CFRelease(src);
            return false;
        }
        size_t width = [info[(__bridge id)kCGImagePropertyPixelWidth] unsignedIntegerValue];
        size_t height = [info[(__bridge id)kCGImagePropertyPixelHeight] unsignedIntegerValue];
        if (!width || !height || width > 8192 || height > 8192 || width * height > 33554432) {
            CFRelease(src);
            return false;
        }
        NSDictionary *opts = @{(__bridge id)kCGImageSourceShouldCacheImmediately: @YES};
        CGImageRef image = CGImageSourceCreateImageAtIndex(src, 0, (__bridge CFDictionaryRef)opts);
        CFRelease(src);
        if (!image) return false;
        // ImageIO may discard a decoded PNG between draws under pressure.
        // Keep a ready-to-blit canvas-format copy for large animated images.
        // At most four 16 MiB copies live per worker, and update_images
        // evicts a source as soon as it leaves the composition.
        if (strncmp(key, "react:", 6) == 0 && c->images.count < 4 &&
            width * height >= 262144 && width * height <= 4194304) {
            CGContextRef tile = CGBitmapContextCreate(NULL, width, height, 8, width * 4, c->rgb,
                kCGBitmapByteOrder32Little | kCGImageAlphaPremultipliedFirst);
            if (tile) {
                CGContextSetBlendMode(tile, kCGBlendModeCopy);
                CGContextSetInterpolationQuality(tile, kCGInterpolationNone);
                CGContextDrawImage(tile, CGRectMake(0, 0, width, height), image);
                CGImageRef decoded = CGBitmapContextCreateImage(tile);
                CGContextRelease(tile);
                if (decoded) {
                    CGImageRelease(image);
                    image = decoded;
                }
            }
        }
        c->images[@(key)] = CFBridgingRelease(image);
        return true;
    }
}

static void addRect(CGContextRef g, CGRect rect, double r) {
    if (r <= 0) { CGContextAddRect(g, rect); return; }
    r = fmin(r, fmin(rect.size.width, rect.size.height) * .5);
    CGPathRef path = CGPathCreateWithRoundedRect(rect, r, r, NULL);
    CGContextAddPath(g, path);
    CGPathRelease(path);
}

void tf_draw_frame(void *ptr, CGImageRef image, double x, double y, double w, double h, double r) {
    CGContextRef g = canvas(ptr)->ctx;
    CGContextSaveGState(g);
    if (r > 0) { addRect(g, CGRectMake(x,y,w,h), r); CGContextClip(g); }
    CGContextTranslateCTM(g, x, y+h);
    CGContextScaleCTM(g, 1, -1);
    CGContextDrawImage(g, CGRectMake(0,0,w,h), image);
    CGContextRestoreGState(g);
}

void tf_image(void *ptr, const char *key, double x, double y, double w, double h, double r) {
    @autoreleasepool {
        TFCanvas *c = canvas(ptr);
        CGImageRef image = (__bridge CGImageRef)c->images[@(key)];
        if (!image) return;
        if (strcmp(key, "icon") == 0) {
            // Downsample the large source logo once per output size. Animated
            // transforms then resample the small texture rather than the PNG.
            int side = (int)ceil(w);
            NSString *keyIcon = [NSString stringWithFormat:@"logo-%d",side];
            id cached = c->images[keyIcon];
            if (!cached && side > 0 && side <= 1024) {
                CGContextRef tile = CGBitmapContextCreate(NULL,side,side,8,side*4,c->rgb,
                    kCGBitmapByteOrder32Little | kCGImageAlphaPremultipliedFirst);
                if (tile) {
                    CGContextSetInterpolationQuality(tile,kCGInterpolationHigh);
                    CGContextDrawImage(tile, CGRectMake(0,0,side,side), image);
                    cached = CFBridgingRelease(CGBitmapContextCreateImage(tile));
                    c->images[keyIcon] = cached;
                    CGContextRelease(tile);
                }
            }
            if (cached) image = (__bridge CGImageRef)cached;
        }
        tf_draw_frame(ptr, image, x, y, w, h, r);
    }
}

void tf_save(void *ptr) { CGContextSaveGState(canvas(ptr)->ctx); }
void tf_restore(void *ptr) { CGContextRestoreGState(canvas(ptr)->ctx); }
void tf_alpha(void *ptr, double a) { CGContextSetAlpha(canvas(ptr)->ctx, a); }
void tf_transform(void *ptr, double x, double y, double scale, double angle) {
    CGContextRef g = canvas(ptr)->ctx;
    CGContextTranslateCTM(g, x, y);
    if (angle) CGContextRotateCTM(g, angle);
    CGContextScaleCTM(g, scale, scale);
}
void tf_clip(void *ptr, double x, double y, double w, double h) {
    CGContextClipToRect(canvas(ptr)->ctx, CGRectMake(x,y,w,h));
}
bool tf_concat(void *ptr, const double *m) {
    CGContextRef g = canvas(ptr)->ctx;
    CGAffineTransform matrix = CGAffineTransformMake(m[0],m[1],m[2],m[3],m[4],m[5]);
    CGAffineTransform t = CGAffineTransformConcat(matrix, CGContextGetCTM(g));
    // Bound the cumulative transform, including nested SVG viewports.
    if (!(fabs(t.a) <= 4096 && fabs(t.b) <= 4096 && fabs(t.c) <= 4096 && fabs(t.d) <= 4096 &&
          fabs(t.tx) <= 1e7 && fabs(t.ty) <= 1e7)) return false;
    CGContextConcatCTM(g, matrix);
    return true;
}
void tf_rounded_clip(void *ptr, double x, double y, double w, double h, double r) {
    CGContextRef g = canvas(ptr)->ctx;
    addRect(g, CGRectMake(x,y,w,h), r);
    CGContextClip(g);
}
bool tf_gradient(void *ptr, const double *line, const double *rgba, const double *at, size_t count) {
    TFCanvas *c = canvas(ptr);
    CGGradientRef gradient = CGGradientCreateWithColorComponents(c->rgb, rgba, at, count);
    if (!gradient) return false;
    CGContextDrawLinearGradient(c->ctx, gradient, CGPointMake(line[0], line[1]),
        CGPointMake(line[2], line[3]), kCGGradientDrawsBeforeStartLocation | kCGGradientDrawsAfterEndLocation);
    CGGradientRelease(gradient);
    return true;
}
void tf_ellipse(void *ptr, double x, double y, double w, double h, uint32_t rgb, double stroke) {
    CGContextRef g = canvas(ptr)->ctx;
    CGFloat red = ((rgb>>16)&255)/255., green = ((rgb>>8)&255)/255., blue = (rgb&255)/255.;
    if (stroke > 0) {
        CGContextSetLineWidth(g, stroke);
        CGContextSetRGBStrokeColor(g, red, green, blue, 1);
        CGContextStrokeEllipseInRect(g, CGRectMake(x,y,w,h));
    } else {
        CGContextSetRGBFillColor(g, red, green, blue, 1);
        CGContextFillEllipseInRect(g, CGRectMake(x,y,w,h));
    }
}
void tf_shadow(void *ptr, double offset, double blur, uint32_t rgb, double opacity) {
    TFCanvas *c = canvas(ptr);
    CGColorRef col = colour(c, rgb, opacity);
    CGContextSetShadowWithColor(c->ctx, CGSizeMake(0, -offset), blur, col);
    CGColorRelease(col);
}
void tf_rect(void *ptr, double x, double y, double w, double h, double r, uint32_t rgb, double stroke) {
    CGContextRef g = canvas(ptr)->ctx;
    CGRect rect = CGRectMake(x, y, w, h);
    if (stroke > 0) {
        addRect(g, rect, r);
        CGContextSetLineWidth(g, stroke);
        CGContextSetRGBStrokeColor(g, ((rgb>>16)&255)/255., ((rgb>>8)&255)/255., (rgb&255)/255., 1);
        CGContextStrokePath(g);
    } else {
        CGContextSetRGBFillColor(g, ((rgb>>16)&255)/255., ((rgb>>8)&255)/255., (rgb&255)/255., 1);
        if (r <= 0) {
            CGContextFillRect(g, rect);
        } else if (w == h && r >= w / 2.) {
            CGContextFillEllipseInRect(g, rect);
        } else {
            addRect(g, rect, r);
            CGContextFillPath(g);
        }
    }
}

void tf_lines(void *ptr, const double *points, size_t count, double width, uint32_t rgb) {
    CGContextRef g = canvas(ptr)->ctx;
    CGContextSetLineWidth(g, width);
    CGContextSetLineCap(g,kCGLineCapRound);
    CGContextSetLineJoin(g,kCGLineJoinRound);
    CGContextSetRGBStrokeColor(g, ((rgb>>16)&255)/255., ((rgb>>8)&255)/255., (rgb&255)/255., 1);
    CGContextAddLines(g, (const CGPoint *)points, count);
    CGContextStrokePath(g);
}

// A reusable soft disc. The radial falloff approximates a blurred circular mask.
void tf_disc(void *ptr, const char *key, uint32_t rgb, double opacity) {
    @autoreleasepool {
        TFCanvas *c = canvas(ptr);
        if (c->images[@(key)]) return;
        enum { n = 1080 };
        CGContextRef g = CGBitmapContextCreate(NULL,n,n,8,n*4,c->rgb,
                    kCGBitmapByteOrder32Little | kCGImageAlphaPremultipliedFirst);
        if (!g) return;
        uint8_t *p = CGBitmapContextGetData(g);
        double profile[n];
        for (int i=0; i<n; i++) profile[i] = opacity * .5 * erfc((i-244)/(90*M_SQRT2));
        for (int y=0; y<n; y++) for (int x=0; x<n; x++, p+=4) {
            double dx = x+.5-n/2, dy = y+.5-n/2;
            double a = profile[(int)sqrt(dx*dx+dy*dy)];
            p[0] = lround((rgb&255)*a); p[1] = lround(((rgb>>8)&255)*a);
            p[2] = lround(((rgb>>16)&255)*a); p[3] = lround(255*a);
        }
        c->images[@(key)] = CFBridgingRelease(CGBitmapContextCreateImage(g));
        CGContextRelease(g);
    }
}
bool tf_png(void *ptr, const char *path) {
    @autoreleasepool {
        NSURL *url = [NSURL fileURLWithPath:@(path)];
        CGImageDestinationRef dest = CGImageDestinationCreateWithURL((__bridge CFURLRef)url, CFSTR("public.png"), 1, NULL);
        if (!dest) return false;
        CGImageRef image = CGBitmapContextCreateImage(canvas(ptr)->ctx);
        if (!image) { CFRelease(dest); return false; }
        CGImageDestinationAddImage(dest, image, NULL);
        bool ok = CGImageDestinationFinalize(dest);
        CGImageRelease(image);
        CFRelease(dest);
        return ok;
    }
}

// Clip to device pixel boundaries with a guard for antialiasing. A normal
// CSS clip would itself add a partially transparent edge to this layer.
void tf_clip_surface(void *ptr, const double *bounds) {
    CGContextRef g = canvas(ptr)->ctx;
    CGAffineTransform t = CGContextGetCTM(g);
    if (t.b || t.c || !t.a || !t.d) return;
    CGRect rect = CGRectMake(bounds[0], bounds[1], bounds[2], bounds[3]);
    CGRect device = CGRectIntegral(CGContextConvertRectToDeviceSpace(g, rect));
    if (CGRectIsInfinite(device) || CGRectIsNull(device)) return;
    CGContextClipToRect(g, CGContextConvertRectToUserSpace(g, CGRectInset(device, -2, -2)));
}

void tf_begin(void *ptr, double opacity) {
    CGContextRef g = canvas(ptr)->ctx;
    CGContextSaveGState(g);
    CGContextSetAlpha(g, opacity);
    CGContextBeginTransparencyLayer(g, NULL);
}
void tf_end(void *ptr) {
    CGContextRef g = canvas(ptr)->ctx;
    CGContextEndTransparencyLayer(g);
    CGContextRestoreGState(g);
}

// Cache only the static plate and its blurred shadow. Draw at the current
// transform and opacity so entrances never require another blur pass.
void tf_panel(void *ptr, double x, double y, double w, double h, double r,
              uint32_t fill, uint32_t shadow, double alpha) {
    @autoreleasepool {
        TFCanvas *c = canvas(ptr);
        NSArray *key = @[@(w),@(h),@(r),@(fill),@(shadow),@(alpha)];
        id cached = c->panels[key];
        enum { pad = 88 };
        if (w<=0 || h<=0 || w>4096 || h>4096) return;
        size_t width = ceil(w)+2*pad, height = ceil(h)+2*pad;
        if (!cached) {
            CGContextRef tile = CGBitmapContextCreate(NULL,width,height,8,width*4,c->rgb,
                kCGBitmapByteOrder32Little | kCGImageAlphaPremultipliedFirst);
            if (!tile) return;
            CGColorRef shade = colour(c,shadow,alpha);
            CGContextSetShadowWithColor(tile, CGSizeMake(0,-18), 48, shade);
            CGColorRelease(shade);
            addRect(tile,CGRectMake(pad,height-pad-h,w,h),r);
            CGContextSetRGBFillColor(tile, ((fill>>16)&255)/255., ((fill>>8)&255)/255., (fill&255)/255., 1);
            CGContextFillPath(tile);
            cached = CFBridgingRelease(CGBitmapContextCreateImage(tile));
            CGContextRelease(tile);
            if (c->panels.count >= 8) [c->panels removeAllObjects];
            c->panels[key] = cached;
        }
        if (!cached) return;
        CGContextRef g = c->ctx;
        CGContextSaveGState(g);
        CGContextTranslateCTM(g,x-pad,y-pad+height);
        CGContextScaleCTM(g,1,-1);
        CGContextDrawImage(g,CGRectMake(0,0,width,height),(__bridge CGImageRef)cached);
        CGContextRestoreGState(g);
    }
}

#include "path.h"
#include "effects.h"
#include "filters.h"
#include "projective.h"
