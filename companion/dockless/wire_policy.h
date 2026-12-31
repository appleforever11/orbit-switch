// OWF5 uses the same exchange() and protected paths as USB Combo 2.
// The console owner approves this capability during installation or upgrade.
static bool wire_allowed(const Exchange *p){
    if(memcmp(p->magic,"ORB2",4) || p->pad[0]>1 || !valid_path(p->path) ||
       p->length>sizeof p->data || memcmp(p->key,(const u8[32]){0},32))return false;
    if(p->command==7 || p->command==8){
        return valid_path(p->other) && p->length==(p->command==8 ? 32u:0u);
    }
    if(p->other[0])return false;
    switch(p->command){
        case 10:return p->length==32;
        case 1: case 2: case 5: case 6: case 11: return p->length==0;
        case 3:return true;
        case 9:return p->length==32 && !strcmp(p->path,"/");
        default:return false;
    }
}
