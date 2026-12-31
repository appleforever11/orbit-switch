#include <CommonCrypto/CommonDigest.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <unistd.h>
#include <fcntl.h>
#include <errno.h>
#include <assert.h>
#include "payload.h"
#include "setup.h"

static int failure,changes;
static bool busy;
static bool interrupt(void){changes++;return failure==changes;}
static void hash256(uint8_t *out,const void *p,size_t sz){CC_SHA256(p,(CC_LONG)sz,out);}
static int kind(const char *p){
    struct stat s;
    if(lstat(p+1,&s)!=0)return errno==ENOENT?MISSING:IO_ERROR;
    return S_ISREG(s.st_mode)?FILE_T:S_ISDIR(s.st_mode)?DIR_T:IO_ERROR;
}
static bool get(const char *p,void *b,size_t n){
    FILE *f=fopen(p+1,"rb");if(!f)return false;
    bool good=fread(b,1,n,f)==n&&fgetc(f)==EOF;fclose(f);return good;
}
static bool put(const char *p,const void *b,size_t n){
    if(interrupt())return false;
    int fd=open(p+1,O_CREAT|O_EXCL|O_WRONLY,0600);
    if(fd<0)return false;
    bool ok=write(fd,b,n)==(ssize_t)n;close(fd);return ok;
}
static bool move_new(const char *from,const char *to){
    if(interrupt()||kind(to)!=MISSING)return false;
    if(renamex_np(from+1,to+1,RENAME_EXCL)==0)return true;
    int e=errno;
    if(e!=ENOTSUP && e!=EINVAL){perror("fixture rename");return false;}
    // Only in the single-process, generated local test image. The Switch
    // implementation always uses fsFsRenameFile with an absent destination.
    fprintf(stderr,"Test image exclusive rename unavailable (%d). Using a single-writer fixture.\n",e);
    return kind(to)==MISSING && rename(from+1,to+1)==0;
}
static bool make_dir(const char *p){return !interrupt()&&!mkdir(p+1,0700);}
static bool remove_empty(const char *p){return !interrupt()&&!rmdir(p+1);}
static bool remove_file(const char *p){return !interrupt()&&!unlink(p+1);}
static bool clear_of_conflicts(void){return !busy;}
#define FS_MAX_PATH 769
static bool card=true;
#include "upgrade.h"
static void ready(const char *dir) {
    assert(!mkdir(dir,0700));assert(!chdir(dir));
    assert(make_dir("/switch"));assert(make_dir(BASE));
    assert(make_dir("/kaihen"));assert(make_dir(ROOT));assert(make_dir(ROOT "/sw2-home-tiles"));
    assert(make_dir(ROOT "/nx-ovlloader"));assert(put(ROOT "/nx-ovlloader/test","stay",4));
    uint8_t k[32],d[32];arc4random_buf(k,sizeof k);hash256(d,k,32);
    assert(put(HANDOFF,k,32));assert(put(ID,d,32));
    assert(inspect()==READY);changes=0;
}
static void check_old(void){assert(same(ROOT "/nx-ovlloader/test","stay",4)&&kind(ROOT "/sw2-home-tiles")==DIR_T);}
int main(int argc,char **argv){
    if(argc==3){
        assert(chdir(argv[2])==0);
        if(!strcmp(argv[1],"install")){
            if(activate()&&inspect()==INSTALLED)return 0;
            fprintf(stderr,"Install failed after %d steps, state %d. %s\n",changes,inspect(),detail);
            return 1;
        }
        if(!strcmp(argv[1],"undo"))return rollback()&&inspect()==REMOVED?0:1;
        return 2;
    }
    char path[]="/private/tmp/orbit-fixture-XXXXXX";assert(mkdtemp(path));assert(!chdir(path));
    for(int i=1;i<=5;i++){
        char name[16];snprintf(name,16,"fail%d",i);ready(name);
        failure=i;assert(!activate());failure=0;check_old();assert(inspect()==READY);
        assert(activate());assert(inspect()==INSTALLED);assert(!activate());
        assert(matches_key(CARDKEY)&&kind(HANDOFF)==MISSING);
        changes=0;failure=i;rollback();failure=0;assert(rollback());check_old();
        assert(kind(BINARY)==MISSING&&kind(CARDKEY)==MISSING&&inspect()==REMOVED);assert(!chdir(".."));
    }
    ready("interrupted");failure=5;assert(!activate());failure=0;assert(rollback());check_old();assert(!chdir(".."));
    ready("tamper");assert(activate());assert(remove_file(BINARY));assert(put(BINARY,"other",5));
    assert(!rollback());assert(same(BINARY,"other",5));assert(matches_key(CARDKEY));assert(!chdir(".."));
    ready("key");assert(put(CARDKEY,"different",9));assert(!activate()&&!rollback());assert(same(CARDKEY,"different",9));
    assert(!chdir(".."));ready("old");assert(make_dir(HOME));assert(!activate()&&!rollback());assert(!chdir(".."));
    ready("busy");busy=true;assert(!activate());assert(rollback());busy=false;check_old();
    assert(!chdir(".."));ready("extra");assert(activate());assert(put(HOME "/other.ini","user",4));
    assert(rollback());assert(same(HOME "/other.ini","user",4));check_old();
    ready("upgrade");
    assert(move_new(HANDOFF,CARDKEY)&&remove_file(ID)&&make_dir(HOME));
    assert(put(BINARY,"legacy",6)&&can_upgrade());
    assert(put(prior,"other",5)&&!can_upgrade()&&remove_file(prior));
    assert(put(staging,"other",5)&&!can_upgrade()&&remove_file(staging));
    busy=true;assert(!can_upgrade());busy=false;
    assert(upgrade_known()&&can_restore()&&same(prior,"legacy",6)&&valid_key());
    assert(restore_known()&&can_upgrade()&&same(BINARY,"legacy",6)&&valid_key());
    assert(remove_file(BINARY)&&put(BINARY,"custom",6)&&!can_upgrade());
    check_old();
    printf("PASS %s\n",path);return 0;
}
