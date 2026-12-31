#include <CommonCrypto/CommonHMAC.h>
#include <stdbool.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>
typedef uint8_t u8;
typedef uint32_t u32;
typedef uint64_t u64;
typedef int Result;
static u8 orbit_key[32];
#define csrngInitialize() 0
#define csrngExit() ((void)0)
#define csrngGetRandomBytes(p,n) (arc4random_buf(p,n),0)
#define R_FAILED(x) ((x)!=0)
#define armGetSystemTick() 0
#define armTicksToNs(x) (x)
#define hmacSha256CalculateMac(o,k,l,p,n) CCHmac(kCCHmacAlgSHA256,k,l,p,n,o)
static bool tcp_send_all(int fd,const void *p,size_t n){
    return write(fd,p,n)==(ssize_t)n;
}
#define FIXTURE 1
#include "fixture-wifi.h"
int main(int argc,char **argv){
    memset(orbit_key,7,32);
    if(!wifi_auth(0))return 2;
    u8 b[200000],out[20];
    u32 n=0;
    if(recv(0,&n,4,MSG_WAITALL)!=4 || n>sizeof b || recv(0,b,n,MSG_WAITALL)!=n)return 3;
    if(argc>1)wifi_key[0]^=1;
    if(!wifi_send_locked(0,b,n))return 4;
    if(argc>1)return 0;
    u32 audio[]={0x53573241,8,0x00010002,0x00030004};
    if(!wifi_send_locked(0,audio,sizeof audio))return 5;
    for(int i=0;i<3;i++){
        if(recv(0,input_record,36,MSG_WAITALL)!=36||!wifi_decode(out))return 6;
        if(i==0 && (memcmp(out,"ORP1",4)||out[4]!=1||out[16]!=100))return 7;
        if(i==1 && (memcmp(out,"ORT1",4)||out[4]!=1||out[10]!=128||out[11]!=2||out[12]!=104||out[13]!=1))return 8;
        if(i==2 && (memcmp(out,"ORT1",4)||out[4]!=0))return 9;
    }
    return 0;
}
