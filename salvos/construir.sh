#!/bin/bash
# A biblioteca, a camada assíncrona e a prova:
#   construir.sh <checkout da libHttpClient> <saída do http/construir-*> <pasta de saída> [win32]
# A libHttpClient (MIT) entra pelas filas e pelo XAsync, já compilada pelo http/construir-linux.py ou, com
# `win32`, pelo http/construir-win32.sh; este pede clang-cl, lld-link, INCLUDE e LIB, como ele.
# Depois, com o caminho inteiro da pasta: prova-salvos <pasta vazia>; e, para a queda no meio da gravação: derrubar.py prova-salvos <pasta vazia>
set -euo pipefail
export MSYS2_ARG_CONV_EXCL='*'
inc=$(cd "$1" && pwd)/Include; hc=$(cd "$2" && pwd); mkdir -p "$3"; saida=$(cd "$3" && pwd); cd "$(dirname "$0")"
[ "$(git -C "$inc" rev-parse HEAD)" = 6240847ef7aeef195baa87f1d0927bbb64f8c855 ] || { echo "outra revisão da libHttpClient"; exit 1; }
export CARGO_TARGET_DIR=$saida/cargo
if [ "${4:-}" = win32 ]; then
  RUSTFLAGS="-C target-feature=+crt-static" cargo build --release --locked --target x86_64-pc-windows-msvc
  objetos=$(ls "$hc"/*.obj | grep -vE '/(fruki_http|prova_http)\.obj$')
  cp fruki_salvos.h assincrono.cpp prova.cpp "$saida"; inc=$(realpath --relative-to="$saida" "$inc"); hc=$(realpath --relative-to="$saida" "$hc"); cd "$saida"
  clang-cl -nologo -std:c++17 -EHsc -MT -O2 -W4 -WX -DNOMINMAX -D_CRT_SECURE_NO_WARNINGS -utf-8 -imsvc "$inc" -c prova.cpp assincrono.cpp
  clang-cl -nologo -Feprova-salvos.exe prova.obj assincrono.obj $(printf "$hc/%s " $(basename -a $objetos)) cargo/x86_64-pc-windows-msvc/release/fruki_salvos.lib \
    -fuse-ld=lld -link winhttp.lib ws2_32.lib crypt32.lib shlwapi.lib advapi32.lib ole32.lib ntdll.lib userenv.lib
else
  cargo build --release --locked
  g++ -std=c++17 -O1 -g ${SAN:-} -Wall -Wextra -Werror -pthread -isystem "$inc" prova.cpp assincrono.cpp \
    "$CARGO_TARGET_DIR/release/libfruki_salvos.a" "$hc/libHttpClient.Linux.so" -Wl,-rpath,"$hc" -o "$saida/prova-salvos"
fi
