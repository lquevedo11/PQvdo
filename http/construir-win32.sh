#!/bin/bash
# A fonte oficial fixada na variante Win32 (WinHTTP, sem o GDK), com a prova:
#   construir-win32.sh <checkout da libHttpClient> <pasta de saída>
# Pede clang-cl e lld-link no PATH, INCLUDE e LIB, como o prova/fazer.sh.
# Sem WebSocket e sem gzip, que a prova não usa. Depois, no Windows:
#   python loopback.py <saída>/prova-http.exe
set -euo pipefail
export MSYS2_ARG_CONV_EXCL='*'
aqui=$(cd "$(dirname "$0")" && pwd); fonte=$(cd "$1" && pwd); mkdir -p "$2"; saida=$(cd "$2" && pwd)
[ "$(git -C "$fonte" rev-parse HEAD)" = 6240847ef7aeef195baa87f1d0927bbb64f8c855 ] || { echo "outra revisão da libHttpClient"; exit 1; }
[ -z "$(git -C "$fonte" status --porcelain --untracked-files=no)" ] || { echo "a fonte da libHttpClient foi mudada"; exit 1; }
cp "$aqui"/fruki_http.* "$aqui"/prova_http.cpp "$saida"
cd "$fonte"
# As unidades do projeto oficial de Win32, menos o WebSocket++.
unidades=$(cat Build/libHttpClient.XAsync/*.vcxitems Build/libHttpClient.Common/*.vcxitems Build/libHttpClient.Win32.Shared/*.vcxitems Build/libHttpClient.Win32/*.vcxproj |
  grep -oE 'Source\\[^"]+\.cpp' | tr '\\' / | grep -v Websocketpp | sort -u)
opcoes="-nologo -std:c++17 -EHsc -MT -O2 -DNDEBUG -DUNICODE -D_UNICODE -D_WIN32_WINNT=0x0A00 -DHC_NOWEBSOCKETS=1 -DHC_NOZLIB=1 -DHC_TRACE_BUILD_LEVEL=5 ${OPCOES:-}"
rm -f "$saida"/*.obj
for u in $unidades; do
  o=${u//\//-}
  echo "clang-cl $opcoes -w -IInclude -IInclude/httpClient -ISource -ISource/Common -ISource/HTTP -ISource/Logger -c $u -Fo$(realpath --relative-to=. "$saida")/${o%.cpp}.obj"
done | xargs -P4 -d '\n' -n1 bash -c
inc=$(realpath --relative-to="$saida" "$fonte")/Include
cd "$saida"
clang-cl $opcoes -W3 -I"$inc" fruki_http.cpp prova_http.cpp -c
clang-cl -nologo -Feprova-http.exe *.obj -fuse-ld=lld -link winhttp.lib ws2_32.lib crypt32.lib shlwapi.lib advapi32.lib ole32.lib
for n in LICENSE.md NOTICE.txt ThirdPartyNotices.txt; do cp "$fonte/$n" "Microsoft-libHttpClient-$n"; done
