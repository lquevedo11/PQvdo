#include "fruki_anfitriao.h"
#include <initializer_list>

HRESULT fruki_anfitriao_ligar(const FrukiAnfitriao* a) noexcept {
    if (!a) return E_INVALIDARG;
    fruki_salvos_observar(fruki_base_alca, fruki_base_erro);
    HRESULT hr = fruki_salvos_configurar(a->pasta_salvos, fruki_usuario_numero, nullptr);
    if (SUCCEEDED(hr)) hr = fruki_local_configurar(a->pasta_local, a->sizeMB, a->growableToMB);
    if (FAILED(hr)) return hr;
    if (a->telas) fruki_ui_configurar(a->telas); // nulo não tira o que a sessão de UI já ligou
    if (a->tela) fruki_tela_configurar(a->tela);
    // Só as famílias inteiras. XGameUI e XUser estão pela metade, e XDisplay só está inteira se o anfitrião a deu inteira.
    using F = XGameRuntimeFeature;
    for (const F f : {F::XAsync, F::XAsyncProvider, F::XTaskQueue, F::XGameSave, F::XPersistentLocalStorage}) fruki_base_oferecer(f);
    if (a->tela && a->tela->hdr && a->tela->adiar) fruki_base_oferecer(F::XDisplay);
    return S_OK;
}
