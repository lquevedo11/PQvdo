# Fruki áudio host (experimental, CPU)
Implementação independente em C++17. Não contém código de ports ou jogo, não exporta XApu/XDsp, não acessa memória de console nem reproduz mídia. O host usa sinais matemáticos neutros em memória somente para verificar processamento; nenhuma saída de áudio reproduzida ou gravada.

## Código próprio e comportamento
- API **interna** Fruki: Host / Job / Result / Mode / Status; enumerações não possuem valores Xbox.
- Uma instância por fluxo; fila FIFO limitada a 1..64 comandos em voo, contando resultados ainda não retirados. Worker conserva ordem, buffer de entrada e saída de propriedade da Fruki, entrega sequência e erros explícitos. Não retorna sucesso para operação desconhecida. A admissão é separada do resultado de execução. Ativação, processamento, reset, desativação, consulta e fechamento drenado.
- FFT radix-2 complexa e IFFT com normalização 1/N (512/1024/2048). PCM mono/estéreo intercalado; espectro completo em pares real/imaginário por bin/canal; IFFT só admite sinal reconstruído real. Formato **Fruki**, não formato binário XDSP.
- Convolução FIR causal streaming mono/estéreo em blocos 512/1024, mesma resposta impulsional **no domínio do tempo** nos canais, até 4096 coeficientes, histórico entre blocos. Não interpreta filtros de hardware em domínio de frequência. Não implementa envelope do hardware.
- Opus opcional via biblioteca oficial externa. Decodifica uma unidade de pacote, PCM float mono/estéreo a 48 kHz; limite conservador de pacote 1276 bytes e janela de saída 120..5760 frames. Reset via OPUS_RESET_STATE. Sem PLC/FEC, sem concatenação, sem alegar cobertura de todos os pacotes Xbox. Sem Opus compilado retorna unsupported.
- Conversão PCM/Opus com HSRC, envelopes, ACP/DSP hardware e comandos não implementados retornam unsupported.

## Matriz de contratos públicos (referência, não ABI)
| Fonte Microsoft | Contrato descrito | Na Fruki |
|---|---|---|
| [XApuConnect](https://docs.xbox.com/reference/audio/xapu/functions/xapuconnect), [ConnectOutputParameters](https://docs.xbox.com/reference/audio/xapu/structs/xapuconnectoutputparameters) | Cliente gerencia streams, memória compartilhada alinhada, evento opcional | Host por fluxo e memória com propriedade local; não mapeia baseData, não oferece evento Win32 Xbox |
| [XApuEnqueueCommand](https://docs.xbox.com/reference/audio/xapu/functions/xapuenqueuecommand), [XApuDequeueResult](https://docs.xbox.com/reference/audio/xapu/functions/xapudequeueresult), [XApuDisconnect](https://docs.xbox.com/reference/audio/xapu/functions/xapudisconnect) | Comandos/resultados e limite, fila drenada, erros de pendência | FIFO próprio e close drena; sem códigos HRESULT, structs ou ordinais Xbox |
| [XApuCommandType](https://docs.xbox.com/reference/audio/xapu/enums/xapucommandtype), [XApuDecodeConvertCommand](https://docs.xbox.com/reference/audio/xapu/structs/xapudecodeconvertcommand) | Activate, Process, Reset, Deactivate; decode e conversão; truncamento e offsets | Operações de vida útil próprias e decode Opus real; falta estado hardware, ajustes de pitch/offset, residual, pré-roll e eventos/coalescing |
| [XApuProcessType](https://docs.xbox.com/reference/audio/xapu/enums/xapuprocesstype), [XAPU overview](https://docs.xbox.com/build/console-features/audio/overviews/xapu-overview) | DecodeOpus, DecodeConvertOpus, ConvertPCM; conversão de alta qualidade | DecodeOpus parcial via libopus; HSRC e combinação não implementados |
| [XDspActivationParameters](https://docs.xbox.com/reference/audio/xdspaudio/structs/xdspactivationparameters), [XDspSubmitCommand](https://docs.xbox.com/reference/audio/xdspaudio/functions/xdspsubmitcommand) | FFT/IFFT blocos 512/1024/2048; convolução blocos 512/1024; buffers registrados, status de sequência | Mesmos tamanhos usuais com cálculo CPU real, estado local, espectro/layout próprios |
| [XDspCommand](https://docs.xbox.com/reference/audio/xdspaudio/structs/xdspcommand), [XDspActivationOptions](https://docs.xbox.com/reference/audio/xdspaudio/enums/xdspactivationoptions), [XDspSubmitCommandWithEnvelope](https://docs.xbox.com/reference/audio/xdspaudio/functions/xdspsubmitcommandwithenvelope) | Rampa de escala, polar, multiplicadores, envelope e resposta de impulso em frequência | Não aceita esses formatos como se compatíveis fossem; falta normalização/packing exatos, formato espectral de convolução, envelopes, status/ABI |
| [XAPU Errors](https://docs.xbox.com/reference/audio/xapu/enums/xapuerrors), [XDSP API](https://docs.xbox.com/reference/audio/xdspaudio/xdspaudio_members) | Erros e contratos console | Status internos próprios, sem emular HRESULT nem afirmar que códigos ou structs correspondem |

O que vem dos contratos oficiais: requisitos de fluxo, fila, vida útil, famílias de operações e tamanhos de bloco. O algoritmo, API, layout, sincronização e testes foram escritos para a Fruki. A ABI de console, event timing e equivalência numérica com DSP/HSRC de hardware devem ser confirmados à parte com dados autorizados. Nenhuma licença ou entitlement simulado.

## Dependências e teste
Opcional: [Opus oficial](https://github.com/xiph/opus), documentação [decoder](https://opus-codec.org/docs/opus_api-1.5/group__opus__decoder.html). Headers de referência verificados em tag v1.5.2, blobs opus.h eadeda75a098b37f13dea8d38b589e2d70117ebc, opus_types.h 7cf675580ffb0ad9ba7b040a5c03eb2828910486, opus_defines.h cd8f4dde867ccdea4efb7f434c8e3cc4eddb2d05. A biblioteca é dependência externa BSD, não incorporada à implementação original. LICENSE-OPUS.txt preserva a licença da referência. Não inclui binário nem headers externos neste ZIP.

Linux com desenvolvimento padrão:
```
g++ -std=c++17 -Wall -Wextra -Wpedantic -Werror -O2 -pthread fruki_audio.cpp test_audio.cpp -o prova-audio && ./prova-audio
# Quando libopus-dev oficial estiver disponível:
g++ -std=c++17 -Wall -Wextra -Wpedantic -Werror -O2 -pthread -DFRUKI_HAVE_OPUS fruki_audio.cpp test_audio.cpp -lopus -o prova-opus && ./prova-opus
```
A prova aqui usou os headers públicos fixados em diretório separado e libopus.so.0 instalada (link -Wl,-l:libopus.so.0). Não instalou nada. Windows MSVC: compilar as duas fontes /std:c++17 /EHsc; para Opus acrescentar definição FRUKI_HAVE_OPUS, include/opus e biblioteca Win64 legítima. Esta receita Windows não foi executada.

Resultado observado Linux:
PASS real Opus encode/decode/reset/corruption
PASS FIFO/capacity, FFT/IFFT, FIR cross-block/reset, unsupported, close
PASS FIFO/capacity, FFT/IFFT, FIR cross-block/reset, unsupported, close (sem Opus)

A prova do teste não atravessa carregador Fruki nem GTA, não mede FPS, não mede latência de hardware, não toca áudio. O ganho aqui é processamento CPU real com infraestrutura de fila reutilizável. Ainda não é integração console.
