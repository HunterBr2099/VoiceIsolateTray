param([string]$Gcc = 'gcc')
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path -Parent $PSScriptRoot
Push-Location $projectRoot
try {
    if (!(Get-Command $Gcc -ErrorAction SilentlyContinue)) {
        $msysCompiler = 'C:\msys64\ucrt64\bin\gcc.exe'
        if (Test-Path -LiteralPath $msysCompiler) { $Gcc = $msysCompiler }
        else { throw 'Install MSYS2 UCRT64 GCC, or pass -Gcc C:\path\to\gcc.exe (x64).' }
    }
    New-Item -ItemType Directory -Path 'native' -Force | Out-Null
    $sources = @('denoise.c', 'rnn_data.c', 'pitch.c', 'kiss_fft.c', 'celt_lpc.c') | ForEach-Object { "vendor/rnnoise/src/$_" }
    $sources += 'native/rnn_optimized.c'
    $flags = @('-O3', '-shared', '-static-libgcc', '-DRNNOISE_BUILD', '-DDLL_EXPORT', '-DWIN32', '-Ivendor/rnnoise/include', '-Ivendor/rnnoise/src', '-ffp-contract=off')
    & $Gcc @flags @sources -o native/rnnoise.dll -lm
    if ($LASTEXITCODE -ne 0) { throw 'RNNoise x64 compilation failed.' }
    & $Gcc @flags -mavx2 -mtune=znver2 @sources -o native/rnnoise-avx2.dll -lm
    if ($LASTEXITCODE -ne 0) { throw 'RNNoise AVX2 compilation failed.' }
    Get-FileHash -LiteralPath 'native/rnnoise.dll', 'native/rnnoise-avx2.dll' -Algorithm SHA256
} finally { Pop-Location }
