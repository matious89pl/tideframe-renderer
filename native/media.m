// One local video track per layer. Decode in presentation order, keeping the
// selected image and one lookahead sample. Never infer time from nominal FPS.
#import "track.h"
#import <VideoToolbox/VideoToolbox.h>
#include <arpa/inet.h>
#include <fcntl.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <unistd.h>

// AVFoundation can autodetect playlists regardless of the path extension.
// Require a local ISO BMFF/QuickTime container before handing it the URL.
static bool localMovie(const char *path) {
    struct stat st;
    if (!path || stat(path, &st) || !S_ISREG(st.st_mode)) return false;
    int fd = open(path, O_RDONLY | O_CLOEXEC | O_NONBLOCK);
    if (fd < 0) return false;
    struct statfs volume;
    uint32_t header[2];
    bool ok = !fstat(fd, &st) && S_ISREG(st.st_mode) &&
              !fstatfs(fd, &volume) && (volume.f_flags & MNT_LOCAL) &&
              read(fd, header, sizeof(header)) == sizeof(header);
    close(fd);
    if (!ok) return false;
    switch (ntohl(header[1])) {
        case 'ftyp': case 'moov': case 'mdat': case 'free': case 'wide': case 'skip':
            return true;
        default: return false;
    }
}

NSString *TFOpenVideoTrack(const char *path, AVURLAsset **outAsset, AVAssetTrack **outTrack) {
    if (!localMovie(path)) return @"Expected local MOV/MP4 media";
    NSURL *url = [NSURL fileURLWithFileSystemRepresentation:path isDirectory:NO relativeToURL:nil];
    if (![@[@"mov", @"mp4"] containsObject:url.pathExtension.lowercaseString])
        return @"Video layers require .mov or .mp4";
    AVURLAsset *asset = [AVURLAsset URLAssetWithURL:url options:@{
        AVURLAssetPreferPreciseDurationAndTimingKey: @YES,
        AVURLAssetReferenceRestrictionsKey: @(AVAssetReferenceRestrictionForbidAll),
        AVURLAssetShouldSupportAliasDataReferencesKey: @NO
    }];
    dispatch_semaphore_t ready = dispatch_semaphore_create(0);
    __block AVAssetTrack *track;
    __block NSError *error;
    [asset loadTracksWithMediaType:AVMediaTypeVideo completionHandler:
        ^(NSArray<AVAssetTrack *> *tracks, NSError *failure) {
            track = tracks.firstObject;
            error = failure;
            dispatch_semaphore_signal(ready);
        }];
    if (dispatch_semaphore_wait(ready, dispatch_time(DISPATCH_TIME_NOW, 30LL*NSEC_PER_SEC)))
        return @"Timed out opening video";
    if (!track) return error.localizedDescription ?: @"No video track";
    *outAsset = asset;
    *outTrack = track;
    return nil;
}

static bool validSize(CGSize size) {
    return size.width > 0 && size.height > 0 &&
           size.width <= 8192 && size.height <= 8192 &&
           size.width * size.height <= 33554432;
}

// VideoToolbox gives our sRGB exports a QuickTime ICC profile (1,13,1).
// For opaque BGRA its RGB values already match the canvas. Use the named
// sRGB space so Core Graphics can skip color matching on transformed draws.
// Compare the actual decoded profile, not just the file's transfer tags.
static bool matchesCanvas(CGImageRef image) {
    if (CGImageGetBitsPerComponent(image) != 8 ||
        CGImageGetAlphaInfo(image) != kCGImageAlphaNoneSkipFirst) return false;
    static CGColorSpaceRef videoSRGB;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        NSDictionary *tags = @{
            (__bridge id)kCVImageBufferColorPrimariesKey: (__bridge id)kCVImageBufferColorPrimaries_ITU_R_709_2,
            (__bridge id)kCVImageBufferTransferFunctionKey: (__bridge id)kCVImageBufferTransferFunction_sRGB,
            (__bridge id)kCVImageBufferYCbCrMatrixKey: (__bridge id)kCVImageBufferYCbCrMatrix_ITU_R_709_2,
        };
        videoSRGB = CVImageBufferCreateColorSpaceFromAttachments((__bridge CFDictionaryRef)tags);
    });
    CGColorSpaceRef space = CGImageGetColorSpace(image);
    return videoSRGB && space && CFEqual(space, videoSRGB);
}

// Track transforms use a top-left origin. Draw them between two Y flips and
// normalize the bounding box even for rotations with missing translation.
static CGImageRef upright(CVPixelBufferRef buffer, CGAffineTransform transform) {
    CGImageRef image = NULL;
    if (!buffer || VTCreateCGImageFromCVPixelBuffer(buffer, NULL, &image) || !image)
        return NULL;
    if (CGAffineTransformIsIdentity(transform)) {
        if (!matchesCanvas(image)) return image;
        CGColorSpaceRef rgb = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        if (!rgb) return image;
        CGImageRef copy = CGImageCreateCopyWithColorSpace(image, rgb);
        CGColorSpaceRelease(rgb);
        if (!copy) return image;
        CGImageRelease(image);
        return copy;
    }
    CGRect source = CGRectMake(0, 0, CGImageGetWidth(image), CGImageGetHeight(image));
    CGRect bounds = CGRectApplyAffineTransform(source, transform);
    CGImageRef result = NULL;
    if (validSize(bounds.size)) {
        size_t w = ceil(bounds.size.width), h = ceil(bounds.size.height);
        CGColorSpaceRef rgb = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        CGContextRef g = CGBitmapContextCreate(NULL, w, h, 8, w*4, rgb,
            kCGBitmapByteOrder32Little | kCGImageAlphaPremultipliedFirst);
        CGColorSpaceRelease(rgb);
        if (g) {
            CGContextTranslateCTM(g, 0, h);
            CGContextScaleCTM(g, 1, -1);
            CGContextTranslateCTM(g, -bounds.origin.x, -bounds.origin.y);
            CGContextConcatCTM(g, transform);
            CGContextTranslateCTM(g, 0, source.size.height);
            CGContextScaleCTM(g, 1, -1);
            CGContextDrawImage(g, source, image);
            result = CGBitmapContextCreateImage(g);
            CGContextRelease(g);
        }
    }
    CGImageRelease(image);
    return result;
}

@interface TFVideoSource : NSObject {
    AVURLAsset *_asset;
    AVAssetTrack *_track;
    AVAssetReader *_reader;
    AVAssetReaderTrackOutput *_output;
    CGAffineTransform _transform;
    CMTimeRange _range;
    CMSampleBufferRef _next;
    double _time;
@public
    double duration;
    CGImageRef image;
}
@end

@implementation TFVideoSource
- (void)reset {
    if (_reader.status == AVAssetReaderStatusReading) [_reader cancelReading];
    _reader = nil;
    _output = nil;
    if (_next) CFRelease(_next);
    _next = NULL;
    CGImageRelease(image);
    image = NULL;
}

- (void)dealloc { [self reset]; }

- (NSString *)open:(const char *)path {
    AVURLAsset *asset = nil;
    AVAssetTrack *track = nil;
    NSString *failure = TFOpenVideoTrack(path, &asset, &track);
    if (failure) return failure;
    _asset = asset;
    _track = track;
    _range = track.timeRange;
    _transform = track.preferredTransform;
    duration = CMTimeGetSeconds(_range.duration);
    if (!isfinite(duration) || duration <= 0 || !CMTIME_IS_NUMERIC(_range.start) ||
        !validSize(track.naturalSize))
        return @"Invalid video track dimensions or duration";
    return nil;
}

- (NSString *)advance {
    if (_next) CFRelease(_next);
    _next = NULL;
    _next = [_output copyNextSampleBuffer];
    if (!_next && _reader.status == AVAssetReaderStatusFailed)
        return _reader.error.localizedDescription ?: @"Video decode failed";
    if (_next && !CMTIME_IS_NUMERIC(CMSampleBufferGetPresentationTimeStamp(_next)))
        return @"Video frame has no presentation time";
    return nil;
}

- (NSString *)start:(double)offset {
    [self reset];
    NSError *error = nil;
    _reader = [[AVAssetReader alloc] initWithAsset:_asset error:&error];
    if (!_reader) return error.localizedDescription ?: @"Could not open video reader";
    _output = [AVAssetReaderTrackOutput assetReaderTrackOutputWithTrack:_track outputSettings:@{
        (__bridge id)kCVPixelBufferPixelFormatTypeKey: @(kCVPixelFormatType_32BGRA)
    }];
    _output.alwaysCopiesSampleData = NO;
    if (![_reader canAddOutput:_output]) return @"Unsupported video format";
    [_reader addOutput:_output];
    CMTime start = CMTimeAdd(_range.start, CMTimeMakeWithSeconds(offset, 1000000000));
    _reader.timeRange = CMTimeRangeFromTimeToTime(start, CMTimeRangeGetEnd(_range));
    if (![_reader startReading])
        return _reader.error.localizedDescription ?: @"Could not start video decoder";
    return [self advance];
}

- (double)nextTime {
    CMTime pts = CMSampleBufferGetPresentationTimeStamp(_next);
    return CMTimeGetSeconds(CMTimeSubtract(pts, _range.start));
}

- (NSString *)selectTime:(double)seconds {
    if (!isfinite(seconds) || seconds < 0) return @"Invalid source time";
    // A nanosecond tolerance absorbs double rounding at exact frame edges.
    double target = fmin(seconds, duration) + 1e-9;
    if (!_reader || target < _time || (_next && target - [self nextTime] > 1.)) {
        // Preroll covers a frame straddling a seek point. Sparse VFR media
        // may have no sample in that window, so widen it until we find one.
        for (double lookback = .25; ; lookback *= 2) {
            double offset = fmax(0., target - lookback);
            NSString *failure = [self start:offset];
            if (failure) return failure;
            if (offset == 0 || (_next && [self nextTime] <= target)) break;
        }
    }
    // Skip conversion for intervening frames when reducing the frame rate.
    id selected = nil;
    while (_next && ((!image && !selected) || [self nextTime] <= target)) {
        _time = [self nextTime];
        selected = (__bridge id)CMSampleBufferGetImageBuffer(_next);
        if (!selected) return @"Video sample has no decoded pixels";
        NSString *failure = [self advance];
        if (failure) return failure;
    }
    if (selected) {
        CGImageRelease(image);
        image = NULL;
        image = upright((__bridge CVPixelBufferRef)selected, _transform);
    }
    return image ? nil : @"No usable video frame";
}
@end

static void diagnostic(char *error, size_t capacity, NSString *message) {
    if (error && capacity) snprintf(error, capacity, "%s", message.UTF8String);
}

void *tf_media_open(const char *path, double *duration, char *error, size_t capacity) {
    @autoreleasepool {
        @try {
            TFVideoSource *source = [TFVideoSource new];
            NSString *failure = [source open:path];
            if (failure) diagnostic(error, capacity, failure);
            else {
                if (duration) *duration = source->duration;
                return (__bridge_retained void *)source;
            }
        } @catch (NSException *exception) {
            diagnostic(error, capacity, exception.description);
        }
        return NULL;
    }
}

CGImageRef tf_media_frame(void *reader, double seconds, char *error, size_t capacity) {
    @autoreleasepool {
        @try {
            TFVideoSource *source = (__bridge TFVideoSource *)reader;
            NSString *failure = source ? [source selectTime:seconds] : @"Missing video source";
            if (!failure) return CGImageRetain(source->image);
            diagnostic(error, capacity, failure);
        } @catch (NSException *exception) {
            diagnostic(error, capacity, exception.description);
        }
        return NULL;
    }
}

void tf_media_close(void *reader) {
    @autoreleasepool {
        @try { (void)CFBridgingRelease(reader); }
        @catch (NSException *exception) { (void)exception; }
    }
}
