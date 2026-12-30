# Polar 0.3.5

Camada de compatibilidade que roda no PC a versão de Xbox Series de GTA VI. For Padre Quevedo.

Aqui não há jogo, nem arquivo do jogo: só o programa e o código dele. É preciso ter a própria cópia.

A Polar é uma versão modificada da VODKA 0.9.2 com peças da larp-more-better 0.8.1, do LarpSandwich Native 0.1.7-beta, da Beddie 2.0 e da VODKA Continued 1.1.1. O que mudou e quem fez cada parte está em [CREDITOS.md](CREDITOS.md). Licença [GPL-3.0-or-later](LICENSE), a mesma dos projetos de origem, sem garantia.

## Baixar

| Arquivo | Para que serve |
| --- | --- |
| [Polar-0.3.5-ryzen.zip](programas/Polar-0.3.5-ryzen.zip) | Para Ryzen 5000 (Zen 3). |
| [Polar-0.3.5-intel.zip](programas/Polar-0.3.5-intel.zip) | Para Core de 13ª geração ou Core 5 210H. |

O passo a passo está no LEIA-ME de cada zip. As somas SHA-256 estão em [Polar-0.3.5-SHA256SUMS.txt](programas/Polar-0.3.5-SHA256SUMS.txt) e, arquivo por arquivo, no [manifesto](programas/Polar-0.3.5-manifesto.json).

## 0.3.7

| Programa | Para quem |
| --- | --- |
| [Polar-0.3.7-intel.zip](programas/Polar-0.3.7-intel.zip) | Alienware, Core 5 210H (Raptor Lake). |
| [Polar-0.3.7-ryzen.zip](programas/Polar-0.3.7-ryzen.zip) | Ryzen 7 5700X (Zen 3). |

Parte da 0.3.5-fg1; nada da 0.3.6 entrou aqui. **Ainda não foi testada no jogo.** Somas em [Polar-0.3.7-SHA256SUMS.txt](programas/Polar-0.3.7-SHA256SUMS.txt) e, arquivo por arquivo, no [manifesto](programas/Polar-0.3.7-manifesto.json). No Windows, `scripts\compilar.ps1 intel` ou `ryzen` compila cada pacote.

| Mudança | Onde | Chave que volta ao que era |
| --- | --- | --- |
| O cache de shaders da NVIDIA ganha uma pasta só da Polar (`%LOCALAPPDATA%\Polar\dxcache`), de até 10 GB | `nvprofile.rs`, `drivercache.rs` | `LARP_DXCACHE_MB=0`; outro número muda o limite |
| Geração de quadros DLSS: as chamadas ao Streamline e a apresentação da imagem não se cruzam mais, e ela desliga em ordem ao minimizar, trocar de janela ou mudar o tamanho | `streamline.rs`, `dlssfg.rs`, `host.rs` | não tem |
| A geração DLSS não descarta mais o quadro anterior a cada pedido do jogo, só quando houve corte de câmera | `dlssfg.rs` | não tem |
| O DLSS usa pelo menos 16 posições de amostra por ciclo, e 32 com Ray Reconstruction, como pede o manual da NVIDIA (antes, 8 em resolução cheia) | `dlss.rs` | `LARP_DLSS_JITTER_32=0` ou `1` fixa o mínimo em 16 ou 32 |
| Shaders já usados que não couberam na memória ao abrir são carregados depois, aos poucos | `pipeline/make/later.rs` | `LARP_PRELOAD_LATER=0` |
| Mais duas quedas do próprio jogo evitadas: na tela de título (`+0x56edab`) e em listas vazias de missões (`+0x3de39f1`) | `kind_lookup_guard.rs`, `parachute_guard.rs` | `LARP_KIND_LOOKUP_GUARD=0` e `LARP_SCRIPT_GUARD=0` |
| O registro da queda diz quais threads estavam ligando um pipeline, e qual | `stall.rs`, `crash.rs` | não tem |
| Duas paradas do próprio jogo deixam de fechá-lo (`+0x31f50` na abertura e `+0x2279daa`) | `crash.rs` | não tem |
| O log avisa quando o driver da NVIDIA é da série 621 | `nvprofile.rs` | não tem |

- O cache próprio precisa de `polar.exe nvprofile` aberto **uma vez como administrador, na mesma conta do Windows que joga**. A partida seguinte já usa a pasta nova e recompila os shaders. Se o perfil da NVIDIA já apontar para outra pasta, ela fica.
- `LARP_DXCACHE_MB=0` não desfaz o que já foi gravado: para isso, apagar o perfil `larp` no NVIDIA Profile Inspector.
- A correção da geração DLSS ataca uma causa possível da queda no driver: o log de um dos PCs trazia o aviso do Streamline de que `slDLSSGGetState` precisa andar junto com a apresentação. Quem fez a correção também não conseguiu reproduzir a queda, então só o jogo confirma.
- Ficou de fora a leitura dos vértices do ray tracing direto do driver (0,26 GB a menos em 4K na VODKA Continued): mexe nos shaders e não havia placa NVIDIA para conferir a imagem.
- Driver: nos relatos da VODKA Continued, 340 de 954 PCs com driver 621 caíram dentro dele, contra 5 de 75 com o 617. Ela recomenda o 617.42.

## 0.3.5-fg1: ajuste da geração de quadros

Este ramo, `polar-0.3.5-fg1`, é a 0.3.5 publicada (`29ac23f`) mais **um commit**. Ainda **não foi testado no jogo**. Fica fora do catálogo do launcher, e a 0.3.5 não muda.

| Pacote | Processador |
| --- | --- |
| [Polar-0.3.5-fg1-ryzen.zip](programas/Polar-0.3.5-fg1-ryzen.zip) | Para Ryzen 5000 (Zen 3). |
| [Polar-0.3.5-fg1-intel.zip](programas/Polar-0.3.5-fg1-intel.zip) | Para Core de 13ª geração ou Core 5 210H. |

- **O defeito:** a geração só se considerava em foco se a janela da frente fosse exatamente a da imagem. Com outra janela da própria Polar na frente, o DLSS não tentava voltar e o FSR parava de gerar.
- **O ajuste** (`dlssfg.rs`): janela da própria Polar conta como foco, menos o console do log e menos com o jogo minimizado. Outro programa na frente continua sendo perda de foco, sem tentativas de religar.
- **No log:** a linha `DLSS frame generation: running` ganhou `foreground=` `Shown`, `Ours`, `Other` ou `Nothing`.
- **Não corrige** a queda dentro de `SetPipelineState` no driver da NVIDIA. A causa não foi provada e nenhuma chave mudou de padrão.

Somas em [Polar-0.3.5-fg1-SHA256SUMS.txt](programas/Polar-0.3.5-fg1-SHA256SUMS.txt) e, arquivo por arquivo, no [manifesto](programas/Polar-0.3.5-fg1-manifesto.json). O log destes programas mostra `commit="29ac23f7d15f+fg1"`: um commit não pode levar o próprio hash dentro do programa. O manifesto traz o hash das árvores `apps/` e `crates/`, que se confere com `git rev-parse HEAD:apps HEAD:crates`.

## Candidata de teste

A 0.3.5 parte da 0.3.3 e ainda **não foi testada no jogo**. A 0.3.3 continua no ramo dela e não muda. Nada da 0.3.4 entrou aqui.

## O que mudou da 0.3.3

| Mudança | Onde | Medida |
| --- | --- | --- |
| Depois que um pipeline passa de 4 s de espera, ele não segura mais até 0,5 s em cada quadro seguinte | `pipeline/make.rs` | teste automático |
| Uma fila de envio ocupada não impede mais as outras de soltar memória | `heapfeed.rs` | teste automático |
| A conversão de texturas pelo processador agrupa as fatias uma vez só | `mips.rs` | agrupar 10 níveis de 256 fatias: 304 µs para 42 µs |
| A arrumação da memória da placa monta o índice antes da trava | `mips/maintenance.rs` | 4000 buscas em 64 blocos: de 79 a 111 µs para 20 a 33 µs |
| O primeiro espaço livre de uma página é achado por bits | `pager.rs` | 7 a 10 ns para 2 ns |

As medidas são das funções isoladas, não do jogo, e somam pouco em um quadro: não são promessa de FPS. As três últimas são do Foguetero.

Em teste, desligadas:

| Chave | O que faz |
| --- | --- |
| `LARP_POLAR_POOL_RESIDENCY=1` ou `2` | com a placa cheia, os blocos dos alvos de desenho saem por último; no `2`, os outros também saem primeiro |
| `LARP_D3D12_BG_MODE=forget` | o driver esquece a cada segundo o que mediu, para testar se a queda em `SetPipelineState` vem da recompilação em segundo plano |

`LARP_DEFER_LISTS=0` já existia. Com ela, o próprio jogo traduz as listas de desenho, em vez dos threads da Polar. A Tequila e a Beddie vêm assim porque mediram menos engasgos em outros PCs. Na Polar ainda não foi medido, e o padrão não mudou. O log agora diz quando está desligada.

## O que já vinha da 0.3.3

| Mudança | Onde | Chave que volta ao que era |
| --- | --- | --- |
| Em processador com 4 a 7 núcleos E (Core 5 210H), a leitura de texturas usa qualquer núcleo | `dstorage.rs` | `LARP_DSTORAGE_ECORES=1` |
| De 13 a 16 threads (Ryzen 7 5700X) e nos híbridos acima, uma leitura atrasada ganha prioridade | `dstorage.rs` | `LARP_DSTORAGE_STARVATION_GUARD=0` |
| Os 174 MB da placa que todo quadro lê pedem prioridade alta | `residency.rs` | `LARP_RESIDENCY_TITLE_HEAP=0` |
| Com menos de 6 GB de RAM livre, blocos do jogo que só têm zeros saem da RAM | `emptypages.rs` | `LARP_TRIM_EMPTY_PAGES=0` |
| Uma partícula de explosão não pede mais trabalho do que a placa aceita de uma vez | `draw.rs`, `indirect.rs` | não tem |
| Mais vagas para os desenhos de cada lista | `descriptor/host.rs` | não tem |
| Com processador AMD, quatro peças da 0.3.0 vêm desligadas | `lib.rs` (`amd_cpu`) | `LARP_SPINFIX=1`, `LARP_DRIVER_THREADS=1`, `LARP_CARD_HEAP_AHEAD=1`, `LARP_CARD_RESERVE=1` |

As seis primeiras vêm da VODKA Continued. Nenhuma foi medida ainda nos PCs da Polar. A última atende a relatos de áudio ruim e memória que cresce no Ryzen a partir da 0.3.0; a causa é suspeita, não provada.

## O que já vinha da 0.3.2

- Com pouca RAM, procura o cache da NVIDIA mesmo quando a última busca não achou nada.
- O registro de congelamento separa a espera pela vez (`FirstBindWait`) da chamada ao driver (`SetPipelineState`), também nos passes da própria camada.
- Coletor do PGO: um arquivo por gravação, só com o jogo. O log mostra o commit de que o programa saiu (na 0.3.3 aparecia "desconhecido"; ela saiu do c9a61dd).

## O que já vinha da 0.3.1

- Em processador com núcleos P e E (Core 5 210H), o trabalho de fundo do driver não fica preso a dois núcleos E. `LARP_DRIVER_THREADS=1` prende de novo.
- Sombras de partículas valem no próximo início. Cada variante de reflexos brutos protege a primeira ligação ao driver separadamente.
- O log resume CPU, filas da placa, apresentação e memória a cada cinco segundos.
- Dois testes opcionais vêm desligados. `LARP_UI_HALF=1` reduz alvos da interface em saídas de até 1080p e pode afetar mapa e textos. `LARP_RESIDENCY_PRIORITY=1` eleva a prioridade de texturas da geração de quadros, da reconstrução e da nitidez com orçamento apertado.

## Compilar

As bibliotecas da NVIDIA, da AMD, da Intel e da Microsoft não ficam no código: `scripts/get-runtimes.ps1` baixa cada uma do fabricante e confere.

| Processador | `RUSTFLAGS` |
| --- | --- |
| Ryzen 5000 (Zen 3) | `-C target-cpu=znver3` |
| Core de 13ª geração ou Core 5 210H | `-C target-cpu=raptorlake -C target-feature=-kl,-widekl` |

### Windows

Precisa do Rust (a versão está em `rust-toolchain.toml`), do Visual Studio Build Tools com C++ x64 e do kit do Windows 10.0.26100, que traz o compilador de shaders 1.8.2502.11. Outra versão dele muda os shaders. A variável `DXC` aponta para o `dxc.exe`.

```
cargo build --release -p larp
python scripts/limpa-exe.py target/release/polar.exe
```

### Linux

Os programas desta versão saíram daqui, no Ubuntu 24.04. Precisa de `clang`, `lld` e `llvm` 18, `cmake`, `ninja`, `nasm`, `wine64` e do Rust.

1. Do NuGet, extrair em uma pasta, a `MSVC`: `VisualCppTools.Community.VS2017Layout` 14.11.25547 em `vc`, `Microsoft.Windows.SDK.CPP` 10.0.28000.3231 em `sdk` e `Microsoft.Windows.SDK.CPP.x64` 10.0.28000.3231 em `sdkx64`.
2. Criar `$MSVC/bin/clang-cl`, atalho para o `clang` 18, `$MSVC/bin/lib.exe`, atalho para o `llvm-lib`, e a pasta `$MSVC/lc/lib`. Rodar `scripts/linux/atalhos1.py` e depois `scripts/linux/atalhos2.py`.
3. Do `Microsoft.Windows.SDK.CPP` 10.0.26100.7705, tirar `dxc.exe`, `dxcompiler.dll` e `dxil.dll` de `c/bin/10.0.26100.0/x64`. `DXC_EXE` aponta para o `dxc.exe`.
4. `MSVC=<pasta> DXC_EXE=<dxc.exe> scripts/linux/compilar.sh ryzen`, ou `intel`.

## PGO

O PGO é uma compilação guiada por uma medição do jogo rodando. São três passos, sempre com este código e o mesmo compilador:

1. `compilar.sh ryzen medicao` faz a versão de medição. Ela é mais lenta que a normal.
2. Jogar de 20 a 30 minutos com ela. As medições ficam em `C:\PolarBuild\pgo-data`.
3. De cada partida, usar só o arquivo de maior número (`polar-<pid>-<n>.profraw`): cada um já traz a partida inteira até ali, e juntar os anteriores contaria o começo várias vezes. Se o último não abrir, usar o anterior. Depois, `llvm-profdata merge -o polar.profdata <um arquivo por partida>` e `compilar.sh ryzen polar.profdata`.

## Pasta do programa

`polar.exe` precisa ter ao lado a pasta `shader-replace`, que a compilação deixa em `target`, e as bibliotecas do `get-runtimes.ps1`.
