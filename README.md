# locallmy

> **Testez facilement les meilleurs LLMs open-source en local — sans jargon, après analyse de votre espace disque et de votre puissance de calcul.**

`locallmy` est un exécuteur open-source écrit en **Rust** pensé pour le grand public :

1. **Analyse matérielle préalable (v0.1)** : vérifie l'espace disque disponible (avec marge de sécurité de 2 Go), la RAM, le CPU et l'accélération graphique (NVIDIA CUDA, Apple Silicon Metal, AMD/Intel Vulkan sous Linux/Windows).
2. **Recommandation zéro-jargon (v0.1)** : traduit les contraintes techniques en 3 profils clairs (*Rapide*, *Recommandé pour votre PC*, *Qualité max*) classés par usage (*Discussion & rédaction*, *Code*, *Analyser & résumer*) avec estimation en **mots/sec**.
3. **Installation et exécution 1 clic (v0.2)** : télécharge et vérifie (**SHA-256**) automatiquement le moteur léger `llama.cpp` (`llama-server`) et le modèle GGUF choisi (avec reprise HTTP Range en cas d'interruption).
4. **Interface Web locale + nettoyage propre (v0.3)** : binaire unique embarquant une interface Web moderne 100 % hors-ligne (chat en streaming, suggestions d'usage, gestion de l'espace disque et bouton **« Tout nettoyer (Mode test sans trace) »**).

## Confidentialité & sécurité

- **100 % local** : le serveur Web et le moteur `llama-server` écoutent exclusivement sur `127.0.0.1`. Aucune télémétrie, aucune donnée envoyée sur Internet.
- **Intégrité vérifiée** : les modèles GGUF du catalogue curé et les archives `llama.cpp` sont vérifiés par empreinte **SHA-256**.
- **Extraction sûre** : protection anti *path-traversal* sur les archives `.tar.gz`/`.zip` et les identifiants de modèles.

## Démarrage rapide

Prérequis : [Rust toolchain](https://rustup.rs/) (édition 2024).

```bash
# Lancer l'interface Web locale guidée (action par défaut)
cargo run

# Autres commandes utiles
cargo run -- scan                         # Diagnostic matériel
cargo run -- scan --json                  # Diagnostic au format JSON
cargo run -- models --use-case coding     # Recommandations par usage (--all pour tout voir)
cargo run -- run qwen3-4b                 # Télécharger, vérifier et discuter dans le terminal
cargo run -- storage                      # Voir l'espace disque occupé
cargo run -- clean --model qwen3-4b       # Supprimer un modèle
cargo run -- clean --all                  # Mode test sans trace (ajouter --include-runtime si souhaité)
```

Options globales : `--data-dir <PATH>` (env `LOCALLMY_DATA_DIR`), `--backend <auto|cpu|vulkan|cuda|metal|rocm>`, `--llama-server-path <PATH>` (env `LOCALLMY_LLAMA_SERVER`).

## Architecture

```text
src/
├── main.rs          # CLI clap (ui, scan, models, run, storage, clean)
├── lib.rs           # Exports de la bibliothèque
├── error.rs         # Types d'erreurs unifiés (thiserror)
├── hardware.rs      # Détection multi-plateforme (sysinfo + sondes GPU) et estimation vitesse
├── catalog.rs       # Catalogue curé de 12 modèles GGUF vérifiés (tailles + SHA-256)
├── recommender.rs   # Scoring, offload hybride, marges disque et profils zéro-jargon
├── storage.rs       # Stockage local, suivi des fichiers partiels et nettoyage 1 clic
├── downloader.rs    # Téléchargement reprenable HTTP Range + vérification SHA-256
├── runtime.rs       # Sélection/extraction llama.cpp et supervision de llama-server
└── server.rs        # Serveur HTTP/SSE local (axum) et proxy de chat streaming
web/
├── index.html       # Parcours guidé en 3 écrans (embarqué dans le binaire)
├── style.css        # Thème clair/sombre sans dépendance externe
└── app.js           # Client SPA (SSE, streaming chat, rendu Markdown sûr, tiroir stockage)
```

## Feuille de route

Voir [ROADMAP.md](ROADMAP.md) pour le détail des jalons `v0.1` à `v1.0`.

## Licence

MIT — voir [LICENSE](LICENSE).
