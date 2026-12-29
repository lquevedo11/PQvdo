#!/bin/bash
# O exemplo oficial D3D12Multithreading, um EXE só, pelo D3D12 do sistema e pela
# Fruki: com o tempo parado no mesmo passo, as duas telas têm de ser iguais.
# Nada do exemplo fica neste repositório. Pede no PATH clang-cl, lld-link,
# convert, compare, import; INCLUDE e LIB como no prova/fazer.sh; e:
#   DGS      clone do microsoft/DirectX-Graphics-Samples no commit abaixo
#   PACOTES  os três nupkg abaixo, <id>.<versão>.nupkg
#   FRUKI    o fruki.exe       MEIO  uma pasta nova    DISPLAY  a tela
#   RODAR    comando que roda um EXE, como "wine64"; vazio no Windows
#   DLLS     pasta com as d3d12.dll, d3d12core.dll e dxgi.dll dos dois lados
#   RECORTE  onde a imagem do exemplo fica na tela (ImageMagick)
set -euo pipefail
COMMIT=6cbc15a09be3cfda26a02791e9f9321ba5e62b4e
aqui=$(cd "$(dirname "$0")" && pwd)
fonte=$DGS/Samples/Desktop/D3D12Multithreading/src
[ "$(git -C "$DGS" rev-parse HEAD)" = $COMMIT ] && [ -z "$(git -C "$DGS" status --porcelain -- "$fonte")" ] || { echo "o exemplo não é o do commit $COMMIT"; exit 1; }
(cd "$PACOTES" && sha256sum -c --quiet) <<'H'
799981b3569eae3a08468891fd4a0b027907b262a75a5cc3f48d621ee68a21db  Microsoft.Direct3D.D3D12.1.618.3.nupkg
c6e82b70c14552f1dd58e4a79c93eeab1567eeb0a9ee63a51564c410429bce3e  Microsoft.Direct3D.DXC.1.8.2505.32.nupkg
726acc93d6968e2146261a1e415521747d50ad69894c2b42b5d0d4c29fd66ec4  WinPixEventRuntime.1.0.240308001.nupkg
H
mkdir "$MEIO" "$MEIO"/{agility,dxc,pix,obj,sai}
unzip -q "$PACOTES/Microsoft.Direct3D.D3D12.1.618.3.nupkg" 'build/native/include/*' -d "$MEIO/agility"
unzip -q "$PACOTES/Microsoft.Direct3D.DXC.1.8.2505.32.nupkg" 'build/native/bin/x64/dx*.*' -x '*.pdb' -d "$MEIO/dxc"
unzip -q "$PACOTES/WinPixEventRuntime.1.0.240308001.nupkg" 'Include/*' -d "$MEIO/pix"
inc=$MEIO/agility/build/native/include
cd "$MEIO/sai"
for s in vs_6_0:VSMain ps_6_0:PSMain; do
  ${RODAR:-} "$MEIO/dxc/build/native/bin/x64/dxc.exe" -nologo -T "${s%:*}" -E "${s#*:}" -Fo "shaders_${s#*:}.cso" "${Z:-}$fonte/shaders.hlsl"
done
clang-cl -nologo -c -O2 -MT -EHsc -DUNICODE -D_UNICODE -DNDEBUG -Wno-everything -fms-compatibility-version=19.40 \
  -I"$fonte" -I"$inc" -I"$inc/d3dx12" -I"$MEIO/pix/Include/WinPixEventRuntime" ${MAIS:-} -Fo"$MEIO/obj/" "$fonte"/*.cpp "$aqui/relogio.c"
lld-link -nologo -Brepro -out:exemplo.exe "$MEIO"/obj/*.obj d3d12.lib dxgi.lib dxguid.lib d3dcompiler.lib user32.lib shell32.lib gdi32.lib ole32.lib kernel32.lib -subsystem:windows
cp "$fonte/SquidRoom.bin" "$FRUKI" .
[ -z "${DLLS:-}" ] || cp "$DLLS"/{d3d12,d3d12core,dxgi}.dll .
sha256sum exemplo.exe fruki.exe ./*.cso ./*.dll

tela() { # tela <nome> <passos> <comando...>
  local nome=$1 passos=$2 rc=0; shift 2
  [ ! -e parou ] || rm parou
  FRUKI_PASSOS=$passos timeout 100 ${RODAR:-} "$@" > "$nome.log" 2>&1 & local eu=$!
  for _ in $(seq 900); do [ ! -e parou ] || break; kill -0 $eu 2>/dev/null || break; sleep .1; done
  [ -e parou ] || { echo "$nome: o exemplo não chegou ao passo $passos"; tail -3 "$nome.log"; exit 1; }
  sleep 1
  import -window root "$nome.tela.png"
  convert "$nome.tela.png" -crop "${RECORTE:-1280x720+4+30}" +repage "$nome.png"
  ${RODAR:-} taskkill /IM "$(basename "${1//\\//}")" > /dev/null 2>&1 || true
  wait $eu || rc=$?
  echo "$nome: código $rc, $(identify -format '%k cores, %#' "$nome.png")"
  [ $rc = 0 ]
}
diferentes() { compare -metric AE "$1.png" "$2.png" null: 2>&1 || true; }
for n in ${PASSOS:-3 90 270}; do
  tela "sistema-$n" "$n" ./exemplo.exe
  tela "fruki-$n" "$n" ./fruki.exe programa exemplo.exe
  grep -q 'ainda vivos: 0, memória retida: 0' "fruki-$n.log" || { echo "sobrou objeto da Fruki"; exit 1; }
  d=$(diferentes "sistema-$n" "fruki-$n")
  echo "passo $n: $d pontos diferentes entre o sistema e a Fruki"
  [ "$d" = 0 ] || exit 1
  if [ -n "${antes:-}" ]; then
    m=$(diferentes "sistema-$antes" "sistema-$n")
    echo "do passo $antes ao $n: $m pontos mudaram"
    [ "$m" != 0 ] || { echo "nada se moveu: a comparação não provaria o movimento"; exit 1; }
  fi
  antes=$n
done
echo CERTO
