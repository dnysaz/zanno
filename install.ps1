$ErrorActionPreference = "Stop"

Push-Location $PSScriptRoot
cargo install --path . --force
Pop-Location

$bin = Join-Path $env:USERPROFILE ".cargo\bin"
$zannoExe = Join-Path $bin "zanno.exe"
$znExe = Join-Path $bin "zn.exe"
if (Test-Path $zannoExe) {
  Copy-Item -Force $zannoExe $znExe
  Write-Host "Short alias created: zn.exe"
}

Write-Host ""
Write-Host "zanno installed (short alias: zn)."
if (($env:Path -split ';') -notcontains $bin) {
  Write-Host "If 'zanno' or 'zn' is not found, add this directory to your PATH:"
  Write-Host "  $bin"
}
Write-Host ""
Write-Host "Run:  zanno --help   or   zn --help"
