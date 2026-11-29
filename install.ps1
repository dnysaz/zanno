$ErrorActionPreference = "Stop"

$Repo = "dnysaz/zanno"
$Base = if ($env:ZANNO_BASE_URL) { $env:ZANNO_BASE_URL } else { "https://github.com/$Repo" }
$Version = if ($env:ZANNO_VERSION) { $env:ZANNO_VERSION } else { "latest" }
$CargoBin = if ($env:CARGO_HOME) { Join-Path $env:CARGO_HOME "bin" } else { Join-Path $env:USERPROFILE ".cargo\bin" }
$InstallDir = if ($env:ZANNO_INSTALL_DIR) { $env:ZANNO_INSTALL_DIR } else { $CargoBin }

function Show-Finish {
  $zanno = Join-Path $InstallDir "zanno.exe"
  $zn = Join-Path $InstallDir "zn.exe"
  if (Test-Path $zanno) {
    $ver = & $zanno --version
    Write-Host "$ver installed to $zanno"
    Write-Host "Short alias: $zn"
  }
  if (($env:Path -split ';') -notcontains $InstallDir) {
    Write-Host "Add to your PATH:  [Environment]::SetEnvironmentVariable('Path', \"$InstallDir;`$env:Path\", 'User')"
  }
  Write-Host "Run:  zanno --help   or   zn --help"
}

# Local checkout mode (ignored when piped from the web).
if ($PSScriptRoot -and (Test-Path (Join-Path $PSScriptRoot "Cargo.toml"))) {
  Write-Host "Building zanno from local source..."
  Push-Location $PSScriptRoot
  cargo install --path . --force
  Pop-Location
  New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
  Copy-Item -Force (Join-Path $CargoBin "zanno.exe") (Join-Path $InstallDir "zanno.exe")
  Copy-Item -Force (Join-Path $InstallDir "zanno.exe") (Join-Path $InstallDir "zn.exe")
  Show-Finish
  exit 0
}

$asset = "zanno-windows-x86_64"
if ($Version -eq "latest") {
  $url = "$Base/releases/latest/download/$asset.zip"
} else {
  $url = "$Base/releases/download/$Version/$asset.zip"
}

$tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("zanno-install-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $tmp | Out-Null
try {
  $zip = Join-Path $tmp "zanno.zip"
  try {
    Invoke-WebRequest -Uri $url -OutFile $zip -ErrorAction Stop
    Expand-Archive -Path $zip -DestinationPath $tmp -Force
    $zannoExe = Join-Path $tmp "zanno.exe"
    if (-not (Test-Path $zannoExe)) { throw "archive does not contain zanno.exe" }
    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    Copy-Item -Force $zannoExe (Join-Path $InstallDir "zanno.exe")
    Copy-Item -Force (Join-Path $InstallDir "zanno.exe") (Join-Path $InstallDir "zn.exe")
  } catch {
    Write-Host "No prebuilt binary found. Falling back to building from source with cargo..."
    cargo install --git "https://github.com/$Repo.git" --force
    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    Copy-Item -Force (Join-Path $CargoBin "zanno.exe") (Join-Path $InstallDir "zanno.exe")
    Copy-Item -Force (Join-Path $InstallDir "zanno.exe") (Join-Path $InstallDir "zn.exe")
  }
  Show-Finish
} finally {
  Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
