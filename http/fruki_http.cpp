#include "fruki_http.hpp"
#include <httpClient/httpProvider.h>
#include <httpClient/trace.h>
#include <algorithm>
#include <cstdio>
#include <limits>
#include <stdexcept>

namespace fruki {
namespace {
void conferir(HRESULT hr, const char* nome) {
    if (FAILED(hr)) {
        char codigo[16]{};
        std::snprintf(codigo, sizeof(codigo), "0x%08X", static_cast<unsigned>(hr));
        throw std::runtime_error(std::string(nome) + " falhou: " + codigo);
    }
}
void exigir(bool condicao, const char* erro) {
    if (!condicao) throw std::runtime_error(erro);
}
class Chamada final {
public:
    explicit Chamada(HCCallHandle h) noexcept : h_(h) {}
    ~Chamada() noexcept { if (h_) HCHttpCallCloseHandle(h_); }
    Chamada(const Chamada&) = delete;
    Chamada& operator=(const Chamada&) = delete;
    HCCallHandle obter() const noexcept { return h_; }
    void fechar() {
        conferir(HCHttpCallCloseHandle(h_), "HCHttpCallCloseHandle");
        h_ = nullptr;
    }
private:
    HCCallHandle h_;
};
// Não transferir ponteiros C emprestados para o código cliente da Fruki.
std::string copiar(const char* s) { return s ? std::string(s) : std::string(); }
}
Http::Http() {
    conferir(XTaskQueueCreate(XTaskQueueDispatchMode::ThreadPool,
        XTaskQueueDispatchMode::ThreadPool, &fila_), "XTaskQueueCreate");
    try {
        conferir(HCInitialize(nullptr), "HCInitialize");
        inicializado_ = true;
    } catch (...) {
        XTaskQueueCloseHandle(fila_);
        fila_ = nullptr;
        throw;
    }
}
Http::~Http() noexcept {
    try { encerrar(); }
    catch (const std::exception& e) { std::fprintf(stderr, "Fruki HTTP: %s\n", e.what()); }
}
void Http::encerrar() {
    if (!fila_) return;
    HRESULT estado = S_OK;
    // O bloco permanece válido até a fila terminar de desenrolar.
    XAsyncBlock cleanup{};
    if (inicializado_) {
        cleanup.queue = fila_;
        estado = HCCleanupAsync(&cleanup);
        if (SUCCEEDED(estado)) estado = XAsyncGetStatus(&cleanup, true);
        // Mesmo após conclusão, a biblioteca pode estar finalizando trabalho na fila.
        inicializado_ = false;
    }
    HRESULT terminou = XTaskQueueTerminate(fila_, true, nullptr, nullptr);
    XTaskQueueCloseHandle(fila_);
    fila_ = nullptr;
    conferir(estado, "HCCleanupAsync");
    conferir(terminou, "XTaskQueueTerminate");
}
RespostaHttp Http::solicitar(const RequisicaoHttp& req) {
    exigir(inicializado_, "Fruki HTTP encerrado");
    exigir(!req.metodo.empty() && !req.url.empty(), "metodo/URL vazios");
    exigir(req.corpo.size() <= (std::numeric_limits<std::uint32_t>::max)(), "corpo grande demais");
    exigir(req.timeout_s > 0 && req.janela_s > 0 && req.atraso_s >= 2 && req.cache_id > 1000,
        "politica HTTP invalida");
    HCCallHandle h = nullptr;
    conferir(HCHttpCallCreate(&h), "HCHttpCallCreate");
    Chamada original(h);
    conferir(HCHttpCallSetTracing(h, false), "HCHttpCallSetTracing");
    conferir(HCHttpCallRequestSetUrl(h, req.metodo.c_str(), req.url.c_str()), "HCHttpCallRequestSetUrl");
    for (const auto& [nome, valor] : req.cabecalhos)
        conferir(HCHttpCallRequestSetHeader(h, nome.c_str(), valor.c_str(), false), "HCHttpCallRequestSetHeader");
    if (req.corpo_texto) {
        exigir(std::find(req.corpo.begin(), req.corpo.end(), 0) == req.corpo.end(), "texto contem NUL");
        const std::string texto(req.corpo.begin(), req.corpo.end());
        conferir(HCHttpCallRequestSetRequestBodyString(h, texto.c_str()), "HCHttpCallRequestSetRequestBodyString");
    } else if (!req.corpo.empty()) {
        conferir(HCHttpCallRequestSetRequestBodyBytes(h, req.corpo.data(), static_cast<std::uint32_t>(req.corpo.size())),
            "HCHttpCallRequestSetRequestBodyBytes");
    }
    conferir(HCHttpCallRequestSetRetryAllowed(h, req.repetir), "HCHttpCallRequestSetRetryAllowed");
    conferir(HCHttpCallRequestSetRetryCacheId(h, req.cache_id), "HCHttpCallRequestSetRetryCacheId");
    conferir(HCHttpCallRequestSetRetryDelay(h, req.atraso_s), "HCHttpCallRequestSetRetryDelay");
    conferir(HCHttpCallRequestSetTimeout(h, req.timeout_s), "HCHttpCallRequestSetTimeout");
    conferir(HCHttpCallRequestSetTimeoutWindow(h, req.janela_s), "HCHttpCallRequestSetTimeoutWindow");

    // Conferir estado configurado nos getters públicos do provedor, não por cópia local.
    const char *m = nullptr, *u = nullptr, *url2 = nullptr;
    conferir(HCHttpCallRequestGetUrl(h, &m, &u), "HCHttpCallRequestGetUrl");
    conferir(HCHttpCallGetRequestUrl(h, &url2), "HCHttpCallGetRequestUrl");
    exigir(copiar(m) == req.metodo && copiar(u) == req.url && copiar(url2) == req.url, "URL/metodo divergentes");
    bool repetir = false;
    std::uint32_t cache = 0, atraso = 0, timeout = 0, janela = 0;
    conferir(HCHttpCallRequestGetRetryAllowed(h, &repetir), "HCHttpCallRequestGetRetryAllowed");
    conferir(HCHttpCallRequestGetRetryCacheId(h, &cache), "HCHttpCallRequestGetRetryCacheId");
    conferir(HCHttpCallRequestGetRetryDelay(h, &atraso), "HCHttpCallRequestGetRetryDelay");
    conferir(HCHttpCallRequestGetTimeout(h, &timeout), "HCHttpCallRequestGetTimeout");
    conferir(HCHttpCallRequestGetTimeoutWindow(h, &janela), "HCHttpCallRequestGetTimeoutWindow");
    exigir(repetir == req.repetir && cache == req.cache_id && atraso == req.atraso_s &&
        timeout == req.timeout_s && janela == req.janela_s, "politica HTTP divergente");
    std::uint32_t nreq = 0;
    conferir(HCHttpCallRequestGetNumHeaders(h, &nreq), "HCHttpCallRequestGetNumHeaders");
    Cabecalhos enviados;
    for (std::uint32_t i = 0; i < nreq; ++i) {
        const char *nome = nullptr, *valor = nullptr;
        conferir(HCHttpCallRequestGetHeaderAtIndex(h, i, &nome, &valor), "HCHttpCallRequestGetHeaderAtIndex");
        enviados.emplace_back(copiar(nome), copiar(valor));
    }
    for (const auto& par : req.cabecalhos)
        exigir(std::find(enviados.begin(), enviados.end(), par) != enviados.end(), "cabecalho nao configurado");
    const std::uint8_t* dados = nullptr;
    std::uint32_t tamanho = 0;
    conferir(HCHttpCallRequestGetRequestBodyBytes(h, &dados, &tamanho), "HCHttpCallRequestGetRequestBodyBytes");
    exigir(tamanho == req.corpo.size() && (!tamanho || (dados && std::equal(req.corpo.begin(), req.corpo.end(), dados))),
        "corpo configurado divergente");

    // Verifica que os dois handles reais compartilham a vida do objeto; fecha um e usa o outro.
    HCCallHandle duplicado = HCHttpCallDuplicateHandle(h);
    exigir(duplicado != nullptr, "HCHttpCallDuplicateHandle falhou");
    Chamada referencia(duplicado);
    original.fechar();
    h = referencia.obter();
    XAsyncBlock async{};
    async.queue = fila_;
    conferir(HCHttpCallPerformAsync(referencia.obter(), &async), "HCHttpCallPerformAsync");
    RespostaHttp resposta;
    resposta.resultado_async = XAsyncGetStatus(&async, true);
    // Um HTTP 404 não é erro de transporte; conservar ambos separadamente.
    conferir(HCHttpCallResponseGetNetworkErrorCode(h, &resposta.erro_rede, &resposta.erro_plataforma),
        "HCHttpCallResponseGetNetworkErrorCode");
    const char* msg = nullptr;
    conferir(HCHttpCallResponseGetPlatformNetworkErrorMessage(h, &msg), "HCHttpCallResponseGetPlatformNetworkErrorMessage");
    resposta.mensagem_plataforma = copiar(msg);
    conferir(HCHttpCallResponseGetStatusCode(h, &resposta.status), "HCHttpCallResponseGetStatusCode");
    conferir(HCHttpCallGetPerformCount(h, &resposta.tentativas), "HCHttpCallGetPerformCount");
    size_t n = 0;
    conferir(HCHttpCallResponseGetResponseBodyBytesSize(h, &n), "HCHttpCallResponseGetResponseBodyBytesSize");
    resposta.corpo.resize(n);
    if (n) {
        size_t usados = 0;
        conferir(HCHttpCallResponseGetResponseBodyBytes(h, n, resposta.corpo.data(), &usados),
            "HCHttpCallResponseGetResponseBodyBytes");
        exigir(usados == n, "corpo recebido truncado");
    }
    std::uint32_t nh = 0;
    conferir(HCHttpCallResponseGetNumHeaders(h, &nh), "HCHttpCallResponseGetNumHeaders");
    for (std::uint32_t i = 0; i < nh; ++i) {
        const char *nome = nullptr, *valor = nullptr;
        conferir(HCHttpCallResponseGetHeaderAtIndex(h, i, &nome, &valor), "HCHttpCallResponseGetHeaderAtIndex");
        resposta.cabecalhos.emplace_back(copiar(nome), copiar(valor));
    }
    if (req.resposta_texto && SUCCEEDED(resposta.erro_rede)) {
        const char* texto = nullptr;
        conferir(HCHttpCallResponseGetResponseString(h, &texto), "HCHttpCallResponseGetResponseString");
        resposta.texto = copiar(texto);
    }
    if (!req.consultar_cabecalho.empty()) {
        const char* valor = nullptr;
        conferir(HCHttpCallResponseGetHeader(h, req.consultar_cabecalho.c_str(), &valor), "HCHttpCallResponseGetHeader");
        resposta.cabecalho_consultado = copiar(valor);
    }
    referencia.fechar();
    return resposta;
}
} // namespace fruki
