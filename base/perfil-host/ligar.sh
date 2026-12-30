#!/bin/bash
# Source-linked host boundary. Inputs: pin checkout, already-built HC output, output, [win32].
set -euo pipefail
repo=$(cd "$1" && pwd)
[ "$(git -C "$repo" rev-parse HEAD)" = 6240847ef7aeef195baa87f1d0927bbb64f8c855 ]
hc=$(cd "$2" && pwd); mkdir -p "$3"; out=$(cd "$3" && pwd)
cd "$(dirname "$0")"
if [ "${4:-}" = win32 ] || [ "${4:-}" = win32-sem-hc ]; then
    for source in bridge.cpp ../../usuario/usuario.cpp; do
        clang-cl -nologo -std:c++17 -EHsc -MT -O2 -W4 -WX -DNOMINMAX -D_CRT_SECURE_NO_WARNINGS -utf-8 -imsvc "$repo/Include" -I.. -I../../usuario -I../../salvos -c "$source" -Fo"$out/$(basename "$source" .cpp).obj"
    done
    # These are the already-authorized pinned libHttpClient objects, not Fruki HTTP wrappers/proofs.
    objects=()
    if [ "${4:-}" = win32 ]; then
        objects=("$hc"/Source-*.obj)
    fi
    lld-link /lib /OUT:"$out/fruki_perfil_host.lib" "$out/bridge.obj" "$out/usuario.obj" "${objects[@]}"
else
    for source in bridge.cpp ../../usuario/usuario.cpp; do
        g++ -std=c++17 -O2 -Wall -Wextra -Werror -pthread -isystem "$repo/Include" -I.. -I../../usuario -I../../salvos -c "$source" -o "$out/$(basename "$source" .cpp).o"
    done
    ar rcs "$out/libfruki_perfil_host.a" "$out/bridge.o" "$out/usuario.o"
    cp "$hc/libHttpClient.Linux.so" "$out/"
fi
