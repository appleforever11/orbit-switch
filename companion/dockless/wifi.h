#include "monocypher.h"
#include <switch/crypto/hmac.h>
#include <switch/services/csrng.h>
// One paired socket. Each direction uses a separate session key and counter.
static u8 file_secret[32];
static u8 input_key[32], input_record[36];
static u64 input_seq;
static size_t input_used;

static u8 wifi_key[32], wifi_buf[65536+20];
static u64 wifi_seq;
static bool wifi_auth(int fd) {
    struct timeval t={.tv_sec=2};
    if(setsockopt(fd,SOL_SOCKET,SO_RCVTIMEO,&t,sizeof t)<0) return false;
    u8 msg[69]="OWF6C", reply[64], proof[32];
    if(R_FAILED(csrngInitialize())) return false;
    Result rc=csrngGetRandomBytes(msg+5,32);
    csrngExit();
    if(R_FAILED(rc)||!tcp_send_all(fd,msg,37)) return false;
    u64 start=armGetSystemTick();
    for(size_t i=0;i<64;){
        ssize_t n=recv(fd,reply+i,64-i,0);
        if(n<=0 || armTicksToNs(armGetSystemTick()-start)>3000000000ULL) return false;
        i+=n;
    }
    memcpy(msg+37,reply,32);
    hmacSha256CalculateMac(proof,orbit_key,32,msg,sizeof msg);
    if(crypto_verify32(proof,reply+32)) return false;
    msg[4]='V';
    hmacSha256CalculateMac(wifi_key,orbit_key,32,msg,sizeof msg);
    msg[4]='I';
    hmacSha256CalculateMac(input_key,orbit_key,32,msg,sizeof msg);
    msg[4]='F';
    hmacSha256CalculateMac(file_secret,orbit_key,32,msg,sizeof msg);
    input_seq=wifi_seq=input_used=0;
    return true;
}
static bool wifi_send_locked(int fd,const void *data,size_t len){
    const u8 *p=data;
    while(len){
        u32 n=len>65536?65536:(u32)len;
        u8 nonce[24]={0};
        memcpy(nonce,&wifi_seq,8);
        if(++wifi_seq==0) return false;
        memcpy(wifi_buf,&n,4);
        crypto_aead_lock(wifi_buf+4,wifi_buf+4+n,wifi_key,nonce,wifi_buf,4,p,n);
        if(!tcp_send_all(fd,wifi_buf,20+n)) return false;
        p+=n;
        len-=n;
    }
    return true;
}
static bool wifi_decode(u8 report[20]){
    u8 nonce[24]={0};
    memcpy(nonce,&input_seq,8);
    if(input_seq==UINT64_MAX || crypto_aead_unlock(report,input_record+20,input_key,nonce,NULL,0,input_record,20))return false;
    ++input_seq;
    u32 magic;memcpy(&magic,report,4);
    if(magic==0x3150524fU){
        u32 ms;memcpy(&ms,report+16,4);
        return ms<=1000;
    }
    return magic==0x3154524fU || (magic==0x3351524fU && report[4]<3);
}
#ifndef FIXTURE
extern void orbit_report(const void *);
extern void orbit_tick(bool);
static Mutex wifi_tx, wifi_rx;
static int wifi_fd=-1;
static atomic_uint wifi_generation=0;
static unsigned next_wifi=0;
static void wifi_begin(int fd){
    mutexLock(&wifi_rx);mutexLock(&wifi_tx);
    wifi_fd=fd;
    if(++next_wifi==0)++next_wifi;
    atomic_store(&wifi_generation,next_wifi);
    mutexUnlock(&wifi_tx);mutexUnlock(&wifi_rx);
}
static void wifi_end(void){
    atomic_store(&wifi_generation,0);
    mutexLock(&wifi_rx);mutexLock(&wifi_tx);
    crypto_wipe(file_secret,32);
    wifi_fd=-1;
    mutexUnlock(&wifi_tx);mutexUnlock(&wifi_rx);
}
static bool wifi_emit(int fd,const void *bytes,size_t n){
    if(wifi_fd<0 || wifi_fd!=fd)return false;
    if(wifi_send_locked(fd,bytes,n))return true;
    shutdown(fd,SHUT_RDWR);
    return false;
}
static bool wifi_send(int fd,const void*bytes,size_t n){
    mutexLock(&wifi_tx);
    bool ok=wifi_emit(fd,bytes,n);
    mutexUnlock(&wifi_tx);
    return ok;
}
static bool wifi_audio(u32 gen,const void *bytes,size_t n){
    mutexLock(&wifi_tx);
    bool ok=gen==atomic_load(&wifi_generation)&&wifi_emit(wifi_fd,bytes,n);
    mutexUnlock(&wifi_tx);
    return ok;
}
// Same thread as the USB controller; never allow simultaneous HID owners.
static bool wifi_poll(void){
    static unsigned previous;
    mutexLock(&wifi_rx);
    unsigned current=atomic_load(&wifi_generation);
    if(current!=previous){orbit_tick(false);previous=current;}
    bool ok=wifi_fd>=0 && current;
    for(unsigned i=0;ok && i<8;++i){
        ssize_t n=recv(wifi_fd,input_record+input_used,sizeof(input_record)-input_used,MSG_DONTWAIT);
        if(n<0 && (errno==EAGAIN||errno==EWOULDBLOCK||errno==EINTR))break;
        if(n<=0){ok=false;break;}
        input_used+=(size_t)n;
        if(input_used==sizeof(input_record)){
            u8 report[20];input_used=0;
            if(!wifi_decode(report)){ok=false;shutdown(wifi_fd,SHUT_RDWR);break;}
            if(!memcmp(report,"ORQ3",4)){
                const unsigned preset=report[4];
                atomic_store(&g_mjpeg_720p,preset!=2);
                s2_wifi_reset_stepdown();
                s2_set_bitrate_mbps_transient(preset==0?5u:(preset==1?10u:16u));
            }else orbit_report(report);
        }
    }
    mutexUnlock(&wifi_rx);
    return ok;
}
#endif
