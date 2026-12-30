#include "fruki_local.h"
#include <cstdio>
#include <cstring>
#include <string>
#include <cstdint>
#define OK(e) do { HRESULT h=(e); if(h!=S_OK){std::printf("FAIL line=%d hr=%08x\n",__LINE__,unsigned(h));return 1;} } while(0)
#define CHECK(e) do {if(!(e)){std::printf("FAIL line=%d\n",__LINE__);return 1;}}while(0)
int main(int argc,char** argv){
 if(argc!=2)return 2;
 CHECK(fruki_local_configurar(argv[1],1,2)==E_INVALIDARG);
 std::puts("PASS invalid declared size refused");
 OK(fruki_local_configurar(argv[1],10,20));
 size_t n=0,used=0; char path[4096]{};
 OK(XPersistentLocalStorageGetPathSize(&n)); CHECK(n<=sizeof path && n==std::strlen(argv[1])+1);
 OK(XPersistentLocalStorageGetPath(n,path,&used));CHECK(used==n && std::strcmp(path,argv[1])==0);
 XPersistentLocalStorageSpaceInfo a{},b{};
 OK(XPersistentLocalStorageGetSpaceInfo(&a)); CHECK(a.usedBytes==0 && a.totalBytes==20971520);
 const std::string file=std::string(path)+"/fixture-data.bin";
 FILE* f=std::fopen(file.c_str(),"wb"); CHECK(f);
 const unsigned char payload[16]={1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16};
 const auto bytes=std::fwrite(payload,1,sizeof payload,f);const auto closed=std::fclose(f);
 CHECK(bytes==sizeof payload && closed==0);
 OK(XPersistentLocalStorageGetSpaceInfo(&b));
 CHECK(b.usedBytes==sizeof payload && b.totalBytes==a.totalBytes && b.totalFreeBytes==a.totalFreeBytes-sizeof payload);
 std::printf("PASS local path; used=%llu total=%llu free=%llu\n",(unsigned long long)b.usedBytes,(unsigned long long)b.totalBytes,(unsigned long long)b.totalFreeBytes);
 // No prompt callback configured: no interaction or physical disk reservation.
 XAsyncBlock async{}; OK(XPersistentLocalStoragePromptUserForSpaceAsync(64,&async));
 CHECK(XAsyncGetStatus(&async,true)==E_ABORT);
 CHECK(XPersistentLocalStoragePromptUserForSpaceResult(&async)==E_ABORT);
 std::puts("PASS no host prompt: declined");
 std::puts("FRUKI_PLS_HOST_LEVE_OK");
 return 0;
}
