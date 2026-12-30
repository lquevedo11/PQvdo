#!/bin/bash
# Recebe checkout MIT pin, pasta HC clean Win32 (não a variante local/V3),
# e diretório de saída exclusivo. Não executa HTTP ou janela.
set -euo pipefail
repo=$(cd "$1" && pwd)
[ "$(git -C "$repo" rev-parse HEAD)" = 6240847ef7aeef195baa87f1d0927bbb64f8c855 ]
[ -z "$(git -C "$repo" status --porcelain --untracked-files=no)" ]
hc=$(cd "$2" && pwd)
mkdir -p "$3"; out=$(cd "$3" && pwd)
cd "$(dirname "$0")"
inc=$(realpath --relative-to=. "$repo")/Include
for s in ui.cpp fruki_ui_host.cpp fruki_ui_dialogo_win.cpp; do
    o=$(realpath --relative-to=. "$out")/${s%.cpp}.obj
    clang-cl -nologo -std:c++17 -EHsc -MT -O2 -W4 -WX -DNOMINMAX -D_CRT_SECURE_NO_WARNINGS -utf-8 -imsvc "$inc" -I../base -c "$s" -Fo"$o"
done
files=("$hc"/Source-*.obj)
[ -f "${files[0]}" ]
lld-link /lib /OUT:"$out/fruki_ui_host.lib" "$out/ui.obj" "$out/fruki_ui_host.obj" "$out/fruki_ui_dialogo_win.obj" "${files[@]}"
