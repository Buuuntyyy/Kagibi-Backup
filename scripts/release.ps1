# Prépare, et au besoin publie, une mise à jour : installeur signé + fichier latest.json.
#
#   powershell -ExecutionPolicy Bypass -File scripts\release.ps1 -Plan
#   powershell -ExecutionPolicy Bypass -File scripts\release.ps1 -Notes "Corrections diverses."
#   powershell -ExecutionPolicy Bypass -File scripts\release.ps1 -Notes "..." -Publish
#
# Avant : augmenter `version` dans app\src-tauri\Cargo.toml (seul endroit où elle est fixée),
# valider et pousser ce commit sur GitHub.
# La clé privée de signature est lue dans les variables d'environnement de Tauri :
#   $env:TAURI_SIGNING_PRIVATE_KEY = "C:\chemin\vers\kagibi-updater.key"  (ou son contenu)
#   $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = "..."                         (si elle en a un)
#
# Résultat dans release\<version>\ : l'installeur (nom sans espace) et latest.json.
#
# Adresse des mises à jour (`ENDPOINT` dans updates.rs) :
# - Releases GitHub (…/releases/latest/download/latest.json) : -Publish crée la Release
#   v<version> avec ses deux fichiers, d'abord en brouillon, puis la rend publique en une
#   fois : les applications installées ne voient jamais une Release à moitié envoyée.
#   Demande `gh` connecté au compte du dépôt. C'est aussi ce que fait la publication
#   automatique (.github/workflows/release.yml) quand on pousse une étiquette v<version>.
# - autre serveur : mettre en ligne d'abord l'installeur, ensuite latest.json (jamais
#   annoncer un fichier qui n'est pas encore en ligne).

param(
    # Note de version affichée dans l'application (texte simple, quelques lignes).
    [string]$Notes = "",
    # Dossier en ligne des installeurs, pour un autre serveur que GitHub. Par défaut,
    # déduit de l'adresse intégrée à l'application (`ENDPOINT` dans updates.rs).
    [string]$BaseUrl = "",
    # Affiche ce qui serait publié, sans rien construire ni demander la clé.
    [switch]$Plan,
    # Crée la Release GitHub (adresse GitHub seulement).
    [switch]$Publish
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$tauriDir = Join-Path $root 'app\src-tauri'

$cargo = Get-Content (Join-Path $tauriDir 'Cargo.toml') -Raw
if ($cargo -notmatch '(?m)^version\s*=\s*"([^"]+)"') { throw "Version introuvable dans Cargo.toml." }
$version = $Matches[1]
$tag = "v$version"
$name = "Kagibi-Backup_${version}_x64-setup.exe"

$rs = Get-Content (Join-Path $tauriDir 'src\updates.rs') -Raw
if ($rs -notmatch 'pub const ENDPOINT: &str =\s*"([^"]+)"') { throw "ENDPOINT introuvable dans updates.rs." }
$endpoint = $Matches[1]
$github = $null
if ($endpoint -match '^https://github\.com/([^/]+/[^/]+)/releases/latest/download/latest\.json$') {
    $github = $Matches[1]
}

if ($github) {
    if ($BaseUrl) { throw "-BaseUrl ne sert pas avec une adresse GitHub." }
    $installerUrl = "https://github.com/$github/releases/download/$tag/$name"
} else {
    if ($Publish) { throw "-Publish ne vaut que pour une adresse de Releases GitHub (ENDPOINT : $endpoint)." }
    if (-not $BaseUrl) { $BaseUrl = $endpoint -replace '/[^/]*$', '' }
    $BaseUrl = $BaseUrl.TrimEnd('/')
    $installerUrl = "$BaseUrl/$version/$name"
}

if ($Plan) {
    Write-Host "Version      : $version"
    Write-Host "Adresse lue  : $endpoint"
    Write-Host "Installeur   : $installerUrl"
    if ($github) { Write-Host "Release      : $tag sur github.com/$github" }
    return
}

$pub = (Get-Content (Join-Path $tauriDir 'updater-key.pub') -Raw -ErrorAction SilentlyContinue)
if (-not $pub -or -not $pub.Trim()) {
    throw "app\src-tauri\updater-key.pub est vide : sans clé publique intégrée, les versions installées refuseraient cette mise à jour."
}
if (-not $env:TAURI_SIGNING_PRIVATE_KEY) {
    throw "Clé privée absente : définis TAURI_SIGNING_PRIVATE_KEY (chemin du fichier .key ou son contenu)."
}

# Publication automatique (GitHub Actions) : l'étiquette poussée désigne déjà le commit.
$fromTag = [bool]$env:GITHUB_ACTIONS
if ($Publish) {
    if ($fromTag) {
        if ($env:GITHUB_REF_NAME -ne $tag) {
            throw "L'étiquette $($env:GITHUB_REF_NAME) ne correspond pas à la version de Cargo.toml ($tag)."
        }
    } else {
        # La Release désigne un commit : il doit être sur GitHub, et c'est bien lui qu'on construit.
        $head = (git -C $root rev-parse HEAD).Trim()
        if ($LASTEXITCODE -ne 0) { throw "Dépôt git introuvable." }
        if (git -C $root status --porcelain) { throw "Des modifications ne sont pas validées : valide-les avant de publier." }
        git -C $root fetch --quiet origin
        $onRemote = git -C $root branch -r --contains $head
        if (-not $onRemote) { throw "Le commit $head n'est pas encore sur GitHub : pousse-le avant de publier." }
    }
    # « release not found » arrive sur la sortie d'erreur : avec 'Stop', PowerShell 5.1 en
    # ferait une erreur fatale. Seul le code de retour compte ici.
    $previous = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    gh release view $tag --repo $github 2>&1 | Out-Null
    $exists = $LASTEXITCODE -eq 0
    $ErrorActionPreference = $previous
    if ($exists) { throw "La Release $tag existe déjà : augmente la version dans Cargo.toml." }
}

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

Copy-Item $setup (Join-Path $out $name) -Force
Copy-Item $sig (Join-Path $out "$name.sig") -Force

$manifest = [ordered]@{
    version   = $version
    notes     = $Notes
    pub_date  = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    platforms = [ordered]@{
        'windows-x86_64' = [ordered]@{
            signature = (Get-Content $sig -Raw).Trim()
            url       = $installerUrl
        }
    }
}
# UTF-8 sans BOM : la note peut contenir des accents.
$json = $manifest | ConvertTo-Json -Depth 5
$latest = Join-Path $out 'latest.json'
[System.IO.File]::WriteAllText($latest, $json, (New-Object System.Text.UTF8Encoding $false))

Write-Host ""
Write-Host "Version $version prête dans $out"

if ($Publish) {
    $notesFile = Join-Path $out 'notes.txt'
    $text = if ($Notes) { $Notes } else { "Kagibi Backup $version" }
    [System.IO.File]::WriteAllText($notesFile, $text, (New-Object System.Text.UTF8Encoding $false))
    $target = if ($fromTag) { @() } else { @('--target', $head) }
    gh release create $tag (Join-Path $out $name) $latest --repo $github @target --title "Kagibi Backup $version" --notes-file $notesFile --draft
    if ($LASTEXITCODE -ne 0) { throw "Création de la Release impossible." }
    # Publique d'un coup, une fois les deux fichiers envoyés : c'est alors la « dernière ».
    gh release edit $tag --repo $github --draft=false --latest
    if ($LASTEXITCODE -ne 0) { throw "La Release $tag est restée en brouillon : publie-la sur GitHub." }
    Write-Host "Publiée : https://github.com/$github/releases/tag/$tag"
} elseif ($github) {
    Write-Host "Pour la publier : relance avec -Publish, ou pousse l'étiquette $tag (publication automatique)."
} else {
    Write-Host "1. Mettre en ligne $name dans $BaseUrl/$version/"
    Write-Host "2. Puis remplacer $BaseUrl/latest.json"
}
