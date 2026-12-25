// Hardware H.264 with an offline (never drop frames) producer. AVAssetWriter
// receives compressed samples, so it only has to put them in the MP4 container.
#import "track.h"
#import <VideoToolbox/VideoToolbox.h>
#include <time.h>
#include <unistd.h>

enum { MaxPendingFrames = 8 };

static double nowMs(void) {
    return clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW) / 1e6;
}

static NSString *statusError(NSString *operation, int32_t code) {
    return [NSString stringWithFormat:@"%@ failed (%d)", operation, code];
}

// A movie track can reuse an existing compressed segment only when its
// decoder configuration matches the opening, including all SPS/PPS bytes.
static bool sameH264(CMFormatDescriptionRef a, CMFormatDescriptionRef b) {
    if (!a || !b || CMFormatDescriptionGetMediaSubType(a) != kCMVideoCodecType_H264 ||
        CMFormatDescriptionGetMediaSubType(b) != kCMVideoCodecType_H264) return false;
    size_t count = 1;
    for (size_t i = 0; i < count; ++i) {
        size_t asz, bsz, other;
        int ah, bh;
        const uint8_t *ap, *bp;
        if (CMVideoFormatDescriptionGetH264ParameterSetAtIndex(a,i,&ap,&asz,&count,&ah) ||
            CMVideoFormatDescriptionGetH264ParameterSetAtIndex(b,i,&bp,&bsz,&other,&bh) ||
            !count || other != count || asz != bsz || ah != bh || memcmp(ap,bp,asz))
            return false;
    }
    return true;
}

// VT calls back in decode order. Disable frame reordering so that is also
// display order. Retain the compressed samples only until the producer can
// drain them. No AVFoundation work or waiting on the codec's callback thread.
@interface TFEncodedSamples : NSObject {
@public
    NSMutableArray *ready;
    NSString *failure;
    dispatch_semaphore_t waiter;
}
@end
@implementation TFEncodedSamples
@end

static void receiveSample(void *ctx, void *frame, OSStatus status,
                          VTEncodeInfoFlags flags, CMSampleBufferRef sample) {
    (void)frame;
    @autoreleasepool {
        TFEncodedSamples *queue = (__bridge TFEncodedSamples *)ctx;
        @synchronized (queue) {
            if (status != noErr) {
                queue->failure = statusError(@"H.264 compression", status);
            } else if ((flags & kVTEncodeInfo_FrameDropped) || !sample ||
                       !CMSampleBufferDataIsReady(sample)) {
                queue->failure = @"VideoToolbox dropped a frame";
            } else {
                [queue->ready addObject:(__bridge id)sample];
            }
            if (queue->waiter) {
                dispatch_semaphore_signal(queue->waiter);
                queue->waiter = nil;
            }
        }
    }
}

@interface TFMovie : NSObject {
    TFEncodedSamples *_queue;
    VTCompressionSessionRef _codec;
    AVAssetWriter *_writer;
    AVAssetWriterInput *_input;
    CMFormatDescriptionRef _format;
    NSURL *_destination;
    NSURL *_temp;
    int32_t _fps;
    size_t _width, _height;
    int64_t _submitted, _written;
    BOOL _needsFlush;
@public
    double encodeMs, muxMs, copyMs, drainMs;
}
@end

@implementation TFMovie

- (NSString *)open:(const char *)path width:(int32_t)w height:(int32_t)h
               fps:(int32_t)fps bitrate:(uint32_t)bitrate quality:(double)quality {
    _destination = [NSURL fileURLWithFileSystemRepresentation:path isDirectory:NO relativeToURL:nil];
    NSString *filename = [NSString stringWithFormat:@".tideframe-%@.mp4", NSUUID.UUID.UUIDString];
    _temp = [[_destination URLByDeletingLastPathComponent] URLByAppendingPathComponent:filename];
    _fps = fps;
    _width = w;
    _height = h;
    _queue = [TFEncodedSamples new];
    _queue->ready = [NSMutableArray new];

    double start = nowMs();
    NSDictionary *hardware = @{
        (__bridge id)kVTVideoEncoderSpecification_RequireHardwareAcceleratedVideoEncoder: @YES,
    };
    NSDictionary *buffer = @{
        (__bridge id)kCVPixelBufferPixelFormatTypeKey: @(kCVPixelFormatType_32BGRA),
        (__bridge id)kCVPixelBufferIOSurfacePropertiesKey: @{},
    };
    OSStatus rc = VTCompressionSessionCreate(NULL, w, h, kCMVideoCodecType_H264,
        (__bridge CFDictionaryRef)hardware, (__bridge CFDictionaryRef)buffer, NULL,
        receiveSample, (__bridge void *)_queue, &_codec);
    if (rc) return statusError(@"Hardware H.264 session creation", rc);

    // Select one rate-control mode. In quality mode a simple hold can use
    // fewer bytes while an intricate transition can spend more.
    NSMutableDictionary *settings = [@{
        (__bridge id)kVTCompressionPropertyKey_ProfileLevel: (__bridge id)kVTProfileLevel_H264_High_AutoLevel,
        (__bridge id)kVTCompressionPropertyKey_RealTime: @NO,
        (__bridge id)kVTCompressionPropertyKey_AllowFrameReordering: @NO,
        (__bridge id)kVTCompressionPropertyKey_ExpectedFrameRate: @(fps),
        // Give holds and gradual motion a longer prediction window. Keep
        // the original cadence for callers requesting a target bitrate.
        (__bridge id)kVTCompressionPropertyKey_MaxKeyFrameInterval: @((bitrate ? 2LL : 6LL) * fps),
        (__bridge id)kVTCompressionPropertyKey_ColorPrimaries: (__bridge id)kCVImageBufferColorPrimaries_ITU_R_709_2,
        (__bridge id)kVTCompressionPropertyKey_TransferFunction: (__bridge id)kCVImageBufferTransferFunction_sRGB,
        (__bridge id)kVTCompressionPropertyKey_YCbCrMatrix: (__bridge id)kCVImageBufferYCbCrMatrix_ITU_R_709_2,
    } mutableCopy];
    if (bitrate)
        settings[(__bridge id)kVTCompressionPropertyKey_AverageBitRate] = @(bitrate);
    else
        settings[(__bridge id)kVTCompressionPropertyKey_Quality] = @(quality);
    rc = VTSessionSetProperties(_codec, (__bridge CFDictionaryRef)settings);
    if (rc) return statusError(@"Configuring H.264", rc);
    rc = VTCompressionSessionPrepareToEncodeFrames(_codec);
    if (rc) return statusError(@"Preparing H.264", rc);
    encodeMs += nowMs() - start;

    start = nowMs();
    NSError *error = nil;
    _writer = [[AVAssetWriter alloc] initWithURL:_temp fileType:AVFileTypeMPEG4 error:&error];
    if (!_writer) return error.localizedDescription ?: @"Could not open MP4";
    _writer.shouldOptimizeForNetworkUse = YES;
    _writer.movieTimeScale = fps;
    muxMs += nowMs() - start;
    return nil;
}

- (NSString *)append:(CMSampleBufferRef)sample {
    CMTime expected = CMTimeMake(_written, _fps);
    if (CMTimeCompare(expected, CMSampleBufferGetPresentationTimeStamp(sample)) != 0)
        return @"Unexpected H.264 frame order";
    if (!_input) {
        // MP4 passthrough requires a hint with the encoder's SPS and PPS.
        _format = CFRetain(CMSampleBufferGetFormatDescription(sample));
        _input = [AVAssetWriterInput assetWriterInputWithMediaType:AVMediaTypeVideo
            outputSettings:nil sourceFormatHint:_format];
        if (![_writer canAddInput:_input]) return @"MP4 writer rejected H.264 format";
        _input.mediaTimeScale = _fps;
        [_writer addInput:_input];
        if (![_writer startWriting]) return _writer.error.localizedDescription ?: @"Cannot start MP4";
        [_writer startSessionAtSourceTime:kCMTimeZero];
    }
    double timeout = nowMs() + 30000;
    while (!_input.readyForMoreMediaData) {
        if (_writer.status != AVAssetWriterStatusWriting)
            return _writer.error.localizedDescription ?: @"MP4 writer stopped";
        if (nowMs() >= timeout) return @"Timed out waiting for MP4 writer";
        usleep(1000);
    }
    if (![_input appendSampleBuffer:sample])
        return _writer.error.localizedDescription ?: @"Cannot write H.264 sample";
    _written++;
    return nil;
}

- (NSString *)drain:(BOOL)all {
    double start = nowMs();
    // A forced flush interrupts continuous hardware compression. At the
    // queue limit let the callback release a slot first. Codecs with deep
    // lookahead may require more input, so use the original forced drain on
    // timeout and for the rest of that session. Never block the callback.
    BOOL full = _submitted - _written >= MaxPendingFrames;
    if (!all && full && !_needsFlush) {
        dispatch_semaphore_t waiter = nil;
        @synchronized (_queue) {
            if (!_queue->failure && !_queue->ready.count)
                _queue->waiter = waiter = dispatch_semaphore_create(0);
        }
        if (waiter && dispatch_semaphore_wait(waiter, dispatch_time(DISPATCH_TIME_NOW, 20 * NSEC_PER_MSEC)))
            _needsFlush = YES;
    }
    if (all || (full && _needsFlush)) {
        OSStatus rc = VTCompressionSessionCompleteFrames(_codec,
            all ? kCMTimeInvalid : CMTimeMake(_written, _fps));
        if (rc) return statusError(@"Flushing H.264", rc);
    }
    NSArray *samples;
    @synchronized (_queue) {
        if (_queue->failure) return _queue->failure;
        samples = [_queue->ready copy];
        [_queue->ready removeAllObjects];
    }
    double elapsed = nowMs() - start;
    drainMs += elapsed;
    encodeMs += elapsed;
    start = nowMs();
    for (id sample in samples) {
        NSString *failure = [self append:(__bridge CMSampleBufferRef)sample];
        if (failure) return failure;
    }
    muxMs += nowMs() - start;
    if (all ? _submitted != _written : _submitted - _written >= MaxPendingFrames)
        return @"H.264 encoder did not return the requested frames";
    return nil;
}

- (NSString *)push:(const uint8_t *)pixels {
    NSString *failure = [self drain:NO];
    if (failure) return failure;
    double start = nowMs();
    CVPixelBufferPoolRef pool = VTCompressionSessionGetPixelBufferPool(_codec);
    if (!pool) return @"No VideoToolbox buffer pool";
    CVPixelBufferRef image = NULL;
    CVReturn rc = CVPixelBufferPoolCreatePixelBuffer(NULL, pool, &image);
    if (rc) return statusError(@"Allocating BGRA buffer", rc);
    if (CVPixelBufferGetPixelFormatType(image) != kCVPixelFormatType_32BGRA ||
        CVPixelBufferGetWidth(image) != _width || CVPixelBufferGetHeight(image) != _height ||
        CVPixelBufferGetBytesPerRow(image) < _width * 4) {
        CVPixelBufferRelease(image);
        return @"VideoToolbox returned an incompatible BGRA pixel buffer";
    }
    rc = CVPixelBufferLockBaseAddress(image, 0);
    if (!rc) {
        uint8_t *base = CVPixelBufferGetBaseAddress(image);
        size_t stride = CVPixelBufferGetBytesPerRow(image);
        size_t row = _width * 4;
        double copyStart = nowMs();
        if (stride == row) {
            memcpy(base, pixels, row * _height);
        } else {
            for (size_t y = 0; y < _height; y++)
                memcpy(base + stride * y, pixels + row * y, row);
        }
        copyMs += nowMs() - copyStart;
        rc = CVPixelBufferUnlockBaseAddress(image, 0);
    }
    if (!rc) {
        rc = VTCompressionSessionEncodeFrame(_codec, image, CMTimeMake(_submitted, _fps),
            CMTimeMake(1, _fps), NULL, NULL, NULL);
    }
    CVPixelBufferRelease(image);
    if (rc) return statusError(@"Submitting BGRA frame", rc);
    _submitted++;
    encodeMs += nowMs() - start;
    return nil;
}

- (NSString *)copyPacket:(CMSampleBufferRef)sample index:(uint32_t)index {
    if (CMSampleBufferGetNumSamples(sample) != 1 ||
        CMTimeCompare(CMSampleBufferGetPresentationTimeStamp(sample), CMTimeMake(index,_fps)) != 0)
        return [NSString stringWithFormat:@"Invalid shared H.264 timestamp, expected %u/%d, got %.6f (%ld samples)",
                index,_fps,CMTimeGetSeconds(CMSampleBufferGetPresentationTimeStamp(sample)),(long)CMSampleBufferGetNumSamples(sample)];
    if (index == 0) {
        if (!sameH264(_format, CMSampleBufferGetFormatDescription(sample)))
            return @"Shared H.264 format differs from the opening. Use --no-reuse";
        NSArray *attachments = (__bridge NSArray *)CMSampleBufferGetSampleAttachmentsArray(sample, false);
        if ([attachments.firstObject[(__bridge id)kCMSampleAttachmentKey_NotSync] boolValue])
            return @"Shared H.264 segment must begin with a keyframe";
    }
    CMSampleTimingInfo timing = {CMTimeMake(1,_fps), CMTimeMake(_written,_fps), kCMTimeInvalid};
    CMSampleBufferRef shifted = NULL;
    OSStatus rc = CMSampleBufferCreateCopyWithNewTiming(NULL, sample, 1, &timing, &shifted);
    if (rc) return statusError(@"Retiming shared frame", rc);
    NSString *failure = [self append:shifted];
    CFRelease(shifted);
    return failure;
}

// Called after the encoder has drained. Read compressed samples straight
// from the independent tail into this writer. No pixel buffers or transcode.
- (NSString *)appendTail:(const char *)path frames:(uint32_t)frames {
    AVURLAsset *asset = nil;
    AVAssetTrack *track = nil;
    NSString *failure = TFOpenVideoTrack(path, &asset, &track);
    if (failure) return failure;
    NSError *error = nil;
    AVAssetReader *reader = [[AVAssetReader alloc] initWithAsset:asset error:&error];
    if (!reader) return error.localizedDescription ?: @"Could not open shared video";
    AVAssetReaderTrackOutput *output =
        [AVAssetReaderTrackOutput assetReaderTrackOutputWithTrack:track outputSettings:nil];
    output.alwaysCopiesSampleData = NO;
    if (![reader canAddOutput:output]) return @"Cannot read compressed tail";
    [reader addOutput:output];
    if (![reader startReading]) return reader.error.localizedDescription ?: @"Cannot read tail";
    uint32_t index = 0;
    for (;;) {
        @autoreleasepool {
            CMSampleBufferRef packet = [output copyNextSampleBuffer];
            if (!packet) break;
            // AVAssetReader may emit empty edit-list markers at the edges.
            // They carry no compressed frame and do not advance the timeline.
            if (CMSampleBufferGetNumSamples(packet) > 0) {
                failure = [self copyPacket:packet index:index++];
            }
            CFRelease(packet);
            if (failure) return failure;
        }
    }
    if (reader.status != AVAssetReaderStatusCompleted || index != frames)
        return reader.error.localizedDescription ?: @"Incomplete shared H.264 segment";
    return nil;
}

- (NSString *)finishWithTail:(const char *)path frames:(uint32_t)frames {
    if (!_submitted) return @"Cannot finalize a video with no frames";
    NSString *failure = [self drain:YES];
    if (failure) return failure;

    double start = nowMs();
    if (path) {
        failure = [self appendTail:path frames:frames];
        if (failure) return failure;
    }
    [_writer endSessionAtSourceTime:CMTimeMake(_written, _fps)];
    [_input markAsFinished];
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    [_writer finishWritingWithCompletionHandler:^{ dispatch_semaphore_signal(done); }];
    if (dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 30LL * NSEC_PER_SEC))) {
        if (_writer.status == AVAssetWriterStatusWriting) [_writer cancelWriting];
        return @"Timed out finalizing MP4";
    }
    if (_writer.status != AVAssetWriterStatusCompleted)
        return _writer.error.localizedDescription ?: @"Could not finalize MP4";
    if (rename(_temp.fileSystemRepresentation, _destination.fileSystemRepresentation) != 0)
        return [NSString stringWithFormat:@"Cannot install MP4: %s", strerror(errno)];
    _temp = nil;
    muxMs += nowMs() - start;
    return nil;
}

- (void)dealloc {
    if (_codec) {
        // Invalidate while the callback context is still alive.
        VTCompressionSessionInvalidate(_codec);
        CFRelease(_codec);
    }
    if (_writer.status == AVAssetWriterStatusWriting) [_writer cancelWriting];
    if (_format) CFRelease(_format);
    if (_temp) unlink(_temp.fileSystemRepresentation);
}

@end

// Rust owns a retained reference from open until drop. Copy diagnostics before
// draining the per-call autorelease pool. Never unwind through the C ABI.
static bool report(char *error, size_t capacity, NSString *message) {
    if (!message) return true;
    snprintf(error, capacity, "%s", message.UTF8String);
    return false;
}

void *tf_encoder_open(const char *path, int32_t w, int32_t h, int32_t fps, uint32_t bitrate,
                      double quality, char *error, size_t capacity) {
    @autoreleasepool {
        @try {
            TFMovie *movie = [TFMovie new];
            if (report(error, capacity, [movie open:path width:w height:h fps:fps
                                                 bitrate:bitrate quality:quality]))
                return (__bridge_retained void *)movie;
        } @catch (NSException *exception) {
            report(error, capacity, exception.description);
        }
        return NULL;
    }
}

bool tf_encoder_push(void *ctx, const uint8_t *pixels, char *error, size_t capacity) {
    @autoreleasepool {
        @try {
            return report(error, capacity, [(__bridge TFMovie *)ctx push:pixels]);
        } @catch (NSException *exception) {
            return report(error, capacity, exception.description);
        }
    }
}

bool tf_encoder_finish(void *ctx, const char *tail, uint32_t frames,
                       double *encode, double *mux, double *copy, double *drain,
                       char *error, size_t capacity) {
    @autoreleasepool {
        @try {
            TFMovie *movie = (__bridge TFMovie *)ctx;
            if (!report(error, capacity, [movie finishWithTail:tail frames:frames])) return false;
            *encode = movie->encodeMs;
            *mux = movie->muxMs;
            *copy = movie->copyMs;
            *drain = movie->drainMs;
            return true;
        } @catch (NSException *exception) {
            return report(error, capacity, exception.description);
        }
    }
}

void tf_encoder_release(void *ctx) {
    @autoreleasepool {
        (void)CFBridgingRelease(ctx);
    }
}
