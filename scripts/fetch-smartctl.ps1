<#
.SYNOPSIS
  Récupère smartctl (smartmontools), embarqué pour l'analyse détaillée des disques.

.DESCRIPTION
  smartmontools ne publie pour Windows qu'un installeur. Ce script ne le lance **jamais** : il
  vérifie sa somme SHA-256 puis en extrait seulement smartctl.exe avec 7-Zip, et vérifie aussi
  la somme du programme extrait. Il n'écrit rien tant que les sommes ne sont pas bonnes.

.PARAMETER SetupPath
  Installeur déjà téléchargé (smartmontools-<version>.win32-setup.exe) : aucun téléchargement.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\fetch-smartctl.ps1
#>
param([string]$SetupPath)

$ErrorActionPreference = 'Stop'

# --- Version fixée : pour en changer, mettre à jour la version ET les deux sommes (la somme
#     de smartctl.exe figure dans doc\checksums64.txt à l'intérieur de l'installeur).
$Version   = '7.5'
$Release   = 'RELEASE_7_5'
$SetupHash = '896337fcc253220614cf8cdbd5cf2321c5aa326a37a04160a672a281e6104c70'
$ExeHash   = 'b5db94e5082c042be44994b7a4fa8f7b5c8e713b2ab1c9a560d8f7a7995ea27d'
$Asset     = "smartmontools-$Version.win32-setup.exe"
$Url       = "https://github.com/smartmontools/smartmontools/releases/download/$Release/$Asset"
$Target    = 'x86_64-pc-windows-msvc'

$Root    = Split-Path $PSScriptRoot -Parent
$BinDir  = Join-Path $Root 'app\src-tauri\binaries'
$ExePath = Join-Path $BinDir "smartctl-$Target.exe"

if ((Test-Path $ExePath) -and ((Get-FileHash $ExePath -Algorithm SHA256).Hash -eq $ExeHash)) {
    Write-Host "smartctl $Version est déjà en place : $ExePath"
    return
}

$SevenZip = (Get-Command 7z -ErrorAction SilentlyContinue).Source
if (-not $SevenZip) { $SevenZip = Join-Path $env:ProgramFiles '7-Zip\7z.exe' }
if (-not (Test-Path $SevenZip)) { throw "7-Zip est nécessaire pour extraire smartctl (https://www.7-zip.org)." }

$Work = Join-Path ([IO.Path]::GetTempPath()) ("smartctl-fetch-" + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $Work | Out-Null
try {
    if ($SetupPath) {
        $Setup = (Resolve-Path $SetupPath).Path
        Write-Host "Installeur local : $Setup"
    } else {
        $Setup = Join-Path $Work $Asset
        Write-Host "Téléchargement de $Url"
        Invoke-WebRequest -Uri $Url -OutFile $Setup -UseBasicParsing
    }
    if ((Get-FileHash -Path $Setup -Algorithm SHA256).Hash -ne $SetupHash) {
        throw "Somme de contrôle incorrecte pour $Asset. Rien n'a été installé."
    }

    $Extract = Join-Path $Work 'extrait'
    & $SevenZip x $Setup "-o$Extract" 'bin\smartctl.exe' -y | Out-Null
    $Exe = Join-Path $Extract 'bin\smartctl.exe'
    if (-not (Test-Path $Exe) -or ((Get-FileHash -Path $Exe -Algorithm SHA256).Hash -ne $ExeHash)) {
        throw "smartctl.exe absent ou différent de celui attendu. Rien n'a été installé."
    }

    New-Item -ItemType Directory -Path $BinDir -Force | Out-Null
    Copy-Item -Path $Exe -Destination $ExePath -Force
    Write-Host "smartctl $Version installé : $ExePath"
}
finally {
    Remove-Item -Path $Work -Recurse -Force -ErrorAction SilentlyContinue
}
