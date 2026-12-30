#include "fruki_http.hpp"
#include <httpClient/trace.h>
#include <algorithm>
#include <cctype>
#include <iostream>
#include <stdexcept>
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
}
int main(int argc, char** argv) {
    try {
        // O WinHTTP do Wine 9 não cumpre o tempo limite: lá este caso fica por provar.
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
        fruki::RequisicaoHttp lento{"GET", base + "/slow", {}, {}};
        lento.timeout_s = 1;
        lento.janela_s = 1;
        const auto timeout = cliente.solicitar(lento);
        exigir(FAILED(timeout.erro_rede) || FAILED(timeout.resultado_async), "timeout nao detectado");
        std::cout << "PASS timeout\n";
        }
        fruki::RequisicaoHttp retentar{"GET", base + "/retry", {}, {}};
        retentar.repetir = true;
        retentar.janela_s = 12;
        retentar.cache_id = 1002;
        const auto retry = cliente.solicitar(retentar);
        exigir(SUCCEEDED(retry.resultado_async) && SUCCEEDED(retry.erro_rede) && retry.status == 200 &&
            retry.tentativas == 2 && corpo(retry) == "recuperado", "retry nao confirmou duas tentativas");
        std::cout << "PASS retry 503 to 200\n";
        cliente.encerrar();
        // Uma segunda vida da biblioteca comprova que a inicialização não ficou presa.
        fruki::Http novamente;
        const auto reabriu = novamente.solicitar({"GET", base + "/texto", {{"X-Fruki-Prova", "teste"}}, {}});
        ok(reabriu, 200);
        novamente.encerrar();
        std::cout << "PASS cleanup and reopen\n" << (sem_timeout ? "FRUKI_HTTP_LOOPBACK_INCOMPLETO\n" : "FRUKI_HTTP_LOOPBACK_OK\n");
        return 0;
    } catch (const std::exception& e) { std::cerr << "FRUKI_HTTP_FAIL: " << e.what() << '\n'; return 1; }
}
