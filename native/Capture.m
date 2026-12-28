#import <AVFoundation/AVFoundation.h>
#import <Accelerate/Accelerate.h>

@interface OrbitMovie : NSObject
@property(nonatomic,strong) AVAssetWriter *writer;
@property(nonatomic,strong) AVAssetWriterInput *video, *sound;
@property(nonatomic,strong) AVAssetWriterInputPixelBufferAdaptor *pixels;
@property(nonatomic) CMAudioFormatDescriptionRef format;
@property(nonatomic) int64_t nextSample;
@end
@implementation OrbitMovie
- (void)dealloc { if (_format) CFRelease(_format); }
@end

void *orbit_movie_open(const char *path, int width, int height, int fps, int bitrate, int audio) {
 @autoreleasepool {
    OrbitMovie *m=[OrbitMovie new];
    NSURL *url=[NSURL fileURLWithPath:[NSString stringWithUTF8String:path]];
    m.writer=[[AVAssetWriter alloc] initWithURL:url fileType:AVFileTypeMPEG4 error:NULL];
    if (!m.writer) return NULL;
    NSDictionary *config=@{AVVideoCodecKey:AVVideoCodecTypeH264,AVVideoWidthKey:@(width),
        AVVideoHeightKey:@(height),AVVideoCompressionPropertiesKey:@{
            AVVideoAverageBitRateKey:@(bitrate),AVVideoExpectedSourceFrameRateKey:@(fps),
            AVVideoMaxKeyFrameIntervalKey:@(fps*2),AVVideoAllowFrameReorderingKey:@NO}};
    m.video=[AVAssetWriterInput assetWriterInputWithMediaType:AVMediaTypeVideo outputSettings:config];
    m.video.expectsMediaDataInRealTime=YES;
    m.pixels=[AVAssetWriterInputPixelBufferAdaptor assetWriterInputPixelBufferAdaptorWithAssetWriterInput:m.video
        sourcePixelBufferAttributes:@{(id)kCVPixelBufferPixelFormatTypeKey:@(kCVPixelFormatType_32ARGB),
        (id)kCVPixelBufferWidthKey:@(width),(id)kCVPixelBufferHeightKey:@(height)}];
    if (![m.writer canAddInput:m.video]) return NULL;
    [m.writer addInput:m.video];
    if (audio) {
        AudioStreamBasicDescription desc={48000,kAudioFormatLinearPCM,kAudioFormatFlagIsSignedInteger|kAudioFormatFlagIsPacked,4,1,4,2,16,0};
        CMAudioFormatDescriptionRef format=NULL;
        if(CMAudioFormatDescriptionCreate(NULL,&desc,0,NULL,0,NULL,NULL,&format)) return NULL;
        m.format=format;
        m.sound=[AVAssetWriterInput assetWriterInputWithMediaType:AVMediaTypeAudio
            outputSettings:@{AVFormatIDKey:@(kAudioFormatMPEG4AAC), AVSampleRateKey:@48000,
            AVNumberOfChannelsKey:@2, AVEncoderBitRateKey:@192000} sourceFormatHint:format];
        m.sound.expectsMediaDataInRealTime=YES;
        if (![m.writer canAddInput:m.sound]) return NULL;
        [m.writer addInput:m.sound];
    }
    if (![m.writer startWriting]) return NULL;
    [m.writer startSessionAtSourceTime:kCMTimeZero];
    return (__bridge_retained void *)m;
 }
}

static BOOL orbit_ready(AVAssetWriterInput *input) {
    if (!input) return NO;
    if (!input.readyForMoreMediaData) {
        for (int i=0; i<6 && !input.readyForMoreMediaData; i++) [NSThread sleepForTimeInterval:0.001];
    }
    return input.readyForMoreMediaData;
}
int orbit_movie_video(void *handle,const unsigned char *rgb, int w,int h,int64_t us) {
 @autoreleasepool {
    OrbitMovie *m=(__bridge OrbitMovie *)handle;
    if (!orbit_ready(m.video) || !m.pixels.pixelBufferPool) return 0;
    CVPixelBufferRef frame=NULL;
    if (CVPixelBufferPoolCreatePixelBuffer(NULL,m.pixels.pixelBufferPool,&frame)) return 0;
    BOOL ok=NO;
    if (CVPixelBufferGetWidth(frame)==(size_t)w && CVPixelBufferGetHeight(frame)==(size_t)h && !CVPixelBufferLockBaseAddress(frame,0)) {
        vImage_Buffer src={(void *)rgb,h,w,w*3},dst={CVPixelBufferGetBaseAddress(frame),h,w,CVPixelBufferGetBytesPerRow(frame)};
        vImage_Error rc=vImageConvert_RGB888toARGB8888(&src,NULL,255,&dst,false,kvImageNoFlags);
        CVPixelBufferUnlockBaseAddress(frame,0);
        if (!rc) ok=[m.pixels appendPixelBuffer:frame withPresentationTime:CMTimeMake(us,1000000)];
    }
    CVPixelBufferRelease(frame);
    return ok;
 }
}

int orbit_movie_audio(void *handle,const unsigned char *pcm,size_t size,int64_t us) {
 @autoreleasepool {
    OrbitMovie *m=(__bridge OrbitMovie *)handle;
    if (!orbit_ready(m.sound) || !size || size%4) return 0;
    int64_t count=size/4, pts=(us*48+500)/1000-count;
    // End timestamps come from the shared 48 kHz clock. Trim samples
    // crossing the cut rather than moving the whole packet into the movie.
    int64_t overlap=m.nextSample-pts;
    if (overlap>1) {
        if (overlap>=count) return 1;
        pcm+=overlap*4;
        size-=overlap*4;
        count-=overlap;
    }
    if (overlap>=-1) pts=m.nextSample;
    CMBlockBufferRef buffer=NULL;
    CMSampleBufferRef sample=NULL;
    if(CMBlockBufferCreateWithMemoryBlock(NULL,NULL,size,NULL,NULL,0,size,0,&buffer))return 0;
    CMSampleTimingInfo timing={CMTimeMake(1,48000),CMTimeMake(pts,48000),kCMTimeInvalid};
    size_t stride=4;
    BOOL ok=NO;
    if(!CMBlockBufferReplaceDataBytes(pcm,buffer,0,size) &&
       !CMSampleBufferCreateReady(NULL,buffer,m.format,count,1,&timing,1,&stride,&sample)){
        ok=[m.sound appendSampleBuffer:sample];
        if(ok)m.nextSample=pts+count;
        CFRelease(sample);
    }
    CFRelease(buffer);
    return ok;
 }
}
int orbit_movie_finish(void *handle,int64_t us) {
 @autoreleasepool {
    OrbitMovie *m=(__bridge_transfer OrbitMovie *)handle;
    if(m.writer.status!=AVAssetWriterStatusWriting)return 0;
    [m.writer endSessionAtSourceTime:CMTimeMake(MAX(1,us),1000000)];
    [m.video markAsFinished];
    [m.sound markAsFinished];
    dispatch_semaphore_t done=dispatch_semaphore_create(0);
    [m.writer finishWritingWithCompletionHandler:^{dispatch_semaphore_signal(done);}];
    if(dispatch_semaphore_wait(done,dispatch_time(DISPATCH_TIME_NOW,30*NSEC_PER_SEC)))return 0;
    return m.writer.status==AVAssetWriterStatusCompleted;
 }
}
