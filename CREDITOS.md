# Créditos e licença

A Polar 0.4.0 é uma versão modificada, em dezembro de 2026, dos projetos abaixo. Ela sai sob a mesma licença deles, a **GPL-3.0-or-later** (arquivo `LICENSE`), e o código completo acompanha cada versão.

- **[LarpSandwich Native](https://git.gtahub.st/MochaMishu/LarpSandwich_Native)** 0.1.7-beta (`8f9599c`), de MochaMishu, sobre o **Hustler**, de CoinTosser: a base inteira, o motor nativo.
- **[VODKA](https://git.gtahub.st/skuza/vodka)** 0.9.2 (`330ec304`), de skuza e colaboradores: `title_opt.rs`, os trechos do jogo trocados por outros mais baratos.
- **[larp-more-better](https://git.gtahub.st/larp-more-better/larp-more-better)** 0.8.1 (`82a3657`): `spinfix.rs` (esperas curtas), `occlusion.rs` (teste de visibilidade em AVX2) e `reserve.rs` (memória da placa pedida como mínimo), este de davemathews12, ideia do [clancy-larp](https://github.com/ka1qux/clancy-larp) 1.10.
- **[AMER](https://github.com/MorizBrasco/amer)** 5.2.7, de MorizBrasco, por meio da **[Beddie](https://github.com/faernn/beddie-port)** 2.0, de faernn: os valores do ray tracing leve (`light_rays.rs`).

O que a Polar mudou: a junção das peças acima, painéis F9 e F10 em português e com as cores da bandeira do Rio Grande do Sul, nomes, ajustes de fábrica para os PCs em que ela roda e os iniciadores `PREPARAR.cmd` e `JOGAR.cmd`.

A bandeira dos painéis é de Srfortes, em domínio público: [Bandeira do Rio Grande do Sul.svg](https://commons.wikimedia.org/wiki/File:Bandeira_do_Rio_Grande_do_Sul.svg), no Wikimedia Commons.

## Créditos da base

Texto original do LarpSandwich Native 0.1.7-beta, em inglês.

### The engine

**Hustler was made by CoinTosser. All credit for it goes to them.** This project starts from version d137 (their commit `a053b8d5b`), uploaded by skodar at [git.gtahub.st/skodar/CoinTosser](https://git.gtahub.st/skodar/CoinTosser), GPL-3.0-or-later. Its own README is kept in [docs/README-HUSTLER.md](docs/README-HUSTLER.md).

Hustler began as a fork of these projects, all GPL-3.0-or-later:

- **[VODKA](https://git.gtahub.st/skuza/vodka)** by skuza and its contributors (from v0.7.0). Its README, with its own long list of credits, is kept in [README-VODKA.md](README-VODKA.md).
- **larp**, the Xbox Series compatibility layer VODKA is a fork of, and [larp-frontier](https://git.gtahub.st/cuddlyblanket/larp-frontier) by CuddlyBlanket and contributors.

Source files keep their notices, and comments that name where a change came from are left as they were.

### Made for LarpSandwich Native

- The tool that makes the graphics pack from the player's own game (`tools/pack`)
- Bringing DLSS, Ray Reconstruction, frame generation, Reflex, DLSS 5 and HDR into Hustler's renderer
- Keeping the graphics driver's shader compiling out of the game's way (`driver_threads.rs`)
- The launcher, and the F9 and F10 overlays on this engine

### From other builds and projects

| Source | What it gave | Where |
|---|---|---|
| **larp and VODKA** | How DLSS and DLSS Frame Generation are set up and fed | `render/upscaler/ngx.rs`, `render/generate.rs` |
| **Beer 0.13.0 (Foxhound)** | Ray Reconstruction guides, raw reflections, full-size reflections | `render/upscaler/rays.rs`, `engine/reflections.rs`, `by_hash/raw_reflections.rs` |
| **[Fidelity](https://git.gtahub.st/808squigg/Fidelity) (808squigg)** | Raw reflections, and the port of Foxhound's work | the same files |
| **rickestrickster (larp fork)** | Ray Reconstruction inputs | `render/upscaler/rays.rs` |
| **larp-rt-ultra** | Reflection tracing | `engine/reflections.rs` |
| **[jaxe](https://git.gtahub.st/MrEikka/jaxe) (MrEikka)**, GPL-3.0 | XeSS Frame Generation started from it | `render/xess.rs` |
| **[openNR](https://github.com/clshortfuse/openNR) (clshortfuse)**, by way of VODKA | How DLSS 5 is set up and fed | `render/neural.rs` |
| **[VI-Ultrawide](https://github.com/outcome/VI-Ultrawide) v0.1.9 (outcome)** | Ultrawide and 16:10 resolutions | `engine/wide.rs` |
| **[RenoDX](https://github.com/clshortfuse/renodx) (clshortfuse and contributors)**, MIT | HDR tone mapping and grading | `shaders/hdr/` |
| **[RHI](https://github.com/RankFTW/RHI) (RankFTW)**, GPL-3.0 | Switching Windows HDR on for the game and off again | `render/hdr.rs` |
| **crsN (Nightlight Fix)**, GPL-3.0-or-later | Only some rooms lit at night | `render/night.rs`, `emit/window_rooms.rs` |
| **[KetcappDev](https://github.com/KetcappDev/Larp-Universal-Rain-Fix)**, MIT, with Enlil and kGierek | Rain fix | `engine/rain.rs` |
| **[sov87](https://github.com/sov87/larp-weather-fix)**, GPL-3.0-or-later | Weather fix | `engine/weather.rs` |
| **LarpCeption** | The first design of the performance overlay and the settings menu | `panels/`, `launcher/` |
| **[Darner](https://git.gtahub.st/TrustNo1/Darner)** | The overlay's painter, ported from a panel in a Darner branch | `panels/canvas.rs` |
| **Feroz** | The PS5 Pro preset (V2) | `launcher/` |

Paths under `render/`, `engine/` and `panels/` are in `crates/hustler-pc/src/`; `emit/` and `by_hash/` are in `crates/larp-shader/src/`.

Something of yours is here and not credited, or credited wrongly? Open an issue and it will be fixed.

### Libraries

See [THIRD-PARTY.txt](THIRD-PARTY.txt).

