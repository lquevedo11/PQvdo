#!/usr/bin/env bash
# First argument: optional path to a clang-cl environment setup script for
# the current, authorized public Windows SDK. No toolchain downloads.
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
work="$here/build"
mkdir -p "$work"
(
  set -x
  g++ --version
  g++ -std=c++17 -O2 -Wall -Wextra -Wpedantic -Werror "$here/test_xmem_hooks.cpp" -o "$work/test-linux"
  file "$work/test-linux"
  "$work/test-linux"
) > "$work/linux-test.log" 2>&1
cat "$work/linux-test.log"
if [[ $# -eq 1 ]]; then
  (
    source "$1"
    set -x
    clang-cl --version
    clang-cl /nologo /std:c++17 /O2 /W4 /WX /EHsc /c "$here/test_xmem_hooks.cpp" "/Fo$work/test-win64.obj"
    file "$work/test-win64.obj"
    objdump -f "$work/test-win64.obj"
    python3 - "$work/test-win64.obj" <<'PY'
from pathlib import Path
import sys
p = Path(sys.argv[1])
machine = int.from_bytes(p.read_bytes()[:2], "little")
assert machine == 0x8664, f"COFF Machine mismatch: {machine:#x}"
print(f"COFF Machine {machine:#06x} (AMD64) verified; object only, not executed")
PY
  ) > "$work/win64-build.log" 2>&1
  cat "$work/win64-build.log"
else
  echo 'Windows compilation not requested (provide env.sh path).'
fi
