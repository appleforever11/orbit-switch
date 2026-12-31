// A file socket is useful only to the current authenticated video session.
// Both peers contribute fresh randomness for every new file connection.
#ifndef FIXTURE
#include <netinet/tcp.h>
#endif
#define WIRE_SIZE 262144
extern void *wire_packet(void);
extern void wire_request(void);
extern void wire_cleanup(void);
static bool wire_read(int fd,u8 *p,size_t len,unsigned gen){
    u64 start=armGetSystemTick();
    while(len && gen==atomic_load(&wifi_generation)){
        ssize_t got=recv(fd,p,len,0);
        if(got<=0 || armTicksToNs(armGetSystemTick()-start)>10000000000ULL)return false;
        p+=got;len-=got;
    }
    return !len;
}
static void wire_session(int fd,unsigned gen,const u8 *base,u8 *keys){
    u8 msg[65]={0},mac[16],nonce[24]={0};
    struct timeval t={.tv_sec=5};
    if(setsockopt(fd,SOL_SOCKET,SO_RCVTIMEO,&t,sizeof t)<0||
       setsockopt(fd,SOL_SOCKET,SO_SNDTIMEO,&t,sizeof t)<0)return;
    if(R_FAILED(csrngInitialize()))return;
    Result rc=csrngGetRandomBytes(msg+1,32);
    csrngExit();
    if(R_FAILED(rc)||!tcp_send_all(fd,msg+1,32)||!wire_read(fd,msg+33,32,gen))return;
    msg[0]='U';hmacSha256CalculateMac(keys,base,32,msg,sizeof msg);
    msg[0]='D';hmacSha256CalculateMac(keys+32,base,32,msg,sizeof msg);
    u8 *data=wire_packet();
    for(u64 seq=0;seq<UINT64_MAX && gen==atomic_load(&wifi_generation);seq++){
        memcpy(nonce,&seq,8);
        u32 size=0,len=0;
        if(!wire_read(fd,(u8*)&size,4,gen)||size<2048||size>WIRE_SIZE||
           !wire_read(fd,data,size,gen)||!wire_read(fd,mac,16,gen)||
           crypto_aead_unlock(data,mac,keys,nonce,(u8*)&size,4,data,size)||
           gen!=atomic_load(&wifi_generation))break;
        memcpy(&len,data+12,4);
        if(len!=size-2048)break;
        wire_request();
        if(gen!=atomic_load(&wifi_generation))break;
        memcpy(&len,data+12,4);
        if(len>WIRE_SIZE-2048)break;
        size=2048+len;
        crypto_aead_lock(data,mac,keys+32,nonce,(u8*)&size,4,data,size);
        if(!tcp_send_all(fd,&size,4)||!tcp_send_all(fd,data,size)||!tcp_send_all(fd,mac,16))break;
    }
}
#ifndef FIXTURE
static void wire_main(void *arg){
    (void)arg;
    while(atomic_load(&g_running)){
        unsigned gen=atomic_load(&wifi_generation);
        if(!gen){s2_sleep_ms(200);continue;}
        int server=open_listen_socket(9094,1);
        if(server<0){s2_sleep_ms(500);continue;}
        while(atomic_load(&g_running)&&gen==atomic_load(&wifi_generation)){
            struct pollfd p={.fd=server,.events=POLLIN};
            int ready=poll(&p,1,250);
            if(!ready)continue;
            if(ready<0||!(p.revents&POLLIN))break;
            int fd=accept(server,NULL,NULL);
            if(fd<0)break;
            int yes=1;setsockopt(fd,IPPROTO_TCP,TCP_NODELAY,&yes,sizeof yes);
            u8 base[32],keys[64];
            mutexLock(&wifi_rx);
            bool active=gen==atomic_load(&wifi_generation);
            if(active)memcpy(base,file_secret,32);
            mutexUnlock(&wifi_rx);
            if(active)wire_session(fd,gen,base,keys);
            crypto_wipe(base,sizeof base);crypto_wipe(keys,sizeof keys);
            wire_cleanup();close(fd);
        }
        close(server);
    }
}
#endif
