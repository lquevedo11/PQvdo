#include "fruki_salvos.h"
#include <cstdio>
#include <cstring>
#include <cstdint>
static XUserHandle teste = reinterpret_cast<XUserHandle>(uintptr_t(0x1000));
static uint64_t quem(XUserHandle u, void*) { return u == teste ? 1 : 0; }
#define OK(e) do { HRESULT h = (e); if (h != S_OK) { std::printf("FAIL line=%d hr=%08x\n", __LINE__, unsigned(h)); return 1; } } while(0)
#define CHECK(e) do { if (!(e)) { std::printf("FAIL line=%d\n", __LINE__); return 1; } } while(0)
int main(int argc, char** argv) {
  if (argc != 2) return 2;
  OK(fruki_salvos_configurar(argv[1], quem, nullptr));
  XGameSaveProviderHandle p{};
  XGameSaveContainerHandle c{};
  XGameSaveUpdateHandle u{};
  OK(XGameSaveInitializeProvider(teste,"00000000-0000-0000-0000-0000F12C1234",false,&p));
  OK(XGameSaveCreateContainer(p,"FrukiHostSmoke",&c));
  OK(XGameSaveCreateUpdate(c,"Host smoke",&u));
  const uint8_t first[]={1,3,5,7,9,11,13,15};
  OK(XGameSaveSubmitBlobWrite(u,"fixture",first,sizeof first));
  OK(XGameSaveSubmitUpdate(u));
  XGameSaveCloseUpdate(u);
  alignas(XGameSaveBlob) uint8_t mem[512]{};
  auto* b=reinterpret_cast<XGameSaveBlob*>(mem);
  const char* names[]={"fixture"};
  uint32_t n=1;
  OK(XGameSaveReadBlobData(c,names,&n,sizeof mem,b));
  CHECK(n==1 && b[0].info.size==sizeof first && std::memcmp(b[0].data,first,sizeof first)==0);
  std::puts("PASS synchronous local save and read");
  XTaskQueueHandle queue{};
  OK(XTaskQueueCreate(XTaskQueueDispatchMode::ThreadPool,XTaskQueueDispatchMode::ThreadPool,&queue));
  OK(XGameSaveCreateUpdate(c,"Host smoke async",&u));
  const uint8_t second[]={2,4,6,8,10,12,14,16};
  OK(XGameSaveSubmitBlobWrite(u,"fixture",second,sizeof second));
  XAsyncBlock a{}; a.queue=queue;
  OK(XGameSaveSubmitUpdateAsync(u,&a));
  OK(XAsyncGetStatus(&a,true));
  OK(XGameSaveSubmitUpdateResult(&a));
  XGameSaveCloseUpdate(u);
  a={};a.queue=queue;
  OK(XGameSaveReadBlobDataAsync(c,names,1,&a));
  OK(XAsyncGetStatus(&a,true));
  size_t required=0;OK(XAsyncGetResultSize(&a,&required));
  CHECK(required<=sizeof mem);
  n=0;std::memset(mem,0,sizeof mem);
  OK(XGameSaveReadBlobDataResult(&a,sizeof mem,b,&n));
  CHECK(n==1 && b[0].info.size==sizeof second && std::memcmp(b[0].data,second,sizeof second)==0);
  std::puts("PASS asynchronous local update and read");
  XGameSaveCloseContainer(c);XGameSaveCloseProvider(p);
  OK(XTaskQueueTerminate(queue,true,nullptr,nullptr));XTaskQueueCloseHandle(queue);
  std::puts("FRUKI_SALVOS_HOST_LEVE_OK");
  return 0;
}
