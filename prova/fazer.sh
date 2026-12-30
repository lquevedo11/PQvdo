#!/bin/bash
# Faz o que o cargo embute e o repositório não guarda, em gerado/: os shaders e
# os módulos de prova. Roda antes do cargo, no Linux ou no Git Bash do Windows.
# Pede no PATH: clang-cl, llvm-lib e lld-link; e no ambiente:
#   DXC      o dxc da Microsoft
#   INCLUDE  cabeçalhos do SDK do Windows;  LIB  as bibliotecas de importação
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p gerado/meio
# O Git Bash trocaria argumentos com cara de caminho; aqui todos são relativos.
export MSYS2_ARG_CONV_EXCL='*'
for s in cs_6_0:Preencher:cs_preencher vs_6_0:Vertice:vs_vertice ps_6_0:Pixel:ps_pixel; do
  IFS=: read -r perfil entrada nome <<<"$s"
  "$DXC" -nologo -T "$perfil" -E "$entrada" -Vn "$nome" -Fh "gerado/meio/$nome.h" prova/cena.hlsl
  # O cabeçalho do dxc traz a listagem em comentário; fica só a tabela.
  sed -n '/^const unsigned char/,$p' "gerado/meio/$nome.h" | tr -d '\r'
done > gerado/cena.h
for s in vs_6_0:Vertice:vs ps_6_0:Pixel:ps; do
  IFS=: read -r perfil entrada nome <<<"$s"
  "$DXC" -nologo -T "$perfil" -E "$entrada" -Fo "gerado/painel_$nome.dxil" d3d12/src/painel.hlsl
done
for s in cs_6_0:Encher vs_6_0:Vertice ps_6_0:Pixel; do
  IFS=: read -r perfil entrada <<<"$s"
  "$DXC" -nologo -T "$perfil" -E "$entrada" -Fo "gerado/interfaces_${perfil%%_*}.dxil" prova/interfaces.hlsl
done
"$DXC" -nologo -T cs_6_5 -E Lancar -Fo gerado/raios_cs.dxil prova/raios.hlsl
printf 'LIBRARY fruki.dll\nEXPORTS\n fruki_relato\n fruki_tamanho\n fruki_apresentar\n fruki_placa\n fruki_controle\n' > gerado/meio/fruki.def
llvm-lib -nologo -machine:x64 -def:gerado/meio/fruki.def -out:gerado/meio/fruki.lib
clang-cl -nologo -c -O2 -GS- -W3 -Igerado -Wno-unused-command-line-argument -Fogerado/meio/prova.obj prova/prova.cpp
lld-link -nologo -entry:Principal -subsystem:console -nodefaultlib -dynamicbase -Brepro \
  -out:gerado/prova.bin gerado/meio/prova.obj gerado/meio/fruki.lib d3d12.lib xinput.lib kernel32.lib dxguid.lib
printf 'LIBRARY prova.dll\nEXPORTS\n anota\n modo\n' > gerado/meio/tls.def
llvm-lib -nologo -machine:x64 -def:gerado/meio/tls.def -out:gerado/meio/tls.lib
clang-cl -nologo -c -O2 -GS- -W3 -Wno-unused-command-line-argument -Fogerado/meio/tls.obj prova/tls.cpp
lld-link -nologo -entry:Principal -subsystem:console -nodefaultlib -dynamicbase -Brepro \
  -out:gerado/tls.bin gerado/meio/tls.obj gerado/meio/tls.lib kernel32.lib
# O ntdll exporta o tratador do `__try`; as bibliotecas do SDK não o listam.
printf 'LIBRARY ntdll.dll\nEXPORTS\n __C_specific_handler\n' > gerado/meio/excecoes.def
llvm-lib -nologo -machine:x64 -def:gerado/meio/excecoes.def -out:gerado/meio/excecoes.lib
clang-cl -nologo -c -O2 -GS- -W3 -Wno-unused-command-line-argument -Fogerado/meio/excecoes.obj prova/excecoes.cpp
lld-link -nologo -entry:Principal -subsystem:console -nodefaultlib -dynamicbase -Brepro \
  -out:gerado/excecoes.bin gerado/meio/excecoes.obj gerado/meio/excecoes.lib kernel32.lib
sha256sum -c --quiet prova/gerado.sha256 ||
  echo "Hash diferente: outra versão das ferramentas (as de referência estão no CONSTRUIR.md) ou fonte mudada. Quem decide é o 'fruki conferir'."
