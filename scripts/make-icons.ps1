# Génère toutes les icônes de l'application à partir de app/src-tauri/icons/logo.svg, et
# les petites tailles à partir de logo-small.svg (le K y est plus grand, donc lisible).
# Les deux viennent du kit logo Kagibi (icône et favicon « backup »).
#
#   powershell -ExecutionPolicy Bypass -File scripts\make-icons.ps1
#
# 1. `tauri icon` produit les icônes de toutes les plateformes (PNG, .icns, .ico).
# 2. L'icon.ico de Tauri ne contient que 16, 24, 32, 48, 64 et 256 pixels : nets à 100 %
#    et 200 % seulement. On le refait avec en plus les tailles des échelles d'affichage
#    courantes (125, 150, 175 %), pour que Windows n'ait jamais à agrandir ou réduire
#    l'icône de la barre des tâches (24 px à 100 %) ni de la barre de titre (16 px).
# 3. Les icônes Android et iOS, inutiles ici, sont supprimées.

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$app = Join-Path $root 'app'
$icons = Join-Path $app 'src-tauri\icons'
$svg = Join-Path $icons 'logo.svg'
$small = Join-Path $icons 'logo-small.svg'
# Jusqu'à cette taille, on prend le dessin des petites tailles.
$smallUpTo = 48

# Barre de titre (16 × échelle), barre des tâches (24 × échelle), grande icône (32 × échelle),
# Explorateur (48, 64, 96, 128, 256).
$sizes = 16, 20, 24, 28, 30, 32, 36, 40, 42, 48, 56, 60, 64, 72, 80, 96, 128, 256

Push-Location $app
try {
    npx tauri icon $svg -o $icons
    if ($LASTEXITCODE -ne 0) { throw "tauri icon a échoué" }

    $tmp = Join-Path ([IO.Path]::GetTempPath()) ("kagibi-icons-" + [guid]::NewGuid())
    New-Item -ItemType Directory $tmp | Out-Null
    npx tauri icon $svg -o $tmp -p (($sizes | Where-Object { $_ -gt $smallUpTo }) -join ',')
    if ($LASTEXITCODE -ne 0) { throw "tauri icon (grandes tailles) a échoué" }
    npx tauri icon $small -o $tmp -p (($sizes | Where-Object { $_ -le $smallUpTo }) -join ',')
    if ($LASTEXITCODE -ne 0) { throw "tauri icon (petites tailles) a échoué" }
} finally {
    Pop-Location
}

# Le PNG de 32 pixels suit le même dessin que les petites tailles de l'icône.
$png32 = Get-ChildItem $tmp -Filter '32*.png' | Where-Object { $_.Name -match '^32x32\.png$|^32\.png$' } | Select-Object -First 1
if ($png32) { Copy-Item $png32.FullName (Join-Path $icons '32x32.png') -Force }

# Fichier ICO : en-tête, une entrée de 16 octets par image, puis les images (PNG).
$images = foreach ($s in $sizes) {
    $png = Get-ChildItem $tmp -Filter "$s*.png" | Where-Object { $_.Name -match "^${s}x${s}\.png$|^$s\.png$" } | Select-Object -First 1
    if (-not $png) { throw "Taille $s introuvable dans $tmp" }
    [pscustomobject]@{ Size = $s; Bytes = [IO.File]::ReadAllBytes($png.FullName) }
}
$out = New-Object IO.MemoryStream
$w = New-Object IO.BinaryWriter($out)
$w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]$images.Count)
$offset = 6 + 16 * $images.Count
foreach ($img in $images) {
    $dim = if ($img.Size -ge 256) { 0 } else { $img.Size }
    $w.Write([byte]$dim); $w.Write([byte]$dim)   # largeur, hauteur (0 = 256)
    $w.Write([byte]0); $w.Write([byte]0)         # palette, réservé
    $w.Write([uint16]1); $w.Write([uint16]32)    # plans, bits par pixel
    $w.Write([uint32]$img.Bytes.Length); $w.Write([uint32]$offset)
    $offset += $img.Bytes.Length
}
foreach ($img in $images) { $w.Write($img.Bytes) }
$w.Flush()
[IO.File]::WriteAllBytes((Join-Path $icons 'icon.ico'), $out.ToArray())

Remove-Item -Recurse -Force $tmp, (Join-Path $icons 'android'), (Join-Path $icons 'ios') -ErrorAction SilentlyContinue
Write-Host "icon.ico : $($sizes -join ', ') px"
