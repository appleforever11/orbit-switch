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

// A single producer publishes interleaved 48 kHz s16 stereo frames. The
// AudioQueue callback is the only consumer. No allocation on the audio thread.
#import <AudioToolbox/AudioToolbox.h>
#import <stdatomic.h>
#import <stdio.h>
#import <stdint.h>
#import <string.h>
enum { capacity=32768, blockFrames=480,  fadeFrames=96 };
static unsigned primeFrames=4800;
void orbit_listen_buffer(unsigned ms){primeFrames=ms*48;}
static int16_t fifo[capacity][2];
static atomic_uint_fast64_t written,consumed,underruns,trims,played,callbacks,outputEnergy;
static uint64_t dropped,packets,inputEnergy;
static bool primed;
static int fade;
static void clearRing(void){
    written=consumed=underruns=trims=played=callbacks=outputEnergy=0;
    primed=false;fade=0;packets=inputEnergy=dropped=0;
}
static void feedRing(const void *data,size_t n) {
    uint64_t w=atomic_load(&written),r=atomic_load(&consumed);
    if(n>capacity-(w-r)){dropped+=n;return;}
    size_t offset=w%capacity;
    size_t first=n<capacity-offset?n:capacity-offset;
    memcpy(&fifo[offset],data,first*4);
    if(first<n)memcpy(fifo,(const uint8_t*)data+4*first,(n-first)*4);
    for(size_t i=0;i<n;i++){
        int32_t sample=fifo[(w+i)%capacity][0];
        inputEnergy+=(uint64_t)(sample*sample);
    }
    atomic_store(&written,w+n);
    ++packets;
}
static void pullRing(int16_t *out){
    uint64_t r=atomic_load(&consumed),w=atomic_load(&written);
    size_t avail=w-r;
    ++callbacks;
    if(!primed && avail<primeFrames){memset(out,0,blockFrames*4);return;}
    if(avail>primeFrames+7680){r=w-primeFrames;avail=primeFrames;++trims;fade=0;}
    primed=true;
    size_t take=avail<blockFrames?avail:blockFrames;
    uint64_t energy=0;
    for(size_t i=0;i<take;i++){
        if(fade<fadeFrames)++fade;
        int gain=fade;
        if(avail-i<(size_t)gain)gain=(int)(avail-i);
        for(int ch=0;ch<2;ch++)out[2*i+ch]=(int32_t)fifo[(r+i)%capacity][ch]*gain/fadeFrames;
        int32_t x=out[2*i];energy+=(uint64_t)(x*x);
    }
    atomic_fetch_add(&outputEnergy,energy);
    atomic_fetch_add(&played,take);
    atomic_store(&consumed,r+take);
    if(avail<blockFrames+fadeFrames){
        memset(out+2*take,0,(blockFrames-take)*4);
        ++underruns;primed=false;fade=0;
    }
}
#ifndef RING_ONLY
static AudioQueueRef liveQueue;
static atomic_int queueError;
static void playback(void *unused,AudioQueueRef q,AudioQueueBufferRef b){
    (void)unused;
    pullRing(b->mAudioData);
    b->mAudioDataByteSize=blockFrames*4;
    OSStatus s=AudioQueueEnqueueBuffer(q,b,0,NULL);
    if(s)atomic_store(&queueError,s);
}
void orbit_listen_stop(void){
    if(liveQueue){
        AudioQueueStop(liveQueue,true);
        AudioQueueDispose(liveQueue,true);
        liveQueue=NULL;
    }
    clearRing();
}
int orbit_listen_pcm(const void*data,size_t n){
    if(!n || n>7680 || n%4)return -1;
    if(!liveQueue){
        clearRing();queueError=0;
        AudioStreamBasicDescription fmt={.mSampleRate=48000,.mFormatID=kAudioFormatLinearPCM,
        .mFormatFlags=kLinearPCMFormatFlagIsSignedInteger|kLinearPCMFormatFlagIsPacked,
        .mBytesPerPacket=4,.mFramesPerPacket=1,.mBytesPerFrame=4,.mChannelsPerFrame=2,.mBitsPerChannel=16};
        OSStatus rc=AudioQueueNewOutput(&fmt,playback,NULL,NULL,NULL,0,&liveQueue);
        if(rc)return -1;
        for(int i=0;i<3;i++){
            AudioQueueBufferRef b;
            if(AudioQueueAllocateBuffer(liveQueue,blockFrames*4,&b)){orbit_listen_stop();return -1;}
            playback(NULL,liveQueue,b);
        }
        if(AudioQueueStart(liveQueue,NULL)){orbit_listen_stop();return -1;}
    }
    if(queueError){orbit_listen_stop();return -1;}
    feedRing(data,n/4);
    static uint64_t nextLog;
    uint64_t w=written;
    if(w<4800)nextLog=48000;
    if(w>=nextLog){
        uint64_t done=played;
        fprintf(stderr,"WiFi PCM frames=%llu packets=%llu played=%llu depth=%llu gaps=%llu drops=%llu trims=%llu inputRMS=%.0f outputRMS=%.0f\n",
            w,packets,done,w-consumed,(uint64_t)underruns,dropped,(uint64_t)trims,sqrt(inputEnergy/(double)w),done?sqrt(outputEnergy/(double)done):0.);
        nextLog=w+240000;
    }
    return 1;
}
#endif
