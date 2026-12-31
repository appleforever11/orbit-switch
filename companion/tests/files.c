// Run the console exchange code on a disposable directory. Paths are relative
// to the fixture's cwd. Use the same directory and archive code as the service.
#define main video_main
#include "fixture.c"
#undef main
#include <fcntl.h>
#include <dirent.h>
#include <stdio.h>
#include <sys/stat.h>
#include <stdatomic.h>
#include <assert.h>
#include <CommonCrypto/CommonDigest.h>
typedef int64_t s64;
typedef int FsFileSystem,FsFile,FsDirEntryType;
typedef DIR *FsDir;
typedef struct {u64 file_size;int type;char name[769];} FsDirectoryEntry;
#define FS_MAX_PATH 769
#define FsDirEntryType_Dir 1
#define FsDirEntryType_File 0
#define FsOpenMode_Write O_WRONLY
#define FsOpenMode_Read O_RDONLY
#define R_SUCCEEDED(x) ((x)==0)
#define fsdevGetDeviceFileSystem(x) ((FsFileSystem*)1)
#define fsFsOpenDirectory(sd,p,flags,d) ((*(d)=opendir((p)[1]?(p)+1:"."))==NULL)
static int fsDirRead(FsDir *d,s64 *count,int limit,FsDirectoryEntry *rows){
    *count=0;
    while(*count<limit){
        struct dirent *entry=readdir(*d);
        if(!entry)break;
        if(!strcmp(entry->d_name,".")||!strcmp(entry->d_name,".."))continue;
        // Simulate the physical card omitting UTF-8 names from enumeration.
        if(getenv("ORBIT_TEST_HIDE_UTF8") && strchr(entry->d_name,0xc3))continue;
        struct stat st;
        if(fstatat(dirfd(*d),entry->d_name,&st,AT_SYMLINK_NOFOLLOW))return -1;
        FsDirectoryEntry *row=&rows[(*count)++];
        row->type=S_ISDIR(st.st_mode);
        row->file_size=st.st_size;
        strlcpy(row->name,entry->d_name,sizeof row->name);
    }
    return 0;
}
#define fsDirClose(d) closedir(*(d))
#define R_VALUE(x) (x)
static int fsFsGetEntryType(int *sd,const char *p,int *t){
    struct stat info;
    if(stat(p+1,&info))return 0x202;
    *t=S_ISDIR(info.st_mode);
    return 0;
}
#define fsFsDeleteFile(sd,p) unlink((p)+1)
#define fsFsCreateDirectory(sd,p) mkdir((p)+1,0700)
#define fsFsRenameFile(sd,p,q) renamex_np((p)+1,(q)+1,RENAME_EXCL)
#define fsFsRenameDirectory(sd,p,q) fsFsRenameFile(sd,p,q)
#define fsFsOpenFile(sd,p,m,f) ((*(f)=open((p)+1,m))<0)
#define fsFileGetSize(f,n) ((*(n)=lseek(*(f),0,SEEK_END))<0)
#define fsFileRead(f,o,d,n,flags,g) ((*(g)=pread(*(f),d,n,o))>(n))
#define fsFileWrite(f,o,d,n,flags) (pwrite(*(f),d,n,o)!=(n))
#define fsFileClose(f) close(*(f))
#define Sha256Context CC_SHA256_CTX
#define sha256ContextCreate(c) CC_SHA256_Init(c)
#define sha256ContextUpdate(c,p,n) CC_SHA256_Update(c,p,n)
#define sha256ContextGetHash(c,h) CC_SHA256_Final(h,c)
static int fsFsCreateFile(int *s,const char *p,u64 n,int unused){
    int f=open(p+1,O_WRONLY|O_CREAT|O_EXCL,0600);
    if(f<0)return -1;
    int rc=ftruncate(f,n);close(f);return rc;
}
static int decode_utf8(u32 *c,const u8 *p){*c=*p;return 1;}
static atomic_uint wifi_generation=1;
#include "fixture-wireless.c"
#include "wire.h"
int main(void){
    u8 base[32],keys[64];
    memset(base,7,32);
    wire_session(0,1,base,keys);
    wire_cleanup();
    return 0;
}
