#!/usr/bin/env python3
"""Compara os padrões de `fruki_texture_layout.rs` com a tabela pública da AMD para RDNA2.

    padroes_rdna2.py <gfx10SwizzlePattern.h>

O cabeçalho (MIT) não está aqui; é o do commit c5e8000 do PAL:
https://github.com/GPUOpen-Drivers/pal/blob/c5e800072a32f68b6ccc4422936d96167c6e0728/src/core/imported/addrlib/src/gfx10/gfx10SwizzlePattern.h
Do byte 256 em diante a regra (Y e X alternados) está repetida aqui; no Rust quem a prova são os vetores.
"""
import re, sys
from pathlib import Path

amd = Path(sys.argv[1]).read_text()
rust = (Path(__file__).parent.parent / "nucleo/src/fruki_texture_layout.rs").read_text()

def tabela(nome):
    i = amd.index("{", amd.index(nome + "[")) + 1
    linhas = re.findall(r"^[ \t]*\{([^}]*)\}", amd[i:amd.index("\n};", i)], re.M)
    return [[x.strip() for x in l.split(",") if x.strip()] for l in linhas]

def nossos(nome):
    bloco = rust.split(f"const {nome}: [&[u8]; 5] = [")[1].split("\n];")[0]
    return [[int(x) for x in l.split(",")] for l in re.findall(r"&\[([^\]]*)\]", bloco)]

partes = [tabela(f"GFX10_SW_PATTERN_NIBBLE{n}") for n in ("01", "2", "3")]
total = erros = 0
for modo, padroes in (("S", nossos("STANDARD")), ("D", nossos("DISPLAY"))):
    for bloco, bits in (("256", 8), ("4K", 12), ("64K", 16)):
        for n, linha in enumerate(tabela(f"GFX10_SW_{bloco}_{modo}_RBPLUS_PATINFO")):
            indices = [int(x) for x in linha[1:4]]
            deles = sum((p[i] for p, i in zip(partes[:(bits - 4) // 4], indices)), [])
            meu = ["0"] * (n % 5) + [f"X{c}" if c < 16 else f"Y{c - 16}" for c in padroes[n % 5]]
            for b in range(8, bits):
                eixo = "XY"[b % 2 == 0]
                meu.append(eixo + str(sum(c[0] == eixo for c in meu)))
            total += 1
            erros += meu != deles
print(f"{total} padrões da AMD, {erros} diferentes")
sys.exit(erros > 0 or total != 450)
