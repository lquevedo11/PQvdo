#!/usr/bin/env bash
set -euo pipefail
# Usage: build-host.sh linux|win64 absolute-opus-1.5.2-proof-directory dist-directory
# Proof directory refers to source-based build in FRUKI XAPU Opus 1.5.2 bundle.
here=$(cd "$(dirname "$0")" && pwd)
opus=$(cd "$2" && pwd)
mkdir -p "$3"; out=$(cd "$3" && pwd)
cd "$here"
expected=65c1d2f78b9f2fb20082c38cbe47c951ad5839345876e46941612ee87f9a7ce1
printf '%s  %s\n' "$expected" "$opus/opus-1.5.2.tar.gz" | sha256sum --quiet -c -
mapfile -t opus_sources < "$opus/opus-source-list.txt"
[[ ${#opus_sources[@]} == 137 ]]
case "$1" in
 linux)
   for s in fruki_audio xapu fruki_audio_abi; do
     g++ -std=c++17 -Wall -Wextra -Wpedantic -Werror -O2 -pthread -DFRUKI_HAVE_OPUS -I"$opus/public" -c "$s.cpp" -o "$out/$s.o"
   done
   # Reuse exact archive's Opus objects; no nested archive.
   objects=()
   for src in "${opus_sources[@]}"; do
     [[ "$src" =~ ^(src|silk|celt)/[a-zA-Z0-9_./-]+\.c$ && "$src" != *..* ]]
     obj="$opus/obj-linux/${src//\//-}.o"
     test -f "$obj"; objects+=("$obj")
   done
   rm -f "$out/libfruki_audio_host.a"
   ar crs "$out/libfruki_audio_host.a" "$out"/fruki_audio.o "$out"/xapu.o "$out"/fruki_audio_abi.o "${objects[@]}"
   [[ "$(ar t "$out/libfruki_audio_host.a" | wc -l)" == 140 ]]
   ;;
 win64)
   for s in fruki_audio xapu fruki_audio_abi; do
     clang-cl -nologo -std:c++17 -EHsc -MT -O2 -W4 -WX -DFRUKI_HAVE_OPUS -I"$opus/public" -c "$s.cpp" "-Fo$out/$s.obj"
   done
   # lld-link /lib accepts archive inputs, merges members.
   [[ "$(ar t "$opus/opus-static.lib" | wc -l)" == 137 ]]
   lld-link /lib /nologo "/out:$out/fruki_audio_host.lib" "$out/fruki_audio.obj" "$out/xapu.obj" "$out/fruki_audio_abi.obj" "$opus/opus-static.lib"
   [[ "$(ar t "$out/fruki_audio_host.lib" | wc -l)" == 140 ]]
   ;;
 *) echo 'unsupported host target' >&2; exit 2 ;;
esac
