# Releases

the base releases are announced on [the base/releases](the base). Old GitHub, Codeberg and CodeFloe links are out of date.

- **What a release is:** `base.exe` alone. There is no zip, no Linux package and no launcher scripts; the replacement shaders are inside the exe. NVIDIA's DLSS and AMD's FSR files are downloaded by the first start when you say yes (or later with `base.exe get-dlss` / `base.exe get-fsr`).
- **Where to get it:** `base.exe` is attached to each release page, and posted in the #releases channel on the Fluxer server ([fluxer.gg/tvbi7U5D](https://fluxer.gg/tvbi7U5D)).
- **Names:** releases are named by date, `vYYYY.MM.DD.NN` (for example `v2026.12.14.02`). The first lines of a log name the build.
- **Update notice:** at each start base asks the repository once, in the background, whether a newer release exists. If one does, the console and a line at the top of the picture say so. Nothing is downloaded. `FRUKI_MOTOR_UPDATE_CHECK=0` turns it off; test builds are never told to update.

## Updating

1. Close the game.
2. Replace `base.exe` in your game folder with the new one.
3. Start it. The first start of a new `base.exe` preloads the shaders earlier runs used (the **Preparing shaders** window); let it finish, or press **Play now**.

Saves, settings, profiles and the shader cache stay where they are (`%LOCALAPPDATA%\base`, or the folders picked in **F1 > Tools > Folders**). Setup for a first install: [Setup and quick start](setup-and-quickstart.md). Linux: [Linux / Proton](linux-proton.md).

## Reporting a problem

Use **F1 > Zip logs for a bug report** (or `base.exe zip-logs`), check the zip, and attach it to an issue at [the base/issues](the base) or post it on the Fluxer server. Say which release you play.
