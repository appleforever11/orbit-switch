// Only a paired client can elicit a response. No identifying beacon or
// configuration is broadcast. Discovery carries no input or file commands.
static int discovery_fd=-1;
static void discovery_poll(void){
    static u64 next;
    const u64 now=armGetSystemTick();
    if(now<next)return;
    next=now+armGetSystemTickFreq()/6;
    if(discovery_fd<0){
        int fd=socket(AF_INET,SOCK_DGRAM,0);
        if(fd<0)return;
        struct sockaddr_in addr={0};
        addr.sin_family=AF_INET;addr.sin_port=htons(9093);
        if(bind(fd,(struct sockaddr*)&addr,sizeof(addr))<0){close(fd);next=now+armGetSystemTickFreq()*3;return;}
        discovery_fd=fd;
    }
    u8 packet[53],mac[32];
    struct sockaddr_in peer={0};socklen_t size=sizeof peer;
    ssize_t len=recvfrom(discovery_fd,packet,sizeof(packet),MSG_DONTWAIT,(struct sockaddr*)&peer,&size);
    if(len<0){
        if(errno!=EWOULDBLOCK&&errno!=EAGAIN&&errno!=EINTR){close(discovery_fd);discovery_fd=-1;}
        return;
    }
    if(len!=52 || memcmp(packet,"ORQ3",4))return;
    hmacSha256CalculateMac(mac,orbit_key,32,packet,20);
    if(crypto_verify32(mac,packet+20))return;
    memcpy(packet,"ORA3",4);
    hmacSha256CalculateMac(packet+20,orbit_key,32,packet,20);
    (void)sendto(discovery_fd,packet,52,MSG_DONTWAIT,(struct sockaddr*)&peer,size);
}
