#include <switch/crypto/sha256.h>
// ORB2: fixed-size bulk messages with absolute paths within the SD filesystem.
#include <strings.h>
typedef struct {
    char magic[4];
    u32 command,sequence,length;
    u64 offset,total;
    u8 key[32];
    char path[FS_MAX_PATH],other[FS_MAX_PATH];
    u8 pad[2048-64-2*FS_MAX_PATH];
    u8 data[262144-2048];
} Exchange;
_Static_assert(sizeof(Exchange)==262144,"packet");
static Exchange packet __attribute__((aligned(4096)));
static char stage[FS_MAX_PATH],destination[FS_MAX_PATH];
static u64 progress,expected,activity;
static bool staging;
static void cancel_upload(void){
    if(staging) fsFsDeleteFile(sd,stage);
    staging=false;
}
static bool valid_path(const char *path){
    size_t n=strnlen(path,FS_MAX_PATH);
    if(n==FS_MAX_PATH || path[0]!='/')return false;
    if(n==1)return true;
    if(path[n-1]=='/' || path[n-1]=='.' || path[n-1]==' ')return false;
    for(size_t i=1;i<n;){
        if(path[i]=='/' && strchr("/. ",path[i-1]))return false;
        u32 c=0;
        ssize_t len=decode_utf8(&c,(const u8*)path+i);
        if(len<=0 || (size_t)len>n-i || c<32 || (c>=127 && c<=159) ||
           (c>=0xd800 && c<=0xdfff) || c>0x10ffff || strchr("\\:*?\"<>|",path[i]))return false;
        i+=len;
    }
    return true;
}
static bool under(const char *s,const char *root){
    size_t n=strlen(root);
    return !strncasecmp(s,root,n) && (!s[n] || s[n]=='/');
}
static bool private_file(const char *s){
    return under(s,"/kaihen/orbit-drive.key") || under(s,"/switch/OrbitStorage/Pairing.bin") ||
           under(s,"/switch/OrbitComboSetup/Pairing.bin") || !strncasecmp(s,"/.orbit-upload-",15);
}
static bool writable(const char *s){
    if(!valid_path(s) || !s[1] || private_file(s) ||
       !strcasecmp(s,"/kaihen") || under(s,"/kaihen/plugins") ||
       under(s,"/kaihen/plugin-packages") || under(s,"/kaihen/bin") ||
       !strcasecmp(s,"/Orbit") || !strncasecmp(s,"/Orbit/OrbitDrive",17) ||
       !strncasecmp(s,"/.orbit-upload-",15))return false;
    if(packet.pad[0]==1)return true;
    return !under(s,"/Nintendo") && !under(s,"/Nintendo Switch 2")
        && !under(s,"/kaihen") && !under(s,"/emuMMC") && !under(s,"/Saves")
        && !under(s,"/JKSV") && !under(s,"/JKSV-NS2") && !under(s,"/atmosphere");
}
static bool list_dir(void){
    FsDir dir;
    if(R_FAILED(fsFsOpenDirectory(sd,packet.path,FsDirOpenMode_ReadFiles|FsDirOpenMode_ReadDirs,&dir)))return false;
    u64 index=0;
    packet.length=0;
    packet.total=0;
    bool ok=true;
    for(;;){
        s64 n=0;
        if(R_FAILED(fsDirRead(&dir,&n,64,entries))){ok=false;break;}
        if(!n)break;
        for(s64 i=0;i<n;i++){
            if(index++<packet.offset) continue;
            if(packet.length+784>sizeof(packet.data)){packet.total=index-1;goto done;}
            u8 *p=packet.data+packet.length;
            memset(p,0,784);
            memcpy(p,&entries[i].file_size,8);
            p[8]=entries[i].type==FsDirEntryType_Dir;
            memcpy(p+9,entries[i].name,strnlen(entries[i].name,FS_MAX_PATH-1));
            packet.length+=784;
        }
    }
done:
    fsDirClose(&dir);
    return ok;
}
// Never expose a general-purpose unlink command. Only exact Orbit recovery
// objects with a matching SHA-256 digest can be retired, even in extended mode.
static bool recovery_object(const char *path){
    static const char *roots[]={"/Orbit/Recovery/Applications/","/Orbit/Recovery/Plugins/",
                                "/Orbit/Recovery/Transfers/","/Orbit/Recovery/Records/"};
    for(unsigned i=0;i<4;i++){
        size_t n=strlen(roots[i]);
        if(strncmp(path,roots[i],n))continue;
        const char *id=path+n;
        return strspn(id,"0123456789abcdef")==16 && !strcmp(id+16,i==3?".json":".bak");
    }
    return false;
}
static bool exchange(void){
    char *target=packet.path;
    if(!valid_path(target) || packet.length>sizeof packet.data)return false;
    if(packet.command==9){
        // An opt-in check never accepts a caller-selected deletion target.
        if(strcmp(target,"/") || packet.length!=32 || staging)return false;
        char probe[FS_MAX_PATH];
        snprintf(probe,sizeof probe,"/.orbit-upload-test-%llx",(unsigned long long)armGetSystemTick());
        if(R_FAILED(fsFsCreateFile(sd,probe,32,0)))return false;
        FsFile f; u8 readback[32]; u64 n=0;
        bool ok=R_SUCCEEDED(fsFsOpenFile(sd,probe,FsOpenMode_Write,&f));
        if(ok){
            ok=R_SUCCEEDED(fsFileWrite(&f,0,packet.data,32,FsWriteOption_Flush));
            fsFileClose(&f);
        }
        if(ok && (ok=R_SUCCEEDED(fsFsOpenFile(sd,probe,FsOpenMode_Read,&f)))){
            ok=R_SUCCEEDED(fsFileRead(&f,0,readback,32,0,&n)) && n==32 && !memcmp(packet.data,readback,32);
            fsFileClose(&f);
        }
        return R_SUCCEEDED(fsFsDeleteFile(sd,probe)) && ok;
    }
    if(packet.command==1)return list_dir();
    if(packet.command==8 || packet.command==10 || packet.command==11){
        bool move=packet.command==8, purge=packet.command==10;
        if(private_file(target) || packet.length!=(move||purge?32u:0u))return false;
        if(move && (!writable(target)||!writable(packet.other)))return false;
        if(purge && (!recovery_object(target)||packet.other[0]||staging))return false;
        FsDirEntryType type;
        if(R_FAILED(fsFsGetEntryType(sd,target,&type)) || type!=FsDirEntryType_File ||
           (move && R_SUCCEEDED(fsFsGetEntryType(sd,packet.other,&type))))return false;
        FsFile f;
        if(R_FAILED(fsFsOpenFile(sd,target,FsOpenMode_Read,&f)))return false;
        s64 size=0;u64 got=0;u8 hash[32],expected_hash[32];
        memcpy(expected_hash,packet.data,32);
        bool ok=R_SUCCEEDED(fsFileGetSize(&f,&size)) && size>=0;
        Sha256Context ctx;sha256ContextCreate(&ctx);
        for(s64 off=0; ok && off<size; off+=(s64)got){
            ok=R_SUCCEEDED(fsFileRead(&f,off,packet.data,sizeof packet.data,0,&got)) && got>0;
            if(ok)sha256ContextUpdate(&ctx,packet.data,got);
        }
        fsFileClose(&f);
        sha256ContextGetHash(&ctx,hash);
        packet.length=0;
        if(!ok)return false;
        if(!move && !purge){memcpy(packet.data,hash,32);packet.length=32;packet.total=size;return true;}
        if(memcmp(hash,expected_hash,32))return false;
        if(purge)return R_SUCCEEDED(fsFsDeleteFile(sd,target));
        return R_SUCCEEDED(fsFsRenameFile(sd,target,packet.other));
    }
    if(packet.command==2 || packet.command==5){
        if(private_file(target))return false;
        FsFile f;
        if(R_FAILED(fsFsOpenFile(sd,target,FsOpenMode_Read,&f)))return false;
        s64 size=0;
        u64 n=0;
        bool ok=R_SUCCEEDED(fsFileGetSize(&f,&size)) && size>=0;
        if(packet.command==5)packet.total=size;
        else ok=ok && (u64)size==packet.total && packet.offset<=packet.total &&
            R_SUCCEEDED(fsFileRead(&f,packet.offset,packet.data,sizeof(packet.data),0,&n));
        fsFileClose(&f);
        packet.length=n;
        if(ok && packet.command==2){
            Sha256Context ctx;sha256ContextCreate(&ctx);
            sha256ContextUpdate(&ctx,packet.data,n);
            sha256ContextGetHash(&ctx,packet.key);
        }
        return ok;
    }
    if(packet.command==6 && !strcmp(target,"/Orbit"))return R_SUCCEEDED(fsFsCreateDirectory(sd,target));
    if(!writable(target))return false;
    FsDirEntryType type;
    if(packet.command==6)return R_SUCCEEDED(fsFsCreateDirectory(sd,target));
    if(packet.command==7){
        if(!writable(packet.other) || R_SUCCEEDED(fsFsGetEntryType(sd,packet.other,&type)) ||
            R_FAILED(fsFsGetEntryType(sd,target,&type)))return false;
        return R_SUCCEEDED(type==FsDirEntryType_Dir ? fsFsRenameDirectory(sd,target,packet.other) :
            fsFsRenameFile(sd,target,packet.other));
    }
    if(packet.command!=3 || packet.total>INT64_MAX || packet.offset>packet.total ||
       (!packet.length && packet.total) || packet.length>packet.total-packet.offset)return false;
    if(!packet.offset){
        cancel_upload();
        if(R_SUCCEEDED(fsFsGetEntryType(sd,target,&type)))return false;
        snprintf(stage,sizeof stage,"/.orbit-upload-%llx",(unsigned long long)armGetSystemTick());
        if(R_FAILED(fsFsCreateFile(sd,stage,packet.total,0)))return false;
        strcpy(destination,target);
        staging=true; progress=0; expected=packet.total;
    }
    if(!staging || strcmp(target,destination) || packet.offset!=progress || packet.total!=expected)return false;
    activity=armGetSystemTick();
    FsFile f;
    if(R_FAILED(fsFsOpenFile(sd,stage,FsOpenMode_Write,&f)))return false;
    bool ok=!packet.length || R_SUCCEEDED(fsFileWrite(&f,progress,packet.data,packet.length,FsWriteOption_Flush));
    fsFileClose(&f);
    if(!ok)return false;
    progress+=packet.length;
    if(progress==expected){
        if(R_FAILED(fsFsRenameFile(sd,stage,target)))return false;
        staging=false;
    }
    return true;
}
