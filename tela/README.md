# Tela: a `XDisplay`

As 3 funções, das folhas de [docs.xbox.com](https://docs.xbox.com/reference/system/xdisplay/xdisplay_members) lidas em 30/12/2026. **Nada aqui muda a tela, a energia ou o Windows.** Serve a quem compila a fonte contra `fruki_tela.h`; um programa já compilado ainda [não chega nela](../base/README.md).

| | |
|---|---|
| `XDisplayTryEnableHdrMode` | só **informa**; não liga HDR. A resposta é do anfitrião, e sem ele é `Unknown`. A folha dá a função só para consoles, embora os tipos dela valham no Windows |
| `fruki_tela_da_cadeia` | a resposta certa para quem tem a cadeia na mão: `Enabled` se o monitor onde ela está usa HDR10 agora **e** ela pode apresentar nesse espaço de cor. A luz é a que o monitor declara; se ele não declara, a que a folha dá por omissão. Vê o HDR ligado ou desligado depois de a cadeia nascer |
| Preferência por HDR ou 120 Hz | vai ao anfitrião. No Windows as duas coisas são do usuário |
| Adiar o apagar da tela | **não existe** se o anfitrião não der `adiar`: `E_NOTIMPL`, e nenhuma alça. Não há implementação aqui. Se ele der, é chamado na primeira alça e na última |

Antes de haver cadeia não há o que perguntar, e o programa que pergunta cedo ouve `Unknown` e começa sem HDR. O nosso `Apresentador` apresenta sem HDR: quem o usa responde `Disabled`.

As provas estão no [anfitrião](../anfitriao/README.md). A resposta `Enabled` só foi vista com um monitor de mentira. **Falta** uma cadeia de verdade, com e sem HDR: a camada do Wine usada aqui cai no próprio `GetContainingOutput`.
