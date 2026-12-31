#import <GameController/GameController.h>
// Positions follow the Switch layout. E.g. the east face button is A.
int orbit_gamepad(float *axes, unsigned *mask) {
    @autoreleasepool {
        GCController *c=GCController.current;
        if(!c.extendedGamepad){
            for(GCController *candidate in GCController.controllers){
                if(candidate.extendedGamepad){c=candidate;break;}
            }
        }
        GCExtendedGamepad *p=c.extendedGamepad;
        if(!p)return 0;
        axes[0]=p.leftThumbstick.xAxis.value;axes[1]=p.leftThumbstick.yAxis.value;
        axes[2]=p.rightThumbstick.xAxis.value;axes[3]=p.rightThumbstick.yAxis.value;
        *mask=0;
#define BTN(i,b) if((b).isPressed)*mask|=1u<<(i)
        BTN(0,p.buttonB);BTN(1,p.buttonA);BTN(2,p.buttonY);BTN(3,p.buttonX);
        BTN(4,p.leftThumbstickButton);BTN(5,p.rightThumbstickButton);
        BTN(6,p.leftShoulder);BTN(7,p.rightShoulder);BTN(8,p.leftTrigger);BTN(9,p.rightTrigger);
        BTN(10,p.buttonMenu);BTN(11,p.buttonOptions);
        BTN(12,p.dpad.left);BTN(13,p.dpad.up);BTN(14,p.dpad.right);BTN(15,p.dpad.down);
#undef BTN
        return 1;
    }
}

#import <CoreWLAN/CoreWLAN.h>
// Only the receiver's signal strength. Never read network names or MAC addresses.
int orbit_signal_level(void){
    @autoreleasepool {
        CWInterface *radio=[[CWWiFiClient sharedWiFiClient] interface];
        return radio ? (int)radio.rssiValue : 0;
    }
}
