// Paired host only. Fixed 20-byte reports share the existing authenticated endpoint.
struct Contact { uint16_t id,x,y; };
struct TouchFrame { uint32_t magic; uint32_t count; Contact finger[2]; };
static_assert(sizeof(TouchFrame)==20 && sizeof(HidTouchState)==40);
static bool touching=false;
static uint64_t touch_deadline=0;
static bool valid_touch(const TouchFrame& f){
    if(f.magic!=0x3154524fU || f.count>2)return false;
    for(unsigned i=0;i<f.count;i++)
        if(f.finger[i].id>15 || f.finger[i].x>=1280 || f.finger[i].y>=720)return false;
    return f.count<2 || f.finger[0].id!=f.finger[1].id;
}
static void lift_touch(){
    if(!touching)return;
    HidTouchState empty{};
    hiddbgSetTouchScreenAutoPilotState(&empty,0);
    hiddbgUnsetTouchScreenAutoPilotState();
    touching=false;
    touch_deadline=0;
}
static void touch_report(const void* bytes){
    TouchFrame f{};
    std::memcpy(&f,bytes,sizeof(f));
    if(!valid_touch(f)||!f.count){lift_touch();return;}
    if(!initialized){
        initialized=R_SUCCEEDED(hiddbgInitialize());
        if(!initialized)return;
    }
    HidTouchState states[2]{};
    for(unsigned i=0;i<f.count;i++){
        auto &s=states[i];
        s.finger_id=f.finger[i].id;
        s.x=f.finger[i].x;s.y=f.finger[i].y;
        s.diameter_x=s.diameter_y=16;
    }
    const auto now=armGetSystemTick();
    idle=now+armGetSystemTickFreq()*15;
    if(R_FAILED(hiddbgSetTouchScreenAutoPilotState(states,(s32)f.count))){
        lift_touch();return;
    }
    touching=true;
    touch_deadline=now+armGetSystemTickFreq()/4;
}
