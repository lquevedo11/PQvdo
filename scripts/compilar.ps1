# Compila a Polar no Windows, um processador por vez (o mesmo que scripts/linux/compilar.sh faz no Linux).
# uso: powershell -File scripts\compilar.ps1 intel|ryzen
param([Parameter(Mandatory)][ValidateSet('intel', 'ryzen')][string]$Cpu)

$repo = Split-Path $PSScriptRoot
$cargo = Join-Path $env:USERPROFILE '.cargo'
$env:PATH = "$cargo\bin;$env:PATH"
$flags = @{ intel = '-C target-cpu=raptorlake -C target-feature=-kl,-widekl'; ryzen = '-C target-cpu=znver3' }[$Cpu]
$env:RUSTFLAGS = "$flags --remap-path-prefix=$cargo\registry\src=crates --remap-path-prefix=$repo=polar -C link-arg=/PDBALTPATH:polar.pdb"
$env:POLAR_BUILD_ID = 'polar-0.3.7'
# Com "-alterado", o programa não corresponde a nenhum commit.
$env:POLAR_COMMIT = "$(git -C $repo rev-parse --short=12 HEAD)$(if (git -C $repo status --porcelain --untracked-files=no) { '-alterado' })"
$env:CARGO_TARGET_DIR = "$repo\target\$Cpu"
(Get-Process -Id $PID).PriorityClass = 'BelowNormal'
Push-Location $repo
# Com --target, os RUSTFLAGS não valem para os programas que rodam durante a compilação.
cmd /c "cargo build --release --locked -j 3 -p larp --target x86_64-pc-windows-msvc 2>&1"
$status = $LASTEXITCODE
Pop-Location
if ($status) { exit $status }
python "$repo\scripts\limpa-exe.py" "$env:CARGO_TARGET_DIR\x86_64-pc-windows-msvc\release\polar.exe"
exit $LASTEXITCODE
