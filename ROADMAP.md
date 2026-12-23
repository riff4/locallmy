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

## Prochaines étapes

- [ ] **v0.4 — Catalogue vivant & benchmark réel**
  - Manifeste JSON distant mis à jour sans réinstaller l'application.
  - Mini-benchmark réel de vitesse (tokens/sec & temps au premier token) pour calibrer les estimations.
  - Comparaison côte-à-côte de deux modèles locaux.
  - Support optionnel d'Ollama s'il est déjà installé.

- [ ] **v1.0 — Distribution grand public**
  - Binaires signés et installeurs natifs (`.dmg`, `.exe`, `.AppImage`), ou empaquetage Tauri.
  - Mise à jour automatique, traduction FR/EN complète.
  - Mode *« Mes documents »* (RAG local privé sur PDF/Markdown).
