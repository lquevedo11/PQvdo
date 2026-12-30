# XAPU: decodificar Opus

`xapu.hpp` traz as seis funções, as estruturas e os valores [como a Microsoft os publica](https://docs.xbox.com/reference/audio/xapu/xapu_members); `xapu.cpp` as cumpre com o `Host` daqui e a libopus. Uma fonte autorizada escrita para a XAPU compila contra isto. **Não é uma DLL do console, não responde a um programa já compilado e não toca som.** Não está ligado ao `fruki.exe`.

| | |
|---|---|
| Faz | `DecodeOpus`: até 500 fluxos, mono ou estéreo, 16 pedidos por fluxo, pacotes de até 20 ms, `firstFrameIndex` e `frameCount`, preparo sem saída, `Reset`, resultados na ordem dos pedidos ou, com a opção, na de cada fluxo |
| Recusa com `E_NOTIMPL` | conversão (`ConvertPCM`, `DecodeConvertOpus`), as três opções sem valor publicado (o que inclui o evento), `XApuGetUtilization`, e tudo se compilado sem `FRUKI_HAVE_OPUS` |

A página não diz tudo. O que se decidiu aqui, e que um console pode fazer de outro modo:

- Fluxo inexistente, tipo de comando errado, ponteiro fora de `baseData` ou desalinhado e fila cheia voltam na hora; o resto vem no resultado. Processar um fluxo inativo dá `E_INVALIDARG`.
- A referência pede `inputDataLength` múltiplo de 16; o exemplo da própria Microsoft passa o tamanho do pacote. Aqui vale o do exemplo, e os bytes são lidos como vieram. Limite: 1276.
- `totalExecutionTime` e `stateData` saem zero: não são medidos.
- O tipo de `XApuHandle` não está publicado; aqui é opaco, do tamanho de um ponteiro.
- A memória de `baseData` é alocada aqui e não no `Heap`, que de propósito não empresta ponteiros.

## Verificar

    g++ -std=c++17 -Wall -Wextra -Wpedantic -Werror -O2 -pthread -DFRUKI_HAVE_OPUS fruki_audio.cpp xapu.cpp test_xapu.cpp -lopus -o prova-xapu && ./prova-xapu

O teste segue o percurso da página da Microsoft com um sinal nosso e exige as amostras iguais, bit a bit, às da libopus chamada diretamente. Passou no Linux com a libopus 1.4 do sistema e os cabeçalhos da 1.5.2, também com ASan, UBSan e TSan. No Windows x64 só se compilou (clang-cl) e se rodou, por Wine, a versão sem Opus, que recusa tudo.

- Recusas host adicionais: pacote acima de 1276 bytes e endereço final exclusivo do arena são recusados antes da cópia; fila cheia é examinada antes de copiar o comando. A identidade do handle e o contador cumulativo não dão a volta (esgotamento retorna `XAPU_E_NO_DEVICE_RESOURCES`). Uma chamada que já obteve a referência mas só alcança a trava depois do fechamento é recusada. O chamador continua responsável por não acessar os dados brutos simultaneamente ao desconectar; nenhum ponteiro retornado fica válido após desconectar.
