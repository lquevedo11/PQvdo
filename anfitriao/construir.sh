#!/bin/bash
# Uma biblioteca só com os módulos do GDK, e a prova que os atravessa:
#   construir.sh <checkout da libHttpClient> <saída do http/construir-*> <pasta de saída> [win32]
# Dá fruki_anfitriao.lib (ou libfruki_anfitriao.a) e prova-anfitriao. Os salvos em Rust NÃO vão na biblioteca: um executável
# Rust liga o crate `fruki-salvos`, como faz `rust/`; um em C++ liga a biblioteca estática dele, como faz a prova.
set -euo pipefail
export MSYS2_ARG_CONV_EXCL='*'
inc=$(cd "$1" && pwd)/Include; hc=$(cd "$2" && pwd); mkdir -p "$3"; saida=$(cd "$3" && pwd); cd "$(dirname "$0")/.."
[ "$(git -C "$inc" rev-parse HEAD)" = 6240847ef7aeef195baa87f1d0927bbb64f8c855 ] || { echo "outra revisão da libHttpClient"; exit 1; }
partes="base/base.cpp ui/ui.cpp usuario/usuario.cpp tela/tela.cpp salvos/assincrono.cpp salvos/local.cpp anfitriao/anfitriao.cpp"
onde="-Ibase -Iui -Iusuario -Itela -Isalvos -Ianfitriao"
export CARGO_TARGET_DIR=$saida/cargo
rm -f "$saida"/*fruki_anfitriao.*
if [ "${4:-}" = win32 ]; then
  (cd salvos && RUSTFLAGS="-C target-feature=+crt-static" cargo build --release --locked --target x86_64-pc-windows-msvc)
  objetos=$(ls "$hc"/*.obj | grep -vE '/(fruki_http|prova_http)\.obj$')
  for m in base ui usuario tela salvos anfitriao; do mkdir -p "$saida/$m"; cp $m/*.h $m/*.cpp "$saida/$m"; done
  inc=$(realpath --relative-to="$saida" "$inc"); hc=$(realpath --relative-to="$saida" "$hc"); cd "$saida"
  clang-cl -nologo -std:c++17 -EHsc -MT -O2 -W4 -WX -DNOMINMAX -D_CRT_SECURE_NO_WARNINGS -utf-8 -imsvc "$inc" $onde -c $partes anfitriao/prova.cpp
  llvm-lib -nologo -out:fruki_anfitriao.lib $(for p in $partes; do basename ${p%.cpp}.obj; done) $(printf "$hc/%s " $(basename -a $objetos))
  clang-cl -nologo -Feprova-anfitriao.exe prova.obj fruki_anfitriao.lib cargo/x86_64-pc-windows-msvc/release/fruki_salvos.lib \
    -fuse-ld=lld -link winhttp.lib ws2_32.lib crypt32.lib shlwapi.lib advapi32.lib ole32.lib dxgi.lib ntdll.lib userenv.lib
else
  (cd salvos && cargo build --release --locked)
  o=$(mktemp -d); trap 'rm -r -- "$o"' EXIT
  for p in $partes; do g++ -std=c++17 -O1 -g -fPIC ${SAN:-} -Wall -Wextra -Werror -pthread -isystem "$inc" $onde -c $p -o "$o/$(basename ${p%.cpp}).o"; done
  ar rcs "$saida/libfruki_anfitriao.a" "$o"/*.o
  g++ -std=c++17 -O1 -g ${SAN:-} -Wall -Wextra -Werror -pthread -isystem "$inc" $onde anfitriao/prova.cpp "$saida/libfruki_anfitriao.a" \
    "$CARGO_TARGET_DIR/release/libfruki_salvos.a" "$hc/libHttpClient.Linux.so" -Wl,-rpath,"$hc" -o "$saida/prova-anfitriao"
fi
