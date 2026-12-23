# locallmy

> **Testez facilement les meilleurs LLMs open-source en local — sans jargon, après analyse de votre espace disque et de votre puissance de calcul.**

`locallmy` est un exécuteur open-source écrit en **Rust** pensé pour le grand public :

1. **Analyse matérielle préalable** : vérifie l'espace disque disponible (avec marge de sécurité), la RAM, le CPU et le GPU/VRAM (NVIDIA, AMD, Apple Silicon).
2. **Recommandation zéro-jargon** : traduit les contraintes techniques en profils compréhensibles (*Rapide*, *Équilibré*, *Qualité max*) adaptés à votre machine et à votre usage.
3. **Installation et test en un clic** : télécharge le moteur d'inférence léger et le modèle recommandé, puis ouvre un espace de test local 100 % privé et hors-ligne.
4. **Nettoyage propre** : possibilité d'essayer un modèle puis de libérer tout l'espace disque en un clic.

## Statut du projet

🚧 **Initialisation (`v0.1.0`)** — Squelette Rust en place (modèle matériel, catalogue initial, moteur de recommandation avec tests unitaires). La roadmap détaillée est en cours de définition.

## Démarrage rapide

Prérequis : [Rust toolchain](https://rustup.rs/) (édition 2024).

```bash
# Lancer l'aperçu du diagnostic et des recommandations
cargo run

# Exécuter les tests unitaires
cargo test
```

## Architecture initiale

```text
src/
├── main.rs          # Point d'entrée CLI
├── lib.rs           # Exports de la bibliothèque locallmy
├── hardware.rs      # Représentation et détection matérielle (CPU, RAM, GPU, disque)
├── catalog.rs       # Catalogue curé des meilleurs LLMs open-source
└── recommender.rs   # Scoring et recommandation (marge disque + capacité de calcul)
```

## Licence

MIT — voir [LICENSE](LICENSE).
