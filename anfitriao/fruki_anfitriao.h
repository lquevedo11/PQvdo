// Liga os módulos do GDK uns aos outros. O anfitrião chama isto uma vez, antes de o programa rodar.
#pragma once
#include "fruki_base.h"
#include "fruki_local.h"
#include "fruki_salvos.h"
#include "fruki_tela.h"
#include "fruki_ui.h"
#include "fruki_usuario.h"

struct FrukiAnfitriao {
    const char* pasta_salvos; // as duas: caminho inteiro, UTF-8, só deste programa
    const char* pasta_local;
    uint32_t sizeMB, growableToMB; // do PersistentLocalStorage, como em fruki_local_configurar
    const XGameUiUiCallbacks* telas; // nulo: XGameUi responde E_NOTIMPL
    const FrukiTela* tela;           // nulo: HDR desconhecido, e não se adia o apagar da tela
};
// Na falha nada fica anunciado. Quem joga é à parte: fruki_usuario_entrar.
extern "C" HRESULT fruki_anfitriao_ligar(const FrukiAnfitriao* a) noexcept;
