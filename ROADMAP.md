# Roadmap — `locallmy`

## Terminé

- [x] **v0.1 — Analyse fiable & catalogue vérifié**
  - Détection multi-plateforme CPU, RAM et disque (`sysinfo`) avec marge de sécurité (2 Go).
  - Sondes GPU : Apple Silicon (Metal), NVIDIA (`nvidia-smi` / CUDA), AMD/Intel (Linux DRM sysfs / Vulkan), repli Windows.
  - Estimation de vitesse en **mots/sec** basée sur la bande passante mémoire (et prise en compte des modèles MoE et de l'offload hybride GPU+RAM).
  - Catalogue curé de 12 modèles GGUF avec tailles exactes et empreintes **SHA-256** vérifiées.

- [x] **v0.2 — Moteur `llama.cpp` & téléchargement vérifié**
  - Sélection automatique des binaires précompilés `ggml-org/llama.cpp` (en ignorant les tags sans binaires) avec extraction sécurisée `.tar.gz`/`.zip`.
  - Téléchargement reprenable (**HTTP Range**) des modèles GGUF avec annulation propre et vérification **SHA-256** en streaming.
  - Supervision du cycle de vie `llama-server` (`127.0.0.1`, port éphémère, `/health`, `LD_LIBRARY_PATH`/`DYLD_LIBRARY_PATH`, arrêt garanti sans orphelin).
  - Gestion de l'espace disque et nettoyage 1 clic (**par modèle** ou **Mode test sans trace**).

- [x] **v0.3 — Expérience grand public (Web UI embarquée + CLI)**
  - Serveur HTTP/SSE local (`axum`) servant une interface Web 100 % autonome (zéro CDN externe).
  - Parcours guidé en 3 écrans : *Analyse du PC → Choix par usage → Chat local en streaming*.
  - Tiroir *Gérer mon espace*, suggestions de prompts, sélecteur de ton, rendu Markdown sécurisé anti-XSS et métriques de vitesse en direct.
  - CLI complet (`ui`, `scan`, `models`, `run`, `storage`, `clean`).

- [x] **v0.4 — Catalogue vivant & benchmark réel**
  - Manifeste JSON distant (`catalog.json`) mis à jour sans réinstaller l'application (`POST /api/catalog/refresh`, `locallmy catalog-refresh`).
  - Mini-benchmark réel de vitesse (tokens/sec & temps au premier token TTFT) pour calibrer les estimations (`src/benchmark.rs`, `POST /api/benchmark`, `locallmy benchmark`).
  - Comparaison côte-à-côte de deux modèles locaux en streaming (`POST /api/compare`).
  - Support optionnel d'Ollama s'il est déjà installé (`src/ollama.rs`, `ollama:<modèle>`).

- [x] **v1.0 — Distribution grand public**
  - Packaging natif multi-plateforme (`.dmg`, `.exe` autonome + installeur Inno Setup, `.AppImage`) et workflow CI de release avec empreintes `SHA256SUMS.txt`.
  - Mise à jour automatique vérifiée (`src/updater.rs`, `locallmy update --apply`) et traduction FR/EN complète de l'interface Web.
  - Mode *« Mes documents »* (RAG local privé sur PDF, Markdown, texte et code via BM25 — `src/rag.rs`).
