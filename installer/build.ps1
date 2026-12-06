<#
.SYNOPSIS
  Builds Starlight for release and assembles the installer payload.

.DESCRIPTION
  1. cargo build --release -p sl-shell            (starlight.exe)
  2. cargo build --release -p sl-update --bin starlight-launcher
  3. npm run build in ui/                         (ui/dist)
  4. Assembles installer/out/stage:
       Starlight.exe (launcher)  current  app-<ver>\starlight.exe  app-<ver>\ui\dist\
       app-<ver>\widgets-builtin\starlight.builtin.*.slw  (from packages/widgets-builtin/release)
  5. Builds the update package installer/out/starlight-<ver>.zip (starlight.exe + ui\dist + widgets-builtin)
  6. Optional: signs the feed (-PackageUrl + -SigningKey) -> installer/out/feed.json
  7. Runs makensis if available (skipped with a warning otherwise).

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File installer\build.ps1
  powershell -File installer\build.ps1 -PackageUrl https://updates.example/stable/starlight-0.2.0.zip -SigningKey D:\offline\update_private.key
#>
[CmdletBinding()]
param(
    [switch]$SkipCargo,
    [switch]$SkipUi,
    [switch]$SkipNsis,
    [switch]$UseNsis,
    [string]$Version,
    [string]$Channel = "stable",
    [string]$PackageUrl,
    [string]$SigningKey
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
$Root = Split-Path -Parent $PSScriptRoot
$Installer = $PSScriptRoot
$Out = Join-Path $Installer "out"
$Stage = Join-Path $Out "stage"
$Target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $Root "target" }
$Release = Join-Path $Target "release"

function Step($msg) { Write-Host "==> $msg" -ForegroundColor Cyan }
function Invoke-Checked($exe, [string[]]$argv, $cwd) {
    Push-Location $cwd
    try {
        & $exe @argv
        if ($LASTEXITCODE -ne 0) { throw "$exe $($argv -join ' ') failed ($LASTEXITCODE)" }
    } finally { Pop-Location }
}

if (-not $Version) {
    $toml = Get-Content (Join-Path $Root "Cargo.toml") -Raw
    if ($toml -match '(?ms)\[workspace\.package\].*?^version\s*=\s*"([^"]+)"') { $Version = $Matches[1] }
    else { throw "No se pudo leer la versión de Cargo.toml; usa -Version" }
}
if ($Version -notmatch '^\d+\.\d+\.\d+(-[0-9A-Za-z.]+)?$') { throw "Versión inválida: $Version" }
Step "Starlight $Version"

if (-not $SkipCargo) {
    Step "cargo build --release -p sl-shell"
    Invoke-Checked "cargo" @("build", "--release", "-p", "sl-shell") $Root
    Step "cargo build --release -p sl-update --bin starlight-launcher"
    Invoke-Checked "cargo" @("build", "--release", "-p", "sl-update", "--bin", "starlight-launcher") $Root
    Step "cargo build --release -p sl-installer"
    Invoke-Checked "cargo" @("build", "--release", "-p", "sl-installer") $Root
}

$Ui = Join-Path $Root "ui"
if (-not $SkipUi) {
    if (-not (Test-Path (Join-Path $Ui "node_modules"))) {
        Step "npm ci (ui)"
        Invoke-Checked "npm.cmd" @("ci") $Ui
    }
    Step "npm run build (ui)"
    Invoke-Checked "npm.cmd" @("run", "build") $Ui
}

# ── assemble ──
Step "Ensamblando $Stage"
foreach ($f in @((Join-Path $Release "starlight.exe"), (Join-Path $Release "starlight-launcher.exe"), (Join-Path $Ui "dist\base.html"))) {
    if (-not (Test-Path $f)) { throw "Falta $f (¿build omitido?)" }
}
if (Test-Path $Stage) { Remove-Item -Recurse -Force $Stage }
$AppDir = Join-Path $Stage "app-$Version"
New-Item -ItemType Directory -Force (Join-Path $AppDir "ui") | Out-Null
Copy-Item (Join-Path $Release "starlight.exe") $AppDir
Copy-Item -Recurse (Join-Path $Ui "dist") (Join-Path $AppDir "ui\dist")
# Factory widgets: sl-shell (builtin_widgets.rs) installs them at start from
# <exe_dir>\widgets-builtin; only `starlight.builtin.*.slw` files are trusted there.
$BuiltinWidgets = Join-Path $Root "packages\widgets-builtin\release"
$slw = @(Get-ChildItem -File -Path $BuiltinWidgets -Filter "starlight.builtin.*.slw" -ErrorAction SilentlyContinue)
if ($slw.Count -eq 0) { throw "No hay widgets integrados en $BuiltinWidgets (npm --prefix packages\widgets-builtin run pack-all)" }
$WidgetsDir = Join-Path $AppDir "widgets-builtin"
New-Item -ItemType Directory -Force $WidgetsDir | Out-Null
foreach ($f in $slw) { Copy-Item $f.FullName $WidgetsDir }
Write-Host "    widgets integrados: $($slw.Count)"
Copy-Item (Join-Path $Release "starlight-launcher.exe") (Join-Path $Stage "Starlight.exe")
[System.IO.File]::WriteAllText((Join-Path $Stage "current"), $Version)

# ── update package (payload of the signed feed) ──
$Pkg = Join-Path $Out "starlight-$Version.zip"
if (Test-Path $Pkg) { Remove-Item -Force $Pkg }
Step "Paquete de actualización $Pkg"
Compress-Archive -Path (Join-Path $AppDir "*") -DestinationPath $Pkg -CompressionLevel Optimal
$hash = (Get-FileHash -Algorithm SHA256 $Pkg).Hash.ToLowerInvariant()
Write-Host "    sha256 $hash  size $((Get-Item $Pkg).Length)"

if ($PackageUrl) {
    if (-not $SigningKey) { throw "-PackageUrl requiere -SigningKey (clave privada offline)" }
    Step "Firmando feed"
    $feed = Join-Path $Out "feed.json"
    Push-Location $Root
    try {
        $json = & cargo run -q --release -p sl-update --example sign-feed -- sign $Pkg $Version $PackageUrl $SigningKey $Channel
        if ($LASTEXITCODE -ne 0) { throw "sign-feed falló" }
        [System.IO.File]::WriteAllText($feed, ($json -join "`n"))
    } finally { Pop-Location }
    Write-Host "    $feed"
}

# ── Custom animated setup.exe (or NSIS fallback with -UseNsis) ──
if ($SkipNsis) { Step "Instalador setup.exe omitido (-SkipNsis)"; return }

$Setup = Join-Path $Out "Starlight-$Version-setup.exe"
$CustomStub = Join-Path $Release "starlight-installer.exe"

if (-not $UseNsis) {
    if (-not (Test-Path $CustomStub)) {
        throw "Falta $CustomStub (compila con cargo build --release -p sl-installer o pasa -UseNsis)"
    }
    $StageZip = Join-Path $Out "stage-bundle-$Version.zip"
    if (Test-Path $StageZip) { Remove-Item -Force $StageZip }
    Step "Empaquetando instalador personalizado -> $Setup"
    Compress-Archive -Path (Join-Path $Stage "*") -DestinationPath $StageZip -CompressionLevel Optimal

    $stubBytes = [System.IO.File]::ReadAllBytes($CustomStub)
    $zipBytes = [System.IO.File]::ReadAllBytes($StageZip)
    $lenBytes = [System.BitConverter]::GetBytes([uint64]$zipBytes.LongLength)
    $magicBytes = [System.Text.Encoding]::ASCII.GetBytes("SLINST01")

    $fs = [System.IO.File]::Create($Setup)
    try {
        $fs.Write($stubBytes, 0, $stubBytes.Length)
        $fs.Write($zipBytes, 0, $zipBytes.Length)
        $fs.Write($lenBytes, 0, $lenBytes.Length)
        $fs.Write($magicBytes, 0, $magicBytes.Length)
    } finally {
        $fs.Dispose()
    }
    Remove-Item -Force $StageZip
    Write-Host "Instalador personalizado: $Setup ($([Math]::Round((Get-Item $Setup).Length / 1MB, 2)) MB)" -ForegroundColor Green
    return
}

$makensis = (Get-Command makensis -ErrorAction SilentlyContinue).Source
if (-not $makensis) {
    foreach ($c in @("${env:ProgramFiles(x86)}\NSIS\makensis.exe", "$env:ProgramFiles\NSIS\makensis.exe")) {
        if ($c -and (Test-Path $c)) { $makensis = $c; break }
    }
}
if (-not $makensis) {
    Write-Warning "makensis no encontrado: se omite el instalador. Instala NSIS 3 (winget install NSIS.NSIS) y repite."
    Write-Host "Carpeta lista: $Stage"
    return
}
Step "makensis -> $Setup"
Invoke-Checked $makensis @("/V2", "/DVERSION=$Version", "/DVIVERSION=$(($Version -split '-')[0]).0", "/DSTAGE=$Stage", "/DOUTFILE=$Setup", (Join-Path $Installer "starlight.nsi")) $Installer
Write-Host "Instalador: $Setup"
