#pragma once
#include <stdbool.h>
#include <stdint.h>
#include <string.h>
#include <stddef.h>

#define BASE "/switch/OrbitStorage"
#define ROOT "/kaihen/plugins"
#define HOME ROOT "/OrbitDrive"
#define BINARY HOME "/OrbitDrive.nso"
#define PART BASE "/install.part"
#define CARDKEY "/kaihen/orbit-drive.key"
#define HANDOFF BASE "/Pairing.bin"
#define ID BASE "/Receipt.bin"
#define DONE BASE "/Undone.bin"
#define OWNED BASE "/Directory.bin"
#define KEYLEN 32
enum Kind { IO_ERROR=-1, MISSING=0, FILE_T=1, DIR_T=2 };
enum Step { BLOCKED, READY, PARTIAL, INSTALLED, REMOVED };
static const char *detail="Check the microSD.";
static int kind(const char *path);
static bool get(const char *path, void *bytes, size_t count);
static bool put(const char *path, const void *bytes, size_t count);
static bool move_new(const char *from,const char *to);
static bool remove_file(const char *path);
static bool make_dir(const char *path);
static bool remove_empty(const char *path);
static bool clear_of_conflicts(void);
static void hash256(uint8_t *out,const void *bytes,size_t count);

static uint8_t scratch[sizeof plugin_bytes],receipt[KEYLEN];
static bool same(const char *path,const void *data,size_t count) {
    return count<=sizeof scratch && get(path,scratch,count) && !memcmp(scratch,data,count);
}
static bool matches_key(const char *path) {
    uint8_t raw[KEYLEN]={0},hash[KEYLEN],zero[KEYLEN]={0};
    bool ok=get(path,raw,sizeof raw) && memcmp(raw,zero,sizeof raw);
    hash256(hash,raw,sizeof raw);
    memset(raw,0,sizeof raw);
    return ok && !memcmp(hash,receipt,KEYLEN);
}
static enum Step stop_here(const char *why){detail=why;return BLOCKED;}
static enum Step inspect(void) {
    if(kind(ROOT)!=DIR_T||kind(BASE)!=DIR_T) return stop_here("Open the setup app from the card prepared by the computer.");
    if(kind(DONE)==FILE_T && kind(ID)==MISSING && kind(BINARY)==MISSING &&
       kind(CARDKEY)==MISSING && kind(HANDOFF)==MISSING && kind(PART)==MISSING){
        detail="Rollback complete. Use Finish cleanup on the same computer.";
        return REMOVED;
    }
    if(kind(DONE)!=MISSING||!get(ID,receipt,KEYLEN)) return stop_here("No matching setup receipt. Run Setup on the computer first.");
    int key=kind(CARDKEY),pending=kind(HANDOFF),dir=kind(HOME),owned=kind(OWNED);
    if((key!=MISSING&&!matches_key(CARDKEY))||(pending!=MISSING&&!matches_key(HANDOFF))||
       (key!=MISSING&&pending!=MISSING)) return stop_here("Pairing mismatch. Preserve the files and use the original computer.");
    if(kind(ROOT "/OrbitDrive.nso")!=MISSING) return stop_here("An older OrbitDrive is installed. No changes made.");
    if(owned!=MISSING&&!same(OWNED,receipt,KEYLEN))return stop_here("Setup ownership could not be verified.");
    if(dir!=MISSING && (dir!=DIR_T||owned!=FILE_T))return stop_here("Existing OrbitDrive folder. It will not be replaced.");
    int active=kind(BINARY),part=kind(PART);
    if(active!=MISSING && (!same(BINARY,plugin_bytes,sizeof plugin_bytes)||key!=FILE_T))
        return stop_here("Existing plugin or pairing differs. No automatic replacement.");
    if(part!=MISSING && !same(PART,plugin_bytes,sizeof plugin_bytes))
        return stop_here("Incomplete staging file. Use card reader recovery.");
    if(active==FILE_T){
        detail="OrbitDrive and pairing verified. Check live video on your computer.";
        return INSTALLED;
    }
    if(key==MISSING && pending==MISSING){
        detail="No active plugin. Finish rollback or use Setup on the computer.";
        return PARTIAL;
    }
    if(!clear_of_conflicts()){
        detail="Another USB service or plugin is present. Rollback is available.";
        return PARTIAL;
    }
    detail="A new pairing is ready. Existing plugins will stay in place.";
    return READY;
}

static bool activate(void) {
    if(inspect()!=READY) return false;
    if(kind(OWNED)==MISSING){
        if(kind(HOME)!=MISSING || !put(OWNED,receipt,KEYLEN))return false;
    }
    if(!same(OWNED,receipt,KEYLEN))return false;
    if(kind(HOME)==MISSING&&!make_dir(HOME))return false;
    if(kind(PART)==MISSING&&!put(PART,plugin_bytes,sizeof plugin_bytes))return false;
    if(!same(PART,plugin_bytes,sizeof plugin_bytes))return false;
    if(kind(CARDKEY)==MISSING&&(!matches_key(HANDOFF)||!move_new(HANDOFF,CARDKEY)))return false;
    // Publish only a complete, verified binary and only after the key is in place.
    if(!matches_key(CARDKEY)||kind(HANDOFF)!=MISSING||!clear_of_conflicts())return false;
    if(!move_new(PART,BINARY))return false;
    return inspect()==INSTALLED;
}
static bool rollback(void){
    enum Step state=inspect();
    if(state==REMOVED)return true;
    if(state==BLOCKED)return false;
    if(kind(BINARY)!=MISSING && (!same(BINARY,plugin_bytes,sizeof plugin_bytes)||!remove_file(BINARY)))return false;
    if(kind(PART)!=MISSING && (!same(PART,plugin_bytes,sizeof plugin_bytes)||!remove_file(PART)))return false;
    if(kind(BINARY)!=MISSING||kind(PART)!=MISSING)return false;
    if(kind(HOME)==DIR_T && same(OWNED,receipt,KEYLEN)) (void)remove_empty(HOME);
    if(kind(CARDKEY)!=MISSING&&(!matches_key(CARDKEY)||!remove_file(CARDKEY)))return false;
    if(kind(HANDOFF)!=MISSING&&(!matches_key(HANDOFF)||!remove_file(HANDOFF)))return false;
    if(kind(CARDKEY)!=MISSING||kind(HANDOFF)!=MISSING)return false;
    if(!same(ID,receipt,KEYLEN)||!move_new(ID,DONE))return false;
    return inspect()==REMOVED;
}
