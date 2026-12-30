# Telas: a `XGameUi`

Mensagem com até três botões, aviso de erro e pedido de texto, das folhas de [docs.xbox.com](https://docs.xbox.com/reference/system/xgameui/xgameui_members) lidas em 30/12/2026. **Nada aqui desenha.** O módulo leva o pedido do programa até quem hospeda e devolve a resposta. Serve a quem compila a fonte contra `fruki_ui.h`; um programa já compilado ainda [não chega nela](../base/README.md), e nada está ligado ao `fruki.exe`.

## Como o menu se liga

O contrato público já prevê telas de fora: `XGameUiSetUiCallbacks` e as `XGameUiSet…UiResponse`, que as folhas dão só para o Steam Deck. O anfitrião usa a mesma estrutura e as mesmas respostas:

    fruki_ui_configurar(&telas);                         // as do anfitrião, no papel das "do sistema"
    // a tela é chamada na fila do programa: copia os textos, entrega ao menu e volta
    // a cada quadro: if (!fruki_ui_aberto(alca)) fecha;   o programa cancelou
    XGameUiSetMessageDialogUiResponse(alca, botao);      // de qualquer thread
    fruki_ui_desistir(alca);                             // o usuário fechou sem responder

| | |
|---|---|
| Qual tela aparece | a do programa, se ele deu uma; com `useSystemUiIfAvailable`, a do anfitrião primeiro. Sem nenhuma: `E_NOTIMPL`, na hora |
| Resposta | uma só. Botão não oferecido ou texto comprido demais dá `E_INVALIDARG`, e a tela **continua aberta** |
| Alça que já acabou, ou de outro tipo | `E_GAMERUNTIME_INVALID_HANDLE`, e o `XError` do programa fica sabendo |
| Desistir ou cancelar | o programa recebe `E_ABORT` |
| Limite do texto | 0 e senha valem 1024, como na folha. Contado em caracteres UTF-8; o tamanho devolvido é em bytes, com o zero final |

## O que as folhas não dizem

O que o programa recebe quando o usuário fecha a caixa de texto sem responder, o erro quando não há tela e o que acontece com mensagem sem botão. Aqui: `E_ABORT`, `E_NOTIMPL` e resposta só pelo primeiro.

## O que ficou de fora

- **Jogadores, perfil, convites, conquistas:** falam de contas Xbox (XUID), e o [perfil local](../usuario/README.md) não tem uma. A estrutura guarda o lugar deles, e ninguém os chama.
- **Teclado sem caixa de texto** (`XGameUiTextEntryOpen` e companhia): a folha diz que no PC não existe, e o valor de `E_GAMEUI_TEXTENTRY_NOT_SHOWN` não está publicado.
- **Entrar em sites** (`XGameUiShowWebAuthentication…`), partilha de estado e a posição dos avisos.
- O modo de menos recursos que o console impõe com uma tela aberta: o programa não recebe aviso nenhum.

Por isso `XGameRuntimeIsFeatureAvailable(XGameUI)` **continua falso**: a pergunta é sobre a família inteira.

## Provas

    ./construir.sh <libHttpClient> <saída do http/construir-*> <saída> [win32]    e rodar prova-ui

Em 30/12/2026, Linux e Windows x64 por Wine. O anfitrião da prova é uma thread com os próprios quadros, como o menu: responde, desiste e fecha a que o programa cancelou. Há 300 corridas entre resposta e cancelamento, e cada pedido termina uma vez só. ASan e UBSan limpos. O TSan aponta só dois avisos dentro da libHttpClient (`AsyncState::valid`, que não é atômico), ao cancelar enquanto a fila começa. Nela, também, ler com espaço pequeno **gasta** o resultado: pergunta-se o tamanho antes. **Falta** Windows real e um menu de verdade.
