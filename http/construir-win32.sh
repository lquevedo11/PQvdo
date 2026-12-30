#!/bin/bash
# A fonte oficial fixada na variante Win32 (WinHTTP, sem o GDK), com a prova:
#   construir-win32.sh <checkout da libHttpClient> <pasta de saída> [local]
# Com `local`, sai o prova-http-local.exe: uma cópia da fonte recebe os remendos
# de http/local, só de teste: um só deixa falar com http://127.0.0.1:PORTA/, o outro
# põe no pedido o tempo limite dos cabeçalhos. Sem
# `local`, a biblioteca é a oficial, sem mudança.
# Pede clang-cl e lld-link no PATH, INCLUDE e LIB, como o prova/fazer.sh.
# Sem WebSocket e sem gzip, que a prova não usa. Depois, no Windows:
#   python loopback.py <saída>/prova-http.exe
set -euo pipefail
export MSYS2_ARG_CONV_EXCL='*'
aqui=$(cd "$(dirname "$0")" && pwd); fonte=$(cd "$1" && pwd); mkdir -p "$2"; saida=$(cd "$2" && pwd)
[ "$(git -C "$fonte" rev-parse HEAD)" = 6240847ef7aeef195baa87f1d0927bbb64f8c855 ] || { echo "outra revisão da libHttpClient"; exit 1; }
[ -z "$(git -C "$fonte" status --porcelain --untracked-files=no)" ] || { echo "a fonte da libHttpClient foi mudada"; exit 1; }
nome=prova-http; modo=
if [ "${3:-}" = local ]; then
  remendos=("$aqui/local/fruki-loopback-only.patch" "$aqui/local/fruki-timeout.patch")
  sha256sum --quiet -c <<F
8a1d2e87fd079f672540eb06d6827865a3a26570120240a557b525c69a7d2695  ${remendos[0]}
6fead34d28c6b13a3e55965bdfda8a12a58b188be0f15a3313b2aba671348684  ${remendos[1]}
F
  mkdir "$saida/fonte"; git -C "$fonte" archive HEAD Source Include Build LICENSE.md NOTICE.txt ThirdPartyNotices.txt | tar x -C "$saida/fonte"
  # Repositório próprio: senão o git apply pularia caminhos dentro de outro.
  fonte=$saida/fonte; git -C "$fonte" init -q; git -C "$fonte" apply "${remendos[@]}"
  nome=prova-http-local; modo="-DFRUKI_LOOPBACK_ONLY=1 -I$(realpath --relative-to="$saida" "$fonte")/Source/HTTP/WinHttp"
fi
cp "$aqui"/fruki_http.* "$aqui"/prova_http.cpp "$saida"
cd "$fonte"
# As unidades do projeto oficial de Win32, menos o WebSocket++.
unidades=$(cat Build/libHttpClient.XAsync/*.vcxitems Build/libHttpClient.Common/*.vcxitems Build/libHttpClient.Win32.Shared/*.vcxitems Build/libHttpClient.Win32/*.vcxproj |
  grep -oE 'Source\\[^"]+\.cpp' | tr '\\' / | grep -v Websocketpp | sort -u)
opcoes="-nologo -std:c++17 -EHsc -MT -O2 -DNDEBUG -DUNICODE -D_UNICODE -D_WIN32_WINNT=0x0A00 -DHC_NOWEBSOCKETS=1 -DHC_NOZLIB=1 -DHC_TRACE_BUILD_LEVEL=5 ${modo%% *} ${OPCOES:-}"
rm -f "$saida"/*.obj
for u in $unidades; do
  o=${u//\//-}
  echo "clang-cl $opcoes -w -IInclude -IInclude/httpClient -ISource -ISource/Common -ISource/HTTP -ISource/Logger -c $u -Fo$(realpath --relative-to=. "$saida")/${o%.cpp}.obj"
done | xargs -P4 -d '\n' -n1 bash -c
inc=$(realpath --relative-to="$saida" "$fonte")/Include
cd "$saida"
clang-cl $opcoes -W3 $modo -I"$inc" fruki_http.cpp prova_http.cpp -c
clang-cl -nologo -Fe$nome.exe *.obj -fuse-ld=lld -link winhttp.lib ws2_32.lib crypt32.lib shlwapi.lib advapi32.lib ole32.lib
for n in LICENSE.md NOTICE.txt ThirdPartyNotices.txt; do cp "$fonte/$n" "Microsoft-libHttpClient-$n"; done
