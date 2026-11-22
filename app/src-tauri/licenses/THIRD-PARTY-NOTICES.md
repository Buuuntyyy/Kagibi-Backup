# Composants tiers

## Kopia

Cette application embarque le programme **Kopia** (sauvegarde chiffrée et dédupliquée), qu'elle
lance en arrière-plan.

- Version : 0.23.1
- Licence : Apache License 2.0 (texte complet dans `kopia-LICENSE.txt`, à côté de ce fichier)
- Source : https://github.com/kopia/kopia

Kopia est un projet indépendant, non modifié ici.

## Autres dépendances

L'interface et le cœur de l'application utilisent des bibliothèques JavaScript et Rust
(Tauri, React, etc.) placées sous leurs propres licences, listées dans `package-lock.json` et
`Cargo.lock` du code source. Un inventaire complet des licences reste à produire avant toute
distribution large.
