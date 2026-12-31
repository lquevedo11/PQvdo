# Third-party notices

## BCPack BC2 constants and reconstruction (MIT)

The BC2 constants in `crates/fruki-formats/src/bcpack_bc2_tables.rs` and the BC2
reconstruction are adapted from revision `d049001ab9a906588f47868277b77e9a00e27053` of a
third-party project, under this licence:

```
MIT License

Copyright (c) 2026 Xbox2Windows contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## BCPack texture decoding (MIT)

The decoder and its tables in `crates/fruki-formats/src/bcpack.rs`, `crates/fruki-formats/src/bcpack-tables.bin`
and `native/crates/fruki-formats/src/bcpack` take from these projects, each under this licence:

```
MIT License

bcpack-rs (https://github.com/Ahmet-Dedeler/bcpack-rs): Copyright (c) 2026 Ahmet Dedeler
fast-bcpack (https://github.com/SergeAx/fast-bcpack): Copyright (c) 2026 Sergey Aksenov
rANS model tables of silicon-rans (https://github.com/microsoft/silicon-rans): Copyright (c) Microsoft Corporation.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## NVIDIA Image Scaling SDK 1.0.3 (MIT)

The sharpener "NIS": `crates/fruki-gpu/src/nis/` and `native/crates/hustler-pc/shaders/nis/`, unchanged.

The MIT License(MIT)

Copyright(c) 2022 NVIDIA CORPORATION & AFFILIATES. All rights reserved.

Permission is hereby granted, free of charge, to any person obtaining a copy of
this software and associated documentation files(the "Software"), to deal in
the Software without restriction, including without limitation the rights to
use, copy, modify, merge, publish, distribute, sublicense, and / or sell copies of
the Software, and to permit persons to whom the Software is furnished to do so,
subject to the following conditions :

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS
FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER
IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN
CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

## Inter (SIL Open Font License 1.1)

The typeface of the panels and of the windows before the game: `assets/fonts/Inter-Regular.ttf` and `assets/fonts/Inter-SemiBold.ttf`, unchanged, compiled
into both programs (`native/crates/fruki-pc/src/panels/f1/overlay/dfont.rs`, `apps/base/src/preload_ui.rs`).

Copyright (c) 2016 The Inter Project Authors (https://github.com/rsms/inter)

This Font Software is licensed under the SIL Open Font License, Version 1.1. The licence is in
`assets/fonts/Inter-LICENSE.txt`, which goes with every release, and is also available with a FAQ at
http://scripts.sil.org/OFL

## Other code under the MIT License

- AMD FidelityFX CAS (GPUOpen-Effects/FidelityFX-CAS, `ffx_cas.h`; `cas.hlsl` in `native/crates/fruki-pc/shaders/` and `crates/fruki-gpu/src/sharpen/`), changed: Copyright (c) 2020 Advanced Micro Devices, Inc. All rights reserved.
- AMD FidelityFX RCAS, of FSR 1 (GPUOpen-Effects/FidelityFX-FSR, `ffx_fsr1.h`; `rcas.hlsl` in the same folders), changed: Copyright (c) 2021 Advanced Micro Devices, Inc. All rights reserved.
- AMD Anti-Lag 2.0 SDK (numbers and structures in `native/crates/fruki-pc/src/render/antilag.rs`): Copyright (c) 2024 Advanced Micro Devices, Inc. All rights reserved.
- Meritline by SumoNoir (https://github.com/iamdopamine/Meritline, commit 5659723; achievements page, button glyphs and pause menu entries, see NOTICE.md), changed: Copyright (c) 2026 SumoNoir
- gta6master (https://github.com/oakboat/gta6master; call layout, by way of ImpulseTriggersVI by okone1995): Copyright (c) 2026 gta6master contributors
- DriveLab (https://codefloe.com/eswrg1243124srg/DriveLab; wheel slip, by way of ImpulseTriggersVI): Copyright (c) 2026 DriveLab contributors
- Larp Universal Rain Fix by KetcappDev (https://github.com/KetcappDev/Larp-Universal-Rain-Fix; `native/crates/fruki-pc/src/engine/rain.rs`, by way of Enlil's rain fix): Copyright (c) 2026 Larp-Universal-Rain-Fix contributors

```
MIT License

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## AMD's address library, addrlib, as shipped in Mesa (MIT)

The texture layouts in `crates/fruki-formats/src/texture.rs` and `native/crates/fruki-formats/src/texture.rs` follow it.

```
Copyright (C) 2007-2026 Advanced Micro Devices, Inc. All rights reserved.
SPDX-License-Identifier: MIT

Permission is hereby granted, free of charge, to any person obtaining a
copy of this software and associated documentation files (the
"Software"), to deal in the Software without restriction, including
without limitation the rights to use, copy, modify, merge, publish,
distribute, sublicense, and/or sell copies of the Software, and to permit
persons to whom the Software is furnished to do so, subject to the
following conditions: the above copyright notice and this permission
notice shall be included in all copies or substantial portions of the
Software. THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED.
```

## Opcode names of Mesa's ACO compiler (MIT)

The table in `crates/fruki-shader/src/gfx10/opcodes.rs` is generated from Mesa's `src/amd/compiler/aco_opcodes.py` (mesa-22.3.0).

```
Copyright (c) 2018 Valve Corporation

Permission is hereby granted, free of charge, to any person obtaining a
copy of this software and associated documentation files (the "Software"),
to deal in the Software without restriction, including without limitation
the rights to use, copy, modify, merge, publish, distribute, sublicense,
and/or sell copies of the Software, and to permit persons to whom the
Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice (including the next
paragraph) shall be included in all copies or substantial portions of the
Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.  IN NO EVENT SHALL
THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS
IN THE SOFTWARE.
```

## FFmpeg (LGPL-2.1-or-later, used here under GPL-3.0-or-later as that licence allows)

The decoder of the console's XMA2 sound (`crates/fruki-formats/src/xma.rs`, and the same under `native/`) follows libavcodec/wmaprodec.c, and its tables (`xma/tables.rs`) are converted from libavcodec/wmaprodata.h (https://ffmpeg.org). Changed for this program. The text of the GNU General Public License is in [LICENSE](LICENSE).

```
wmaprodec.c:  Copyright (c) 2007 Baptiste Coudurier, Benjamin Larsson, Ulion
              Copyright (c) 2008 - 2011 Sascha Sommer, Benjamin Larsson
wmaprodata.h: Copyright (c) 2007 Baptiste Coudurier, Benjamin Larsson, Ulion
              Copyright (c) 2008 - 2009 Sascha Sommer
```
