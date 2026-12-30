# Contratos públicos do Xbox: o que têm e o que falta

Lido em [docs.xbox.com](https://docs.xbox.com/reference/gc-reference-toc) em 30/12/2026; o levantamento de partida é [fontes-2026-12-30.md](fontes-2026-12-30.md). Ter folha não é ter contrato: para responder a um programa é preciso assinatura, disposição, valores **e** o que a função faz. Nada aqui foi provado num console nem com jogo.

| Família | Publicado | Falta | Na Fruki |
|---|---|---|---|
| **XAPU** (`xapu.h`) | as 6 funções, todas as estruturas, os valores, os 12 erros, limites, ordem, e o que entra e sai: um pacote Opus, PCM float a 48 kHz | o valor de 3 opções de ligação (canais separados e evento), o filtro do conversor, os limites do aparelho | **`DecodeOpus` operacional**, para quem compila a fonte: [audio-host/README-xapu.md](../audio-host/README-xapu.md). O resto é recusado |
| **XDSP** (`XDspAudio.h`) | as 7 funções, estruturas, valores, os erros, vida e limites | **o formato do espectro**: quantas faixas, em que ordem, onde vai Nyquist, que escala, e o tamanho da transformada da convolução. É o formato da entrada e da saída | nada: ligar e aceitar comandos sem poder fazer a conta seria sucesso falso. A FFT e o FIR do `audio-host` têm formato nosso |
| **APU** (`apu.h`) | as 7 funções e `ApuHeapState` | o tipo `APU_ADDRESS`, os valores de `APU_ALLOC_*` e dos erros `APU_E_*` | a semântica de memória, com interface nossa: [README-heap.md](../audio-host/README-heap.md) |
| **ACP e SHAPE** (`acphal.h`) | funções, comandos, contextos | a ordem da tabela de `IAcpHal`, endereços do aparelho, o que o processador faz | nada |
| **XMem** (`xmem.h`) | 22 folhas de função | a folha de `XMemAlloc` e a montagem dos atributos, que as outras pressupõem | nada |
| **XGameSave** (`XGameSave.h`) | as 27 funções, as estruturas, 15 erros com valor, limites e a regra de tudo ou nada | o valor de `GS_MAX_BLOB_NAME_SIZE`; o que a `xgameruntime.lib` pede à `xgameruntime.dll` | **operacional** para quem compila a fonte, só em disco local: [salvos/README.md](../salvos/README.md) |
| **XPersistentLocalStorage** | as 6 funções, a estrutura, a declaração e o que cada número quer dizer | o erro de quem não declarou o espaço; a codificação do caminho | **operacional** para quem compila a fonte, com o limite só informado: [salvos/README-local.md](../salvos/README-local.md) |
| **Base do GDK**: `XGameRuntimeInit`, `XGameRuntimeFeature`, `XError`, `XThread`, `XSystem` | as 18 funções, os tipos com valor, a ordem de iniciar e sair, e que a `.lib` carrega a `xgameruntime.dll` | o que a DLL exporta e como se pede uma interface; três constantes de tamanho | **operacional** para quem compila a fonte: [base/README.md](../base/README.md) |
| **Telas**: `XGameUi` | assinaturas, valores e as telas de fora (`XGameUiSetUiCallbacks`, dada só para o Steam Deck) | o erro sem tela e ao fechar sem responder; `E_GAMEUI_TEXTENTRY_NOT_SHOWN` | mensagem, erro e texto **operacionais** para quem compila a fonte; o resto pede conta Xbox: [ui/README.md](../ui/README.md) |
| **Usuário**: `XUser` | assinaturas, valores, erros e a ordem dos avisos | nada que o perfil local precise; conta e token pedem os serviços Xbox | perfil local **operacional** para quem compila a fonte, sem conta: [usuario/README.md](../usuario/README.md) |
| **Tela**: `XDisplay` | as 3 funções, valores e a luz por omissão | nada | **operacional** para quem compila a fonte, sem mudar tela nem energia: [tela/README.md](../tela/README.md) |
| **DirectStorage do console** (`dstorage_xs.h`) | fábrica, filas, pedidos | os objetos do Direct3D do console que recebem os dados, e o formato dos arquivos | nada |
| **Direct3D 12 do console** (`d3d12_xs.h`) | centenas de folhas de métodos, estruturas e enums | nenhuma folha diz **como se cria o dispositivo**, nem a ordem das tabelas; as páginas se contradizem num retorno (`GetDevice`) e num ponteiro (`D3D12_SHADER_BYTECODE`) | nada: continua o [bloqueio](../INTERFACES.md#o-bloqueio-que-permanece) |
| **Pipeline e shader** | o exemplo MIT [HlslCompile](https://github.com/microsoft/Xbox-GDK-Samples/tree/b443df0569e52e5c511ce61020dbd1fd4696a648/Samples/Graphics/HlslCompile) mostra que há um pacote por estágio | a disposição binária dele | nada |
| **FSR do Xbox** | o exemplo MIT [AMD_FSR](https://github.com/microsoft/Xbox-GDK-Samples/blob/b1e77b6ac10f95b07296025fda171ca2ddc42dbe/Samples/Graphics/AMD_FSR/AMD_FSR.cpp#L2919) usa um descritor de Xbox | o número e a disposição dele, e o dispositivo | recusado |

Em todas falta a mesma coisa para um programa **já compilado**: a página diz a biblioteca de ligação (`xapu.lib`, `Chad.lib`, `acphal.lib`), e não o nome da DLL nem se a função sai por nome ou por número. A exceção é a `xgameruntime.lib`: o nome da DLL dela é público, e o que ela exporta, não. Isso está na tabela de importação do programa autorizado; não se deduz.

## Cruzar uma lista

`catalogo.tsv` tem os nomes que têm folha. A lista de importações de um programa fica com o dono dele:

    python contratos/cruzar.py lista.txt

Não publicar a lista nem a saída com `nomes`.
