<#
.SYNOPSIS
  Builds the Windows MSI installer for Starlight (per-user x64, embedded CAB).

.DESCRIPTION
  Uses installer\out\stage\ (running installer\build.ps1 -SkipNsis first if missing
  or when -BuildStage is passed) and compiles installer\out\Starlight-<version>-x64.msi
  via WiX Toolset CLI (wix.exe).

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File installer\build-msi.ps1
#>
[CmdletBinding()]
param(
    [switch]$BuildStage,
    [string]$Version
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
$Installer = $PSScriptRoot
$Out = Join-Path $Installer "out"
$Stage = Join-Path $Out "stage"

if (-not $Version) {
    $toml = Get-Content (Join-Path $Root "Cargo.toml") -Raw
    if ($toml -match '(?ms)\[workspace\.package\].*?^version\s*=\s*"([^"]+)"') {
        $Version = $Matches[1]
    } else {
        throw "No se pudo leer la versión de Cargo.toml; usa -Version"
    }
}
$MsiVersion = ($Version -split '-')[0]
if ($MsiVersion -notmatch '^\d+\.\d+\.\d+$') {
    throw "Versión MSI inválida: $MsiVersion"
}

if ($BuildStage -or -not (Test-Path (Join-Path $Stage "Starlight.exe"))) {
    Write-Host "==> Generando stage con installer\build.ps1 -SkipNsis" -ForegroundColor Cyan
    & (Join-Path $Installer "build.ps1") -SkipNsis -Version $Version
    if ($LASTEXITCODE -ne 0) { throw "installer\build.ps1 falló ($LASTEXITCODE)" }
}

foreach ($req in @(
    (Join-Path $Stage "Starlight.exe"),
    (Join-Path $Stage "current"),
    (Join-Path $Stage "app-$Version\starlight.exe"),
    (Join-Path $Root "brand\windows\starlight.ico")
)) {
    if (-not (Test-Path $req)) { throw "Falta el archivo requerido: $req" }
}

function Find-WixExe {
    $cmd = Get-Command "wix.exe" -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }

    $candidates = @(
        "${env:ProgramFiles}\WiX Toolset v5.0\bin\wix.exe",
        "${env:ProgramFiles}\WiX Toolset v5\bin\wix.exe",
        "${env:ProgramFiles}\WiX Toolset v6.0\bin\wix.exe",
        "${env:ProgramFiles}\WiX Toolset v7.0\bin\wix.exe",
        "${env:ProgramFiles(x86)}\WiX Toolset v5.0\bin\wix.exe",
        "${env:ProgramFiles(x86)}\WiX Toolset v5\bin\wix.exe",
        "${env:USERPROFILE}\.dotnet\tools\wix.exe"
    )
    foreach ($c in $candidates) {
        if ($c -and (Test-Path $c)) { return $c }
    }

    $wingetMatch = Get-ChildItem -Path "${env:LOCALAPPDATA}\Microsoft\WinGet\Packages","${env:ProgramFiles}","${env:ProgramFiles(x86)}" -Recurse -Filter "wix.exe" -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($wingetMatch) { return $wingetMatch.FullName }

    throw "No se encontró wix.exe. Instala WiX Toolset CLI (winget install WiXToolset.WiXCLI)."
}

$WixExe = Find-WixExe

function Find-WixUiExtension($wixPath) {
    $wixRoot = Split-Path -Parent (Split-Path -Parent $wixPath)
    $parent1 = if ($wixRoot) { Split-Path -Parent $wixRoot } else { $null }
    $parent2 = if ($parent1) { Split-Path -Parent $parent1 } else { $null }
    $searchRoots = @(
        $wixRoot,
        $parent1,
        $parent2,
        "${env:USERPROFILE}\.wix"
    )
    foreach ($r in $searchRoots) {
        if ($r -and (Test-Path $r)) {
            $hit = Get-ChildItem -Path $r -Recurse -Filter "WixToolset.UI.wixext.dll" -ErrorAction SilentlyContinue | Select-Object -First 1
            if ($hit) { return $hit.FullName }
        }
    }
    return $null
}

$UiExt = Find-WixUiExtension $WixExe
New-Item -ItemType Directory -Force $Out | Out-Null
$OutMsi = Join-Path $Out "Starlight-$Version-x64.msi"
$IconPath = Join-Path $Root "brand\windows\starlight.ico"
$DialogBmp = Join-Path $Root "brand\installer\wix-dialog.bmp"
$BannerBmp = Join-Path $Root "brand\installer\wix-banner.bmp"
$LicenseRtf = Join-Path $Installer "license.rtf"
$WxsPath = Join-Path $Installer "starlight.wxs"

foreach ($asset in @($DialogBmp, $BannerBmp, $LicenseRtf)) {
    if (-not (Test-Path $asset)) { throw "Falta el recurso visual del instalador: $asset" }
}

Write-Host "==> Compilando MSI con $WixExe -> $OutMsi" -ForegroundColor Cyan
$wixArgs = @(
    "build",
    "-arch", "x64",
    "-d", "Version=$MsiVersion",
    "-d", "StageDir=$Stage",
    "-d", "IconPath=$IconPath",
    "-d", "DialogBmp=$DialogBmp",
    "-d", "BannerBmp=$BannerBmp",
    "-d", "LicenseRtf=$LicenseRtf",
    "-o", $OutMsi,
    $WxsPath
)
if ($UiExt) {
    $wixArgs = @("build", "-ext", $UiExt) + $wixArgs[1..($wixArgs.Length - 1)]
}
& $WixExe @wixArgs

if ($LASTEXITCODE -ne 0) {
    throw "wix build falló con código $LASTEXITCODE"
}

Write-Host "MSI generado: $OutMsi" -ForegroundColor Green
