[CmdletBinding()]
param(
    [switch]$Verify,
    [switch]$Live,
    [string]$MingwBin = 'C:\msys64\mingw64\bin'
)

$ErrorActionPreference = 'Stop'
$originalPath = $env:Path
Push-Location -LiteralPath $PSScriptRoot
try {
    if (Test-Path -LiteralPath $MingwBin -PathType Container) {
        $env:Path = "$MingwBin;$env:Path"
    }
    foreach ($tool in 'cargo', 'gcc', 'windres', 'ar') {
        if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) {
            throw "Missing $tool. Install Rust and MinGW-w64 or specify -MingwBin. See README.md."
        }
    }
    if ($Verify) {
        cargo fmt --check
        if ($LASTEXITCODE) { throw 'Formatting check failed' }
        cargo clippy --release --locked --all-targets -- -D warnings
        if ($LASTEXITCODE) { throw 'Clippy check failed' }
        cargo test --release --locked
        if ($LASTEXITCODE) { throw 'Tests failed' }
    }
    if ($Live) {
        cargo test --release --locked -- --ignored --nocapture --test-threads=1
        if ($LASTEXITCODE) { throw 'Live or tray tests failed' }
    }
    cargo build --release --locked
    if ($LASTEXITCODE) { throw 'Build failed' }
    $target = (cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json).target_directory
    if ($LASTEXITCODE) { throw 'Unable to locate the Cargo build directory' }
    Copy-Item -LiteralPath (Join-Path $target 'release\tg-gate.exe') -Destination (Join-Path $PSScriptRoot 'tg-gate.exe') -Force
    Get-FileHash -LiteralPath (Join-Path $PSScriptRoot 'tg-gate.exe') -Algorithm SHA256
} finally {
    $env:Path = $originalPath
    Pop-Location
}
