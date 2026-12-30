#!/usr/bin/env python3
"""Cruza nomes importados com as folhas públicas de catalogo.tsv.

    python contratos/cruzar.py lista.txt [nomes]

Um por linha: `funcao` ou `biblioteca!funcao`. Só lê os dois arquivos, sem rede.
Mostra contagens; os nomes, só com `nomes`, para a saída poder ser contada a
outros sem dizer de que programa é.
"""
import collections
import pathlib
import sys

# Ver CONTRATOS.md. O que não está aqui tem folha e não foi avaliado.
ESTADO = {
    "audio/xapu": "contrato completo para DecodeOpus; escrito em audio-host/xapu.cpp",
    "audio/xdspaudio": "ABI publicada; falta o formato do espectro",
    "audio/apu": "assinaturas; faltam APU_ADDRESS, os flags e os erros",
    "audio/acphal": "assinaturas; faltam a tabela e o processador",
    "system/xmem": "parcial; XMemAlloc não tem folha",
    "system/dstorage": "assinaturas; depende do D3D12 do console",
    "graphics/d3d12": "folhas de métodos; faltam criação do dispositivo e tabelas",
}


def main():
    if len(sys.argv) not in (2, 3) or (len(sys.argv) == 3 and sys.argv[2] != "nomes"):
        sys.exit(__doc__)
    folhas = collections.defaultdict(list)
    for linha in pathlib.Path(__file__).with_name("catalogo.tsv").read_text(encoding="utf-8").splitlines():
        if not linha.startswith("#"):
            familia, nome, _, folha = linha.split("\t")
            folhas[nome.lower()].append((familia, folha))
    grupos = collections.defaultdict(list)
    for linha in pathlib.Path(sys.argv[1]).read_text(encoding="utf-8-sig").splitlines():
        nome = linha.strip()
        if nome:
            achadas = folhas.get(nome.rsplit("!", 1)[-1].lower(), [])
            familias = sorted({f for f, _ in achadas})
            grupos[" ou ".join(familias) or "sem folha pública"].append((nome, achadas))
    for grupo, itens in sorted(grupos.items(), key=lambda g: -len(g[1])):
        print(f"{len(itens):4}  {grupo}: {ESTADO.get(grupo, 'com folha, não avaliada') if itens[0][1] else 'nem ABI nem comportamento'}")
        if len(sys.argv) == 3:
            for nome, achadas in itens:
                print("      ", nome, *(f for _, f in achadas))
    print(f"{sum(map(len, grupos.values())):4}  no total")


if __name__ == "__main__":
    main()
