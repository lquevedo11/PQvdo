#pragma once
#include <httpClient/httpClient.h>
#include <cstdint>
#include <string>
#include <utility>
#include <vector>

namespace fruki {
using Cabecalhos = std::vector<std::pair<std::string, std::string>>;
struct RequisicaoHttp {
    std::string metodo;
    std::string url;
    Cabecalhos cabecalhos;
    std::vector<std::uint8_t> corpo;
    bool repetir = false;
    std::uint32_t timeout_s = 3;
    std::uint32_t janela_s = 3;
    std::uint32_t atraso_s = 2;
    std::uint32_t cache_id = 1001;
    bool corpo_texto = false;
    bool resposta_texto = false;
    std::string consultar_cabecalho{};
};
struct RespostaHttp {
    HRESULT resultado_async = E_FAIL;
    HRESULT erro_rede = E_FAIL;
    std::uint32_t erro_plataforma = 0;
    std::uint32_t status = 0;
    std::string mensagem_plataforma;
    std::vector<std::uint8_t> corpo;
    Cabecalhos cabecalhos;
    std::uint32_t tentativas = 0;
    std::string texto;
    std::string cabecalho_consultado;
};
// Instância de propriedade de uma thread: não chamar solicitar/encerrar em paralelo.
// Usa a biblioteca Microsoft externa, sem exportar uma ABI de console.
class Http final {
public:
    Http();
    ~Http() noexcept;
    Http(const Http&) = delete;
    Http& operator=(const Http&) = delete;
    RespostaHttp solicitar(const RequisicaoHttp& req);
    void encerrar();
private:
    XTaskQueueHandle fila_ = nullptr;
    bool inicializado_ = false;
};
} // namespace fruki
