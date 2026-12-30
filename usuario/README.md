# Usuário: o núcleo local da `XUser`

Um perfil **desta máquina**, das folhas de [docs.xbox.com](https://docs.xbox.com/reference/system/xuser/xuser_members) lidas em 30/12/2026: 19 funções. Dá ao programa a alça que a [`XGameSave`](../salvos/README.md) pede. Serve a quem compila a fonte contra `fruki_usuario.h`; um programa já compilado ainda [não chega nela](../base/README.md), e nada está ligado ao `fruki.exe`.

**Não é conta Xbox, e o programa fica sabendo disso.** Nenhum XUID, nenhum token, nenhum privilégio. Nada é lido do Windows nem enviado a lugar algum.

## Ligar

    fruki_usuario_entrar(numero, "Nome");                          // o menu diz quem joga; de novo, troca
    fruki_salvos_configurar(raiz, fruki_usuario_numero, nullptr);  // cada perfil com a sua pasta
    fruki_usuario_sair();

O número é do anfitrião e tem de ser sempre o mesmo para a mesma pessoa: é ele que acha os salvos.

| | |
|---|---|
| `XUserAddAsync` | o perfil atual. Sem perfil: `E_GAMEUSER_NO_DEFAULT_USER` em silêncio, `E_ABORT` nos outros modos. Não há seletor, porque só há um |
| `XUserGetState` | `SignedIn` enquanto o perfil está em uso. **A folha fala em entrada nos serviços Xbox, e aqui ela não houve** |
| `XUserGetId` | `E_GAMEUSER_RESOLVE_USER_ISSUE_REQUIRED`, o que a folha dá quando não se pode ter o XUID |
| `XUserCheckPrivilege` | sempre negado, motivo desconhecido: rede, voz, nuvem e convites são da conta |
| Nome | só o clássico: 1 a 15 letras, números ou espaços. **Sem acento** |
| Idade | desconhecida |
| Avisos de mudança | na ordem, um por vez, e só de quem o programa tem alça. `SigningOut` e `SignedOut` vêm juntos: ao receber o primeiro, o estado **já é** `SignedOut`, e adiar dá `E_GAMEUSER_DEFERRAL_NOT_AVAILABLE` |

Quem deixou um espaço de salvos aberto continua gravando nele depois de sair; abrir outro com a alça dele é que já não dá.

## O que ficou de fora

Tokens e assinaturas, resolver problemas na tela, convidados, foto, convites, entrada por outro aparelho, `XUserSignOutAsync` (`XUserIsSignOutPresent` é falso). Também a ligação entre pessoa e controle, e a saída de áudio de cada uma: dependem do módulo de entrada. Por isso `XGameRuntimeIsFeatureAvailable(XUser)` **continua falso**.

## Provas

    ./construir.sh <libHttpClient> <saída do http/construir-*> <saída> [win32]    e rodar prova-usuario

Em 30/12/2026, Linux e Windows x64 por Wine, com ASan, UBSan e TSan limpos. A `prova-salvos` faz o caminho inteiro: entra um perfil, grava, entra outro que não vê nada, e o primeiro volta e acha o que era dele. **Falta** Windows real.
