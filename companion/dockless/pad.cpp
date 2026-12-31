// Orbit USB-only, single virtual pad. No network or filesystem commands.
#include <switch.h>
#include "ps5_protocol.hpp"
#include <cstdio>
#include <cstring>

namespace {
using namespace ps5::SwitchButton;
constexpr uint64_t buttons = kA|kB|kX|kY|kStickL|kStickR|kL|kR|kZL|kZR|kPlus|kMinus|kLeft|kUp|kRight|kDown|kHome|kCapture;
struct Report { uint32_t tag, keys; int16_t lx,ly,rx,ry; uint32_t duration; };
static_assert(sizeof(Report)==20 && sizeof(ps5::HiddbgHdlsState)==sizeof(HiddbgHdlsState));
alignas(4096) uint8_t work[4096];
HiddbgHdlsSessionId session{};
HiddbgHdlsHandle handle{};
bool initialized=false, reserved=false, attached=false;
uint64_t deadline=0, idle=0;
#include "touch.h"
bool send(const Report& r) {
    ps5::HiddbgHdlsState raw{};
    raw.buttons=r.keys;
    raw.stick_l_x=r.lx; raw.stick_l_y=r.ly; raw.stick_r_x=r.rx; raw.stick_r_y=r.ry;
    HiddbgHdlsState state{};
    std::memcpy(&state,&raw,sizeof(state));
    return R_SUCCEEDED(hiddbgSetHdlsState(handle,&state));
}
void close_pad() {
    lift_touch();
    if(attached){ send({}); hiddbgDetachHdlsVirtualDevice(handle); }
    if(reserved)hiddbgReleaseHdlsWorkBuffer(session);
    if(initialized)hiddbgExit();
    attached=reserved=initialized=false; deadline=idle=0;
}
bool attach() {
    if(attached)return true;
#ifndef ORBIT_PAIRED
    auto *file=std::fopen("sdmc:/config/ouncedvr/orbit-input.enabled","r");
    if(!file)return false;
    std::fclose(file);
#endif
    if(!initialized)initialized=R_SUCCEEDED(hiddbgInitialize());
    if(!initialized)return false;
    reserved=R_SUCCEEDED(hiddbgAttachHdlsWorkBuffer(&session,work,sizeof(work)));
    if(!reserved){close_pad();return false;}
    HiddbgHdlsDeviceInfo info{};
    info.npadInterfaceType=1;
    info.singleColorBody=0xff4b435f;
    info.singleColorButtons=0xff292535;
    for(auto type:{ps5::kHdlsDeviceTypeProController2,ps5::kHdlsDeviceTypeProController}){
        info.deviceType=type;
        if(R_SUCCEEDED(hiddbgAttachHdlsVirtualDevice(&handle,&info))){attached=true;return true;}
    }
    close_pad();return false;
}
}
extern "C" void orbit_tick(bool active){
    if(!initialized)return;
    const auto now=armGetSystemTick();
    if(!active || now>=idle){close_pad();return;}
    if(touching && now>=touch_deadline)lift_touch();
    if(attached && deadline && now>=deadline){if(!send({}))close_pad();deadline=0;}
}
extern "C" void orbit_report(const void *bytes){
    Report r{};
    std::memcpy(&r,bytes,sizeof(r));
    if(r.tag==0x3154524fU){touch_report(bytes);return;}
    if(r.tag!=0x3150524f || (r.keys&~buttons) || r.duration>1000 || !r.duration){close_pad();return;}
    if(!attach() || !send(r)){close_pad();return;}
    const auto now=armGetSystemTick();
    deadline=now+armGetSystemTickFreq()*r.duration/1000;
    idle=deadline+armGetSystemTickFreq()*15;
}
