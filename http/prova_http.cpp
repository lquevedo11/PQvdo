#include "fruki_http.hpp"
#include <httpClient/trace.h>
#include <algorithm>
#include <cctype>
#include <iostream>
#include <stdexcept>
#if defined(FRUKI_LOOPBACK_ONLY)
#include <chrono>
#include "fruki_loopback_guard.h"
#endif
#if HC_PLATFORM == HC_PLATFORM_GDK
#include <XGameRuntimeInit.h>
#endif

HC_DEFINE_TRACE_AREA(FRUKI_HTTP, HCTraceLevel::Information);
namespace {
void exigir(bool condicao, const char* erro) {
    if (!condicao) throw std::runtime_error(erro);
}
#if HC_PLATFORM == HC_PLATFORM_GDK
class InicioGdk final {
public:
    InicioGdk() { exigir(SUCCEEDED(XGameRuntimeInitialize()), "XGameRuntimeInitialize falhou"); }
    ~InicioGdk() { XGameRuntimeUninitialize(); }
};
#endif
std::string minusculas(std::string s) {
    for (char& c : s) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    return s;
}
std::string cabecalho(const fruki::RespostaHttp& r, const std::string& nome) {
    for (const auto& par : r.cabecalhos) if (minusculas(par.first) == minusculas(nome)) return par.second;
    return {};
}
std::string corpo(const fruki::RespostaHttp& r) { return {r.corpo.begin(), r.corpo.end()}; }
void ok(const fruki::RespostaHttp& r, unsigned status) {
    exigir(SUCCEEDED(r.resultado_async) && SUCCEEDED(r.erro_rede) && r.status == status, "status/transporte divergente");
    exigir(r.tentativas == 1, "contagem de tentativas divergente");
}
#if defined(FRUKI_LOOPBACK_ONLY)
// O servidor responde ao /slow em 3 s. Os números saem antes de julgar, passe ou não.
void tempo_limite(fruki::Http& cliente, const std::string& base) {
    fruki::RequisicaoHttp lento{"GET", base + "/slow", {}, {}};
    lento.timeout_s = 1;
    lento.janela_s = 1;
    const auto inicio = std::chrono::steady_clock::now();
    const auto r = cliente.solicitar(lento);
    const auto ms = std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now() - inicio).count();
    std::cout << "TIMEOUT diagnostic elapsed_ms=" << ms << " http=" << r.status << std::hex
              << " async=0x" << static_cast<std::uint32_t>(r.resultado_async) << " network=0x" << static_cast<std::uint32_t>(r.erro_rede)
              << " platform=0x" << r.erro_plataforma << std::dec << " attempts=" << r.tentativas << '\n';
    exigir(FAILED(r.erro_rede) || FAILED(r.resultado_async), "timeout nao detectado");
    exigir(r.status == 0 && r.tentativas == 1 && r.corpo.empty(), "timeout com resposta ou repeticao indevida");
    exigir(ms >= 500 && ms < 2750, "timeout fora do intervalo, que acaba antes da resposta de /slow");
    // Native timeout (12002) remains valid. Our elapsed wall deadline is
    // ERROR_TIMEOUT (1460), not a fabricated WinHTTP timeout. The native
    // cancellation callback can report OPERATION_CANCELLED (12017); zero means
    // the handle drained without an error notification, not a native timeout.
    const bool plataforma_timeout = r.erro_plataforma == 12002u || r.erro_plataforma == 0x80072EE2u;
    const bool prazo_fruki = static_cast<std::uint32_t>(r.erro_rede) == 0x800705B4u &&
        (r.erro_plataforma == 0u || r.erro_plataforma == 12017u || r.erro_plataforma == 0x80072EF1u || plataforma_timeout);
    const bool prazo_nativo = plataforma_timeout && !prazo_fruki;
    exigir(prazo_nativo || prazo_fruki, "o erro nao e prazo nativo nem cancelamento por deadline Fruki");
    std::cout << "PASS timeout source=" << (prazo_fruki ? "fruki_deadline" : "native_winhttp") << '\n';
}
// Na `armadilha` ninguém pode bater: quem confere é o servidor. Tudo o que aqui
// se passa à biblioteca aponta para este PC, mesmo que o guard falhasse.
void so_local(fruki::Http& cliente, const std::string& base, const std::string& armadilha) {
    for (const char* rota : {"/redir", "/redir-fora"}) {
        const auto r = cliente.solicitar({"GET", base + rota, {}, {}});
        ok(r, 302);
        exigir(!cabecalho(r, "Location").empty(), "302 sem Location");
    }
    std::cout << "PASS 302 not followed\n";

    const auto proxy = "http://127.0.0.1:" + armadilha;
    // No Win32, esta versão da libHttpClient não liga a chamada pública ao WinHTTP:
    // recusa tudo, até o vazio, e a função que o remendo altera nem é alcançada.
    for (const char* p : {proxy.c_str(), "", static_cast<const char*>(nullptr)})
        exigir(HCSetGlobalProxy(p) == E_NOTIMPL, "proxy nao recusado");
    ok(cliente.solicitar({"GET", base + "/texto", {{"X-Fruki-Prova", "teste"}}, {}}), 200);
    std::cout << "PASS proxy refused\n";

    for (const std::string& url : {
        "http://localhost:" + armadilha + "/", "http://127.1:" + armadilha + "/", "http://2130706433:" + armadilha + "/",
        "http://0x7f.0.0.1:" + armadilha + "/", "http://[::1]:" + armadilha + "/", "https://127.0.0.1:" + armadilha + "/",
        "HTTP://127.0.0.1:" + armadilha + "/", "http://a@127.0.0.1:" + armadilha + "/",
        "http://127.0.0.1:" + armadilha + "@localhost:" + armadilha + "/", "http://127.0.0.1:" + armadilha,
        "http://127.0.0.1:" + armadilha + "/a?b", "http://127.0.0.1:" + armadilha + "/%2e", "http://127.0.0.1:" + armadilha + "/a#b"}) {
        HRESULT hr = S_OK;
        try { const auto r = cliente.solicitar({"GET", url, {}, {}}); hr = FAILED(r.resultado_async) ? r.resultado_async : r.erro_rede; }
        // A própria biblioteca recusa algumas ao guardar a URL.
        catch (const std::runtime_error& e) { hr = std::string(e.what()).find("SetUrl") != std::string::npos ? E_INVALIDARG : S_OK; }
        if (hr != E_INVALIDARG) throw std::runtime_error("URL nao recusada: " + url);
    }
    // As de fora só se perguntam ao guard, nunca à biblioteca.
    for (const char* url : {static_cast<const char*>(nullptr), "", "http://192.0.2.1:80/", "http://10.0.0.1:80/", "http://exemplo.invalid:80/",
        "http://127.0.0.1.exemplo.invalid:80/", "http://127.0.0.10:80/", "http://127.0.0.1:0/", "http://127.0.0.1:65536/", "http://127.0.0.1:/"})
        exigir(!FrukiLoopbackOnlyUrl(url), "guard aceitou URL de fora");
    std::cout << "PASS other URLs refused\n";
}
#endif
}
int main(int argc, char** argv) {
    try {
#if defined(FRUKI_LOOPBACK_ONLY)
        // Aqui há mais um argumento, no fim: a porta em que ninguém pode bater.
        exigir(argc > 2, "uso: prova-http-local PORTA_LOOPBACK [sem-timeout] PORTA_PROIBIDA");
        const std::string armadilha = argv[--argc];
#endif
        // Sem o limite dos cabeçalhos, que a biblioteca não põe, o WinHTTP espera a resposta.
        const bool sem_timeout = argc == 3 && std::string(argv[2]) == "sem-timeout";
        if (argc != 2 && !sem_timeout) throw std::runtime_error("uso: prova-http PORTA_LOOPBACK [sem-timeout]");
        const std::string porta = argv[1];
        exigir(!porta.empty() && porta.size() <= 5 && std::all_of(porta.begin(), porta.end(),
            [](unsigned char c){ return c >= '0' && c <= '9'; }), "porta invalida");
        exigir(std::stoul(porta) > 0 && std::stoul(porta) <= 65535, "porta fora da faixa");
        const auto base = "http://127.0.0.1:" + porta;
#if HC_PLATFORM == HC_PLATFORM_GDK
        InicioGdk gdk;
#endif
#if defined(FRUKI_LOOPBACK_ONLY)
        bool falhou = false;
#endif
        fruki::Http cliente;
        HCTraceLevel nivel = HCTraceLevel::Off;
        exigir(SUCCEEDED(HCSettingsSetTraceLevel(HCTraceLevel::Information)), "trace set");
        exigir(SUCCEEDED(HCSettingsGetTraceLevel(&nivel)) && nivel == HCTraceLevel::Information, "trace get");
        HC_TRACE_INFORMATION(FRUKI_HTTP, "Fruki: prova HTTP local %d", 1);
#if HC_PLATFORM_IS_MICROSOFT
        HCTraceSetEtwEnabled(false);
#endif
        exigir(SUCCEEDED(HCSettingsSetTraceLevel(HCTraceLevel::Off)), "trace off");
        std::cout << "PASS trace\n";
        fruki::RequisicaoHttp pedido_get{"GET", base + "/texto", {{"X-Fruki-Prova", "teste"}}, {}};
        pedido_get.resposta_texto = true;
        pedido_get.consultar_cabecalho = "X-Fruki-Resposta";
        const auto get = cliente.solicitar(pedido_get);
        ok(get, 200);
        exigir(corpo(get) == "Fruki local" && get.texto == "Fruki local" &&
            get.cabecalho_consultado == "texto" && cabecalho(get, "X-Fruki-Resposta") == "texto", "GET incorreto");
        std::cout << "PASS GET body/header\n";
        const std::vector<std::uint8_t> bytes{0, 1, 127, 255, 0, 42};
        const auto post = cliente.solicitar({"POST", base + "/echo", {{"X-Fruki-Prova", "teste"}, {"Content-Type", "application/octet-stream"}}, bytes});
        ok(post, 201);
        exigir(post.corpo == bytes && cabecalho(post, "X-Fruki-Resposta") == "echo", "POST binario incorreto");
        std::cout << "PASS POST binary\n";
        fruki::RequisicaoHttp pedido_texto{"POST", base + "/echo", {{"X-Fruki-Prova", "teste"}, {"Content-Type", "text/plain"}}, {'a', 'b', 'c'}};
        pedido_texto.corpo_texto = true;
        pedido_texto.resposta_texto = true;
        const auto post_texto = cliente.solicitar(pedido_texto);
        ok(post_texto, 201);
        exigir(post_texto.texto == "abc", "POST texto incorreto");
        std::cout << "PASS POST text\n";
        const auto nao = cliente.solicitar({"GET", base + "/nao-existe", {}, {}});
        ok(nao, 404);
        exigir(corpo(nao) == "ausente", "404 corpo divergente");
        std::cout << "PASS 404 transport distinguished\n";
        const auto falha = cliente.solicitar({"GET", base + "/drop", {}, {}});
        exigir(FAILED(falha.erro_rede) || FAILED(falha.resultado_async), "falha de rede nao detectada");
        exigir(falha.status == 0, "erro de transporte convertido em status falso");
        std::cout << "PASS connection failure\n";
        if (sem_timeout) std::cout << "INCOMPLETO timeout\n";
        else {
#if defined(FRUKI_LOOPBACK_ONLY)
        // Falhar aqui não esconde os casos seguintes, mas a prova termina em 1.
        try { tempo_limite(cliente, base); }
        catch (const std::exception& e) { falhou = true; std::cout << "FRUKI_HTTP_FAIL: " << e.what() << '\n'; }
#else
        fruki::RequisicaoHttp lento{"GET", base + "/slow", {}, {}};
        lento.timeout_s = 1;
        lento.janela_s = 1;
        const auto timeout = cliente.solicitar(lento);
        exigir(FAILED(timeout.erro_rede) || FAILED(timeout.resultado_async), "timeout nao detectado");
        std::cout << "PASS timeout\n";
#endif
        }
        fruki::RequisicaoHttp retentar{"GET", base + "/retry", {}, {}};
        retentar.repetir = true;
        retentar.janela_s = 12;
        retentar.cache_id = 1002;
        const auto retry = cliente.solicitar(retentar);
        exigir(SUCCEEDED(retry.resultado_async) && SUCCEEDED(retry.erro_rede) && retry.status == 200 &&
            retry.tentativas == 2 && corpo(retry) == "recuperado", "retry nao confirmou duas tentativas");
        std::cout << "PASS retry 503 to 200\n";
#if defined(FRUKI_LOOPBACK_ONLY)
        so_local(cliente, base, armadilha);
#endif
        cliente.encerrar();
        // Uma segunda vida da biblioteca comprova que a inicialização não ficou presa.
        fruki::Http novamente;
        const auto reabriu = novamente.solicitar({"GET", base + "/texto", {{"X-Fruki-Prova", "teste"}}, {}});
        ok(reabriu, 200);
        novamente.encerrar();
#if defined(FRUKI_LOOPBACK_ONLY)
        if (falhou) { std::cout << "PASS cleanup and reopen\n"; return 1; }
#endif
        std::cout << "PASS cleanup and reopen\n" << (sem_timeout ? "FRUKI_HTTP_LOOPBACK_INCOMPLETO\n" : "FRUKI_HTTP_LOOPBACK_OK\n");
        return 0;
    } catch (const std::exception& e) { std::cerr << "FRUKI_HTTP_FAIL: " << e.what() << '\n'; return 1; }
}
