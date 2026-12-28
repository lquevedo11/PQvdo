# Polar 0.3.4: manifesto

Marcas: **MEDIDO**, **INFERIDO DO CÓDIGO**, **HIPÓTESE**. Módulos e interfaces em [PPA.md](PPA.md).

## Base

| | Commit | Programa conferido |
| --- | --- | --- |
| Base: 0.3.3 (`polar-0.3.3`) | `b0f4677`, código em `c9a61dd` | MEDIDO: o `polar.exe` instalado é o do zip publicado |
| Referência: 0.3.0 (`polar-0.3.0`) | `9bd1894` | MEDIDO: idem |

Nada da 0.4.0 entrou.

## Mudanças

| Mudança | Arquivos | Vem | Chave | Prova |
| --- | --- | --- | --- | --- |
| Causa de cada pausa no log | `ppa.rs`, `list/thin.rs`, `stall.rs`, `host.rs` | ligada, só mede | `LARP_PPA_LOG=0` desliga | MEDIDO: menos de 1 µs por quadro, 0,12 por envio, 0,18 por espera e 0,02 por pedaço traduzido, na versão sem otimização |

Nenhuma mudança desta versão altera a imagem ou a ordem do trabalho. Não há chave experimental nova, porque nenhum ajuste passou no ensaio.

## O que os logs mostram

Quatro partidas de 26 e 27/12/2026 no Core 5 210H + RTX 4050 6 GB + 16 GB, driver 621.47. Rotas livres, não repetidas: servem para achar suspeitos, não para declarar vencedor.

- MEDIDO: acima do orçamento da placa, o quadro mediano da 0.3.3 é 3% a 8% mais rápido que o da 0.3.0 na mesma faixa de desenhos. Exemplo: 47,7 contra 51,4 ms entre 4000 e 5000 desenhos.
- MEDIDO: os picos da 0.3.3 são piores. O p99 vai de 71,3 para 76,4 ms na mesma faixa, e as pausas de 100 ms ou mais passam de 143 para 182 por hora.
- MEDIDO: a espera pelos tradutores é dona de 51% a 70% das pausas de 100 a 200 ms. De 21% a 38% das pausas não tinham dono.
- MEDIDO: com menos RAM livre há mais pausas. Na partida de 3,4 h da 0.3.0: 1,5 por minuto com 1,5 a 2,5 GB livres, 2,5 com 1 a 1,5 GB e 4,8 com 0,6 a 1 GB, com quase os mesmos desenhos. A 0.3.3 repete a tendência em uma de duas partidas. É coincidência medida; a causa é HIPÓTESE. Os campos `faltas_de_pagina` e `paginas_do_disco` existem para responder isso.
- MEDIDO: `pso_wait` aparece em 11 das 219 pausas causadas pelos tradutores na 0.3.3.

## Auditoria do que a 0.3.3 mudou

| Mudança da 0.3.3 | Conclusão |
| --- | --- |
| Leitores soltos dos núcleos E | INFERIDO DO CÓDIGO: continuaram 4, em prioridade normal, agora nos mesmos núcleos do jogo. Suspeito dos picos. Ensaiado, sem ganho; ver abaixo |
| Escape contra espera infinita | INFERIDO DO CÓDIGO: passou a valer no 210H, porque os leitores deixaram de ter núcleos próprios. Mantido |
| Prioridade dos 174 MB de todo quadro | Sem efeito visível nos logs. Mantida |
| Páginas vazias fora da RAM | MEDIDO: devolveu pouco, 34 MB. Nenhuma prova de dano. Mantida, com `LARP_TRIM_EMPTY_PAGES=0` |
| Limite de partículas e mais descritores | INFERIDO DO CÓDIGO: evitam pedidos inválidos. Não são ganho de velocidade. Mantidos |
| Quatro peças desligadas em AMD | Continua suspeita, sem log do Ryzen para confirmar |

## Regressões conhecidas

Os picos da 0.3.3 continuam na 0.3.4. Falta saber a causa, e é isso que esta versão mede.

## Ensaios feitos e recusados

No Core 5 210H, sem o jogo, com o ar da máquina livre e 12 threads disputando. São ensaios, não medições de jogo.

| Ideia | Resultado MEDIDO no ensaio | Decisão |
| --- | --- | --- |
| 2 leitores + 2 ajudantes no lugar de 4 | lote dos tradutores, p99: 20,2 → 20,0 ms (igual). Leitura, p99: 38 → 195 ms | recusada, código retirado |
| Leitores presos nos núcleos E, como na 0.3.0 | lote dos tradutores, p99: 20,2 → 20,0 ms (igual). Leitura, p99: 38 → 46 ms | recusada, fica como na 0.3.3 |
| Tradutores sempre acima do normal | quadro, mediana: 57 → 62 ms e, com mais carga, 30 → 86 ms | recusada, fica a regra atual |
| Leitura de arquivo com prioridade de memória baixa | 500 MB do jogo parados, depois de ler 3 GB: 1,1 a 1,5 mil páginas voltaram do disco na prioridade normal, 1,9 mil na baixa | recusada, sem ganho |

## Descartado sem ensaio

| Ideia | Motivo |
| --- | --- |
| Mudar cache, reuso ou preparo de pipelines | as pausas medidas não vêm daí |
| Subir o orçamento da placa | fora do pedido, e o uso já passa do orçamento |
| Prender tradutores nos núcleos rápidos | `LARP_THIN_CORES=fast` já existe; só vale testar se `rodando_e_ms` for alto |
| Um só programa para Intel e AMD | cada pacote usa instruções do seu processador, e o launcher já escolhe. O medidor detecta o tipo de núcleo na hora e serve aos dois |

## Próximo passo com fundamento

O gargalo é código nosso rodando no processador, o tipo de caso que o PGO atende. O LTO completo já está ligado. O PGO precisa de uma partida de 20 a 30 minutos com a versão de medição. O ganho é HIPÓTESE até ser medido.
