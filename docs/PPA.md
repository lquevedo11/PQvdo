# Polar Performance Architecture (PPA)

Camada interna de desempenho da Polar 0.3.4, sobre a arquitetura da 0.3.3. Não troca o tradutor de D3D12X nem traz o motor da 0.4.0.

Cada afirmação abaixo leva uma marca: **MEDIDO** (número de log ou de teste), **INFERIDO DO CÓDIGO** (o código faz isso, o efeito não foi medido) ou **HIPÓTESE**.

## Módulos

| Módulo | O que é na 0.3.4 | Onde |
| --- | --- | --- |
| Performance Intelligence | **Novo.** Diz a causa de cada pausa | `larp-gpu/src/ppa.rs` |
| Dynamic Work Scheduler | Já existia, sem mudança: tipo de núcleo, prioridade dos tradutores só quando o envio espera, leitores e ajudantes. Dois ajustes foram ensaiados e recusados | `list/thin.rs`, `placement.rs`, `dstorage.rs` |
| Intelligent Streaming Engine | Já existia, sem mudança: classes de prioridade, idade da leitura, limite de memória em trânsito, escape contra espera infinita | `dstorage.rs`, `mips` |
| Adaptive Resource Manager | Já existia, sem mudança: orçamento da placa, residência, ordem de devolução da RAM | `cardmem.rs`, `residency.rs`, `ram.rs`, `emptypages.rs` |
| Pipeline Optimization System | Já existia, sem mudança: cache, reuso, proteção da primeira ligação | `pipeline/`, `drivercache.rs` |

Quatro módulos ficaram sem código novo de propósito. Refazer o que já existe criaria dois sistemas para a mesma coisa, e nenhuma medição ou ensaio mostrou ganho:

- **Pipelines.** MEDIDO: nas duas partidas da 0.3.3, só 11 das 219 pausas de 100 ms ou mais causadas pelos tradutores tinham espera por pipeline.
- **Memória da placa.** MEDIDO: uso mediano de 5480 MB para um orçamento perto de 4950 MB. Subir o orçamento foi descartado. Baixar o uso mexe na imagem.
- **Streaming.** O atraso de textura relatado na 0.3.1 e na 0.3.2 segue com a causa aberta. O medidor novo mostra a fila de leitura no instante de cada pausa.

## Performance Intelligence

Interface, em `ppa.rs`:

| Função | Quem chama |
| --- | --- |
| `Seen::started`, `Seen::here` | cada tradutor, ao nascer e antes de cada pedaço |
| `Watch::begin` / `end` | o envio, em volta de cada espera por uma lista |
| `waited` | o envio, quando ele mesmo traduz ou espera outro envio |
| `sent` | o envio, quando as listas dele estão prontas |
| `frame` | o medidor de quadros, uma vez por quadro |

Linha `Polar PPA: pausa`, uma por quadro acima de `LARP_HITCH_MS` (65 ms):

| Campo | Significado |
| --- | --- |
| `dono` | a parte que tomou 40% do quadro ou mais, senão `misto` |
| `propria_ms` | o envio traduziu listas ele mesmo |
| `fila_ms` | a lista esperava um tradutor livre |
| `driver_ms` | o tradutor estava no driver, ligando um pipeline |
| `pipeline_ms` | o tradutor fazia ou esperava um pipeline |
| `anotada_ms` | o tradutor estava em outra espera conhecida (trava, placa, disco) |
| `parado_ms` | o tradutor ficou menos de 25% do tempo no processador |
| `rodando_p_ms`, `rodando_e_ms` | o tradutor trabalhava, em núcleo rápido ou em núcleo E |
| `antes_de_enviar_ms`, `entre_envios_ms` | tempo do próprio jogo |
| `faltas_de_pagina` | vezes que o PC buscou uma página fora do lugar durante o quadro, quase sempre na própria RAM |
| `paginas_do_disco` | páginas que o Windows leu do disco durante o quadro |
| `leituras_na_fila`, `leitura_mais_velha_ms` | a fila de texturas naquele instante |

Linha `Polar PPA: minuto, por quadro`: as mesmas contas por minuto, com as faltas de página e as páginas do disco nos quadros normais e nas pausas separadas.

Limites: cada espera é olhada no começo e no fim, e dura no máximo 5 ms. O tempo vai inteiro para a causa vista. As duas contas de página são do PC todo, e a leitura de texturas também entra em `paginas_do_disco`. Um tradutor `parado` pode estar sem processador, à espera do disco ou em uma espera que ninguém anota; as páginas ajudam a separar.

`LARP_PPA_LOG=0` desliga.

## Dynamic Work Scheduler: o que foi ensaiado

Ensaios sintéticos, sem o jogo, no Core 5 210H. MEDIDO para os ensaios; que o jogo se comporte igual é HIPÓTESE. Os números estão em [MANIFESTO-0.3.4.md](MANIFESTO-0.3.4.md).

1. **Menos leitores de textura disputando os núcleos rápidos** (2 normais e 2 ajudantes no lugar de 4). Os tradutores não ficaram mais rápidos e a leitura mais lenta piorou de 38 para 195 ms. Recusado: traria de volta a textura atrasada.
2. **Tradutores sempre acima do normal.** A espera do envio cai, mas o quadro inteiro demora mais, porque o jogo grava as listas mais devagar. A regra atual, que só sobe a prioridade quando o envio espera, foi a melhor das três. Mantida.
