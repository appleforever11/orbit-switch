#import <Vision/Vision.h>
#import <Foundation/Foundation.h>
#include <string.h>
char *orbit_recognize(const unsigned char *bytes, size_t length) {
 @autoreleasepool {
    NSData *data=[NSData dataWithBytes:bytes length:length];
    VNImageRequestHandler *handler=[[VNImageRequestHandler alloc] initWithData:data options:@{}];
    VNRecognizeTextRequest *req=[[VNRecognizeTextRequest alloc] init];
    req.recognitionLevel=VNRequestTextRecognitionLevelAccurate;
    req.usesLanguageCorrection=NO;
    if(![handler performRequests:@[req] error:nil])return NULL;
    NSMutableArray *rows=[NSMutableArray array];
    for(VNRecognizedTextObservation *o in req.results){
        VNRecognizedText *t=[o topCandidates:1].firstObject;
        if(!t)continue;
        CGRect b=o.boundingBox;
        [rows addObject:@{@"text":t.string,@"confidence":@(t.confidence),@"x":@(CGRectGetMidX(b)),@"y":@(1-CGRectGetMidY(b)),@"width":@(b.size.width),@"height":@(b.size.height)}];
    }
    NSData *json=[NSJSONSerialization dataWithJSONObject:rows options:0 error:nil];
    if(!json)return NULL;
    return strdup([[[NSString alloc]initWithData:json encoding:NSUTF8StringEncoding] UTF8String]);
 }
}
void orbit_release_text(char *p){free(p);}
