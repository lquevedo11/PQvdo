#!/usr/bin/env python3
"""Apaga do polar.exe os comentários de código que falam dos projetos de origem.

O exe leva parte do próprio código como texto, porque as chaves dos caches de shaders saem dele. A chave
do tradutor descarta os comentários (`hash_source_normalized`, em crates/larp-gpu/src/shader_cache.rs):
trocá-los por espaços, sem mudar o tamanho, não mexe nela. No código-fonte os créditos continuam inteiros.

uso: python scripts/limpa-exe.py polar.exe
"""
import re
import sys
from pathlib import Path

MARCA = re.compile(rb"vodka|more-better|skuza|tequila|whiskey|larp ?city|gtahub", re.I)
# Entram em chaves de cache com os comentários: apagá-los faria refazer as texturas e os pipelines salvos.
FICAM = {"bcpack.rs", "pipeline.rs"}
ESPACO = b" \t\n\x0c\r"


def separa(t):
    """O texto que entra na chave e os trechos de comentário, com as regras de `hash_source_normalized`."""
    norma, comentarios, i, n, dentro, branco = bytearray(), [], 0, len(t), 0, True
    while i < n:
        b = t[i]
        if dentro:
            norma.append(b)
            if b == 0x5C and i + 1 < n:
                norma.append(t[i + 1])
                i += 2
                continue
            if b == dentro:
                dentro = 0
            branco = False
            i += 1
        elif t.startswith(b"//", i):
            fim = t.find(b"\n", i)
            fim = n if fim < 0 else fim
            comentarios.append((i, fim))
            i = fim
        elif t.startswith(b"/*", i):
            inicio, nivel, i = i, 1, i + 2
            while i < n and nivel:
                passo = {b"/*": 1, b"*/": -1}.get(t[i:i + 2], 0)
                nivel += passo
                i += 2 if passo else 1
            comentarios.append((inicio, i))
            if not nivel and not branco:
                norma.append(0x20)
                branco = True
        elif b in ESPACO:
            if not branco:
                norma.append(0x20)
                branco = True
            i += 1
        else:
            if b == 0x22 or b == 0x27 and i + 2 < n and (t[i + 1] == 0x5C or t[i + 2] == 0x27):
                dentro = b
            norma.append(b)
            branco = False
            i += 1
    return bytes(norma).rstrip(b" "), comentarios


def limpa(t):
    novo = bytearray(t)
    norma, comentarios = separa(t)
    for a, z in comentarios:
        novo[a:z] = bytes(c if c in b"\r\n" else 0x20 for c in t[a:z])
    assert len(novo) == len(t) and separa(bytes(novo))[0] == norma, "a chave do cache mudaria"
    return bytes(novo)


def main(exe):
    raiz = Path(__file__).resolve().parents[1] / "crates"
    dados, achados = bytearray(exe.read_bytes()), 0
    for fonte in sorted(raiz.rglob("*.rs")):
        texto = fonte.read_bytes()
        if fonte.name in FICAM or not MARCA.search(texto):
            continue
        limpo, i = limpa(texto), dados.find(texto)
        achados += i >= 0
        while i >= 0:
            dados[i:i + len(texto)] = limpo
            i = dados.find(texto, i + len(texto)) if limpo != texto else -1
    assert achados, "nenhum texto no exe: ele é deste código-fonte, ou já foi limpo?"
    exe.write_bytes(dados)
    print(f"{exe}: comentários apagados em {achados} textos")


if __name__ == "__main__":
    main(Path(sys.argv[1]))
