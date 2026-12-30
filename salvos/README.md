# Salvos: a `XGameSave` por cima de uma pasta nossa

A `XPersistentLocalStorage`, na mesma biblioteca, está em [README-local.md](README-local.md).

As 27 funções de [XGameSave](https://docs.xbox.com/reference/system/xgamesave/xgamesave_members) (as outras duas folhas são os tipos dos retornos), escritas das folhas públicas, lidas em 30/12/2026. O cabeçalho do GDK não foi aberto: a licença dele só serve a título de Windows.

**O que não é.** Quem compila a fonte contra `fruki_salvos.h` usa hoje. Um programa **já compilado** não: a `xgameruntime.lib` que vai dentro dele carrega a `xgameruntime.dll`, e o que uma pede à outra [não é público](../base/README.md). Nada foi ligado ao carregador nem ao `fruki.exe`, nem rodou com jogo ou console. Não há nuvem, conta nem direito de uso: é disco local.

## O anfitrião

Antes de o programa rodar: `fruki_salvos_configurar(raiz, quem, contexto)`. `quem` recebe a alça de usuário do programa e devolve um número fixo dele, ou 0. O [perfil local](../usuario/README.md) tem uma pronta, `fruki_usuario_numero`. A Fruki não inventa usuário: sem isto, ou com 0, abrir dá `E_GS_NO_ACCESS`. Cada par usuário e SCID tem a sua pasta, com formato nosso; a pasta da Microsoft não é lida nem escrita.

Quem usa o [`base`](../base/README.md) passa as funções dele a `fruki_salvos_observar`, e as alças daqui entram no `XSystemHandleTrack`.

As funções `Async` usam o `XAsync` e as filas da libHttpClient (MIT), que o módulo `http` já traz.

## Das folhas

| | |
|---|---|
| Atualização | tudo ou nada, até 16 MiB, uma mudança por dado; enviada, certa ou não, a alça não serve mais (`E_GS_HANDLE_EXPIRED`) |
| Cota | 256 MiB por usuário |
| Nome de recipiente | a regra de `XGameSaveCreateContainer`; passa a existir no primeiro envio |
| Leitura | tabela de `XGameSaveBlob`, depois nome e dado de cada um: a conta de tamanho do exemplo da folha |
| `needsSync` | sempre falso, porque não há o que sincronizar |

## Onde as folhas não dizem, e o que escolhemos

| | |
|---|---|
| Apagar dado ou recipiente que não existe | `S_OK`: o pedido já está cumprido |
| Segunda mudança do mesmo dado | `E_INVALIDARG`, e o envio também falha: quem ignora a recusa não grava metade |
| "Menor que" ou "no máximo" 16 MiB (as páginas divergem) | no máximo |
| `GS_MAX_BLOB_NAME_SIZE` | o valor não é publicado: não há limite nosso |
| Alinhamento do dado lido | nenhum: a conta da folha não tem folga |
| Cancelar | não interrompe; o resultado diz o que houve |
| Outro processo com o mesmo espaço | `0x80070020` |
| Arquivo estragado | `0x80070570`. Com um índice ilegível o espaço inteiro não abre, e nada é apagado: melhor que o programa achar que não há salvo e gravar por cima |

O espaço fica aberto até o processo acabar, mesmo depois de `XGameSaveCloseProvider`. A soma dos arquivos acusa estrago, não protege contra quem os edite.

## Provas

    cargo test --locked
    ./construir.sh <libHttpClient> <saída do http/construir-*> <saída> [win32]
    <saída>/prova-salvos <pasta vazia, caminho inteiro>
    python3 derrubar.py <saída>/prova-salvos <outra pasta vazia, caminho inteiro>

| | Resultado em 30/12/2026 |
|---|---|
| Falha em cada toque no disco, um por vez | o estado é o antigo ou o novo, em memória e em disco |
| Índice com cada byte trocado e com cada corte | recusado, e os dados continuam lá |
| Processo morto durante a gravação | Linux 300 vezes, Windows por software 40: nenhuma geração confirmada perdida ou pela metade |
| Disco cheio de verdade | `E_GS_OUT_OF_LOCAL_STORAGE`, e o salvo anterior inteiro |
| ASan e UBSan no C++ | limpos |
| TSan em tudo, inclusive Rust e libHttpClient | nada nosso. Em 1 de 12 vezes, um aviso no encerramento das filas dentro da libHttpClient (`TaskQueue.cpp:135`) |

**Falta:** Windows real; queda de energia, que matar o processo não imita; antivírus segurando o arquivo na hora da troca (o envio falha e o salvo anterior fica).
