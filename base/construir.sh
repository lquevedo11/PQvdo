#!/bin/bash
# O alicerce e a prova dele: construir.sh <checkout da libHttpClient> <pasta de saída> [win32]
# Da libHttpClient (MIT) só entram os tipos do pal.h. Para win32: clang-cl e lld-link no PATH, INCLUDE e LIB.
set -euo pipefail
export MSYS2_ARG_CONV_EXCL='*'
inc=$(cd "$1" && pwd)/Include; mkdir -p "$2"; saida=$(cd "$2" && pwd); cd "$(dirname "$0")"
if [ "${3:-}" = win32 ]; then
  cp *.h *.cpp "$saida"; cd "$saida"
  clang-cl -nologo -std:c++17 -EHsc -MT -O2 -W4 -WX -DNOMINMAX -utf-8 -imsvc "$(realpath --relative-to=. "$inc")" prova.cpp base.cpp -Feprova-base.exe -fuse-ld=lld -link advapi32.lib
else
  g++ -std=c++17 -O1 -g ${SAN:-} -Wall -Wextra -Werror -pthread -isystem "$inc" prova.cpp base.cpp -o "$saida/prova-base"
fi
