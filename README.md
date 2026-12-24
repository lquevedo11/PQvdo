# Polar 0.4.0

Faz da versão de Xbox Series de GTA VI um programa de PC, a partir da cópia de quem joga. For Padre Quevedo.

Aqui não há jogo, nem arquivo do jogo: só o programa e o código dele. É preciso ter a própria cópia, na versão 1.0.2.1.

A Polar 0.4.0 é uma versão modificada do LarpSandwich Native 0.1.7-beta, sobre o Hustler, com peças da VODKA 0.9.2, da larp-more-better 0.8.1 e da Beddie 2.0. O que mudou e quem fez cada parte está em [CREDITOS.md](CREDITOS.md). Licença [GPL-3.0-or-later](LICENSE), a mesma dos projetos de origem, sem garantia.

É uma versão de teste.

## Baixar

| Arquivo | Para que serve |
| --- | --- |
| [Polar-0.4.0-ryzen.zip](programas/Polar-0.4.0-ryzen.zip) | Para Ryzen 5000 (Zen 3), com placa de 12 GB ou mais. |
| [Polar-0.4.0-intel.zip](programas/Polar-0.4.0-intel.zip) | Para Core de 13ª geração ou Core 5 210H, com placa de 6 GB. |

Extrair, abrir o `PREPARAR.cmd` e depois o `JOGAR.cmd`. O passo a passo está no LEIA-ME de cada zip.

O `PREPARAR.cmd` faz `bin\polar.exe`, `bin\render.pack` e `bin\render.pipelines` a partir do jogo de cada um. Esses três não se passam a ninguém.

## Compilar

As bibliotecas da NVIDIA, da Intel e da Microsoft não ficam no código: `scripts/get-runtimes.ps1` baixa cada uma do fabricante e confere.

| Processador | `RUSTFLAGS` |
| --- | --- |
| Ryzen 5000 (Zen 3) | `-C target-cpu=znver3` |
| Core de 13ª geração ou Core 5 210H | `-C target-cpu=raptorlake -C target-feature=-kl,-widekl` |

São três programas: `polar-preparar.exe` e `polar_motor.dll` (`apps/game`) e `larp-pack.exe` (`tools/pack`). A pasta `shader-replace` são os arquivos de `shaders/replace` compilados com o dxc 1.8.2502.11. A pasta `pacote` tem os iniciadores e os ajustes de fábrica.

```
cargo build --release --locked -p hustler-game -p larp-pack
```

### Linux

Foi como saíram os programas desta versão, no Ubuntu 24.04. Precisa de `clang`, `lld` e `llvm` 18, `cmake`, `ninja`, `nasm`, `wine64` e do Rust.

1. Do NuGet, extrair em uma pasta, a `MSVC`: `VisualCppTools.Community.VS2017Layout` 14.11.25547 em `vc`, `Microsoft.Windows.SDK.CPP` 10.0.28000.3231 em `sdk` e `Microsoft.Windows.SDK.CPP.x64` 10.0.28000.3231 em `sdkx64`.
2. Criar `$MSVC/bin/clang-cl`, atalho para o `clang` 18, `$MSVC/bin/lib.exe`, atalho para o `llvm-lib`, e a pasta `$MSVC/lc/lib`. Rodar `scripts/linux/atalhos1.py` e depois `scripts/linux/atalhos2.py`.
3. Do `Microsoft.Windows.SDK.CPP` 10.0.26100.7705, tirar `dxc.exe`, `dxcompiler.dll` e `dxil.dll` de `c/bin/10.0.26100.0/x64`. `DXC_EXE` aponta para o `dxc.exe`.
4. `MSVC=<pasta> DXC_EXE=<dxc.exe> scripts/linux/compilar.sh ryzen`, ou `intel`.
