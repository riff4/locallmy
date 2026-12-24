# locallmy

> **Testez facilement les meilleurs LLMs open-source en local — sans jargon, après analyse de votre espace disque et de votre puissance de calcul.**

`locallmy` est un exécuteur open-source écrit en **Rust** pensé pour le grand public (version **1.0.0**) :

1. **Analyse matérielle préalable** : vérifie l'espace disque disponible (avec marge de sécurité de 2 Go), la RAM, le CPU, l'accélération graphique (NVIDIA CUDA, Apple Silicon Metal, AMD/Intel Vulkan) et la présence éventuelle d'**Ollama**.
2. **Recommandation zéro-jargon & catalogue vivant** : 3 profils clairs (*Rapide*, *Recommandé pour votre PC*, *Qualité max*) classés par usage, alimentés par un **manifeste JSON distant** actualisable sans réinstaller (`catalog.json`).
3. **Installation & exécution 1 clic** : télécharge et vérifie (**SHA-256**) automatiquement `llama.cpp` (`llama-server`) et le modèle GGUF choisi (avec reprise HTTP Range).
4. **Benchmark réel & comparaison côte-à-côte** : mini-benchmark mesurant le temps au premier token (**TTFT**) et les **tokens/sec** réels pour calibrer les estimations, plus comparaison directe de 2 modèles locaux.
5. **Interface Web locale FR/EN + RAG privé** : binaire unique embarquant une interface bilingue hors-ligne avec mode **« Mes documents »** (PDF, Markdown, texte, code — indexation locale BM25), mise à jour automatique et nettoyage 1 clic (**« Tout nettoyer »**).

## Exécution rapide (exécutable autonome Windows)

Il suffit de lancer `dist\locallmy.exe` (double-clic ou terminal PowerShell) :

```powershell
.\dist\locallmy.exe
```

L'interface Web s'ouvre automatiquement sur `http://127.0.0.1:4141`.

## Compiler depuis les sources

Prérequis : [Rust toolchain](https://rustup.rs/) (édition 2024).

```bash
# Lancer l'interface Web locale guidée (action par défaut)
cargo run

# Autres commandes utiles
cargo run -- scan                         # Diagnostic matériel, catalogue, calibration et Ollama
cargo run -- scan --json                  # Diagnostic au format JSON
cargo run -- models --use-case coding     # Recommandations par usage (--all pour tout voir)
cargo run -- catalog-refresh              # Actualiser le catalogue JSON distant
cargo run -- run qwen3-4b                 # Télécharger, vérifier et discuter dans le terminal
cargo run -- run ollama:qwen3:4b          # Utiliser un modèle Ollama déjà installé
cargo run -- benchmark qwen3-4b           # Mesurer TTFT / tokens/sec et calibrer les estimations
cargo run -- update                       # Vérifier les mises à jour (--apply pour installer)
cargo run -- storage                      # Voir l'espace disque occupé
cargo run -- clean --model qwen3-4b       # Supprimer un modèle
cargo run -- clean --all                  # Mode test sans trace (ajouter --include-runtime si souhaité)
```

Options globales : `--data-dir <PATH>` (`LOCALLMY_DATA_DIR`), `--backend <auto|cpu|vulkan|cuda|metal|rocm>`, `--llama-server-path <PATH>` (`LOCALLMY_LLAMA_SERVER`), `--catalog-url <URL>` (`LOCALLMY_CATALOG_URL`), `--ollama-url <URL>` (`LOCALLMY_OLLAMA_URL`).

## Packaging multi-plateforme

- **Windows** : exécutable portable `dist\locallmy.exe` + installeur Inno Setup [`packaging/windows/locallmy.iss`](packaging/windows/locallmy.iss).
- **macOS** : [`packaging/macos/build-dmg.sh`](packaging/macos/build-dmg.sh) (`.app` + `.dmg`, hooks `codesign` / `notarytool`).
- **Linux** : [`packaging/linux/build-appimage.sh`](packaging/linux/build-appimage.sh) (`.AppImage`).
- **CI Release** : [`.github/workflows/release.yml`](.github/workflows/release.yml) publie tous les artefacts et `SHA256SUMS.txt` sur tag `v*`.

## Architecture

```text
src/
├── main.rs          # CLI clap (ui, scan, models, catalog-refresh, benchmark, update, run, storage, clean)
├── lib.rs           # Exports de la bibliothèque
├── error.rs         # Types d'erreurs unifiés (thiserror)
├── hardware.rs      # Détection multi-plateforme (sysinfo + sondes GPU) et estimation vitesse
├── catalog.rs       # Catalogue curé + manifeste JSON distant vérifié (cache local)
├── ollama.rs        # Détection et intégration optionnelle d'Ollama local
├── benchmark.rs     # Mini-benchmark réel (TTFT, tokens/sec) et calibration persistée
├── rag.rs           # Indexation locale et recherche BM25 sur PDF/Markdown/texte
├── updater.rs       # Vérification et mise à jour sécurisée du binaire
├── recommender.rs   # Scoring, offload hybride, calibration et profils zéro-jargon
├── storage.rs       # Stockage local, cache, documents RAG et nettoyage 1 clic
├── downloader.rs    # Téléchargement reprenable HTTP Range + vérification SHA-256
├── runtime.rs       # Gestion llama.cpp (llama-server) et sessions Ollama
└── server.rs        # Serveur HTTP/SSE local (axum), chat RAG, benchmark et comparaison
web/
├── index.html       # Parcours guidé bilingue FR/EN (embarqué dans le binaire)
├── style.css        # Thème clair/sombre sans dépendance externe
└── app.js           # Client SPA (SSE, streaming, Markdown sûr, RAG, comparaison, mise à jour)
```

## Feuille de route

Voir [ROADMAP.md](ROADMAP.md) pour le détail des jalons `v0.1` à `v1.0`.

## Licence

MIT — voir [LICENSE](LICENSE).
