#include "fruki_ui.h"
#include "../base/fruki_base.h"
#include <XAsyncProvider.h>
#include <map>
#include <memory>
#include <mutex>
#include <new>
#include <string.h>
#include <string>
#include <utility>

namespace {
using Botao = XGameUiMessageDialogButton;

struct Texto { // nulo continua nulo
    bool ha;
    std::string s;
    Texto(const char* t = nullptr) : ha(t), s(t ? t : "") {}
    const char* ver() const { return ha ? s.c_str() : nullptr; }
};

struct Pedido {
    enum Tipo { Mensagem, Erro, Entrada } tipo;
    XGameUiUiCallbacks telas;
    Texto titulo{}, corpo{}, extra[3]{}; // extra: os botões, ou o texto inicial em extra[0]
    Botao padrao{}, cancelar{};
    HRESULT erro{};
    XGameUiTextEntryInputScope escopo{};
    uint32_t maximo{};

    XGameUiCallbackHandle alca{};
    XAsyncBlock* bloco{};
    struct Fila { // uma referência nossa: a tela pode usá-la enquanto o pedido durar
        XTaskQueueHandle h = nullptr;
        ~Fila() { if (h) XTaskQueueCloseHandle(h); }
    } fila{};
    // a resposta
    Botao botao{};
    std::string texto{};
};
using Ref = std::shared_ptr<Pedido>;

std::mutex trava; // nunca presa ao chamar uma tela ou o XAsync
XGameUiUiCallbacks do_anfitriao{}, do_programa{};
bool prefere_anfitriao = false;
std::map<XGameUiCallbackHandle, Ref> abertos; // só os que ninguém respondeu nem cancelou
uintptr_t ultimo = 0;

// Quem tira o pedido do mapa é quem o conclui: resposta e cancelamento podem chegar juntos.
Ref tirar(XGameUiCallbackHandle alca) {
    std::lock_guard<std::mutex> g(trava);
    const auto i = abertos.find(alca);
    if (i == abertos.end()) return nullptr;
    Ref p = i->second;
    abertos.erase(i);
    return p;
}

bool falhar(XGameUiCallbackHandle alca, HRESULT hr) {
    const Ref p = tirar(alca);
    if (p) XAsyncComplete(p->bloco, hr, 0);
    return p != nullptr;
}

// `guardar` põe a resposta no pedido; se a recusar, ele continua aberto.
template <class F> HRESULT responder(XGameUiCallbackHandle alca, Pedido::Tipo tipo, size_t bytes, F guardar) try {
    Ref p;
    {
        std::lock_guard<std::mutex> g(trava);
        const auto i = abertos.find(alca);
        if (i != abertos.end() && i->second->tipo == tipo) {
            if (!guardar(*i->second)) return E_INVALIDARG;
            p = i->second;
            abertos.erase(i);
        }
    }
    if (!p) {
        fruki_base_erro(E_GAMERUNTIME_INVALID_HANDLE, "XGameUi: resposta a uma tela que já acabou, ou que é de outro tipo");
        return E_GAMERUNTIME_INVALID_HANDLE;
    }
    XAsyncComplete(p->bloco, S_OK, bytes);
    return S_OK;
} catch (const std::bad_alloc&) {
    return E_OUTOFMEMORY;
}

void mostrar(const Pedido& p) {
    const auto& t = p.telas;
    if (p.tipo == Pedido::Mensagem) t.showMessageDialogCallback(p.alca, p.fila.h, p.titulo.ver(), p.corpo.ver(), p.extra[0].ver(), p.extra[1].ver(), p.extra[2].ver(), p.padrao, p.cancelar, t.context);
    if (p.tipo == Pedido::Erro) t.showErrorDialogCallback(p.alca, p.fila.h, p.erro, p.corpo.ver(), t.context);
    if (p.tipo == Pedido::Entrada) t.showTextEntryCallback(p.alca, p.fila.h, p.titulo.ver(), p.corpo.ver(), p.extra[0].ver(), p.escopo, p.maximo, t.context);
}

HRESULT comecar(const Ref& p, XAsyncBlock* bloco) try {
    XGameUiCallbackHandle alca;
    p->bloco = bloco;
    {
        std::lock_guard<std::mutex> g(trava);
        alca = p->alca = reinterpret_cast<XGameUiCallbackHandle>(++ultimo);
        abertos.emplace(alca, p);
    }
    const HRESULT hr = XAsyncSchedule(bloco, 0);
    if (FAILED(hr)) falhar(alca, hr);
    return S_OK;
} catch (const std::bad_alloc&) {
    return E_OUTOFMEMORY;
}

HRESULT CALLBACK provedor(XAsyncOp op, const XAsyncProviderData* d) {
    auto* const dono = static_cast<Ref*>(d->context);
    switch (op) {
    case XAsyncOp::Begin: return comecar(*dono, d->async);
    case XAsyncOp::DoWork:
        mostrar(**dono);
        return E_PENDING; // quem conclui é a resposta, que pode ter vindo de dentro da tela
    case XAsyncOp::Cancel: falhar((*dono)->alca, E_ABORT); break;
    case XAsyncOp::GetResult:
        if ((*dono)->tipo == Pedido::Mensagem) memcpy(d->buffer, &(*dono)->botao, sizeof(Botao));
        else memcpy(d->buffer, (*dono)->texto.c_str(), (*dono)->texto.size() + 1);
        break;
    case XAsyncOp::Cleanup: delete dono; break;
    }
    return S_OK;
}

// A tela que vale para este pedido, ou nada.
template <class T> bool escolher(T XGameUiUiCallbacks::*qual, XGameUiUiCallbacks& telas) {
    std::lock_guard<std::mutex> g(trava);
    const bool anfitriao = do_anfitriao.*qual && (prefere_anfitriao || !(do_programa.*qual));
    telas = anfitriao ? do_anfitriao : do_programa;
    return telas.*qual != nullptr;
}

template <class T> HRESULT pedir(XAsyncBlock* async, T XGameUiUiCallbacks::*qual, const void* identidade, const char* nome, Pedido&& pedido) {
    if (!escolher(qual, pedido.telas)) return E_NOTIMPL; // não há quem mostre
    std::unique_ptr<Ref> p(new Ref(std::make_shared<Pedido>(std::move(pedido))));
    if (async->queue) {
        const HRESULT hr = XTaskQueueDuplicateHandle(async->queue, &(*p)->fila.h);
        if (FAILED(hr)) return hr;
    } else {
        XTaskQueueGetCurrentProcessTaskQueue(&(*p)->fila.h); // sem nenhuma, o XAsyncBegin recusa
    }
    const HRESULT hr = XAsyncBegin(async, p.get(), identidade, nome, provedor);
    if (SUCCEEDED(hr)) p.release(); // daqui em diante é o Cleanup que o solta
    return hr;
}

const void* id_mensagem() { return reinterpret_cast<const void*>(XGameUiShowMessageDialogAsync); }
const void* id_erro() { return reinterpret_cast<const void*>(XGameUiShowErrorDialogAsync); }
const void* id_texto() { return reinterpret_cast<const void*>(XGameUiShowTextEntryAsync); }
} // namespace

void fruki_ui_configurar(const XGameUiUiCallbacks* telas) noexcept {
    std::lock_guard<std::mutex> g(trava);
    do_anfitriao = telas ? *telas : XGameUiUiCallbacks{};
}

bool fruki_ui_aberto(XGameUiCallbackHandle alca) noexcept {
    std::lock_guard<std::mutex> g(trava);
    return abertos.count(alca) != 0;
}

bool fruki_ui_desistir(XGameUiCallbackHandle alca) noexcept { return falhar(alca, E_ABORT); }

HRESULT XGameUiSetUiCallbacks(const XGameUiUiCallbacks* callbacks, bool useSystemUiIfAvailable) noexcept {
    if (!callbacks) return E_INVALIDARG;
    std::lock_guard<std::mutex> g(trava);
    do_programa = *callbacks;
    prefere_anfitriao = useSystemUiIfAvailable;
    return S_OK;
}

HRESULT XGameUiSetMessageDialogUiResponse(XGameUiCallbackHandle callbackHandle, XGameUiMessageDialogButton response) noexcept {
    return responder(callbackHandle, Pedido::Mensagem, sizeof(Botao), [&](Pedido& p) {
        const bool sem_botoes = !p.extra[0].ha && !p.extra[1].ha && !p.extra[2].ha;
        if (response > Botao::Third || !(p.extra[uint32_t(response)].ha || (sem_botoes && response == Botao::First))) return false;
        p.botao = response;
        return true;
    });
}

HRESULT XGameUiSetErrorDialogUiResponse(XGameUiCallbackHandle callbackHandle) noexcept {
    return responder(callbackHandle, Pedido::Erro, 0, [](Pedido&) { return true; });
}

HRESULT XGameUiSetTextEntryUiResponse(XGameUiCallbackHandle callbackHandle, const char* response) noexcept {
    if (!response) return E_INVALIDARG;
    size_t caracteres = 0; // UTF-8: os bytes que não continuam outro
    for (const char* c = response; *c; c++) caracteres += (*c & 0xC0) != 0x80;
    return responder(callbackHandle, Pedido::Entrada, strlen(response) + 1, [&](Pedido& p) {
        if (caracteres > p.maximo) return false;
        p.texto = response;
        return true;
    });
}

HRESULT XGameUiShowMessageDialogAsync(XAsyncBlock* async, const char* titleText, const char* contentText, const char* firstButtonText, const char* secondButtonText, const char* thirdButtonText, XGameUiMessageDialogButton defaultButton, XGameUiMessageDialogButton cancelButton) noexcept try {
    if (!async || !titleText || !contentText || defaultButton > Botao::Third || cancelButton > Botao::Third) return E_INVALIDARG;
    Pedido p{Pedido::Mensagem, {}, titleText, contentText, {firstButtonText, secondButtonText, thirdButtonText}, defaultButton, cancelButton};
    return pedir(async, &XGameUiUiCallbacks::showMessageDialogCallback, id_mensagem(), "XGameUiShowMessageDialogAsync", std::move(p));
} catch (const std::bad_alloc&) {
    return E_OUTOFMEMORY;
}

HRESULT XGameUiShowMessageDialogResult(XAsyncBlock* async, XGameUiMessageDialogButton* resultButton) noexcept {
    return async && resultButton ? XAsyncGetResult(async, id_mensagem(), sizeof(*resultButton), resultButton, nullptr) : E_INVALIDARG;
}

HRESULT XGameUiShowErrorDialogAsync(XAsyncBlock* async, HRESULT errorCode, const char* context) noexcept try {
    if (!async) return E_INVALIDARG;
    Pedido p{Pedido::Erro, {}};
    p.erro = errorCode;
    p.corpo = context;
    return pedir(async, &XGameUiUiCallbacks::showErrorDialogCallback, id_erro(), "XGameUiShowErrorDialogAsync", std::move(p));
} catch (const std::bad_alloc&) {
    return E_OUTOFMEMORY;
}

HRESULT XGameUiShowErrorDialogResult(XAsyncBlock* async) noexcept {
    return async ? XAsyncGetResult(async, id_erro(), 0, nullptr, nullptr) : E_INVALIDARG;
}

HRESULT XGameUiShowTextEntryAsync(XAsyncBlock* async, const char* titleText, const char* descriptionText, const char* defaultText, XGameUiTextEntryInputScope inputScope, uint32_t maxTextLength) noexcept try {
    if (!async) return E_INVALIDARG;
    Pedido p{Pedido::Entrada, {}, titleText, descriptionText, {defaultText}};
    p.escopo = inputScope;
    p.maximo = !maxTextLength || inputScope == XGameUiTextEntryInputScope::Password ? 1024 : maxTextLength;
    return pedir(async, &XGameUiUiCallbacks::showTextEntryCallback, id_texto(), "XGameUiShowTextEntryAsync", std::move(p));
} catch (const std::bad_alloc&) {
    return E_OUTOFMEMORY;
}

HRESULT XGameUiShowTextEntryResultSize(XAsyncBlock* async, uint32_t* resultTextBufferSize) noexcept {
    if (!async || !resultTextBufferSize) return E_INVALIDARG;
    size_t n = 0;
    const HRESULT hr = XAsyncGetResultSize(async, &n);
    *resultTextBufferSize = uint32_t(n);
    return hr;
}

HRESULT XGameUiShowTextEntryResult(XAsyncBlock* async, uint32_t resultTextBufferSize, char* resultTextBuffer, uint32_t* resultTextBufferUsed) noexcept {
    if (!async || !resultTextBuffer) return E_INVALIDARG;
    size_t n = 0;
    const HRESULT hr = XAsyncGetResult(async, id_texto(), resultTextBufferSize, resultTextBuffer, &n);
    if (resultTextBufferUsed) *resultTextBufferUsed = SUCCEEDED(hr) ? uint32_t(n) : 0;
    return hr;
}
