#pragma once
#import <AVFoundation/AVFoundation.h>

// Resolve one local, self-contained file. The caller retains the asset for
// the full lifetime of the returned first video track.
NSString *TFOpenVideoTrack(const char *path, AVURLAsset **outAsset, AVAssetTrack **outTrack);
