// Separate translation unit: no DMA buffer, directory cursor or partial
// upload is shared with the USB file worker.
#include <switch.h>
#include <switch/runtime/util/utf.h>
#include <string.h>
#include <stdio.h>
#include "monocypher.h"
static FsFileSystem *sd;
static FsDirectoryEntry entries[64];
#include "exchange.h"
#include "wire_policy.h"

void *wire_packet(void){return &packet;}
void wire_cleanup(void){
    cancel_upload();
    crypto_wipe(&packet,sizeof packet);
}
void wire_request(void){
    sd=fsdevGetDeviceFileSystem("sdmc");
    bool ok=sd && wire_allowed(&packet);
    if(ok && ((packet.command==1 && !strcmp(packet.path,"/Orbit")) || (packet.command==3 && !packet.offset && !strncmp(packet.path,"/Orbit/",7)))){
        FsDirEntryType kind;
        Result result=fsFsGetEntryType(sd,"/Orbit",&kind);
        if(R_VALUE(result)==0x202){
            if(packet.command==1){
                packet.command=packet.length=packet.total=0;
                memset(packet.data,0,sizeof packet.data);
                return;
            }
            ok=R_SUCCEEDED(fsFsCreateDirectory(sd,"/Orbit"));
        }else ok=R_SUCCEEDED(result) && kind==FsDirEntryType_Dir;
    }
    if(ok)ok=exchange() && packet.length<=sizeof packet.data;
    if(!ok)cancel_upload();
    if(!ok || packet.command==3)packet.length=0;
    memset(packet.data+packet.length,0,sizeof(packet.data)-packet.length);
    packet.command=ok?0:1;
}
