param(
    [string]$Output = (Join-Path $PSScriptRoot "dist")
)

$ErrorActionPreference = "Stop"
$cargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
$mingwPkg = Get-ChildItem "$env:LOCALAPPDATA\Microsoft\WinGet\Packages" -Filter "BrechtSanders.WinLibs*" -ErrorAction SilentlyContinue | Select-Object -First 1
if ($mingwPkg) {
    $mingwBin = Join-Path $mingwPkg.FullName "mingw64\bin"
    if (Test-Path $mingwBin) { $env:PATH = "$mingwBin;$env:PATH" }
}
if (Test-Path $cargoBin) { $env:PATH = "$cargoBin;$env:PATH" }

$resolved = [System.IO.Path]::GetFullPath($Output)
$primaryData = Join-Path $resolved "LocalDeck-data"
$backup = $null
if (Test-Path $primaryData) {
    $backup = Join-Path ([System.IO.Path]::GetTempPath()) ("LocalDeck-rs-data-" + [Guid]::NewGuid().ToString("N"))
    New-Item -ItemType Directory -Force $backup | Out-Null
    Get-ChildItem -LiteralPath $primaryData -Force | Copy-Item -Destination $backup -Recurse -Force
}

Set-Location $PSScriptRoot
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed" }

$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $PSScriptRoot "target" }
$builtExe = Join-Path $targetDir "release\LocalDeck.exe"

New-Item -ItemType Directory -Force $resolved | Out-Null
Copy-Item $builtExe (Join-Path $resolved "LocalDeck.exe") -Force
Copy-Item (Join-Path $PSScriptRoot "assets\DSEG-LICENSE.txt") (Join-Path $resolved "DSEG-LICENSE.txt") -Force
if (Test-Path (Join-Path $PSScriptRoot "README.md")) {
    Copy-Item (Join-Path $PSScriptRoot "README.md") (Join-Path $resolved "README.md") -Force
}

if ($backup) {
    New-Item -ItemType Directory -Force $primaryData | Out-Null
    Get-ChildItem -LiteralPath $backup -Force | Copy-Item -Destination $primaryData -Recurse -Force
    Remove-Item $backup -Recurse -Force -ErrorAction SilentlyContinue
}

$exeOut = Join-Path $resolved "LocalDeck.exe"
if (Test-Path $exeOut) {
    try { icacls $exeOut /setintegritylevel Medium | Out-Null } catch {}
    try { Unblock-File -LiteralPath $exeOut -ErrorAction SilentlyContinue } catch {}
}

$kb = [math]::Round((Get-Item (Join-Path $resolved "LocalDeck.exe")).Length / 1KB, 1)
Write-Host "Built standalone Rust LocalDeck.exe: $kb KB (zero runtime needed)" -ForegroundColor Green
