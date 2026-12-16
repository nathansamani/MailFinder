# MailFinder

Application de bureau en Rust (`eframe` / `egui`) pour trouver et qualifier les coordonnées publiques d'entreprises à partir d'une recherche en langage naturel (métier et ville), d'une adresse de site web ou d'une liste par lot.

![MailFinder](shots/now.png)

## Fonctionnalités

- **Sources ouvertes et respectueuses** : annuaire officiel des entreprises (codes NAF + commune), OpenStreetMap et recherche web, avec respect systématique de `robots.txt` et espacement des requêtes.
- **Enrichissement automatique des contacts** : extraction des numéros de téléphone, profils réseaux sociaux (LinkedIn, Instagram, Facebook, X, YouTube), code postal / ville et numéro SIRET / SIREN (pages de contact, mentions légales et registre officiel).
- **Vérification DNS / MX en direct** : contrôle asynchrone des enregistrements `MX` (et repli `A`/`AAAA` selon RFC 5321, détection Null MX RFC 7505) pour écarter les domaines inactifs.
- **Recherche par lot** : saisie multi-lignes (ou séparateur `;`) et import de fichiers `.txt` / `.csv`.
- **Gestion de prospection** : tri interactif par colonnes, sélection multiple, favoris (`★`) persistants, dédoublonnage inter-recherches (« Nouveaux uniquement ») et thème **Clair / Sombre**.
- **Exports multiples** :
  - **CSV** compatible Excel / Numbers (BOM UTF-8, séparateur `;`, protection anti-formules)
  - **JSON** structuré complet
  - **TXT** (un e-mail par ligne)
- **Mode terminal** : `--cherche "photographe mariage lyon"`, `--lot liste.txt` et `--approfondie`.

## Construire et lancer

Lancer directement avec Cargo :

```bash
cargo run --release
```

Générer l'application macOS autonome `build/MailFinder.app` (avec icône Retina `AppIcon.icns` et signature locale ad hoc, ou via `MAILFINDER_SIGN_IDENTITY`) :

```bash
./build.sh
open build/MailFinder.app
```
