#import <AppKit/AppKit.h>
// Passive direct contacts only. Ordinary AppKit buttons retain click synthesis.
typedef struct { uint64_t id; double x,y; int phase; } OTPoint;
static OTPoint queue[128];
static int count;
@interface OrbitContacts:NSGestureRecognizer @end
@implementation OrbitContacts
-(void)receive:(NSEvent*)event phase:(NSTouchPhase)mask kind:(int)kind {
    NSView *v=self.view;
    for(NSTouch *t in [event touchesMatchingPhase:mask inView:v]){
        if(t.type!=NSTouchTypeDirect)continue;
        NSPoint pt=[t locationInView:v];
        if(count>=128){count=1;queue[0]=(OTPoint){0,0,0,3};return;}
        queue[count++]=(OTPoint){(uint64_t)t.identity.hash,pt.x,v.isFlipped?pt.y:v.bounds.size.height-pt.y,kind};
    }
}
-(void)touchesBeganWithEvent:(NSEvent*)e {[self receive:e phase:NSTouchPhaseBegan kind:0];}
-(void)touchesMovedWithEvent:(NSEvent*)e {[self receive:e phase:NSTouchPhaseMoved kind:1];}
-(void)touchesEndedWithEvent:(NSEvent*)e {[self receive:e phase:NSTouchPhaseEnded kind:2];}
-(void)touchesCancelledWithEvent:(NSEvent*)e {[self receive:e phase:NSTouchPhaseCancelled kind:3];}
@end
int orbit_contacts(OTPoint *dst, bool enabled){
    static OrbitContacts *observer;
    if(![NSThread isMainThread])return 0;
    NSView *v=enabled?NSApp.keyWindow.contentView:nil;
    if(observer.view!=v){
        [observer.view removeGestureRecognizer:observer];count=0;
        if(v){
            observer=[[OrbitContacts alloc] initWithTarget:nil action:NULL];
            observer.allowedTouchTypes=NSTouchTypeMaskDirect;
            [v addGestureRecognizer:observer];
        }
    }
    if(!v){count=0;return 0;}
    int n=count;memcpy(dst,queue,n*sizeof(OTPoint));count=0;return n;
}
