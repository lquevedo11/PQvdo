# Hustler

**Made by CoinTosser.** All credit for Hustler goes to them. This is a cleaned copy of version d137 (their commit `a053b8d5b`), uploaded by skodar.
Hustler stands on VODKA (skuza and its contributors) and larp; see "Where it comes from, and the licence" below.

Changed in this copy (2026-12-23): folder paths of the author's PC were taken out of notes, comments and test code, and `shaders/` (the game's own
shaders, rewritten; nothing that is compiled uses them) and `.github/` were left out. The program's code is as it was.

**It does not run from this repository alone.** It needs your own copy of the game (Xbox Series build 1.0.2.1), and `render.pack` with `render.pipelines`,
which hold the game's translated shaders. Those are game content, so they are not here, and nothing here makes them.

Build: `cargo build --release --locked -p hustler-game` (Rust 1.98.1, Visual C++ build tools). Put `hustler.exe` and `hustler_game.dll` from
`target/release` in `bin\`, then `MAKE.cmd` makes `bin\larp.exe` from your own game, and `START.cmd` starts it.

Hustler makes a PC program of one title's Xbox Series executable, from a copy you supply. The title's own code runs as it is, since both machines
have the same kind of processor. What it asked the console for is Windows code of ours: its renderer makes ordinary Direct3D 12 calls, and its
memory, files, window, input, sound and saves are those of a PC program. No console is imitated, and nothing is translated while it runs.

This repository contains no game files, game code, game assets, saves, caches or proprietary SDK binaries.

| | |
|---|---|
| `apps/game` | `hustler_game.dll`, in which the title's PC program begins, and `hustler.exe`, which makes that program: `hustler pc-program <the title's executable> <the program>` |
| `crates/hustler-pc` | the renderer, and what the title asks of its system: `docs/PC_RENDER.md`, `docs/PC_SYSTEM.md` |
| `crates/hustler-input` | controllers, keyboard and mouse |
| `crates/hustler-sound` | waves, streams and reverb |
| `crates/larp-*` in the workspace | parts below these that know of no console: executables and how their code is changed, the title's containers and settings, texture and sound formats |

`docs/history` has what is over: how the way here went, and what was tried.

## Where it comes from, and the licence

Hustler began as a fork of [VODKA](https://github.com/skuza-oss/vodka) (from its v0.7.0, by skuza and its contributors), which is itself a fork of
`larp`, an Xbox Series compatibility layer. The parts of that layer which stood in for the console (`apps/larp`, `crates/larp-gpu`, `larp-hle`,
`larp-shader`, `larp-pipeline`, `larp-ultrawide`) are still in the tree, to look things up; nothing of them is compiled. `README-VODKA.md` and
`CHANGELOG.md` describe them. VODKA's launcher (`launcher/`), its installer and release scripts (`scripts/`) and its Linux scripts (`linux/`) are
neither built nor used.

Licence: GPL-3.0-or-later, as VODKA and larp (see `LICENSE`). The credits for VODKA's and larp's code stay with their authors: the source files keep
their notices, and the comments that name where a change came from (VODKA issues, vodka-rdna, larp pull requests) are kept as they are.
