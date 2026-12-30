#!/usr/bin/env python3
"""Compila a árvore oficial fixada com o backend HTTP Linux e a prova Fruki separada."""
import argparse
import concurrent.futures
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import sys

REVISAO = '6240847ef7aeef195baa87f1d0927bbb64f8c855'
CLONE = 'https://github.com/microsoft/libHttpClient.git'
AQUI = Path(__file__).resolve().parent

def rodar(args, cwd=None):
    subprocess.run([str(x) for x in args], cwd=cwd, check=True)

def consultar(args, cwd=None):
    return subprocess.check_output([str(x) for x in args], cwd=cwd, text=True).strip()

def main():
    p = argparse.ArgumentParser()
    p.add_argument('upstream', type=lambda v: Path(v).resolve(strict=True))
    p.add_argument('saida', type=lambda v: Path(v).resolve())
    p.add_argument('--jobs', type=int, choices=range(1, 9), default=3)
    arg = p.parse_args()
    fonte, saida = arg.upstream, arg.saida
    if consultar(['git', 'rev-parse', 'HEAD'], fonte) != REVISAO:
        raise SystemExit('Revisao Microsoft diferente da fixada')
    if consultar(['git', 'status', '--porcelain', '--untracked-files=no'], fonte):
        raise SystemExit('Fonte Microsoft modificada; use checkout limpo')
    if saida == fonte or fonte in saida.parents or saida == AQUI or AQUI in saida.parents:
        raise SystemExit('Use diretorio de saida externo a ambas as arvores')
    saida.mkdir(parents=True, exist_ok=True)
    comum = (fonte/'Build/libHttpClient.CMake/GetCommonHCSourceFiles.cmake').read_text()
    linux = (fonte/'Build/libHttpClient.Linux/CMakeLists.txt').read_text()
    # Lista de unidades proveniente do próprio build suportado. Sem WebSocket, que não é escopo desta prova HTTP.
    arquivos = re.findall(r'\$\{PATH_TO_ROOT\}/(Source/[^" ]+\.cpp)"', comum)
    arquivos += re.findall(r'\$\{PATH_TO_ROOT\}/(Source/[^" ]+\.cpp)"', linux[:linux.index('if (NOT HC_NOWEBSOCKETS)')])
    if len(arquivos) != 30 or len(set(arquivos)) != 30:
        raise SystemExit('Lista de unidades upstream diferente da revisão validada')
    flags = ['g++', '-std=c++17', '-O1', '-fPIC', '-DHC_NOWEBSOCKETS=1',
             '-DHC_TRACE_BUILD_LEVEL=HC_PRIVATE_TRACE_LEVEL_VERBOSE', '-pthread']
    flags += ['-I'+str(fonte/x) for x in ['Include', 'Include/httpClient', 'Source', 'Source/Common', 'Source/HTTP', 'Source/Logger']]
    flags += shlex.split(consultar(['pkg-config', '--cflags', 'libcurl']))
    def compilar(arquivo):
        obj = saida/(arquivo.replace('/', '-')+'.o')
        rodar(flags + ['-c', str(fonte/arquivo), '-o', str(obj)])
        print('compilado', arquivo, flush=True)
        return obj
    with concurrent.futures.ThreadPoolExecutor(max_workers=arg.jobs) as pool:
        objetos = list(pool.map(compilar, arquivos))
    biblioteca = saida/'libHttpClient.Linux.so'
    rodar(['g++', '-shared', '-pthread', '-o', biblioteca, *objetos,
           *shlex.split(consultar(['pkg-config', '--libs', 'libcurl'])), '-lz'])
    for nome in ('LICENSE.md', 'NOTICE.txt', 'ThirdPartyNotices.txt'):
        shutil.copy2(fonte/nome, saida/('Microsoft-libHttpClient-'+nome))
    prova = saida/'prova-http'
    rodar(['g++', '-std=c++17', '-Wall', '-Wextra', '-Wpedantic', '-Werror',
           '-DHC_NOWEBSOCKETS=1', '-DHC_TRACE_BUILD_LEVEL=HC_PRIVATE_TRACE_LEVEL_VERBOSE',
           '-I'+str(fonte/'Include'), AQUI/'fruki_http.cpp', AQUI/'prova_http.cpp',
           '-L'+str(saida), '-Wl,-rpath,'+str(saida), '-l:libHttpClient.Linux.so', '-pthread', '-o', prova])
    rodar([sys.executable, AQUI/'loopback.py', prova])

if __name__ == '__main__':
    main()
