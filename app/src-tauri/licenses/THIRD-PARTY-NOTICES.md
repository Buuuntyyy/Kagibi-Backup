# Composants tiers

## Kopia

Cette application embarque le programme **Kopia** (sauvegarde chiffrée et dédupliquée), qu'elle
lance en arrière-plan.

- Version : 0.23.1
- Licence : Apache License 2.0 (texte complet dans `kopia-LICENSE.txt`, à côté de ce fichier)
- Source : https://github.com/kopia/kopia

Kopia est un projet indépendant, non modifié ici.

## smartmontools (Windows)

Cette application embarque le programme **smartctl** du projet smartmontools, qu'elle ne lance
que pour l'analyse détaillée des disques demandée par l'utilisateur.

- Version : 7.5
- Licence : GNU General Public License, version 2 ou ultérieure (texte dans
  `smartmontools-COPYING.txt`, à côté de ce fichier)
- Code source de cette version :
  https://github.com/smartmontools/smartmontools/releases/download/RELEASE_7_5/smartmontools-7.5.tar.gz
- Site : https://www.smartmontools.org

smartctl est un programme séparé, non modifié ici, lancé comme tel.

## Autres dépendances

L'interface et le cœur de l'application utilisent des bibliothèques JavaScript et Rust
(Tauri, React, etc.) placées sous leurs propres licences, listées dans `package-lock.json` et
`Cargo.lock` du code source. Un inventaire complet des licences reste à produire avant toute
distribution large.
