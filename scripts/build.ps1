param([switch]$FrameworkDependent, [switch]$SkipTests, [string]$Dotnet = 'dotnet')
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path -Parent $PSScriptRoot
Push-Location $projectRoot
try {
    if (Test-Path -LiteralPath '.tools\dotnet\dotnet.exe') { $Dotnet = Join-Path $projectRoot '.tools\dotnet\dotnet.exe' }
    $env:DOTNET_CLI_TELEMETRY_OPTOUT = '1'
    & (Join-Path $PSScriptRoot 'build-native.ps1')
    if (!$SkipTests) {
        New-Item -ItemType Directory -Path 'artifacts' -Force | Out-Null
        & $Dotnet run --project tests/VoiceIsolateTray.Tests.csproj -c Release -- artifacts/benchmark.json
        if ($LASTEXITCODE -ne 0) { throw 'Self-checks failed.' }
    }
    $flavor = if ($FrameworkDependent) { 'runtime-required' } else { 'portable' }
    $selfContained = if ($FrameworkDependent) { 'false' } else { 'true' }
    & $Dotnet publish VoiceIsolateTray.csproj -c Release -r win-x64 --self-contained $selfContained -p:PublishSingleFile=true -o "dist/$flavor"
    if ($LASTEXITCODE -ne 0) { throw 'Publish failed.' }
    Get-Item -LiteralPath "dist/$flavor/VoiceIsolateTray.exe" | Select-Object FullName, Length
    Get-FileHash -LiteralPath "dist/$flavor/VoiceIsolateTray.exe" -Algorithm SHA256
} finally { Pop-Location }
