# Fruki: heap interno de áudio (host)

Módulo C++17 independente, sem dependências externas. Não está conectado a `fruki.exe`, nem à tabela de imports. Não abre PE, DLL, jogo, arquivos protegidos, nem acessa hardware. Não acrescenta exports com nomes do console.

## Escopo
O objeto único do processo reserva um arena de bytes na criação explícita; aloca blocos reais, disjuntos, alinhados, inicializados e liberáveis, com reutilização do espaço e geração única por alocação. A capacidade limita a soma dos blocos e a fragmentação; não equivale a reserva física ou garantia de RAM residente pelo SO. A memória é normal de processo, sem alteração de políticas de cache. A criação rejeita políticas não implementadas. A arena vive até o encerramento normal do processo.

Dois identificadores, ambos com geração não reutilizada: `HostAddress` tem o endereço numérico de processo (diagnóstico, **não** um ponteiro a ser desreferenciado) e `AudioAddress` tem o deslocamento no arena, **não** um endereço físico. A conversão preserva offsets interiores válidos em ambos os sentidos, aceita só blocos vivos, rejeita cruzamentos e endereços externos. `valid` verifica alinhamento do endereço de memória normal. `AudioAddress.offset` não tem promessa de alinhamento físico: o host alinha o endereço real, não uma suposta APU. Leitura e escrita copiam dados sob mutex, sem emprestar ponteiros. A liberação requer o início e a geração correta; invalida ambos os identificadores. Nenhuma operação faz mapeamento físico. Nenhum acesso externo à arena por ponteiros é suportado.

## Proveniência e limites
Implementação original FRUKI, escrita a partir de documentação pública Microsoft, consultada 30/12/2026 (folhas atualizadas 11/11/2026), sem copiar código, estruturas binárias, constantes, cabeçalhos ou implementação de terceiros. O repositório de referência `fruki-registro-modulos-exp` foi lido; o arquivo LICENSE não foi localizado pela API. Entrega para integração no projeto do titular, sem acrescentar licença de redistribuição. A semântica interna e os erros são próprios.

| Referência pública | Cobertura real, não ABI |
|---|---|
| [ApuCreateHeap](https://docs.xbox.com/reference/audio/apu/functions/apucreateheap) | heap único e capacidade explícita; não implementa heap não-cacheado nem default implícito |
| [ApuAlloc](https://docs.xbox.com/reference/audio/apu/functions/apualloc) | tamanho positivo, potência de dois >=4, alocação real e duas visões; não é memória de APU |
| [ApuFree](https://docs.xbox.com/reference/audio/apu/functions/apufree) | libera bloco da arena, invalida identificadores; erro explícito para interior, inválido, duplo free |
| [ApuHeapGetState](https://docs.xbox.com/reference/audio/apu/functions/apuheapgetstate), [ApuHeapState](https://docs.xbox.com/reference/audio/apu/structs/apuheapstate) | contagem, tamanhos próprios, perda por padding mínimo e maior bloco com alinhamento 4; maior alinhamento pode diminuir o disponível |
| [ApuIsVirtualAddressValid](https://docs.xbox.com/reference/audio/apu/functions/apuisvirtualaddressvalid) | valida ownership, geração, faixa e alinhamento de host |
| [ApuMapApuAddress](https://docs.xbox.com/reference/audio/apu/functions/apumapapuaddress), [ApuMapVirtualAddress](https://docs.xbox.com/reference/audio/apu/functions/apumapvirtualaddress) | conversão reversível intra-bloco para recursos próprios; não aceita APU_ADDRESS nem os ponteiros de chamadas externas |
| [AcpHalCreate](https://docs.xbox.com/reference/audio/acphal/functions/acphalcreate), [IAcpHal](https://docs.xbox.com/reference/audio/acphal/interfaces/IAcpHal/iacphal) | fonte conceitual do ownership de recursos; não há HAL, flowgraph, DSP, sincronização de hardware ou áudio reproduzido |

A descrição de ApuCreateHeap sugere inicialização default por chamada anterior a qualquer método; ApuHeapGetState diz devolver erro antes da criação. Não escolhemos arbitrariamente comportamento de console: nosso contrato exige criação explícita, e consulta anterior retorna `not_created`. O tamanho aproximado do heap default não é implementado. Cache não controlável é rejeitado, não simulado. Não há HRESULTs, APU_ADDRESS, SHAPE, assinaturas de export, ABI, suporte a import, intermediário gráfico nem tradução de áudio. O módulo pode ser útil para um fluxo host autorizado, com adaptador futuro validado separadamente. Não anuncia suporte ao Xbox.

## Verificar
Em Linux GCC:
```sh
g++ -std=c++17 -O2 -Wall -Wextra -Werror -Wpedantic -pthread heap.cpp test_heap.cpp -o fruki-audio-heap-test
./fruki-audio-heap-test
```
O teste verifica inicialização, criação única, ausência de cache não suportado, alinhamento, erros e saída limpa, roundtrip com offset, leitura/escrita e limites, falsa geração/ponteiro, free duplo/interior, zero no reuso, falha por capacidade, métricas e 300 ciclos em três threads. A compilação otimizada e ASan+UBSan passaram na nuvem Linux; LeakSanitizer desabilitado porque o executor usa ptrace. Sem teste Windows, hardware, entrada `fruki.exe programa`, jogo ou integração; não há adaptador executável no checkout consultado.
