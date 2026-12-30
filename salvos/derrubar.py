#!/usr/bin/env python3
"""Mata a prova no meio da gravação, muitas vezes, e confere o que ficou: derrubar.py <prova-salvos> <pasta vazia, caminho inteiro> [vezes]"""
import random
import subprocess
import sys
import time

prova, pasta, vezes = sys.argv[1], sys.argv[2], int(sys.argv[3]) if len(sys.argv) > 3 else 200
confirmada = 0
for i in range(vezes):
    p = subprocess.Popen([prova, pasta, 'gravar'], stdout=subprocess.PIPE, text=True)
    primeira = p.stdout.readline()
    if not primeira.strip().isdigit():
        sys.exit(f'nao gravou: {primeira}{p.stdout.read()}')
    if i == 0:  # com o espaco aberto por outro processo, abrir e recusado
        r = subprocess.run([prova, pasta, 'conferir', '0'], capture_output=True, text=True)
        if r.returncode != 1 or '80070020' not in r.stdout:
            sys.exit(f'dois processos no mesmo espaco: {r.stdout}{r.stderr}')
    time.sleep(random.uniform(0, 0.03))
    p.kill()
    linhas = [primeira] + p.stdout.readlines()
    p.wait()
    # a ultima linha pode ter sido cortada
    confirmada = max(confirmada, *(int(x) for x in linhas if x.endswith('\n')))
    r = subprocess.run([prova, pasta, 'conferir', str(confirmada)], capture_output=True, text=True)
    if r.returncode:
        sys.exit(f'queda {i}: {r.stdout}{r.stderr}')
print(f'{vezes} quedas, {confirmada} geracoes confirmadas, nenhuma perdida ou pela metade')
