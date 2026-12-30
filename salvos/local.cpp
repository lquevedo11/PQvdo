// O pedido de espaço ao usuário. Não ocupa a fila do programa: quem conclui é a resposta do anfitrião.
#include "fruki_local.h"
#include <XAsyncProvider.h>
#include <map>
#include <memory>
#include <mutex>
#include <new>

namespace {
std::mutex trava;
FrukiLocalPerguntar* ao_faltar = nullptr;
void* do_anfitriao = nullptr;
std::map<uint64_t, XAsyncBlock*> pedidos; // só os que ninguém respondeu nem cancelou
uint64_t ultimo = 0;

// Quem tira o pedido do mapa é quem o conclui: resposta e cancelamento podem chegar juntos.
bool concluir(uint64_t pedido, HRESULT hr) noexcept {
    XAsyncBlock* bloco;
    {
        std::lock_guard<std::mutex> g(trava);
        const auto i = pedidos.find(pedido);
        if (i == pedidos.end()) return false;
        bloco = i->second;
        pedidos.erase(i);
    }
    XAsyncComplete(bloco, hr, 0);
    return true;
}

struct Pedido { uint64_t bytes, numero; };

HRESULT comecar(Pedido& p, XAsyncBlock* bloco) try {
    FrukiLocalPerguntar* perguntar;
    void* contexto;
    const uint64_t bytes = p.bytes;
    uint64_t numero;
    {
        std::lock_guard<std::mutex> g(trava);
        if (!ao_faltar) return E_ABORT;
        perguntar = ao_faltar;
        contexto = do_anfitriao;
        numero = p.numero = ++ultimo;
        pedidos.emplace(numero, bloco);
    }
    perguntar(numero, bytes, contexto); // `p` pode acabar aqui dentro
    return S_OK;
} catch (const std::bad_alloc&) {
    return E_OUTOFMEMORY;
}

HRESULT CALLBACK provedor(XAsyncOp op, const XAsyncProviderData* d) {
    auto* p = static_cast<Pedido*>(d->context);
    if (op == XAsyncOp::Begin) return comecar(*p, d->async);
    if (op == XAsyncOp::Cancel) concluir(p->numero, E_ABORT);
    if (op == XAsyncOp::Cleanup) delete p;
    return S_OK;
}

const void* identidade() { return reinterpret_cast<const void*>(XPersistentLocalStoragePromptUserForSpaceAsync); }
} // namespace

void fruki_local_ao_faltar(FrukiLocalPerguntar* perguntar, void* contexto) noexcept {
    std::lock_guard<std::mutex> g(trava);
    ao_faltar = perguntar;
    do_anfitriao = contexto;
}

bool fruki_local_respondeu(uint64_t pedido, bool tentou) noexcept { return concluir(pedido, tentou ? S_OK : E_ABORT); }

HRESULT XPersistentLocalStoragePromptUserForSpaceAsync(uint64_t requestedBytes, XAsyncBlock* asyncBlock) noexcept {
    if (!asyncBlock) return E_INVALIDARG;
    std::unique_ptr<Pedido> p(new (std::nothrow) Pedido{requestedBytes, 0});
    if (!p) return E_OUTOFMEMORY;
    const HRESULT hr = XAsyncBegin(asyncBlock, p.get(), identidade(), "XPersistentLocalStoragePromptUserForSpaceAsync", provedor);
    if (SUCCEEDED(hr)) p.release(); // daqui em diante é o Cleanup que o solta
    return hr;
}

HRESULT XPersistentLocalStoragePromptUserForSpaceResult(XAsyncBlock* asyncBlock) noexcept {
    return asyncBlock ? XAsyncGetResult(asyncBlock, identidade(), 0, nullptr, nullptr) : E_INVALIDARG;
}
