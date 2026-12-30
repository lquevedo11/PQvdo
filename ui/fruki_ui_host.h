// Interface C privada do anfitrião Fruki. Não é ABI Xbox, exportação PE,
// nem reconhecimento de capacidades da família XGameUI.
#pragma once
#include <stdint.h>

static constexpr uint32_t FRUKI_UI_MENSAGEM = 1;
static constexpr uint32_t FRUKI_UI_ERRO = 2;
static constexpr uint32_t FRUKI_UI_CONFIRMA_ERRO = 3;
static constexpr uint32_t FRUKI_UI_MAXIMO = 16;

struct FrukiUiPedidoHost {
    uint64_t alca;
    uint32_t tipo;
    uint32_t botoes;
    int32_t erro;
    char titulo[512];
    char corpo[4096];
    char rotulos[3][256];
};

extern "C" {
uint64_t fruki_ui_host_abrir() noexcept;
void fruki_ui_host_fechar(uint64_t geracao) noexcept;
bool fruki_ui_host_pendente(uint64_t geracao) noexcept;
bool fruki_ui_host_proximo(uint64_t geracao, FrukiUiPedidoHost* saida) noexcept;
bool fruki_ui_host_aberto(uint64_t geracao, uint64_t alca) noexcept;
// Apenas a escolha explícita do botão oferecido ou reconhecimento explícito
// de erro; não serve para fechar, nem responde a outra geração.
int32_t fruki_ui_host_responder(uint64_t geracao, uint64_t alca, uint32_t escolha) noexcept;
bool fruki_ui_host_cancelar(uint64_t geracao, uint64_t alca) noexcept;
#ifdef _WIN32
// Só para HWND próprio do host, thread e PID atuais, na frente. Exibe no máx.
// uma tela modal com dono. 0 sem tela; 1 pedido tratado/abortado.
uint32_t fruki_ui_host_dialogo(uint64_t geracao, uintptr_t janela) noexcept;
#endif
}
