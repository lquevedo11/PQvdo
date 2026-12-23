#!/bin/bash
# O dxc.exe do kit do Windows, pelo Wine: troca os caminhos do Linux pelos do Wine.
# DXC_EXE = caminho do dxc.exe 1.8.2502.11
a=(); for x in "$@"; do [[ $x == /* ]] && x="Z:${x//\//\\}"; a+=("$x"); done
exec env -i HOME="$HOME" PATH=/usr/bin:/bin LANG=C.UTF-8 WINEDEBUG=-all /usr/lib/wine/wine64 "$DXC_EXE" "${a[@]}"
