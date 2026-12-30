#!/bin/bash
# Build the private Fruki host bridge, not an Xbox runtime DLL.
# Usage: bash ligar-host.sh <pinned libHttpClient checkout> <output> [win32]
set -euo pipefail
inc=$(cd "$1" && pwd)/Include
mkdir -p "$2"
out=$(cd "$2" && pwd)
cd "$(dirname "$0")"
if [ "${3:-}" = win32 ]; then
    clang-cl -nologo -std:c++17 -EHsc -MT -O2 -W4 -WX -DNOMINMAX -utf-8 -imsvc "$inc" -c base.cpp -Fo"$out/base.obj"
    clang-cl -nologo -std:c++17 -EHsc -MT -O2 -W4 -WX -DNOMINMAX -utf-8 -imsvc "$inc" -c fruki_base_host_bridge.cpp -Fo"$out/bridge.obj"
    lld-link /lib /OUT:"$out/fruki_base_host.lib" "$out/base.obj" "$out/bridge.obj"
else
    g++ -std=c++17 -O2 -Wall -Wextra -Werror -pthread -isystem "$inc" -c base.cpp -o "$out/base.o"
    g++ -std=c++17 -O2 -Wall -Wextra -Werror -pthread -isystem "$inc" -c fruki_base_host_bridge.cpp -o "$out/bridge.o"
    ar rcs "$out/libfruki_base_host.a" "$out/base.o" "$out/bridge.o"
fi
