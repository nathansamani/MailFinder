# MailFinder

Application de bureau en Rust (`eframe` / `egui`) pour trouver des adresses e-mail publiques d'entreprises à partir d'une recherche en langage naturel (métier et ville) ou de l'adresse d'un site web.

![MailFinder](shots/now.png)

## Fonctionnement

- **Sources ouvertes et respectueuses** : annuaire officiel des entreprises (codes NAF + commune), OpenStreetMap et recherche web, avec respect systématique de `robots.txt` et espacement des requêtes.
- **Modes de recherche** : *Rapide* ou *Approfondie*, avec priorité donnée aux pages de contact et mentions légales.
- **Export** : copie dans le presse-papiers et export CSV compatible Excel (séparateur `;` et BOM UTF-8).
- **Mode terminal** : disponible via `--cherche "photographe mariage lyon"` (et `--approfondie`).

## Lancer l'application

```bash
cargo run --release
```
