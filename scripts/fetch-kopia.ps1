<#
.SYNOPSIS
  Récupère le binaire Kopia embarqué dans l'application, après vérification de sa somme SHA-256.

.DESCRIPTION
  Tauri exige que le programme embarqué (« sidecar ») existe avant toute compilation, sous le
  nom  binaries/kopia-<cible>.exe. Ce script le télécharge depuis la version officielle de
  Kopia, vérifie la somme de contrôle fixée ci-dessous, puis le copie au bon endroit.

  Il n'écrit rien tant que la somme de contrôle n'est pas bonne.

.PARAMETER ZipPath
  Archive déjà téléchargée (kopia-<version>-windows-x64.zip) : aucun téléchargement.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\fetch-kopia.ps1
  powershell -ExecutionPolicy Bypass -File scripts\fetch-kopia.ps1 -ZipPath C:\Temp\kopia-0.23.1-windows-x64.zip
#>
param([string]$ZipPath)

$ErrorActionPreference = 'Stop'

# --- Version fixée : pour en changer, mettre à jour la version ET la somme de contrôle
#     (publiée dans checksums.txt de la version sur GitHub), puis relancer ce script.
$Version = '0.23.1'
$Sha256  = 'f0369d9657dbe47a1b8b6ff4e308c5958a4813b405d4e32ae9d81b3f2b3d8251'
$Asset   = "kopia-$Version-windows-x64.zip"
$Url     = "https://github.com/kopia/kopia/releases/download/v$Version/$Asset"
$Target  = 'x86_64-pc-windows-msvc'   # cible de compilation Rust correspondante

$Root     = Split-Path $PSScriptRoot -Parent
$BinDir   = Join-Path $Root 'app\src-tauri\binaries'
$ExePath  = Join-Path $BinDir "kopia-$Target.exe"
$Stamp    = Join-Path $BinDir 'kopia.version'

if ((Test-Path $ExePath) -and (Test-Path $Stamp) -and ((Get-Content $Stamp -Raw).Trim() -eq $Version)) {
    Write-Host "Kopia $Version est déjà en place : $ExePath"
    return
}

# Chaque téléchargement et chaque extraction ont leur propre dossier neuf, jamais le dossier du projet.
$Work = Join-Path ([IO.Path]::GetTempPath()) ("kopia-fetch-" + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $Work | Out-Null
try {
    if ($ZipPath) {
        $Zip = (Resolve-Path $ZipPath).Path
        Write-Host "Archive locale : $Zip"
    } else {
        $Zip = Join-Path $Work $Asset
        Write-Host "Téléchargement de $Url"
        Invoke-WebRequest -Uri $Url -OutFile $Zip -UseBasicParsing
    }

    $Actual = (Get-FileHash -Path $Zip -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($Actual -ne $Sha256) {
        throw "Somme de contrôle incorrecte pour $Asset.`n  attendue : $Sha256`n  obtenue  : $Actual`nRien n'a été installé."
    }
    Write-Host "Somme de contrôle vérifiée."

    $Extract = Join-Path $Work 'extrait'
    New-Item -ItemType Directory -Path $Extract | Out-Null
    Expand-Archive -Path $Zip -DestinationPath $Extract -Force

    $Exe = Get-ChildItem -Path $Extract -Recurse -Filter 'kopia.exe' | Select-Object -First 1
    if (-not $Exe) { throw "kopia.exe introuvable dans l'archive." }

    New-Item -ItemType Directory -Path $BinDir -Force | Out-Null
    Copy-Item -Path $Exe.FullName -Destination $ExePath -Force
    Set-Content -Path $Stamp -Value $Version -Encoding ascii
    Write-Host "Kopia $Version installé : $ExePath"
}
finally {
    Remove-Item -Path $Work -Recurse -Force -ErrorAction SilentlyContinue
}
