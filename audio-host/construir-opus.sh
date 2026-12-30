#!/usr/bin/env bash
set -euo pipefail
# A pasta que o build-host.sh pede, a partir do opus-1.5.2.tar.gz oficial (downloads.xiph.org/releases/opus):
#   construir-opus.sh linux|win64 <opus-1.5.2.tar.gz> <pasta nova, caminho inteiro>
# C portátil, ponto flutuante, sem SIMD. Para win64: clang-cl e lld-link no PATH, INCLUDE e LIB.
echo "65c1d2f78b9f2fb20082c38cbe47c951ad5839345876e46941612ee87f9a7ce1  $2" | sha256sum --quiet -c -
mkdir "$3"; mkdir "$3"/{fonte,public,obj-linux,obj-win64}; cp "$2" "$3/opus-1.5.2.tar.gz"; cd "$3/fonte"
tar xzf ../opus-1.5.2.tar.gz --strip-components=1; mkdir ../public/opus; cp include/*.h ../public; cp include/*.h ../public/opus
python3 -I - > ../opus-source-list.txt <<'P'
import re
for m, listas in (('opus', ('OPUS_SOURCES', 'OPUS_SOURCES_FLOAT')), ('celt', ('CELT_SOURCES',)), ('silk', ('SILK_SOURCES', 'SILK_SOURCES_FLOAT'))):
    texto = open(m + '_sources.mk').read().replace('\\\n', ' ')
    for l in listas:
        print(*re.search(rf'^{l}\s*=(.*)$', texto, re.M)[1].split(), sep='\n')
P
D="-DOPUS_BUILD -DUSE_ALLOCA -DHAVE_LRINT -DHAVE_LRINTF -Iinclude -Icelt -Isilk -Isilk/float"
while read -r s; do
  o=${s//\//-}
  case "$1" in
    linux) echo "gcc -O2 -w $D -c $s -o ../obj-linux/$o.o" ;;
    win64) echo "clang-cl -nologo -MT -O2 -w -FIintrin.h $D -c $s -Fo../obj-win64/$o.obj" ;;
    *) echo "exit 255" ;;
  esac
done < ../opus-source-list.txt | xargs -P4 -d '\n' -n1 bash -c
[ "$1" = linux ] || lld-link /lib /nologo /out:../opus-static.lib ../obj-win64/*.obj
