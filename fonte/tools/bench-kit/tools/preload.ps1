# preload.ps1 [-Engine native|classic]: makes every shader and pipeline of the kit's fruki-motor.exe before a bench, without starting the
# game. After each new build, for each engine: bench.ps1 waits 300 s for the world and a new build needs longer. Stopped halfway,
# the next one goes on there.
param([ValidateSet('', 'native', 'classic')][string]$Engine = '')
if ($Engine) { $env:KIT_ENGINE = $Engine }
$cfg = & (Join-Path $PSScriptRoot '..\kit-config.ps1')
$exe = Join-Path $cfg.LayerDir $cfg.Exe
if (Get-Process fruki -ErrorAction SilentlyContinue) { 'REFUSED: a fruki-motor.exe is running.'; exit 2 }
$env:FRUKI_MOTOR_CACHE_DIR = $cfg.CacheDir
$env:NO_COLOR = '1'
$null = New-Item -ItemType Directory -Force -Path (Join-Path $cfg.KitDir 'logs')
$out = Join-Path $cfg.KitDir ('logs\preload-{0}-{1:yyyyMMdd-HHmmss}.txt' -f $cfg.Engine, (Get-Date))
$t0 = Get-Date
if ($cfg.Engine -eq 'native') {
    $env:FRUKI_MOTOR_HOME = $cfg.HomeDir; $env:FRUKI_MOTOR_DATA_DIR = $cfg.DataDir; $env:FRUKI_MOTOR_GAME_DIR = Split-Path $cfg.GameExe
    $program = Join-Path (Split-Path $exe) 'native\fruki-motor.exe'   # made beside fruki-motor.exe by its first start
    if (-not (Test-Path -LiteralPath $program)) { "REFUSED: no ${program}: start the build once first, it makes that from the game's files."; exit 1 }
    # A start renews these from fruki-motor.exe; without one, a new build's come from the checkout, or the old library's shaders are made.
    $built = Join-Path $cfg.LayerDir 'native\target\release'
    if (Test-Path -LiteralPath (Join-Path $built 'fruki_motor.dll')) {
        Copy-Item -LiteralPath (Join-Path $built 'fruki_motor.dll'), (Join-Path $built 'fruki-motor-maker.exe') -Destination (Split-Path $program) -Force
        & (Join-Path (Split-Path $program) 'fruki-motor-maker.exe') pc-program $cfg.GameExe $program bench
        if ($LASTEXITCODE) { 'REFUSED: the native program was not made.'; exit 1 }
    }
    $card = "$(& $exe native-card | Select-Object -Last 1)".Trim() -replace '^card: ', ''
    & $exe native-prepare $program 1 (Join-Path $cfg.KitDir 'logs\preload-native.log') $card $cfg.CacheDir > $out 2>&1
} else {
    & $exe preload $cfg.GameExe --all --record > $out 2>&1
}
$code = $LASTEXITCODE
"$($cfg.Engine): exit $code after {0:N1} minutes; $out" -f ((Get-Date) - $t0).TotalMinutes
Get-Content -LiteralPath $out -Tail 3
exit $code
