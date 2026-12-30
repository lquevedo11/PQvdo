# Fruki: layout 2D RDNA2 experimental (não é DLL do Xbox)

Este módulo portátil calcula o tamanho e os endereços de elementos de
superfícies 2D (inclusive arrays e mip chains) em layouts linear, standard e
display de 256 B, 4 KiB e 64 KiB, sem XOR de bancos/pipes. O elemento pode ser
um texel ou bloco 4x4 (BC, sem decodificar). Converte elementos entre linhas e
o layout com checagem de entrada.

## Procedência

Reimplementação Rust do subconjunto 2D do algoritmo de Holy Interoperability
(copyright 2026 mewiof, licença MIT), revisão fixa
[9eca5bc5af03e20a77a98d6c022fa34d61dcb197](https://github.com/mewiof/Holy-Interoperability/commit/9eca5bc5af03e20a77a98d6c022fa34d61dcb197),
usando padrões e regras de `core/libs/gpu_layout.{h,cpp}` e vetores de teste
`tests/unit/test_gpu_layout.cpp`. A licença original acompanha este módulo
em `LICENCAS/Holy-Interoperability-MIT.txt`. O original declara usar as regras
AMD addrlib (MIT, Mesa `src/amd/addrlib`) e comparar o resultado com Navi 21,
sem pipe-bank XOR. Os vetores do teste são **publicados pelo Holy**, que os
atribui ao AMD addrlib. A Fruki não executou a biblioteca AMD nem comparou com
um console; conferiu à parte os padrões de endereço com a tabela pública da AMD
(`prova/padroes_rdna2.py`): iguais nas 450 linhas de RDNA2. O modo display de
4 bytes **difere** da tabela de RDNA1, que este módulo não atende. Não se alega sala limpa sobre
este módulo: a derivação algorítmica e os vetores são explicitamente atribuídos.
Também verificamos a licença MIT dos arquivos públicos AMD Addrlib na
[revisão c5e800072 do GPUOpen PAL](https://github.com/GPUOpen-Drivers/pal/tree/c5e800072a32f68b6ccc4422936d96167c6e0728/src/core/imported/addrlib).
Os avisos de direitos autorais AMD estão em `LICENCAS/AMD-addrlib-MIT.txt`
como atribuição de origem indireta. Nenhum arquivo de implementação AMD foi
importado diretamente. Distribuições que usem o módulo devem conservar os
avisos MIT correspondentes e este registro de procedência.

Nenhum shader, arquivo do jogo, SDK Xbox, DLL privada ou código de carregador
foi importado. A derivação externa é a descrita acima.

## Limites

- 2D, 1..16384 texels por dimensão e camadas, mip count válido para a extensão,
  1/2/4/8/16 bytes por elemento, blocos 1x1 ou 4x4, uma amostra.
- Não implementa 3D, MSAA, XOR de pipe/banco, metadados de compressão de
  render targets/depth/stencil, multiplanos, layouts mistos ou formatos não
  representáveis pelos elementos básicos. Modos não suportados são recusados
  sem aproximação PC. Não recebe descritores Xbox, não exporta biblioteca de console,
  não interpreta ABI privada, não abre jogo.
- É cálculo de endereçamento relativo e reorganização de buffers próprios. Não
  é prova de renderização nem prova de desempenho em GPU. Para integração com
  uma origem de dados autorizada, ainda faltam o contrato binário, a seleção
  de modo, configuração de hardware específica e testes independentes.

## Verificação

- `cargo test --offline -p fruki-core`: 38 testes preexistentes e 7 novos;
  os novos verificam 13 vetores upstream de tamanho, cauda e hash dos endereços,
  endereços manuais, ida/volta de buffers com padding, 490 descrições de
  superfícies sem alias entre elementos, limites, erros e extensão máxima.
- `cargo check --offline -p fruki-core --tests --target x86_64-pc-windows-gnu`:
  checagem de tipos e compilação intermediária para Windows x64 passou. Não houve
  execução Windows ou hardware.
- `cargo test --offline -p fruki-core --release --test fruki_texture_layout`:
  os 7 testes passam também em modo otimizado.
