// Called serially by the capture library's background reader. Nothing in
// this file requires a window, a media player, or access to the USB session.
#import <AVFoundation/AVFoundation.h>
#import <CoreGraphics/CoreGraphics.h>
#import <math.h>

int64_t orbit_movie_poster(const char *path, uint8_t *rgba, int width, int height) {
    @autoreleasepool {
        if (!path || !rgba || width < 1 || width > 512 || height < 1 || height > 512)
            return 0;
        NSString *name = [NSString stringWithUTF8String:path];
        if (!name || !name.isAbsolutePath) return 0;

        AVURLAsset *asset = [AVURLAsset URLAssetWithURL:[NSURL fileURLWithPath:name]
                                                options:@{AVURLAssetPreferPreciseDurationAndTimingKey:@NO}];
        double seconds = CMTimeGetSeconds(asset.duration);
        if (!isfinite(seconds) || seconds <= 0 || seconds > 604800) return 0;
        AVAssetImageGenerator *generator = [AVAssetImageGenerator assetImageGeneratorWithAsset:asset];
        generator.appliesPreferredTrackTransform = YES;
        generator.maximumSize = CGSizeMake(width, height);
        CMTime target = CMTimeMakeWithSeconds(fmin(seconds * .25, 1.), 600);
        CGImageRef still = [generator copyCGImageAtTime:target actualTime:NULL error:NULL];
        if (!still) return 0;
        CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        CGContextRef ctx = space ? CGBitmapContextCreate(rgba, width, height, 8, width * 4,
            space, kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big) : NULL;
        if (space) CGColorSpaceRelease(space);
        if (!ctx) {
            CGImageRelease(still);
            return 0;
        }
        CGFloat w = CGImageGetWidth(still), h = CGImageGetHeight(still);
        CGFloat scale = fmin(width / w, height / h);
        CGRect imageRect = CGRectMake((width - w * scale) / 2, (height - h * scale) / 2,
                                      w * scale, h * scale);
        CGContextSetInterpolationQuality(ctx, kCGInterpolationMedium);
        CGContextDrawImage(ctx, imageRect, still);
        CGContextRelease(ctx);
        CGImageRelease(still);
        return MAX((int64_t)1, (int64_t)llround(seconds * 1000.));
    }
}
