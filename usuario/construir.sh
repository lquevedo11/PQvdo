#!/bin/bash
# O perfil local e a prova dele: construir.sh <checkout da libHttpClient> <saída do http/construir-*> <pasta de saída> [win32]
# A libHttpClient (MIT) entra pelas filas e pelo XAsync, como em salvos/construir.sh.
set -euo pipefail
export MSYS2_ARG_CONV_EXCL='*'
inc=$(cd "$1" && pwd)/Include; hc=$(cd "$2" && pwd); mkdir -p "$3"; saida=$(cd "$3" && pwd); cd "$(dirname "$0")"
[ "$(git -C "$inc" rev-parse HEAD)" = 6240847ef7aeef195baa87f1d0927bbb64f8c855 ] || { echo "outra revisão da libHttpClient"; exit 1; }
if [ "${4:-}" = win32 ]; then
  objetos=$(ls "$hc"/*.obj | grep -vE '/(fruki_http|prova_http)\.obj$')
  mkdir -p "$saida/usuario" "$saida/base"; cp *.h *.cpp "$saida/usuario"; cp ../base/fruki_base.h ../base/base.cpp "$saida/base"
  inc=$(realpath --relative-to="$saida" "$inc"); hc=$(realpath --relative-to="$saida" "$hc"); cd "$saida"
  clang-cl -nologo -std:c++17 -EHsc -MT -O2 -W4 -WX -DNOMINMAX -D_CRT_SECURE_NO_WARNINGS -utf-8 -imsvc "$inc" -Ibase usuario/prova.cpp usuario/usuario.cpp base/base.cpp $(printf "$hc/%s " $(basename -a $objetos)) \
    -Feprova-usuario.exe -fuse-ld=lld -link winhttp.lib ws2_32.lib crypt32.lib shlwapi.lib advapi32.lib ole32.lib
else
  g++ -std=c++17 -O1 -g ${SAN:-} -Wall -Wextra -Werror -pthread -isystem "$inc" -I../base prova.cpp usuario.cpp ../base/base.cpp "$hc/libHttpClient.Linux.so" -Wl,-rpath,"$hc" -o "$saida/prova-usuario"
fi
