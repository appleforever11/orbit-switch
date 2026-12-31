static u8 orbit_key[32];
static bool orbit_load_pairing(void) {
    FILE *f=fopen("sdmc:/kaihen/orbit-drive.key","rb");
    if(!f)return false;
    bool ok=fread(orbit_key,1,sizeof orbit_key,f)==sizeof orbit_key && fgetc(f)==EOF;
    fclose(f);
    unsigned nonzero=0;
    for(size_t i=0;i<sizeof orbit_key;i++) nonzero|=orbit_key[i];
    return ok && nonzero;
}
static inline bool paired(const u8 *key){
    volatile unsigned diff=0;
    for(size_t i=0;i<sizeof orbit_key;i++)diff|=key[i]^orbit_key[i];
    return diff==0;
}
