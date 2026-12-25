# Polar 0.3.1

Camada de compatibilidade que roda no PC a versão de Xbox Series de GTA VI. For Padre Quevedo.

Aqui não há jogo, nem arquivo do jogo: só o programa e o código dele. É preciso ter a própria cópia.

A Polar é uma versão modificada da VODKA 0.9.2 com peças da larp-more-better 0.8.1, do LarpSandwich Native 0.1.7-beta e da Beddie 2.0. O que mudou e quem fez cada parte está em [CREDITOS.md](CREDITOS.md). Licença [GPL-3.0-or-later](LICENSE), a mesma dos projetos de origem, sem garantia.

## Situação

Só o código, ainda sem programas para baixar. A versão pronta para usar é a do ramo [polar-0.3.0](https://github.com/lquevedo11/PQvdo/tree/polar-0.3.0).

Mudanças desde a 0.3.0

- Sombras de partículas passam a valer no próximo início. Cada variante de reflexos brutos protege a primeira ligação ao driver separadamente.
- O log resume CPU, filas da placa, apresentação e memória a cada cinco segundos. O veredito repetitivo dos reflexos fica no nível DEBUG.
- Dois testes opcionais vêm desligados. `LARP_UI_HALF=1` reduz alvos elegíveis da interface em saídas de até 1080p com memória compartilhada entre alvos. Pode afetar mapa e textos. `LARP_RESIDENCY_PRIORITY=1` eleva a prioridade de texturas dedicadas de geração de quadros, reconstrução e nitidez com orçamento apertado.

- Em processador com núcleos P e E (Core 5 210H), o trabalho de fundo do driver não fica mais preso a dois núcleos E. É o principal suspeito de uma queda dentro do driver da NVIDIA (621.47); falta confirmar jogando. `LARP_DRIVER_THREADS=1` prende de novo. No Ryzen nada muda.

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

Foi como saíram os programas desta versão, no Ubuntu 24.04. Precisa de `clang`, `lld` e `llvm` 18, `cmake`, `ninja`, `nasm`, `wine64` e do Rust.

1. Do NuGet, extrair em uma pasta, a `MSVC`: `VisualCppTools.Community.VS2017Layout` 14.11.25547 em `vc`, `Microsoft.Windows.SDK.CPP` 10.0.28000.3231 em `sdk` e `Microsoft.Windows.SDK.CPP.x64` 10.0.28000.3231 em `sdkx64`.
2. Criar `$MSVC/bin/clang-cl`, atalho para o `clang` 18, `$MSVC/bin/lib.exe`, atalho para o `llvm-lib`, e a pasta `$MSVC/lc/lib`. Rodar `scripts/linux/atalhos1.py` e depois `scripts/linux/atalhos2.py`.
3. Do `Microsoft.Windows.SDK.CPP` 10.0.26100.7705, tirar `dxc.exe`, `dxcompiler.dll` e `dxil.dll` de `c/bin/10.0.26100.0/x64`. `DXC_EXE` aponta para o `dxc.exe`.
4. `MSVC=<pasta> DXC_EXE=<dxc.exe> scripts/linux/compilar.sh ryzen`, ou `intel`.

## PGO

O PGO é uma compilação guiada por uma medição do jogo rodando. São três passos, sempre com este código e o mesmo compilador:

1. `compilar.sh ryzen medicao` faz a versão de medição. Ela é mais lenta que a normal.
2. Jogar de 20 a 30 minutos com ela. As medições ficam em `C:\PolarBuild\pgo-data`.
3. Juntar com `llvm-profdata merge -o polar.profdata *.profraw` e compilar com `compilar.sh ryzen polar.profdata`.

## Pasta do programa

`polar.exe` precisa ter ao lado a pasta `shader-replace`, que a compilação deixa em `target`, e as bibliotecas do `get-runtimes.ps1`.
