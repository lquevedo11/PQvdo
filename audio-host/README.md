# Fruki audio-host integrado
Dois módulos internos independentes, fonte original preservada.

- [Heap](README-heap.md): arena, ranges e gerações, alocação/liberação e cópias verificadas.
- [DSP e Opus](README-dsp.md): fila FIFO com ciclo de vida, FFT/IFFT, FIR e Opus opcional. Licença externa preservada em LICENSE-OPUS.txt. Nenhuma biblioteca externa ou executável está incluído neste pacote.
- [XAPU](README-xapu.md): as funções públicas de decodificação de Opus do Xbox, para compilar com a fonte.
- test_integracao.cpp: integração via API interna. Lê e escreve PCM float IEEE de 32 bits intercalado (mono/estéreo conforme fluxo), cópias com memcpy, nenhum ponteiro Xbox ou raw pointer desreferenciado. Resultado tem outra alocação com limite independente. O processamento usa buffers possuídos pelo Host, não empréstimo de ponteiro na arena.

## Prova real da integração
Em Linux GCC C++17:
```sh
cd audio-host
g++ -std=c++17 -Wall -Wextra -Wpedantic -Werror -O2 -pthread heap.cpp fruki_audio.cpp test_integracao.cpp -o prova-integracao
./prova-integracao
```
Resultado observado:
```
PASS heap -> PCM -> FFT/IFFT -> heap -> FIR across blocks -> free/stale/reuse; zero live allocations
```
Prova: inicializa arena; aloca entrada e saída; escreve impulso neutro intercalado; recusa escrita fora do bloco; lê através do identificador com geração; executa FFT, escreve o espectro, relê e executa IFFT; grava PCM reconstruído e compara; FIR verifica a cauda em bloco seguinte e separação de canais; libera, rejeita leitura/escrita stale e confirma nova geração no reuso; zero alocações vivas.

Testes individuais preservados: test_heap.cpp (veja receita em README-heap.md) e test_audio.cpp (veja receita e dependência opcional em README-dsp.md). As duas partes foram previamente verificadas separadamente; esta prova integradora compilou as mesmas duas unidades no GCC.

**Escopo:** não ligado a carregador, não expõe ABI Xbox, não faz mapeamento físico, não executa jogo nem áudio audível. Sem teste Windows nesta rodada. Código original de ambos os módulos não foi modificado; só nomes de documentação/teste heap separados. Sem push.
