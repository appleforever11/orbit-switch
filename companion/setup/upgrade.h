static const char prior[FS_MAX_PATH]="/kaihen/plugins/OrbitDrive.pre-210-auto.bak";
static const char staging[FS_MAX_PATH]="/kaihen/plugins/OrbitDrive.210-part";
static bool previous_ok(const char *path){
    unsigned char digest[32];
    for(size_t i=0;i<sizeof prior_builds/sizeof *prior_builds;i++){
        if(!get(path,scratch,prior_builds[i].size))continue;
        hash256(digest,scratch,prior_builds[i].size);
        if(!memcmp(digest,prior_builds[i].digest,32))return true;
    }
    return false;
}
static bool valid_key(void){
    unsigned char key[32]={0},zero[32]={0};
    bool ok=get(CARDKEY,key,32)&&memcmp(key,zero,32);
    memset(key,0,sizeof key);
    return ok;
}
static bool can_upgrade(void){
    return card && clear_of_conflicts() && valid_key() && kind(prior)==MISSING && kind(staging)==MISSING &&
        kind(ID)==MISSING && kind(HANDOFF)==MISSING && previous_ok(BINARY);
}
static bool upgrade_known(void){
    if(!can_upgrade()||!put(staging,plugin_bytes,sizeof(plugin_bytes)))return false;
    if(!previous_ok(BINARY)||!move_new(BINARY,prior))return false;
    if(!move_new(staging,BINARY)){move_new(prior,BINARY);return false;}
    if(same(BINARY,plugin_bytes,sizeof(plugin_bytes)) && previous_ok(prior))return true;
    if(move_new(BINARY,staging))move_new(prior,BINARY);
    return false;
}
static bool can_restore(void){
    return card && valid_key() && kind(staging)==MISSING && kind(ID)==MISSING &&
           kind(HANDOFF)==MISSING && same(BINARY,plugin_bytes,sizeof plugin_bytes) && previous_ok(prior);
}
static bool restore_known(void){
    if(!can_restore() || !move_new(BINARY,staging))return false;
    if(!move_new(prior,BINARY)){move_new(staging,BINARY);return false;}
    if(!previous_ok(BINARY)){
        if(move_new(BINARY,prior))move_new(staging,BINARY);
        return false;
    }
    return same(staging,plugin_bytes,sizeof plugin_bytes) && remove_file(staging);
}
