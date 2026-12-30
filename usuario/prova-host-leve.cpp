#include "fruki_base.h"
#include "fruki_usuario.h"
#include "fruki_salvos.h"
#include <atomic>
#include <cstdio>
#include <cstring>
#define CHECK(e) do { if (!(e)) { std::printf("FAIL line=%d\n",__LINE__); return 1; } } while(0)
#define OK(e) do { HRESULT hr=(e); if (hr!=S_OK) { std::printf("FAIL line=%d hr=%08x\n",__LINE__,unsigned(hr)); return 1; } } while(0)
static std::atomic<int> abertas{0};
static void CALLBACK alcas(XSystemHandle, XSystemHandleType, XSystemHandleCallbackReason r, void*) { abertas += r==Created?1:-1; }
static bool CALLBACK conta(const XGameSaveContainerInfo*, void* p) { ++*static_cast<unsigned*>(p); return true; }
int main(int argc,char** argv) {
    if(argc!=2) return 2;
    OK(XGameRuntimeInitialize());
    OK(XSystemHandleTrack(alcas,nullptr));
    fruki_salvos_observar(fruki_base_alca,fruki_base_erro);
    OK(fruki_salvos_configurar(argv[1],fruki_usuario_numero,nullptr));
    XTaskQueueHandle q{};
    OK(XTaskQueueCreate(XTaskQueueDispatchMode::ThreadPool,XTaskQueueDispatchMode::ThreadPool,&q));
    const char* scid="00000000-0000-0000-0000-0000F12C1234";
    constexpr uint64_t perfis[]={101,102,101};
    for(unsigned i=0;i<3;++i) {
        OK(fruki_usuario_entrar(perfis[i],i==1?"Fixture B":"Fixture A"));
        XAsyncBlock a{}; a.queue=q;
        OK(XUserAddAsync(XUserAddOptions::AddDefaultUserSilently,&a));
        OK(XAsyncGetStatus(&a,true));
        XUserHandle u{}; OK(XUserAddResult(&a,&u));
        CHECK(u && fruki_usuario_numero(u,nullptr)==perfis[i]);
        uint64_t xid=7; CHECK(XUserGetId(u,&xid)==E_GAMEUSER_RESOLVE_USER_ISSUE_REQUIRED && xid==0);
        bool allow=true; XUserPrivilegeDenyReason reason{};
        OK(XUserCheckPrivilege(u,XUserPrivilegeOptions::None,XUserPrivilege::Multiplayer,&allow,&reason));
        CHECK(!allow && reason==XUserPrivilegeDenyReason::Unknown);
        CHECK(!XGameRuntimeIsFeatureAvailable(XGameRuntimeFeature::XUser));
        XGameSaveProviderHandle p{};
        OK(XGameSaveInitializeProvider(u,scid,false,&p));
        unsigned n=0; OK(XGameSaveEnumerateContainerInfo(p,&n,conta));
        CHECK(n==(i==2?1u:0u));
        if(i!=1) {
            XGameSaveContainerHandle c{};
            OK(XGameSaveCreateContainer(p,"FrukiFixture",&c));
            if(i==0) {
                XGameSaveUpdateHandle up{}; OK(XGameSaveCreateUpdate(c,"Fruki",&up));
                const uint8_t bytes[]={7,8,9};
                OK(XGameSaveSubmitBlobWrite(up,"dado",bytes,sizeof bytes)); OK(XGameSaveSubmitUpdate(up)); XGameSaveCloseUpdate(up);
            } else {
                alignas(XGameSaveBlob) uint8_t mem[256]{}; auto* b=reinterpret_cast<XGameSaveBlob*>(mem);
                const char* names[]={"dado"}; uint32_t count=1;
                OK(XGameSaveReadBlobData(c,names,&count,sizeof mem,b));
                const uint8_t expected[]={7,8,9};
                CHECK(count==1 && b[0].info.size==sizeof expected && std::memcmp(b[0].data,expected,sizeof expected)==0);
            }
            XGameSaveCloseContainer(c);
        }
        XGameSaveCloseProvider(p); fruki_usuario_sair(); XUserCloseHandle(u);
    }
    CHECK(abertas==0); OK(XTaskQueueTerminate(q,true,nullptr,nullptr)); XTaskQueueCloseHandle(q);
    OK(XSystemHandleTrack(nullptr,nullptr)); XGameRuntimeUninitialize();
    std::puts("FRUKI_PERFIS_LOCAIS_OK; sem XUID/privilegios, dois perfis isolados, 3 bytes recuperados, zero alcas");
}
