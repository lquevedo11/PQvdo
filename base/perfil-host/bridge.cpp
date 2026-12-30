// Fruki host-only boundary. No console ABI, DLL, account or privilege.
#include "fruki_base.h"
#include "fruki_usuario.h"
#include "fruki_salvos.h"
#include <memory>
#include <new>

namespace {
struct Perfil {
    XTaskQueueHandle fila = nullptr;
    XUserHandle usuario = nullptr;
    XGameSaveProviderHandle provedor = nullptr;
    bool entrou = false;
    bool observando = false;
    ~Perfil() {
        if (provedor) XGameSaveCloseProvider(provedor);
        if (usuario) XUserCloseHandle(usuario);
        if (entrou) fruki_usuario_sair();
        if (fila) XTaskQueueCloseHandle(fila);
        if (observando) fruki_salvos_observar(nullptr, nullptr);
    }
};
// For Fruki's own local data only. This is an application namespace,
// not any game's SCID or an entitlement identifier.
constexpr char escopo[] = "9c4d552e-8027-4fa4-a381-d07872e2cf29";
}
extern "C" int32_t fruki_host_perfil_open(uint64_t numero, const char* nome, const char* raiz, void** saida) noexcept {
    if (!saida) return E_INVALIDARG;
    *saida = nullptr;
    if (!numero || !nome || !raiz || !XGameRuntimeIsFeatureAvailable(XGameRuntimeFeature::XSystem))
        return E_INVALIDARG;
    std::unique_ptr<Perfil> p(new (std::nothrow) Perfil);
    if (!p) return E_OUTOFMEMORY;
    HRESULT hr = fruki_usuario_entrar(numero, nome);
    if (FAILED(hr)) return hr;
    p->entrou = true;
    fruki_salvos_observar(fruki_base_alca, fruki_base_erro);
    p->observando = true;
    if (FAILED(hr = fruki_salvos_configurar(raiz, fruki_usuario_numero, nullptr))) return hr;
    if (FAILED(hr = XTaskQueueCreate(XTaskQueueDispatchMode::ThreadPool, XTaskQueueDispatchMode::ThreadPool, &p->fila))) return hr;
    XAsyncBlock a{}; a.queue = p->fila;
    if (FAILED(hr = XUserAddAsync(XUserAddOptions::AddDefaultUserSilently, &a))) return hr;
    if (FAILED(hr = XAsyncGetStatus(&a, true))) return hr;
    if (FAILED(hr = XUserAddResult(&a, &p->usuario))) return hr;
    if (fruki_usuario_numero(p->usuario, nullptr) != numero) return E_FAIL;
    if (FAILED(hr = XGameSaveInitializeProvider(p->usuario, escopo, false, &p->provedor))) return hr;
    *saida = p.release();
    return S_OK;
}
extern "C" int32_t fruki_host_perfil_quota(void* contexto, int64_t* bytes) noexcept {
    if (!contexto || !bytes) return E_INVALIDARG;
    *bytes = 0;
    return XGameSaveGetRemainingQuota(static_cast<Perfil*>(contexto)->provedor, bytes);
}
extern "C" void fruki_host_perfil_close(void* contexto) noexcept {
    delete static_cast<Perfil*>(contexto);
}
