// As cinco operações assíncronas: a versão síncrona, chamada na porta de trabalho da fila do programa.
// Cancelar não interrompe: uma gravação já pedida termina, e o resultado diz o que houve.
#include "fruki_salvos.h"
#include <XAsyncProvider.h>
#include <memory>
#include <new>
#include <string.h>
#include <string>
#include <vector>

namespace {
struct Pedido {
    virtual ~Pedido() = default;
    virtual HRESULT fazer(size_t& bytes) = 0;
    virtual void entregar(void*) {}
};

HRESULT CALLBACK provedor(XAsyncOp op, const XAsyncProviderData* d) {
    auto* p = static_cast<Pedido*>(d->context);
    switch (op) {
    case XAsyncOp::Begin:
        return XAsyncSchedule(d->async, 0);
    case XAsyncOp::DoWork: {
        size_t bytes = 0;
        HRESULT hr;
        try { hr = p->fazer(bytes); } catch (const std::bad_alloc&) { hr = E_OUTOFMEMORY; }
        XAsyncComplete(d->async, hr, SUCCEEDED(hr) ? bytes : 0);
        return E_PENDING; // já concluída: com S_OK a biblioteca concluiria de novo, com o resultado talvez já entregue
    }
    case XAsyncOp::GetResult:
        p->entregar(d->buffer);
        break;
    case XAsyncOp::Cleanup:
        delete p;
        break;
    case XAsyncOp::Cancel:
        break;
    }
    return S_OK;
}

template <class T, class... A>
HRESULT comecar(XAsyncBlock* async, const void* de, const char* nome, A... a) noexcept {
    if (!async) return E_INVALIDARG;
    try {
        std::unique_ptr<Pedido> p(new T(a...));
        HRESULT hr = XAsyncBegin(async, p.get(), de, nome, provedor);
        if (SUCCEEDED(hr)) p.release(); // daqui em diante é o Cleanup que o solta
        return hr;
    } catch (const std::bad_alloc&) {
        return E_OUTOFMEMORY;
    }
}
#define COMECAR(T, funcao, ...) comecar<T>(async, reinterpret_cast<const void*>(funcao), #funcao, __VA_ARGS__)

struct Iniciar : Pedido {
    XUserHandle usuario; std::string scid; bool sod; XGameSaveProviderHandle alca = nullptr;
    Iniciar(XUserHandle u, const char* s, bool d) : usuario(u), scid(s), sod(d) {}
    ~Iniciar() override { if (alca) XGameSaveCloseProvider(alca); } // ninguém veio buscar
    HRESULT fazer(size_t& n) override { n = sizeof(alca); return XGameSaveInitializeProvider(usuario, scid.c_str(), sod, &alca); }
    void entregar(void* b) override { memcpy(b, &alca, sizeof(alca)); alca = nullptr; }
};

struct Cota : Pedido {
    XGameSaveProviderHandle alca; int64_t resta = 0;
    explicit Cota(XGameSaveProviderHandle p) : alca(p) {}
    HRESULT fazer(size_t& n) override { n = sizeof(resta); return XGameSaveGetRemainingQuota(alca, &resta); }
    void entregar(void* b) override { memcpy(b, &resta, sizeof(resta)); }
};

struct Apagar : Pedido {
    XGameSaveProviderHandle alca; std::string nome;
    Apagar(XGameSaveProviderHandle p, const char* n) : alca(p), nome(n) {}
    HRESULT fazer(size_t&) override { return XGameSaveDeleteContainer(alca, nome.c_str()); }
};

struct Enviar : Pedido {
    XGameSaveUpdateHandle alca;
    explicit Enviar(XGameSaveUpdateHandle u) : alca(u) {}
    HRESULT fazer(size_t&) override { return XGameSaveSubmitUpdate(alca); }
};

struct Ler : Pedido {
    XGameSaveContainerHandle alca; bool todos; std::vector<std::string> nomes;
    uint32_t quantos = 0; size_t bytes = 0; std::vector<XGameSaveBlob> lido; // vector de XGameSaveBlob pelo alinhamento
    Ler(XGameSaveContainerHandle c, const char** n, uint32_t q) : alca(c), todos(!n) { if (n) nomes.assign(n, n + q); }
    HRESULT fazer(size_t& n) override {
        std::vector<const char*> ps;
        for (auto& s : nomes) ps.push_back(s.c_str());
        // Outra gravação pode mudar o tamanho entre a pergunta e a leitura.
        const char* nada = nullptr;
        const char** lista = todos ? nullptr : ps.empty() ? &nada : ps.data();
        HRESULT hr;
        do {
            quantos = static_cast<uint32_t>(ps.size());
            hr = fruki_salvos_tamanho(alca, lista, &quantos, &bytes);
            if (FAILED(hr)) return hr;
            lido.resize(bytes / sizeof(XGameSaveBlob) + 1);
            quantos = static_cast<uint32_t>(ps.size());
            hr = XGameSaveReadBlobData(alca, lista, &quantos, bytes, lido.data());
        } while (hr == E_GS_PROVIDED_BUFFER_TOO_SMALL);
        n = bytes;
        return hr;
    }
    void entregar(void* b) override {
        memcpy(b, lido.data(), bytes);
        auto* saida = static_cast<XGameSaveBlob*>(b);
        const char* base = reinterpret_cast<const char*>(lido.data());
        for (uint32_t i = 0; i < quantos; i++) {
            saida[i].info.name = static_cast<char*>(b) + (lido[i].info.name - base);
            saida[i].data = static_cast<uint8_t*>(b) + (reinterpret_cast<const char*>(lido[i].data) - base);
        }
    }
};
} // namespace

HRESULT XGameSaveInitializeProviderAsync(XUserHandle u, const char* scid, bool sod, XAsyncBlock* async) noexcept {
    return scid ? COMECAR(Iniciar, XGameSaveInitializeProviderAsync, u, scid, sod) : E_INVALIDARG;
}
HRESULT XGameSaveInitializeProviderResult(XAsyncBlock* async, XGameSaveProviderHandle* p) noexcept {
    if (!async || !p) return E_INVALIDARG;
    *p = nullptr;
    return XAsyncGetResult(async, reinterpret_cast<const void*>(XGameSaveInitializeProviderAsync), sizeof(*p), p, nullptr);
}
HRESULT XGameSaveGetRemainingQuotaAsync(XGameSaveProviderHandle p, XAsyncBlock* async) noexcept {
    return COMECAR(Cota, XGameSaveGetRemainingQuotaAsync, p);
}
HRESULT XGameSaveGetRemainingQuotaResult(XAsyncBlock* async, int64_t* resta) noexcept {
    if (!async || !resta) return E_INVALIDARG;
    return XAsyncGetResult(async, reinterpret_cast<const void*>(XGameSaveGetRemainingQuotaAsync), sizeof(*resta), resta, nullptr);
}
HRESULT XGameSaveDeleteContainerAsync(XGameSaveProviderHandle p, const char* nome, XAsyncBlock* async) noexcept {
    return nome ? COMECAR(Apagar, XGameSaveDeleteContainerAsync, p, nome) : E_INVALIDARG;
}
HRESULT XGameSaveDeleteContainerResult(XAsyncBlock* async) noexcept {
    return async ? XAsyncGetResult(async, reinterpret_cast<const void*>(XGameSaveDeleteContainerAsync), 0, nullptr, nullptr) : E_INVALIDARG;
}
HRESULT XGameSaveSubmitUpdateAsync(XGameSaveUpdateHandle u, XAsyncBlock* async) noexcept {
    return COMECAR(Enviar, XGameSaveSubmitUpdateAsync, u);
}
HRESULT XGameSaveSubmitUpdateResult(XAsyncBlock* async) noexcept {
    return async ? XAsyncGetResult(async, reinterpret_cast<const void*>(XGameSaveSubmitUpdateAsync), 0, nullptr, nullptr) : E_INVALIDARG;
}
HRESULT XGameSaveReadBlobDataAsync(XGameSaveContainerHandle c, const char** nomes, uint32_t n, XAsyncBlock* async) noexcept {
    for (uint32_t i = 0; nomes && i < n; i++) if (!nomes[i]) return E_INVALIDARG;
    return COMECAR(Ler, XGameSaveReadBlobDataAsync, c, nomes, n);
}
HRESULT XGameSaveReadBlobDataResult(XAsyncBlock* async, size_t tamanho, XGameSaveBlob* saida, uint32_t* quantos) noexcept {
    if (!async || !quantos) return E_INVALIDARG;
    size_t usados = 0;
    HRESULT hr = XAsyncGetResult(async, reinterpret_cast<const void*>(XGameSaveReadBlobDataAsync), tamanho, saida, &usados);
    if (hr == E_NOT_SUFFICIENT_BUFFER) return E_GS_PROVIDED_BUFFER_TOO_SMALL;
    if (FAILED(hr)) return hr;
    // O primeiro nome vem logo depois da tabela, e por isso diz o tamanho dela.
    *quantos = usados ? static_cast<uint32_t>((reinterpret_cast<const XGameSaveBlob*>(saida[0].info.name) - saida)) : 0;
    return S_OK;
}
