# Requer Visual Studio Developer PowerShell x64, Windows SDK 10.0.19041 e GDK desktop público 2510+ instalado.
# Nada instala, não renomeia DLL. Receita ainda não executada no Windows.
param(
    [Parameter(Mandatory=$true)][string]$Upstream,
    [Parameter(Mandatory=$true)][string]$Saida,
    [string]$GdkRoot = $env:GameDKCoreLatest
)
$ErrorActionPreference = 'Stop'
$Rev = '6240847ef7aeef195baa87f1d0927bbb64f8c855'
$Upstream = (Resolve-Path -LiteralPath $Upstream).Path
$Saida = [IO.Path]::GetFullPath($Saida)
if (-not $GdkRoot) { throw 'Informe -GdkRoot para o GDK desktop público instalado.' }
$GdkRoot = (Resolve-Path -LiteralPath $GdkRoot).Path.TrimEnd('\') + '\'
$GdkInclude = Join-Path $GdkRoot 'windows\include'
$GdkLib = Join-Path $GdkRoot 'windows\lib\x64'
if (-not (Test-Path "$GdkLib\xgameruntime.lib") -or -not (Test-Path "$GdkInclude\XAsync.h")) { throw 'GDK desktop 2510+ incompleto; não use GDKX.' }
Get-Command git, msbuild.exe, cl.exe, dumpbin.exe, python.exe | Out-Null
if ((& git -C $Upstream rev-parse HEAD).Trim() -ne $Rev -or $LASTEXITCODE) { throw 'Revisao Microsoft diferente da fixada' }
if (& git -C $Upstream status --porcelain --untracked-files=no) { throw 'Fonte Microsoft modificada; use checkout limpo' }
foreach ($root in @($Upstream, $PSScriptRoot)) {
    if ($Saida.TrimEnd('\').Equals($root.TrimEnd('\'), 'OrdinalIgnoreCase') -or
        $Saida.StartsWith($root.TrimEnd('\')+'\', 'OrdinalIgnoreCase')) { throw 'Use diretorio de saida externo a ambas as arvores' }
}
New-Item -ItemType Directory -Force $Saida | Out-Null
$env:GDKCrossPlatformPath = $GdkRoot
& msbuild.exe (Join-Path $Upstream 'Build\libHttpClient.GDK\libHttpClient.GDK.vcxproj') /p:Configuration=Release /p:Platform=x64 /p:LibHttpClientIncludeSuffix=true /p:HCNoWebSockets=true /m
if ($LASTEXITCODE) { throw "Build upstream falhou: $LASTEXITCODE" }
$Build = Join-Path $Upstream 'Out\x64\Release\libHttpClient.GDK'
$Dll = Join-Path $Build 'libHttpClient.GDK.dll'
$Lib = Join-Path $Build 'libHttpClient.GDK.lib'
if (-not (Test-Path $Dll) -or -not (Test-Path $Lib)) { throw 'Build não produziu DLL e import lib de desktop esperadas' }
$Export = (& dumpbin.exe /exports $Dll | Out-String)
if ($LASTEXITCODE) { throw 'dumpbin falhou' }
$Export | Set-Content -Encoding UTF8 (Join-Path $Saida 'exports-libHttpClient.GDK.txt')
# Exports necessários pelo adaptador, derivados de seus próprios usos; não são dados do título.
$Codigo = (Get-Content -Raw (Join-Path $PSScriptRoot 'fruki_http.cpp')) + (Get-Content -Raw (Join-Path $PSScriptRoot 'prova_http.cpp'))
$Necessarios = [regex]::Matches($Codigo, '\bHC(?:HttpCall\w+|Initialize|CleanupAsync|SettingsGetTraceLevel|SettingsSetTraceLevel|TraceSetEtwEnabled)\b') |
    ForEach-Object Value
$Necessarios = @($Necessarios) + 'HCTraceImplMessage' | Sort-Object -Unique
foreach ($Nome in $Necessarios) {
    if ($Export -notmatch ('(?m)\s'+[regex]::Escape($Nome)+'\s*$')) { throw "Export obrigatório do adaptador ausente: $Nome" }
}
Copy-Item -LiteralPath $Dll -Destination $Saida
foreach ($Nome in @('LICENSE.md','NOTICE.txt','ThirdPartyNotices.txt')) {
    Copy-Item -LiteralPath (Join-Path $Upstream $Nome) -Destination (Join-Path $Saida ('Microsoft-libHttpClient-'+$Nome))
}
Push-Location $Saida
try {
    & cl.exe /nologo /EHsc /MD /std:c++17 /W4 /DHC_PLATFORM=HC_PLATFORM_GDK /DHC_DATAMODEL=HC_DATAMODEL_LLP64 /DHC_TRACE_BUILD_LEVEL=HC_PRIVATE_TRACE_LEVEL_VERBOSE "/I$GdkInclude" "/I$Upstream\Include" (Join-Path $PSScriptRoot 'fruki_http.cpp') (Join-Path $PSScriptRoot 'prova_http.cpp') /Fe:prova-http.exe /link $Lib (Join-Path $GdkLib 'xgameruntime.lib')
    if ($LASTEXITCODE) { throw "compilacao da prova Windows falhou: $LASTEXITCODE" }
    & python.exe (Join-Path $PSScriptRoot 'loopback.py') (Join-Path $Saida 'prova-http.exe')
    if ($LASTEXITCODE) { throw "prova de loopback do Windows falhou: $LASTEXITCODE" }
} finally { Pop-Location }
