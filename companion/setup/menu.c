#include <switch.h>
#include <switch/crypto/sha256.h>
#include <stdio.h>
#include <strings.h>
#include "payload.h"
#include "setup.h"

static FsFileSystem *card;
static void hash256(uint8_t *out,const void *bytes,size_t count){sha256CalculateHash(out,bytes,count);}
static int kind(const char *path) {
    FsDirEntryType entry;
    Result r=fsFsGetEntryType(card,path,&entry);
    if(R_SUCCEEDED(r))return entry==FsDirEntryType_Dir?DIR_T:FILE_T;
    return R_VALUE(r)==0x202 ? MISSING : IO_ERROR;
}
static bool get(const char *path,void *bytes,size_t count){
    FsFile f; s64 size=0;u64 n=0;
    if(R_FAILED(fsFsOpenFile(card,path,FsOpenMode_Read,&f)))return false;
    bool ok=R_SUCCEEDED(fsFileGetSize(&f,&size))&&size==(s64)count&&
            R_SUCCEEDED(fsFileRead(&f,0,bytes,count,FsReadOption_None,&n))&&n==count;
    fsFileClose(&f);return ok;
}
static bool put(const char *path,const void *bytes,size_t count){
    if(R_FAILED(fsFsCreateFile(card,path,count,0)))return false;
    FsFile f;bool ok=false;
    if(R_SUCCEEDED(fsFsOpenFile(card,path,FsOpenMode_Write,&f))){
        ok=R_SUCCEEDED(fsFileWrite(&f,0,bytes,count,FsWriteOption_Flush));
        fsFileClose(&f);
    }
    if(!ok||!same(path,bytes,count)){fsFsDeleteFile(card,path);return false;}
    return true;
}
static bool move_new(const char *from,const char *to){
    return kind(to)==MISSING&&R_SUCCEEDED(fsFsRenameFile(card,from,to));
}
static bool make_dir(const char *p){return R_SUCCEEDED(fsFsCreateDirectory(card,p));}
static bool remove_empty(const char *p){return R_SUCCEEDED(fsFsDeleteDirectory(card,p));}
static bool remove_file(const char *p){return R_SUCCEEDED(fsFsDeleteFile(card,p));}
static bool clear_of_conflicts(void){
    static const char *names[]={"sys-haze","OunceDVR","OrbitCombo","orbitusb","sys-usb","usb-botbase","SimpleStreamer","usbfs","NS2xUSBDirect","sysdvr","sys_haze"};
    FsDir dir; FsDirectoryEntry e; s64 count=0;bool ok=true;
    if(R_FAILED(fsFsOpenDirectory(card,ROOT,FsDirOpenMode_ReadFiles|FsDirOpenMode_ReadDirs,&dir)))return false;
    do{
        if(R_FAILED(fsDirRead(&dir,&count,1,&e))){ok=false;break;}
        // Only these retired, non-loadable regular files are known backups.
        // Keep directories and all other matching names subject to conflict checks.
        if(count>0 && e.type==FsDirEntryType_File &&
           (!strcasecmp(e.name,"OrbitCombo.finished") ||
            !strcasecmp(e.name,"OrbitUSB2.finished") ||
            !strcasecmp(e.name,"sys-haze.orbit-paused")))continue;
        if(count>0)for(size_t i=0;i<sizeof(names)/sizeof(names[0]);i++)
            if(!strncasecmp(e.name,names[i],strlen(names[i])))ok=false;
    }while(count>0&&ok);
    fsDirClose(&dir);return ok;
}

#include "upgrade.h"
int orbit_setup(void){
    consoleInit(NULL);
    PadState pad;padConfigureInput(1,HidNpadStyleSet_NpadStandard);padInitializeDefault(&pad);
    card=fsdevGetDeviceFileSystem("sdmc");
    int prompt=0,tools=0;bool redraw=true,released=false;
    enum Step state=BLOCKED;bool upgrade=false,paired=false;
    const char *note="";
    while(appletMainLoop()){
        if(redraw){
            state=card?inspect():stop_here("No microSD card.");
            upgrade=can_upgrade();
            paired=card&&valid_key()&&same(BINARY,plugin_bytes,sizeof plugin_bytes);
            consoleClear();
            printf("\n  ORBIT    /    SWITCH 2                         2.1.0\n  ---------------------------------------------------------------------\n\n");
            printf("  ORBIT SETUP    VIDEO  /  AUDIO  /  FILES  /  INPUT\n\n  %s\n\n",paired?"Installed on card. Live connection is checked on the computer.":upgrade?"Paired Orbit detected. Update keeps the existing key.":detail);
            if(prompt){
                printf("  %s\n",prompt==4?"Restore the previous service and keep this pairing?":prompt==1?"Install the paired service on this card?":prompt==2?"Remove this setup's service and pairing?":"Back up Orbit and update the paired service?");
                printf("  Only pair with a trusted computer on a private network.\n  The service streams video and audio and accepts paired input.\n  USB and paired Wi-Fi allow card browsing, writes and moves.\n  Your paired computer can install and update homebrew.\n  No automatic restart.\n\n  A   Confirm             B   Cancel\n");
            }else{
                if(upgrade||state==READY)printf("  A   Review %s\n",upgrade?"update":"installation and pairing");
                if(paired){
                    printf("  After startup, open Live Control on the computer.\n  Cable   Bottom USB-C port, file transfer off.\n  Wi-Fi   Same LAN, select Wi-Fi and Find Switch.\n  Files   Open Files for the full card over USB or Wi-Fi.\n");
                }else if(!upgrade&&state==BLOCKED)printf("  New user? Open Switch 2 setup in Orbit on the computer.\n  Keep existing pairings. Do not replace keys.\n");
                if(can_restore())printf("  X   Review restore of previous service (keep key)\n");
                else if(state!=BLOCKED && state!=REMOVED)printf("  X   Review rollback for this pairing\n");
                printf("\n  Y   Storage, themes and Orbit Link\n  +   Return to hbmenu\n");
            }
            printf("\n  %s\n",note);redraw=false;
        }
        consoleUpdate(NULL);padUpdate(&pad);
        u64 down=padGetButtonsDown(&pad);
        if(!padGetButtons(&pad))released=true;
        if(released && down){
            released=false;redraw=true;
            if(down==HidNpadButton_Plus)break;
            if(prompt){
                if(down==HidNpadButton_B)prompt=0;
                else if(down==HidNpadButton_A){
                    bool ok=prompt==1?activate():prompt==2?rollback():prompt==4?restore_known():upgrade_known();
                    note=ok?"Verified. Takes effect at your next normal kaiHEN start.":"Stopped. Check the card before restarting.";
                    prompt=0;
                }
            }else if(down==HidNpadButton_Y){tools=1;break;}
            else if(down==HidNpadButton_A && (upgrade||state==READY))prompt=upgrade?3:1;
            else if(down==HidNpadButton_X && can_restore())prompt=4;
            else if(down==HidNpadButton_X && state!=BLOCKED && state!=REMOVED)prompt=2;
        }
        svcSleepThread(16000000);
    }
    consoleExit(NULL);return tools;
}
