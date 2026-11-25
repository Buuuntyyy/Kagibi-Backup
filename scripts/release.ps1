# Prépare une mise à jour à publier : installeur signé + fichier latest.json.
#
#   powershell -ExecutionPolicy Bypass -File scripts\release.ps1 -Notes "Corrections diverses."
#
# Avant : augmenter `version` dans app\src-tauri\Cargo.toml (seul endroit où elle est fixée).
# La clé privée de signature est lue dans les variables d'environnement de Tauri :
#   $env:TAURI_SIGNING_PRIVATE_KEY = "C:\chemin\vers\kagibi-updater.key"  (ou son contenu)
#   $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = "..."                         (si elle en a un)
#
# Résultat dans release\<version>\ : l'installeur (nom sans espace) et latest.json.
# À mettre en ligne dans cet ordre : d'abord l'installeur, ensuite latest.json (jamais
# annoncer un fichier qui n'est pas encore en ligne). latest.json remplace le précédent.

param(
    # Note de version affichée dans l'application (texte simple, quelques lignes).
    [string]$Notes = "",
    # Dossier en ligne qui contient latest.json et les installeurs. Par défaut, celui de
    # l'adresse intégrée à l'application (`ENDPOINT` dans updates.rs).
    [string]$BaseUrl = ""
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$tauriDir = Join-Path $root 'app\src-tauri'

if (-not $env:TAURI_SIGNING_PRIVATE_KEY) {
    throw "Clé privée absente : définis TAURI_SIGNING_PRIVATE_KEY (chemin du fichier .key ou son contenu)."
}
$pub = (Get-Content (Join-Path $tauriDir 'updater-key.pub') -Raw -ErrorAction SilentlyContinue)
if (-not $pub -or -not $pub.Trim()) {
    throw "app\src-tauri\updater-key.pub est vide : sans clé publique intégrée, les versions installées refuseraient cette mise à jour."
}

$cargo = Get-Content (Join-Path $tauriDir 'Cargo.toml') -Raw
if ($cargo -notmatch '(?m)^version\s*=\s*"([^"]+)"') { throw "Version introuvable dans Cargo.toml." }
$version = $Matches[1]

if (-not $BaseUrl) {
    $rs = Get-Content (Join-Path $tauriDir 'src\updates.rs') -Raw
    if ($rs -notmatch 'pub const ENDPOINT: &str = "([^"]+)"') { throw "ENDPOINT introuvable dans updates.rs." }
    $BaseUrl = $Matches[1] -replace '/[^/]*$', ''
}
$BaseUrl = $BaseUrl.TrimEnd('/')

$out = Join-Path $root "release\$version"
New-Item -ItemType Directory -Force $out | Out-Null

# Les fichiers de mise à jour (.sig) ne sont produits que pour une publication : une
# construction ordinaire (`npx tauri build`) n'a pas besoin de la clé privée.
# Tauri vérifie la signature produite avec la clé publique de la configuration : on y met
# celle d'updater-key.pub (seule source), ce qui refuse aussi une clé privée qui ne
# correspondrait pas à la clé intégrée au programme.
$config = Join-Path $out 'build-config.json'
$override = @{
    bundle  = @{ createUpdaterArtifacts = $true }
    plugins = @{ updater = @{ pubkey = $pub.Trim() } }
} | ConvertTo-Json -Depth 5
[System.IO.File]::WriteAllText($config, $override, (New-Object System.Text.UTF8Encoding $false))

Push-Location (Join-Path $root 'app')
try {
    npx tauri build --config $config
    if ($LASTEXITCODE -ne 0) { throw "La construction a échoué." }
} finally {
    Pop-Location
    Remove-Item $config -ErrorAction SilentlyContinue
}

$bundle = Join-Path $tauriDir 'target\release\bundle\nsis'
$setup = Join-Path $bundle "Kagibi Backup_${version}_x64-setup.exe"
$sig = "$setup.sig"
if (-not (Test-Path $setup) -or -not (Test-Path $sig)) { throw "Installeur ou signature introuvable dans $bundle." }

$name = "Kagibi-Backup_${version}_x64-setup.exe"
Copy-Item $setup (Join-Path $out $name) -Force
Copy-Item $sig (Join-Path $out "$name.sig") -Force

$manifest = [ordered]@{
    version   = $version
    notes     = $Notes
    pub_date  = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    platforms = [ordered]@{
        'windows-x86_64' = [ordered]@{
            signature = (Get-Content $sig -Raw).Trim()
            url       = "$BaseUrl/$version/$name"
        }
    }
}
# UTF-8 sans BOM : la note peut contenir des accents.
$json = $manifest | ConvertTo-Json -Depth 5
[System.IO.File]::WriteAllText((Join-Path $out 'latest.json'), $json, (New-Object System.Text.UTF8Encoding $false))

Write-Host ""
Write-Host "Version $version prête dans $out"
Write-Host "1. Mettre en ligne $name dans $BaseUrl/$version/"
Write-Host "2. Puis remplacer $BaseUrl/latest.json"
