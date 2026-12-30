#!/bin/bash
# A biblioteca, a camada assíncrona e a prova:
#   construir.sh <checkout da libHttpClient> <saída do http/construir-*> <pasta de saída> [win32]
# A libHttpClient (MIT) entra pelas filas e pelo XAsync, já compilada pelo http/construir-linux.py ou, com
# `win32`, pelo http/construir-win32.sh; este pede clang-cl, lld-link, INCLUDE e LIB, como ele.
# Depois, com o caminho inteiro da pasta: prova-local e prova-salvos <pasta vazia>; e, para a queda no meio da gravação: derrubar.py prova-salvos <pasta vazia>
set -euo pipefail
export MSYS2_ARG_CONV_EXCL='*'
inc=$(cd "$1" && pwd)/Include; hc=$(cd "$2" && pwd); mkdir -p "$3"; saida=$(cd "$3" && pwd); cd "$(dirname "$0")"
[ "$(git -C "$inc" rev-parse HEAD)" = 6240847ef7aeef195baa87f1d0927bbb64f8c855 ] || { echo "outra revisão da libHttpClient"; exit 1; }
export CARGO_TARGET_DIR=$saida/cargo
if [ "${4:-}" = win32 ]; then
  RUSTFLAGS="-C target-feature=+crt-static" cargo build --release --locked --target x86_64-pc-windows-msvc
  objetos=$(ls "$hc"/*.obj | grep -vE '/(fruki_http|prova_http)\.obj$')
  cp *.h *.cpp ../base/fruki_base.h ../base/base.cpp ../usuario/fruki_usuario.h ../usuario/usuario.cpp "$saida"; inc=$(realpath --relative-to="$saida" "$inc"); hc=$(realpath --relative-to="$saida" "$hc"); cd "$saida"
  clang-cl -nologo -std:c++17 -EHsc -MT -O2 -W4 -WX -DNOMINMAX -D_CRT_SECURE_NO_WARNINGS -utf-8 -imsvc "$inc" -c prova.cpp assincrono.cpp prova_local.cpp local.cpp base.cpp usuario.cpp
  for p in "salvos prova.obj assincrono.obj base.obj usuario.obj" "local prova_local.obj local.obj"; do
    set -- $p
    clang-cl -nologo -Feprova-$1.exe ${@:2} $(printf "$hc/%s " $(basename -a $objetos)) cargo/x86_64-pc-windows-msvc/release/fruki_salvos.lib \
      -fuse-ld=lld -link winhttp.lib ws2_32.lib crypt32.lib shlwapi.lib advapi32.lib ole32.lib ntdll.lib userenv.lib
  done
else
  cargo build --release --locked
  for p in "salvos prova.cpp assincrono.cpp ../base/base.cpp ../usuario/usuario.cpp" "local prova_local.cpp local.cpp"; do
    set -- $p
    g++ -std=c++17 -O1 -g ${SAN:-} -Wall -Wextra -Werror -pthread -isystem "$inc" -I../base -I../usuario ${@:2} \
      "$CARGO_TARGET_DIR/release/libfruki_salvos.a" "$hc/libHttpClient.Linux.so" -Wl,-rpath,"$hc" -o "$saida/prova-$1"
  done
fi
