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
    }
    return self;
}
- (void)dealloc {
    if (ctx) CGContextRelease(ctx);
    CGColorSpaceRelease(rgb);
}
@end

static inline TFCanvas *canvas(void *ptr) { return (__bridge TFCanvas *)ptr; }

void *tf_canvas(uint32_t w, uint32_t h) {
    @autoreleasepool {
        TFCanvas *c = [TFCanvas new];
        c->ctx = CGBitmapContextCreate(NULL, w, h, 8, (size_t)w * 4, c->rgb,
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

bool tf_load_image(void *ptr, const char *key, const char *path) {
    @autoreleasepool {
        TFCanvas *c = canvas(ptr);
        if (c->images[@(key)]) return true;
        NSURL *url = [NSURL fileURLWithPath:@(path)];
        CGImageSourceRef src = CGImageSourceCreateWithURL((__bridge CFURLRef)url, NULL);
        if (!src) return false;
        NSDictionary *info = CFBridgingRelease(CGImageSourceCopyPropertiesAtIndex(src, 0, NULL));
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
