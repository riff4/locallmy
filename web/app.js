(() => {
  const state = {
    status: null,
    lang: localStorage.getItem("locallmy_lang") === "en" ? "en" : "fr",
    currentStep: 1,
    step3Mode: "chat",
    useCase: "general_chat",
    showAllModels: false,
    messages: [],
    tone: "balanced",
    isStreaming: false,
    isComparing: false,
    eventSource: null,
    latestUpdate: null,
    lastBenchmark: null,
    activeJob: null,
  };

  const I18N = {
    fr: {
      "brand.tag": "100 % local · Hors-ligne · Privé",
      "top.mem_title": "Mémoire utilisable pour le modèle",
      "top.mem_label": "Mémoire IA",
      "top.disk_title": "Espace disque libre",
      "top.disk_label": "Disque libre",
      "top.manage_space": "Gérer mon espace",
      "step.1": "Analyse du PC",
      "step.2": "Choix par usage",
      "step.3": "Chat local privé",
      "hw.title": "Vérifions ce que votre ordinateur peut faire tourner",
      "hw.subtitle": "Aucune connaissance technique nécessaire : locallmy mesure votre mémoire et votre espace disque libre avant de vous proposer les meilleurs modèles open-source compatibles.",
      "hw.analyzing": "Analyse en cours…",
      "hw.mem_kicker": "Mémoire utilisable",
      "hw.disk_kicker": "Espace disque libre",
      "hw.accel_kicker": "Puissance & accélération",
      "hw.refresh": "Réanalyser mon PC",
      "hw.next": "Choisir un modèle →",
      "models.title": "Quel usage voulez-vous tester ?",
      "models.subtitle": "Choisissez simplement votre besoin. Les tailles disque et vitesses affichées sont adaptées à votre machine.",
      "catalog.refresh": "Actualiser le catalogue",
      "uc.chat.title": "Discussion & rédaction",
      "uc.chat.desc": "E-mails, questions, idées en français",
      "uc.code.title": "Code & développement",
      "uc.code.desc": "Scripts, debug, explication de code",
      "uc.docs.title": "Analyser & résumer",
      "uc.docs.desc": "Comptes rendus, synthèses privées",
      "ollama.title": "Modèles Ollama détectés sur ce PC",
      "ollama.refresh": "Actualiser",
      "ollama.use": "Utiliser",
      "models.show_all": "Voir tous les autres modèles compatibles",
      "models.hide_all": "Masquer la liste complète",
      "prep.cancel": "Annuler",
      "prep.s1": "1. Moteur local",
      "prep.s2": "2. Téléchargement",
      "prep.s3": "3. Vérification SHA-256",
      "prep.s4": "4. Démarrage",
      "mode.chat": "Chat privé",
      "mode.compare": "Comparer 2 modèles",
      "bench.run": "Mini-benchmark",
      "chat.new": "Nouvelle discussion",
      "chat.change": "Changer de modèle",
      "chat.stop": "Arrêter le moteur",
      "chat.delete": "Supprimer ce modèle",
      "chat.empty_title": "Prêt à discuter hors-ligne",
      "chat.empty_sub": "Essayez l'une de ces idées ou écrivez votre propre question :",
      "chat.placeholder": "Écrivez votre message (Entrée pour envoyer, Maj+Entrée pour une ligne)…",
      "chat.tone_label": "Ton :",
      "tone.precise": "Précis",
      "tone.balanced": "Équilibré",
      "tone.creative": "Créatif",
      "chat.send": "Envoyer",
      "rag.title": "Mes documents (RAG privé)",
      "rag.add": "+ Ajouter PDF / Markdown",
      "rag.use_docs": "Utiliser mes documents",
      "compare.model_a": "Modèle A",
      "compare.model_b": "Modèle B",
      "compare.need_two": "Installez au moins 2 modèles (ou démarrez Ollama) pour comparer leurs réponses côte à côte.",
      "compare.placeholder": "Posez une question unique aux deux modèles…",
      "compare.run": "Comparer côte à côte",
      "compare.faster": "Plus rapide",
      "drawer.title": "Gérer mon espace",
      "drawer.models": "Modèles installés",
      "drawer.partials": "Téléchargements partiels",
      "drawer.runtime": "Moteur local (llama.cpp)",
      "drawer.docs": "Documents RAG locaux",
      "drawer.total": "Total utilisé par locallmy",
      "drawer.present": "Modèles présents sur le disque",
      "drawer.include_runtime": "Supprimer aussi le moteur local (sera retéléchargé au prochain essai)",
      "drawer.cleanup_all": "Tout nettoyer (Mode test sans trace)",
      "update.title": "Mises à jour",
      "update.check": "Vérifier",
      "update.install": "Installer la mise à jour",
      "calibrated": "Calibré",
      "copy": "Copier",
      "copied": "Copié !",
      "installed": "Déjà installé",
      "open_chat": "Ouvrir le chat",
      "start_test": "Démarrer et tester",
      "install_test": "Installer et tester",
      "tech_details": "Détails techniques",
      "aria.close": "Fermer",
      "aria.stepper": "Parcours guidé",
      "aria.usecase": "Usage souhaité",
      "aria.tone": "Style de réponse",
      "aria.storage": "Gestion de l'espace disque",
      "doc.delete": "Supprimer",
      "storage.partial": "Partiel",
      "license": "Licence",
      "context": "Contexte :",
      "error": "Erreur",
      "doc.title": "locallmy — Votre IA locale, sans jargon",
    },
    en: {
      "brand.tag": "100% local · Offline · Private",
      "top.mem_title": "Memory available for the model",
      "top.mem_label": "AI Memory",
      "top.disk_title": "Free disk space",
      "top.disk_label": "Free disk",
      "top.manage_space": "Manage storage",
      "step.1": "PC Scan",
      "step.2": "Pick by use case",
      "step.3": "Private local chat",
      "hw.title": "Let's check what your computer can run",
      "hw.subtitle": "No technical jargon needed: locallmy measures your memory and free disk space before recommending the best open-source models that fit.",
      "hw.analyzing": "Scanning hardware…",
      "hw.mem_kicker": "Usable memory",
      "hw.disk_kicker": "Free disk space",
      "hw.accel_kicker": "Compute & acceleration",
      "hw.refresh": "Rescan my PC",
      "hw.next": "Choose a model →",
      "models.title": "What would you like to try?",
      "models.subtitle": "Simply choose your goal. Disk sizes and speeds are tailored to your machine.",
      "catalog.refresh": "Refresh catalog",
      "uc.chat.title": "Chat & writing",
      "uc.chat.desc": "Emails, Q&A, brainstorming locally",
      "uc.code.title": "Code & dev",
      "uc.code.desc": "Scripts, debugging, code explanations",
      "uc.docs.title": "Analyze & summarize",
      "uc.docs.desc": "Meeting notes, private summaries",
      "ollama.title": "Ollama models detected on this PC",
      "ollama.refresh": "Refresh",
      "ollama.use": "Use",
      "models.show_all": "Show all other compatible models",
      "models.hide_all": "Hide full list",
      "prep.cancel": "Cancel",
      "prep.s1": "1. Local engine",
      "prep.s2": "2. Download",
      "prep.s3": "3. SHA-256 check",
      "prep.s4": "4. Starting",
      "mode.chat": "Private chat",
      "mode.compare": "Compare 2 models",
      "bench.run": "Mini-benchmark",
      "chat.new": "New chat",
      "chat.change": "Switch model",
      "chat.stop": "Stop engine",
      "chat.delete": "Delete model",
      "chat.empty_title": "Ready to chat offline",
      "chat.empty_sub": "Try one of these prompts or type your own question:",
      "chat.placeholder": "Type your message (Enter to send, Shift+Enter for a newline)…",
      "chat.tone_label": "Tone:",
      "tone.precise": "Precise",
      "tone.balanced": "Balanced",
      "tone.creative": "Creative",
      "chat.send": "Send",
      "rag.title": "My documents (Private RAG)",
      "rag.add": "+ Add PDF / Markdown",
      "rag.use_docs": "Use my documents",
      "compare.model_a": "Model A",
      "compare.model_b": "Model B",
      "compare.need_two": "Install at least 2 models (or start Ollama) to compare responses side by side.",
      "compare.placeholder": "Ask one shared question to both models…",
      "compare.run": "Compare side by side",
      "compare.faster": "Faster",
      "drawer.title": "Manage storage",
      "drawer.models": "Installed models",
      "drawer.partials": "Partial downloads",
      "drawer.runtime": "Local engine (llama.cpp)",
      "drawer.docs": "Local RAG documents",
      "drawer.total": "Total used by locallmy",
      "drawer.present": "Models on disk",
      "drawer.include_runtime": "Also delete local engine (re-downloaded on next run)",
      "drawer.cleanup_all": "Clean everything (Zero-trace mode)",
      "update.title": "Updates",
      "update.check": "Check",
      "update.install": "Install update",
      "calibrated": "Calibrated",
      "copy": "Copy",
      "copied": "Copied!",
      "installed": "Installed",
      "open_chat": "Open chat",
      "start_test": "Start & test",
      "install_test": "Install & test",
      "tech_details": "Technical details",
      "aria.close": "Close",
      "aria.stepper": "Guided flow",
      "aria.usecase": "Desired use case",
      "aria.tone": "Response style",
      "aria.storage": "Disk storage management",
      "doc.delete": "Delete",
      "storage.partial": "Partial",
      "license": "License",
      "context": "Context:",
      "error": "Error",
      "doc.title": "locallmy — Your local AI, zero jargon",
    },
  };

  const USE_CASE_PROMPTS = {
    fr: {
      general_chat: [
        "Rédige un e-mail court et poli pour reporter une réunion à jeudi matin.",
        "Explique-moi simplement comment fonctionne une IA qui tourne hors-ligne.",
        "Propose 5 idées de repas rapides pour la semaine avec des ingrédients simples.",
      ],
      coding: [
        "Écris une fonction Rust qui vérifie si un mot est un palindrome.",
        "Explique la différence entre Mutex et RwLock avec un exemple simple.",
        "Donne une commande shell pour trouver les 10 fichiers les plus volumineux.",
      ],
      document_summary: [
        "Résume en 5 points clés mes documents ajoutés ci-dessous.",
        "Transforme ces notes de réunion en liste d'actions avec priorités.",
        "Compare deux options techniques en listant avantages et limites.",
      ],
    },
    en: {
      general_chat: [
        "Write a short, polite email to reschedule a meeting to Thursday morning.",
        "Explain simply how an AI model running offline on my PC works.",
        "Suggest 5 quick weekday dinner ideas with simple ingredients.",
      ],
      coding: [
        "Write a Rust function that checks if a word is a palindrome.",
        "Explain the difference between Mutex and RwLock with a simple example.",
        "Show a shell command to find the 10 largest files in a folder.",
      ],
      document_summary: [
        "Summarize my attached documents in 5 concise bullet points.",
        "Turn these meeting notes into a prioritized action list.",
        "Compare two technical options listing pros and limits.",
      ],
    },
  };

  const $ = (id) => document.getElementById(id);

  function t(key) {
    return I18N[state.lang]?.[key] || I18N.fr[key] || key;
  }

  function applyI18n() {
    document.documentElement.lang = state.lang;
    document.title = t("doc.title");
    document.querySelectorAll("[data-i18n]").forEach((el) => {
      el.textContent = t(el.dataset.i18n);
    });
    document.querySelectorAll("[data-i18n-placeholder]").forEach((el) => {
      el.placeholder = t(el.dataset.i18nPlaceholder);
    });
    document.querySelectorAll("[data-i18n-title]").forEach((el) => {
      el.title = t(el.dataset.i18nTitle);
    });
    document.querySelectorAll("[data-i18n-aria]").forEach((el) => {
      el.setAttribute("aria-label", t(el.dataset.i18nAria));
    });
    $("btn-lang-toggle").textContent = state.lang === "fr" ? "EN" : "FR";
    $("btn-toggle-all").textContent = state.showAllModels
      ? t("models.hide_all")
      : t("models.show_all");
  }

  function modelDisplayName(model) {
    if (!model) return "";
    return state.lang === "en" && model.display_name_en
      ? model.display_name_en
      : model.display_name;
  }

  function modelSummary(model) {
    if (!model) return "";
    return state.lang === "en" && model.summary_en
      ? model.summary_en
      : model.summary;
  }

  function lookupCatalogModel(modelId) {
    const recs = state.status?.recommendations;
    if (!recs || !modelId) return null;
    for (const bundle of Object.values(recs)) {
      const list = bundle?.all_compatible || [];
      const found = list.find((item) => item?.model?.id === modelId);
      if (found) return found.model;
    }
    return null;
  }

  function formatDiskUsageLabel(diskGib, freeDiskGib) {
    const used = formatGib(diskGib);
    const free = formatGib(freeDiskGib);
    return state.lang === "en"
      ? `${used} of your ${free} free`
      : `${used} sur vos ${free} libres`;
  }

  function formatSpeedLabel(wps) {
    const rounded = Math.round(wps || 0);
    if (state.lang === "en") {
      const qual =
        wps >= 25
          ? "Very smooth"
          : wps >= 12
          ? "Smooth"
          : wps >= 5
          ? "Comfortable"
          : "Slow but usable";
      return `~${rounded} words/sec · ${qual}`;
    }
    const qual =
      wps >= 25
        ? "Très fluide"
        : wps >= 12
        ? "Fluide"
        : wps >= 5
        ? "Confortable"
        : "Lent mais utilisable";
    return `~${rounded} mots/sec · ${qual}`;
  }

  function formatEta(seconds) {
    if (typeof seconds !== "number" || !Number.isFinite(seconds) || seconds <= 0) {
      return "";
    }
    const s = Math.ceil(seconds);
    if (s < 60) {
      return state.lang === "en" ? `${s}s left` : `${s} s restantes`;
    }
    if (s < 3600) {
      const m = Math.floor(s / 60);
      const rem = s % 60;
      return state.lang === "en"
        ? `${m}m ${rem}s left`
        : `${m} min ${rem} s restantes`;
    }
    const h = Math.floor(s / 3600);
    const m = Math.floor((s % 3600) / 60);
    return state.lang === "en"
      ? `${h}h ${m}m left`
      : `${h} h ${m} min restantes`;
  }

  function formatBytes(bytes) {
    if (!bytes || bytes <= 0) return state.lang === "fr" ? "0 Mo" : "0 MB";
    const gib = bytes / (1024 * 1024 * 1024);
    if (gib >= 1) {
      const val = gib.toFixed(1);
      return state.lang === "fr" ? `${val.replace(".", ",")} Go` : `${val} GB`;
    }
    const mib = Math.max(1, Math.round(bytes / (1024 * 1024)));
    return state.lang === "fr" ? `${mib} Mo` : `${mib} MB`;
  }

  function formatGib(gib) {
    if (typeof gib !== "number" || Number.isNaN(gib)) return "—";
    const val = gib.toFixed(1);
    return state.lang === "fr" ? `${val.replace(".", ",")} Go` : `${val} GB`;
  }

  function escapeHtml(str) {
    return String(str)
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;")
      .replace(/'/g, "&#39;");
  }

  function renderMarkdownSafe(raw) {
    let text = escapeHtml(raw);
    const codeBlocks = [];
    text = text.replace(/```([\w+-]*)\n([\s\S]*?)```/g, (_, _lang, code) => {
      const idx =
        codeBlocks.push(
          `<pre><button type="button" class="copy-code-btn">${escapeHtml(t("copy"))}</button><code>${code.trimEnd()}</code></pre>`
        ) - 1;
      return `@@CODE_BLOCK_${idx}@@`;
    });

    text = text.replace(/`([^`\n]+)`/g, "<code>$1</code>");
    text = text.replace(/\*\*([^*\n]+)\*\*/g, "<strong>$1</strong>");
    text = text.replace(/\n/g, "<br>");

    codeBlocks.forEach((block, idx) => {
      text = text.replace(`@@CODE_BLOCK_${idx}@@`, block);
    });
    return text;
  }

  function showToast(msg, duration = 3500) {
    const el = $("global-toast");
    el.textContent = msg;
    el.classList.remove("hidden");
    clearTimeout(showToast._timer);
    showToast._timer = setTimeout(() => el.classList.add("hidden"), duration);
  }

  function setStep(step) {
    state.currentStep = step;
    document.querySelectorAll(".step-item").forEach((btn) => {
      btn.classList.toggle("active", Number(btn.dataset.step) === step);
    });
    document.querySelectorAll(".panel").forEach((panel, idx) => {
      panel.classList.toggle("active", idx + 1 === step);
    });
    if (step === 3) {
      populateCompareSelectors();
    }
  }

  function setStep3Mode(mode) {
    state.step3Mode = mode;
    $("btn-mode-chat").classList.toggle("active", mode === "chat");
    $("btn-mode-compare").classList.toggle("active", mode === "compare");
    $("chat-view").classList.toggle("hidden", mode !== "chat");
    $("compare-view").classList.toggle("hidden", mode !== "compare");
    if (mode === "compare") {
      populateCompareSelectors();
    }
  }

  function backendLabel(backend) {
    const map =
      state.lang === "en"
        ? {
            cpu: "Processor (CPU)",
            metal: "Apple Silicon (Metal)",
            cuda: "NVIDIA (CUDA)",
            vulkan: "Graphics card (Vulkan)",
            rocm: "AMD (ROCm)",
          }
        : {
            cpu: "Processeur (CPU)",
            metal: "Apple Silicon (Metal)",
            cuda: "NVIDIA (CUDA)",
            vulkan: "Carte graphique (Vulkan)",
            rocm: "AMD (ROCm)",
          };
    return map[backend] || backend || "CPU";
  }

  function tierLabel(tier) {
    const map =
      state.lang === "en"
        ? { fast: "Fast", recommended: "Recommended for your PC", max_quality: "Max quality" }
        : { fast: "Rapide", recommended: "Recommandé pour votre PC", max_quality: "Qualité max" };
    return map[tier] || (state.lang === "en" ? "Compatible" : "Compatible");
  }

  function installedIds() {
    const list = state.status?.storage?.installed_models || [];
    return new Set(list.filter((m) => !m.is_partial).map((m) => m.id));
  }

  function renderHardware() {
    const hw = state.status.hardware;
    const usableMem = state.status.effective_memory_gib;
    $("top-version").textContent = `v${state.status.version}`;
    $("top-mem").textContent = formatGib(usableMem);
    $("top-disk").textContent = formatGib(hw.free_disk_gib);

    $("hw-mem-usable").textContent = formatGib(usableMem);
    $("hw-mem-detail").textContent = hw.gpu_vram_gib
      ? state.lang === "en"
        ? `Dedicated / unified VRAM: ${formatGib(hw.gpu_vram_gib)} · RAM: ${formatGib(hw.total_ram_gib)}`
        : `Mémoire dédiée / unifiée : ${formatGib(hw.gpu_vram_gib)} · RAM : ${formatGib(hw.total_ram_gib)}`
      : state.lang === "en"
      ? `Out of ${formatGib(hw.total_ram_gib)} total RAM (OS buffer reserved)`
      : `Sur ${formatGib(hw.total_ram_gib)} de RAM totale (marge réservée au système)`;
    const memRatio =
      hw.total_ram_gib > 0
        ? Math.min(100, (usableMem / Math.max(usableMem, hw.total_ram_gib)) * 100)
        : 0;
    $("hw-mem-bar").style.width = `${memRatio}%`;

    $("hw-disk-free").textContent = formatGib(hw.free_disk_gib);
    const diskTotal = hw.total_disk_gib || 0;
    const diskFreePct =
      diskTotal > 0 ? Math.min(100, (hw.free_disk_gib / diskTotal) * 100) : 50;
    $("hw-disk-bar").style.width = `${diskFreePct}%`;
    $("hw-disk-detail").textContent =
      state.lang === "en"
        ? diskTotal > 0
          ? `Out of ${formatGib(diskTotal)} total · 2 GB safety buffer kept free`
          : "2 GB safety buffer kept free"
        : diskTotal > 0
        ? `Sur ${formatGib(diskTotal)} au total · marge de sécurité de 2 Go préservée`
        : "Marge de sécurité de 2 Go préservée";

    $("hw-accel-name").textContent = hw.gpu_name || backendLabel(hw.recommended_backend);
    $("hw-cpu-detail").textContent =
      state.lang === "en"
        ? `${hw.cpu_brand} · ${hw.cpu_logical_cores} logical cores`
        : `${hw.cpu_brand} · ${hw.cpu_logical_cores} cœurs logiques`;
    $("hw-backend-badge").textContent = backendLabel(hw.recommended_backend);

    const verdict = $("hw-verdict");
    const rec = state.status.recommendations?.[state.useCase];
    if (rec && rec.profiles && rec.profiles.length > 0) {
      verdict.classList.remove("verdict-error");
      const hasGpu = hw.gpu_kind && hw.gpu_kind !== "none";
      const n = rec.all_compatible.length;
      verdict.textContent =
        state.lang === "en"
          ? hasGpu
            ? `Great news: GPU acceleration detected. ${n} open-source models fit your PC.`
            : `Your PC is ready for local CPU AI: ${n} lightweight and balanced models fit.`
          : hasGpu
          ? `Excellente nouvelle : votre accélération graphique est détectée. ${n} modèles open-source sont compatibles avec votre PC.`
          : `Votre PC est prêt pour l'IA locale en mode processeur : ${n} modèles légers et équilibrés sont compatibles.`;
    } else if (rec && rec.reason === "insufficient_disk") {
      verdict.classList.add("verdict-error");
      verdict.textContent =
        state.lang === "en"
          ? `Insufficient disk space (${formatGib(rec.free_gib)} free, need ${formatGib(rec.min_needed_gib)} with safety buffer).`
          : `Espace disque insuffisant (${formatGib(rec.free_gib)} libres, il faut au moins ${formatGib(rec.min_needed_gib)} avec la marge de sécurité).`;
    } else if (rec && rec.reason === "insufficient_memory") {
      verdict.classList.add("verdict-error");
      verdict.textContent =
        state.lang === "en"
          ? `Insufficient memory (${formatGib(rec.available_gib)} usable, minimum ${formatGib(rec.min_needed_gib)}).`
          : `Mémoire disponible insuffisante (${formatGib(rec.available_gib)} utilisables, minimum requis : ${formatGib(rec.min_needed_gib)}).`;
    }
  }

  function renderCatalogAndOllama() {
    const meta = state.status.catalog_meta;
    if (meta) {
      const sourceLabel =
        meta.source === "remote"
          ? state.lang === "en"
            ? "remote"
            : "distant"
          : meta.source === "cache"
          ? "cache"
          : state.lang === "en"
          ? "built-in"
          : "intégré";
      $("catalog-meta-label").textContent =
        state.lang === "en"
          ? `Catalog: ${meta.model_count} verified models (${sourceLabel} · ${meta.updated_at})`
          : `Catalogue : ${meta.model_count} modèles vérifiés (${sourceLabel} · ${meta.updated_at})`;
    }

    const cal = state.status.calibration;
    const calPill = $("calibration-pill");
    if (cal && cal.sample_count > 0) {
      calPill.classList.remove("hidden");
      calPill.textContent = `${t("calibrated")} ×${cal.factor.toFixed(2)}`;
    } else {
      calPill.classList.add("hidden");
    }

    const ollama = state.status.ollama;
    const sec = $("ollama-section");
    if (ollama && ollama.available && ollama.models && ollama.models.length > 0) {
      sec.classList.remove("hidden");
      $("ollama-version-label").textContent = ollama.version ? ` · v${ollama.version}` : "";
      $("ollama-models-list").innerHTML = ollama.models
        .map(
          (m) => `
            <div class="ollama-card">
              <strong>${escapeHtml(m.name)}</strong>
              <span class="small muted">${escapeHtml(formatBytes(m.size_bytes))}${m.parameter_size ? ` · ${escapeHtml(m.parameter_size)}` : ""}</span>
              <button class="btn btn-secondary btn-sm" data-ollama-model="${escapeHtml(m.name)}" type="button">
                ${escapeHtml(t("ollama.use"))}
              </button>
            </div>
          `
        )
        .join("");
      $("ollama-models-list")
        .querySelectorAll("[data-ollama-model]")
        .forEach((btn) => {
          btn.addEventListener("click", () => handleUseOllama(btn.dataset.ollamaModel));
        });
    } else {
      sec.classList.add("hidden");
    }
  }

  function renderModels() {
    const rec = state.status.recommendations?.[state.useCase];
    const grid = $("profiles-grid");
    const errBox = $("compat-error");
    const installed = installedIds();
    const activeId = state.status.active_session?.model_id;

    if (!rec || rec.reason) {
      grid.innerHTML = "";
      $("all-models-list").innerHTML = "";
      errBox.classList.remove("hidden");
      errBox.textContent =
        rec?.reason === "insufficient_disk"
          ? state.lang === "en"
            ? `Not enough free disk space (${formatGib(rec.free_gib)} free, need ${formatGib(rec.min_needed_gib)}).`
            : `Espace disque insuffisant (${formatGib(rec.free_gib)} libres, minimum ${formatGib(rec.min_needed_gib)}).`
          : state.lang === "en"
          ? "No compatible model found for your current hardware."
          : "Aucun modèle compatible trouvé pour votre configuration actuelle.";
      return;
    }

    errBox.classList.add("hidden");
    grid.innerHTML = rec.profiles
      .map((item) => {
        const m = item.model;
        const isInstalled = installed.has(m.id);
        const isActive = activeId === m.id;
        const isRec = item.tier === "recommended";
        const btnLabel = isActive
          ? t("open_chat")
          : isInstalled
          ? t("start_test")
          : t("install_test");
        return `
          <article class="profile-card ${isRec ? "recommended" : ""}">
            <div class="profile-top">
              <span class="pill ${isRec ? "" : "pill-subtle"}">${escapeHtml(tierLabel(item.tier))}</span>
              ${isInstalled ? `<span class="pill pill-success">${escapeHtml(t("installed"))}</span>` : ""}
              ${item.is_calibrated ? `<span class="pill pill-success">${escapeHtml(t("calibrated"))}</span>` : ""}
            </div>
            <h3>${escapeHtml(modelDisplayName(m))}</h3>
            <p class="profile-summary">${escapeHtml(modelSummary(m))}</p>
            <div class="profile-badges">
              <span class="pill pill-subtle">${escapeHtml(formatDiskUsageLabel(m.disk_size_gib, state.status.hardware.free_disk_gib))}</span>
              <span class="pill pill-subtle">${escapeHtml(formatSpeedLabel(item.estimated_words_per_sec))}</span>
            </div>
            <details class="tech-details">
              <summary>${escapeHtml(t("tech_details"))}</summary>
              <p>${escapeHtml(m.technical_name)} · ${escapeHtml(t("license"))} ${escapeHtml(m.license)}<br>${escapeHtml(m.hf_repo)}<br>${escapeHtml(t("context"))} ${m.recommended_ctx} tokens</p>
            </details>
            <button class="btn ${isRec ? "btn-primary" : "btn-secondary"}" data-action="prepare" data-model-id="${escapeHtml(m.id)}" type="button">
              ${escapeHtml(btnLabel)}
            </button>
          </article>
        `;
      })
      .join("");

    const allList = $("all-models-list");
    allList.innerHTML = rec.all_compatible
      .map((item) => {
        const m = item.model;
        const isInstalled = installed.has(m.id);
        return `
          <div class="compact-model-row">
            <div>
              <strong>${escapeHtml(modelDisplayName(m))}</strong>
              ${isInstalled ? `<span class="pill pill-success">${escapeHtml(t("installed"))}</span>` : ""}
              <div class="small muted">${escapeHtml(formatDiskUsageLabel(m.disk_size_gib, state.status.hardware.free_disk_gib))} · ${escapeHtml(formatSpeedLabel(item.estimated_words_per_sec))}</div>
            </div>
            <button class="btn btn-secondary btn-sm" data-action="prepare" data-model-id="${escapeHtml(m.id)}" type="button">
              ${escapeHtml(isInstalled ? t("start_test") : t("install_test"))}
            </button>
          </div>
        `;
      })
      .join("");

    grid.querySelectorAll('[data-action="prepare"]').forEach((btn) => {
      btn.addEventListener("click", () => handlePrepareModel(btn.dataset.modelId));
    });
    allList.querySelectorAll('[data-action="prepare"]').forEach((btn) => {
      btn.addEventListener("click", () => handlePrepareModel(btn.dataset.modelId));
    });
  }

  function renderJob(job) {
    state.activeJob = job || null;
    const panel = $("prep-panel");
    if (!job || job.phase === "completed" || job.phase === "cancelled") {
      panel.classList.add("hidden");
      return;
    }

    const catalogModel = lookupCatalogModel(job.model_id);
    const displayName = catalogModel ? modelDisplayName(catalogModel) : job.model_name;

    panel.classList.remove("hidden");
    $("prep-title").textContent = displayName
      ? state.lang === "en"
        ? `Preparing ${displayName}`
        : `Préparation de ${displayName}`
      : state.lang === "en"
      ? "Preparing model…"
      : "Préparation du modèle…";

    const phaseMessages =
      state.lang === "en"
        ? {
            checking: "Checking your setup and local engine…",
            downloading: "Downloading model…",
            verifying: "Verifying SHA-256 integrity…",
            extracting: "Installing local engine…",
            starting: "Loading model into local memory…",
          }
        : {
            checking: "Vérification de votre configuration et du moteur local…",
            downloading: "Téléchargement du modèle…",
            verifying: "Vérification d'intégrité SHA-256…",
            extracting: "Installation du moteur local…",
            starting: "Chargement du modèle en mémoire locale…",
          };
    $("prep-message").textContent =
      job.phase === "failed"
        ? job.message || t("error")
        : phaseMessages[job.phase] || job.message || "…";

    const pct = Math.round(job.percent || 0);
    $("prep-bar").style.width = `${pct}%`;
    $("prep-percent").textContent =
      job.total_bytes && job.total_bytes > 0
        ? `${pct} % · ${formatBytes(job.downloaded_bytes)} / ${formatBytes(job.total_bytes)}`
        : `${pct} %`;

    let speedLabel = "";
    if (job.phase === "downloading" && job.speed_bytes_per_sec > 0) {
      const mbps = (job.speed_bytes_per_sec / (1024 * 1024)).toFixed(1);
      const speedText =
        state.lang === "en"
          ? `${mbps} MB/s`
          : `${mbps.replace(".", ",")} Mo/s`;
      const etaSec =
        typeof job.eta_seconds === "number"
          ? job.eta_seconds
          : job.total_bytes && job.downloaded_bytes < job.total_bytes
          ? (job.total_bytes - job.downloaded_bytes) / job.speed_bytes_per_sec
          : null;
      const etaText = etaSec ? formatEta(etaSec) : "";
      speedLabel = etaText ? `${speedText} · ~${etaText}` : speedText;
    } else if (job.phase === "verifying") {
      speedLabel = state.lang === "en" ? "Checking file…" : "Contrôle du fichier…";
    }
    $("prep-speed").textContent = speedLabel;

    const phaseOrder = {
      checking: 0,
      downloading: 1,
      verifying: 2,
      extracting: 0,
      starting: 3,
      completed: 4,
      failed: -1,
    };
    const activeIdx = phaseOrder[job.phase] ?? 0;
    const stepMap = ["engine", "download", "verify", "start"];
    document.querySelectorAll(".prep-step").forEach((el) => {
      const idx = stepMap.indexOf(el.dataset.phase);
      el.classList.toggle("active", idx === activeIdx);
      el.classList.toggle("done", idx < activeIdx);
    });
  }

  function renderDocuments() {
    const docs = state.status.documents || [];
    $("rag-count-label").textContent =
      docs.length > 0 ? `(${docs.length})` : "";
    const chk = $("chk-use-docs");
    if (docs.length === 0) {
      chk.checked = false;
      chk.disabled = true;
      $("rag-docs-list").innerHTML = "";
      return;
    }
    chk.disabled = false;
    $("rag-docs-list").innerHTML = docs
      .map(
        (d) => `
          <span class="doc-chip">
            ${escapeHtml(d.filename)} (${formatBytes(d.size_bytes)})
            <button type="button" data-delete-doc="${escapeHtml(d.id)}" title="${escapeHtml(t("doc.delete"))}">×</button>
          </span>
        `
      )
      .join("");
    $("rag-docs-list")
      .querySelectorAll("[data-delete-doc]")
      .forEach((btn) => {
        btn.addEventListener("click", () => handleDeleteDocument(btn.dataset.deleteDoc));
      });
  }

  function renderBenchmarkStrip() {
    const el = $("benchmark-strip");
    const res = state.lastBenchmark || state.status?.calibration?.results?.slice(-1)[0];
    if (!res) {
      el.classList.add("hidden");
      return;
    }
    const benchModel = lookupCatalogModel(res.model_id);
    const benchName = benchModel ? modelDisplayName(benchModel) : res.model_name;
    el.classList.remove("hidden");
    el.innerHTML =
      state.lang === "en"
        ? `<span>Last benchmark (${escapeHtml(benchName)}):</span><span>TTFT: ${res.ttft_ms} ms</span><span>${res.tokens_per_sec} tok/s</span><span>${res.words_per_sec} words/s</span><span>Factor ×${res.calibration_factor.toFixed(2)}</span>`
        : `<span>Dernier benchmark (${escapeHtml(benchName)}) :</span><span>TTFT : ${res.ttft_ms} ms</span><span>${res.tokens_per_sec} tok/s</span><span>${res.words_per_sec} mots/s</span><span>Facteur ×${res.calibration_factor.toFixed(2)}</span>`;
  }

  function renderChatHeader() {
    const session = state.status.active_session;
    const dot = $("chat-status-dot");
    if (session) {
      const activeModel = lookupCatalogModel(session.model_id);
      dot.classList.add("online");
      $("chat-model-name").textContent = activeModel
        ? modelDisplayName(activeModel)
        : session.model_name;
      $("chat-backend-pill").textContent =
        session.provider === "ollama" ? "Ollama" : backendLabel(session.backend);
      $("chat-model-meta").textContent =
        state.lang === "en"
          ? `Running locally on your machine · Context ${session.ctx_size} tokens · 0 bytes sent to the cloud`
          : `Exécuté en local sur votre machine · Mémoire contexte ${session.ctx_size} tokens · 0 donnée envoyée sur Internet`;
      $("btn-stop-session").disabled = false;
      $("btn-run-benchmark").disabled = false;
      $("btn-delete-active").disabled = session.provider === "ollama";
      $("btn-send-chat").disabled = state.isStreaming;
    } else {
      dot.classList.remove("online");
      $("chat-model-name").textContent =
        state.lang === "en" ? "No active model" : "Aucun modèle actif";
      $("chat-backend-pill").textContent = state.lang === "en" ? "Stopped" : "Arrêté";
      $("chat-model-meta").textContent =
        state.lang === "en"
          ? "Pick a model in step 2 to start a private chat."
          : "Choisissez un modèle à l'étape 2 pour commencer une discussion privée.";
      $("btn-stop-session").disabled = true;
      $("btn-run-benchmark").disabled = true;
      $("btn-delete-active").disabled = true;
      $("btn-send-chat").disabled = true;
    }

    const prompts = USE_CASE_PROMPTS[state.lang][state.useCase] || USE_CASE_PROMPTS.fr.general_chat;
    const starterEl = $("starter-prompts");
    starterEl.innerHTML = prompts
      .map((p) => `<button type="button" class="prompt-chip">${escapeHtml(p)}</button>`)
      .join("");
    starterEl.querySelectorAll(".prompt-chip").forEach((btn) => {
      btn.addEventListener("click", () => {
        $("chat-input").value = btn.textContent;
        $("chat-input").focus();
      });
    });

    $("chat-empty-state").classList.toggle("hidden", state.messages.length > 0);
  }

  function renderMessages() {
    const container = $("chat-messages");
    $("chat-empty-state").classList.toggle("hidden", state.messages.length > 0);
    container.innerHTML = state.messages
      .map((msg) => {
        const cls = msg.role === "user" ? "msg msg-user" : "msg msg-assistant";
        const body =
          msg.role === "user"
            ? escapeHtml(msg.content).replace(/\n/g, "<br>")
            : renderMarkdownSafe(msg.content || "…");
        const meta = msg.meta ? `<div class="msg-meta">${escapeHtml(msg.meta)}</div>` : "";
        let sourcesHtml = "";
        if (msg.sources && msg.sources.length > 0) {
          const uniqueFiles = [...new Set(msg.sources.map((s) => s.filename))];
          sourcesHtml = `<div class="msg-sources">${uniqueFiles
            .map((f) => `<span class="pill pill-subtle">📄 ${escapeHtml(f)}</span>`)
            .join("")}</div>`;
        }
        return `<div class="${cls}"><div class="msg-content">${body}</div>${sourcesHtml}${meta}</div>`;
      })
      .join("");

    container.querySelectorAll(".copy-code-btn").forEach((btn) => {
      btn.addEventListener("click", async () => {
        const code = btn.nextElementSibling?.textContent || "";
        try {
          await navigator.clipboard.writeText(code);
          btn.textContent = t("copied");
          setTimeout(() => (btn.textContent = t("copy")), 1500);
        } catch {
          btn.textContent = "Err";
        }
      });
    });
  }

  function renderStorage() {
    const storage = state.status.storage;
    $("storage-dir-label").textContent = storage.data_dir;
    $("storage-models-size").textContent = formatBytes(storage.models_bytes);
    $("storage-partial-size").textContent = formatBytes(storage.partial_bytes);
    $("storage-runtime-size").textContent = formatBytes(storage.runtime_bytes);
    $("storage-docs-size").textContent = formatBytes(storage.documents_bytes || 0);
    $("storage-total-size").textContent = formatBytes(storage.total_bytes);

    const listEl = $("storage-models-list");
    if (!storage.installed_models || storage.installed_models.length === 0) {
      listEl.innerHTML = `<p class="muted small">${
        state.lang === "en"
          ? "No models downloaded on disk."
          : "Aucun modèle téléchargé sur votre disque."
      }</p>`;
      return;
    }

    listEl.innerHTML = storage.installed_models
      .map(
        (m) => `
          <div class="storage-item">
            <div>
              <strong>${escapeHtml(m.id)}</strong>
              ${m.is_partial ? `<span class="pill pill-subtle">${escapeHtml(t("storage.partial"))}</span>` : ""}
              <div class="small muted">${formatBytes(m.size_bytes)}</div>
            </div>
            <button class="btn btn-danger-outline btn-sm" data-delete-id="${escapeHtml(m.id)}" type="button">
              ${state.lang === "en" ? "Delete" : "Supprimer"} (${formatBytes(m.size_bytes)})
            </button>
          </div>
        `
      )
      .join("");

    listEl.querySelectorAll("[data-delete-id]").forEach((btn) => {
      btn.addEventListener("click", () => handleDeleteModel(btn.dataset.deleteId));
    });
  }

  function availableCompareModels() {
    const opts = [];
    (state.status?.storage?.installed_models || [])
      .filter((m) => !m.is_partial)
      .forEach((m) => {
        const cm = lookupCatalogModel(m.id);
        opts.push({ id: m.id, label: cm ? modelDisplayName(cm) : m.id });
      });
    if (state.status?.ollama?.available) {
      (state.status.ollama.models || []).forEach((m) =>
        opts.push({ id: `ollama:${m.name}`, label: `${m.name} (Ollama)` })
      );
    }
    return opts;
  }

  function populateCompareSelectors() {
    const opts = availableCompareModels();
    const selA = $("compare-model-a");
    const selB = $("compare-model-b");
    const prevA = selA.value;
    const prevB = selB.value;

    const html = opts
      .map((o) => `<option value="${escapeHtml(o.id)}">${escapeHtml(o.label)}</option>`)
      .join("");
    selA.innerHTML = html;
    selB.innerHTML = html;

    if (opts.length >= 1) {
      selA.value = opts.some((o) => o.id === prevA) ? prevA : opts[0].id;
    }
    if (opts.length >= 2) {
      selB.value = opts.some((o) => o.id === prevB) ? prevB : opts[1].id;
    }

    const needTwo = opts.length < 2;
    $("compare-hint").classList.toggle("hidden", !needTwo);
    $("btn-run-compare").disabled = needTwo || state.isComparing;
  }

  function renderAll() {
    if (!state.status) return;
    applyI18n();
    renderHardware();
    renderCatalogAndOllama();
    renderModels();
    renderJob(state.activeJob || state.status.active_job);
    renderDocuments();
    renderBenchmarkStrip();
    renderChatHeader();
    renderStorage();
    populateCompareSelectors();
  }

  async function fetchStatus() {
    const res = await fetch("/api/status");
    if (!res.ok) throw new Error("Status fetch failed");
    state.status = await res.json();
    renderAll();
  }

  async function handleRefreshHardware() {
    const btn = $("btn-refresh-hw");
    btn.disabled = true;
    try {
      const res = await fetch("/api/hardware/refresh", { method: "POST" });
      if (!res.ok) throw new Error();
      state.status = await res.json();
      renderAll();
      showToast(state.lang === "en" ? "Hardware scan refreshed." : "Analyse matérielle mise à jour.");
    } catch {
      showToast(state.lang === "en" ? "Unable to rescan hardware." : "Impossible de réanalyser le matériel.");
    } finally {
      btn.disabled = false;
    }
  }

  async function handleRefreshCatalog() {
    const btn = $("btn-refresh-catalog");
    btn.disabled = true;
    try {
      const res = await fetch("/api/catalog/refresh", { method: "POST" });
      if (!res.ok) {
        const err = await res.json().catch(() => ({}));
        throw new Error(err.error || "Catalog refresh failed");
      }
      state.status = await res.json();
      renderAll();
      showToast(
        state.lang === "en" ? "Catalog refreshed!" : "Catalogue actualisé avec succès !"
      );
    } catch (e) {
      showToast(e.message || "Error");
    } finally {
      btn.disabled = false;
    }
  }

  async function handleRefreshOllama() {
    try {
      const res = await fetch("/api/ollama/status");
      if (res.ok) {
        state.status.ollama = await res.json();
        renderCatalogAndOllama();
        populateCompareSelectors();
      }
    } catch {
      // ignore
    }
  }

  async function handleUseOllama(modelName) {
    try {
      const res = await fetch("/api/ollama/use", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ model: modelName }),
      });
      if (!res.ok) throw new Error();
      await fetchStatus();
      setStep(3);
      setStep3Mode("chat");
      showToast(
        state.lang === "en"
          ? `Connected to Ollama: ${modelName}`
          : `Connecté à Ollama : ${modelName}`
      );
    } catch {
      showToast(state.lang === "en" ? "Failed to connect to Ollama." : "Échec de connexion à Ollama.");
    }
  }

  async function handleRunBenchmark() {
    const btn = $("btn-run-benchmark");
    btn.disabled = true;
    showToast(
      state.lang === "en" ? "Running speed mini-benchmark…" : "Mini-benchmark de vitesse en cours…"
    );
    try {
      const res = await fetch("/api/benchmark", { method: "POST" });
      const data = await res.json().catch(() => ({}));
      if (!res.ok) throw new Error(data.error || "Benchmark failed");
      state.lastBenchmark = data.result;
      state.status.calibration = data.calibration;
      await fetchStatus();
      showToast(
        state.lang === "en"
          ? `Benchmark done: ${data.result.tokens_per_sec} tok/s (TTFT ${data.result.ttft_ms} ms)`
          : `Benchmark terminé : ${data.result.tokens_per_sec} tok/s (TTFT ${data.result.ttft_ms} ms)`
      );
    } catch (e) {
      showToast(e.message || "Error");
    } finally {
      btn.disabled = !state.status?.active_session;
    }
  }

  async function fileToBase64(file) {
    return new Promise((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => {
        const result = String(reader.result || "");
        const commaIdx = result.indexOf(",");
        resolve(commaIdx >= 0 ? result.slice(commaIdx + 1) : result);
      };
      reader.onerror = () => reject(reader.error);
      reader.readAsDataURL(file);
    });
  }

  async function uploadDocumentFile(file) {
    try {
      const content_base64 = await fileToBase64(file);
      const res = await fetch("/api/documents", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ filename: file.name, content_base64 }),
      });
      const data = await res.json().catch(() => ({}));
      if (!res.ok) {
        showToast(data.error || "Upload failed");
        return;
      }
      await fetchStatus();
      $("chk-use-docs").checked = true;
      showToast(
        state.lang === "en"
          ? `Indexed: ${data.filename} (${data.chunk_count} chunks)`
          : `Document indexé : ${data.filename} (${data.chunk_count} extraits)`
      );
    } catch {
      showToast(state.lang === "en" ? "Could not read file." : "Impossible de lire le fichier.");
    }
  }

  async function handleDeleteDocument(docId) {
    const res = await fetch(`/api/documents/${encodeURIComponent(docId)}`, {
      method: "DELETE",
    });
    if (res.ok) {
      await fetchStatus();
    }
  }

  async function handlePrepareModel(modelId) {
    if (state.status?.active_session?.model_id === modelId) {
      setStep(3);
      return;
    }
    try {
      const res = await fetch(`/api/models/${encodeURIComponent(modelId)}/prepare`, {
        method: "POST",
      });
      if (res.status === 409) {
        showToast(
          state.lang === "en"
            ? "Another preparation is already running."
            : "Une préparation est déjà en cours."
        );
        return;
      }
      if (!res.ok) {
        const err = await res.json().catch(() => ({}));
        showToast(err.error || "Error");
        return;
      }
      $("prep-panel").classList.remove("hidden");
    } catch {
      showToast(state.lang === "en" ? "Network error." : "Erreur réseau.");
    }
  }

  async function handleCancelJob() {
    await fetch("/api/jobs/cancel", { method: "POST" });
    showToast(
      state.lang === "en"
        ? "Cancellation requested (download can resume later)."
        : "Annulation demandée (le téléchargement pourra reprendre plus tard)."
    );
  }

  async function handleStopSession() {
    const res = await fetch("/api/session/stop", { method: "POST" });
    if (res.ok) {
      await fetchStatus();
      showToast(
        state.lang === "en"
          ? "Engine stopped — RAM freed."
          : "Moteur arrêté — la mémoire vive est libérée."
      );
    }
  }

  async function handleDeleteModel(modelId) {
    const msg =
      state.lang === "en"
        ? `Delete model "${modelId}" and free its disk space?`
        : `Supprimer le modèle "${modelId}" et libérer son espace disque ?`;
    if (!confirm(msg)) return;
    const res = await fetch(`/api/models/${encodeURIComponent(modelId)}`, {
      method: "DELETE",
    });
    if (res.ok) {
      const data = await res.json();
      await fetchStatus();
      showToast(
        state.lang === "en"
          ? `Deleted — ${formatBytes(data.freed_bytes)} freed.`
          : `Modèle supprimé — ${formatBytes(data.freed_bytes)} libérés.`
      );
    }
  }

  async function handleCleanupAll() {
    const includeRuntime = $("chk-include-runtime").checked;
    const msg =
      state.lang === "en"
        ? includeRuntime
          ? "Delete all models, documents, temp files AND the local engine?"
          : "Delete all models, documents, and partial downloads?"
        : includeRuntime
        ? "Supprimer tous les modèles, documents, fichiers temporaires ET le moteur local ?"
        : "Supprimer tous les modèles, documents et téléchargements partiels ?";
    if (!confirm(msg)) return;

    const res = await fetch("/api/storage/cleanup", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ include_runtime: includeRuntime }),
    });
    if (res.ok) {
      const data = await res.json();
      await fetchStatus();
      showToast(
        state.lang === "en"
          ? `Cleanup complete — ${formatBytes(data.freed_bytes)} freed.`
          : `Nettoyage terminé — ${formatBytes(data.freed_bytes)} libérés.`
      );
    }
  }

  async function handleCheckUpdate() {
    const statusText = $("update-status-text");
    statusText.textContent = state.lang === "en" ? "Checking…" : "Vérification…";
    try {
      const res = await fetch("/api/update/check");
      const data = await res.json().catch(() => ({}));
      if (!res.ok) throw new Error(data.error || "Update check failed");
      state.latestUpdate = data;
      if (data.update_available) {
        statusText.textContent =
          state.lang === "en"
            ? `New version v${data.latest_version} available!`
            : `Nouvelle version v${data.latest_version} disponible !`;
        $("btn-apply-update").classList.remove("hidden");
        $("update-banner-text").textContent = statusText.textContent;
        $("update-banner").classList.remove("hidden");
      } else {
        statusText.textContent =
          state.lang === "en"
            ? `You're up to date (v${data.current_version}).`
            : `Vous utilisez la dernière version (v${data.current_version}).`;
        $("btn-apply-update").classList.add("hidden");
      }
    } catch (e) {
      statusText.textContent = e.message || "Error";
    }
  }

  async function handleApplyUpdate() {
    showToast(state.lang === "en" ? "Downloading update…" : "Téléchargement de la mise à jour…");
    try {
      const res = await fetch("/api/update/apply", { method: "POST" });
      const data = await res.json().catch(() => ({}));
      if (!res.ok) throw new Error(data.error || "Update failed");
      showToast(data.message || "Updated!", 7000);
      $("update-status-text").textContent = data.message || "";
    } catch (e) {
      showToast(e.message || "Error");
    }
  }

  async function handleChatSubmit(event) {
    event.preventDefault();
    if (state.isStreaming || !state.status?.active_session) return;

    const input = $("chat-input");
    const prompt = input.value.trim();
    if (!prompt) return;

    input.value = "";
    state.messages.push({ role: "user", content: prompt });
    const assistantMsg = {
      role: "assistant",
      content: "",
      meta: state.lang === "en" ? "Generating locally…" : "Génération locale…",
      sources: [],
    };
    state.messages.push(assistantMsg);
    state.isStreaming = true;
    renderChatHeader();
    renderMessages();

    try {
      const payloadMessages = state.messages
        .slice(0, -1)
        .map((m) => ({ role: m.role, content: m.content }));

      const res = await fetch("/api/chat", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          messages: payloadMessages,
          creativity: state.tone,
          use_documents: $("chk-use-docs").checked,
        }),
      });

      if (!res.ok || !res.body) {
        const err = await res.json().catch(() => ({}));
        assistantMsg.content = err.error || t("error");
        assistantMsg.meta = t("error");
        return;
      }

      const reader = res.body.getReader();
      const decoder = new TextDecoder();
      let buffer = "";

      while (true) {
        const { value, done } = await reader.read();
        if (done) break;
        buffer += decoder.decode(value, { stream: true });
        const events = buffer.split("\n\n");
        buffer = events.pop() || "";

        for (const chunk of events) {
          const line = chunk.split("\n").find((l) => l.startsWith("data:"));
          if (!line) continue;
          const jsonStr = line.slice(5).trim();
          if (!jsonStr) continue;
          let evt;
          try {
            evt = JSON.parse(jsonStr);
          } catch {
            continue;
          }
          if (evt.error) {
            assistantMsg.content += `\n\n[${evt.error}]`;
            assistantMsg.meta = t("error");
          } else if (evt.delta) {
            assistantMsg.content += evt.delta;
          }
          if (evt.sources && evt.sources.length > 0) {
            assistantMsg.sources = evt.sources;
          }
          if (evt.done && evt.stats) {
            const wps = evt.stats.words_per_sec.toFixed(1);
            assistantMsg.meta =
              state.lang === "en"
                ? `~${wps} words/sec · local on your PC`
                : `~${wps.replace(".", ",")} mots/sec · exécuté sur votre PC`;
          }
          renderMessages();
        }
      }
    } catch {
      assistantMsg.content =
        state.lang === "en"
          ? "Connection lost with local server."
          : "Connexion interrompue avec le serveur local.";
      assistantMsg.meta = t("error");
    } finally {
      state.isStreaming = false;
      renderChatHeader();
      renderMessages();
    }
  }

  async function handleCompareSubmit(event) {
    event.preventDefault();
    if (state.isComparing) return;

    const model_a = $("compare-model-a").value;
    const model_b = $("compare-model-b").value;
    const prompt = $("compare-input").value.trim();
    if (!model_a || !model_b || !prompt) return;

    state.isComparing = true;
    $("btn-run-compare").disabled = true;
    const acc = { a: "", b: "" };
    const stats = { a: null, b: null };

    ["a", "b"].forEach((s) => {
      $(`compare-output-${s}`).textContent = "";
      $(`compare-output-${s}`).classList.remove("muted");
      $(`compare-status-${s}`).textContent = state.lang === "en" ? "Waiting" : "En attente";
      $(`compare-stats-${s}`).textContent = "";
    });

    try {
      const res = await fetch("/api/compare", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          model_a,
          model_b,
          prompt,
          creativity: state.tone,
          use_documents: $("chk-compare-docs").checked,
        }),
      });
      if (!res.ok || !res.body) {
        const err = await res.json().catch(() => ({}));
        showToast(err.error || "Compare failed");
        return;
      }

      const reader = res.body.getReader();
      const decoder = new TextDecoder();
      let buffer = "";

      while (true) {
        const { value, done } = await reader.read();
        if (done) break;
        buffer += decoder.decode(value, { stream: true });
        const events = buffer.split("\n\n");
        buffer = events.pop() || "";

        for (const chunk of events) {
          const line = chunk.split("\n").find((l) => l.startsWith("data:"));
          if (!line) continue;
          let evt;
          try {
            evt = JSON.parse(line.slice(5).trim());
          } catch {
            continue;
          }
          const s = evt.side;
          if (s !== "a" && s !== "b") continue;
          const cmpModel = lookupCatalogModel(s === "a" ? model_a : model_b);
          $(`compare-title-${s}`).textContent = cmpModel
            ? modelDisplayName(cmpModel)
            : evt.model_name;
          if (evt.phase === "starting") {
            $(`compare-status-${s}`).textContent = state.lang === "en" ? "Loading…" : "Chargement…";
          } else if (evt.phase === "streaming" && evt.delta) {
            $(`compare-status-${s}`).textContent = state.lang === "en" ? "Generating…" : "Génération…";
            acc[s] += evt.delta;
            $(`compare-output-${s}`).innerHTML = renderMarkdownSafe(acc[s]);
          } else if (evt.phase === "error") {
            $(`compare-status-${s}`).textContent = t("error");
            $(`compare-output-${s}`).textContent = evt.error || t("error");
          } else if (evt.phase === "done" && evt.stats) {
            stats[s] = evt.stats;
            $(`compare-status-${s}`).textContent = "OK";
            const unit = state.lang === "en" ? "words/s" : "mots/s";
            $(`compare-stats-${s}`).textContent = `TTFT ${evt.stats.ttft_ms} ms · ${evt.stats.tokens_per_sec} tok/s · ${evt.stats.words_per_sec} ${unit}`;
          }
        }
      }

      if (stats.a && stats.b) {
        const faster = stats.a.tokens_per_sec >= stats.b.tokens_per_sec ? "a" : "b";
        $(`compare-status-${faster}`).textContent = `⚡ ${t("compare.faster")}`;
      }
      await fetchStatus();
    } catch {
      showToast(state.lang === "en" ? "Comparison interrupted." : "Comparaison interrompue.");
    } finally {
      state.isComparing = false;
      $("btn-run-compare").disabled = false;
    }
  }

  function connectEvents() {
    if (state.eventSource) state.eventSource.close();
    const es = new EventSource("/api/events");
    es.onmessage = async (event) => {
      try {
        const payload = JSON.parse(event.data);
        if (payload.type === "job_progress") {
          renderJob(payload.job);
          if (payload.job.phase === "failed") {
            showToast(payload.job.message || "Error", 6000);
          }
        } else if (payload.type === "session_started") {
          await fetchStatus();
          if (!state.isComparing) {
            showToast(`${payload.session.model_name}`);
            setStep(3);
          }
        } else if (payload.type === "session_stopped") {
          await fetchStatus();
        }
      } catch {
        // ignore malformed event
      }
    };
    state.eventSource = es;
  }

  function openStorageDrawer(open) {
    $("storage-backdrop").classList.toggle("hidden", !open);
    $("storage-drawer").classList.toggle("hidden", !open);
  }

  function bindEvents() {
    $("btn-lang-toggle").addEventListener("click", () => {
      state.lang = state.lang === "fr" ? "en" : "fr";
      localStorage.setItem("locallmy_lang", state.lang);
      renderAll();
    });

    document.querySelectorAll(".step-item").forEach((btn) => {
      btn.addEventListener("click", () => setStep(Number(btn.dataset.step)));
    });
    $("btn-goto-step-2").addEventListener("click", () => setStep(2));
    $("btn-refresh-hw").addEventListener("click", handleRefreshHardware);
    $("btn-refresh-catalog").addEventListener("click", handleRefreshCatalog);
    $("btn-refresh-ollama").addEventListener("click", handleRefreshOllama);

    document.querySelectorAll(".tab").forEach((tab) => {
      tab.addEventListener("click", () => {
        state.useCase = tab.dataset.usecase;
        document.querySelectorAll(".tab").forEach((tEl) => tEl.classList.toggle("active", tEl === tab));
        renderAll();
      });
    });

    $("btn-toggle-all").addEventListener("click", () => {
      state.showAllModels = !state.showAllModels;
      $("all-models-list").classList.toggle("hidden", !state.showAllModels);
      $("btn-toggle-all").textContent = state.showAllModels
        ? t("models.hide_all")
        : t("models.show_all");
    });

    $("btn-mode-chat").addEventListener("click", () => setStep3Mode("chat"));
    $("btn-mode-compare").addEventListener("click", () => setStep3Mode("compare"));
    $("btn-run-benchmark").addEventListener("click", handleRunBenchmark);
    $("btn-cancel-job").addEventListener("click", handleCancelJob);
    $("btn-stop-session").addEventListener("click", handleStopSession);
    $("btn-change-model").addEventListener("click", () => setStep(2));
    $("btn-new-chat").addEventListener("click", () => {
      state.messages = [];
      renderMessages();
      renderChatHeader();
    });
    $("btn-delete-active").addEventListener("click", () => {
      const id = state.status?.active_session?.model_id;
      if (id) handleDeleteModel(id);
    });

    $("btn-upload-doc").addEventListener("click", () => $("rag-file-input").click());
    $("rag-file-input").addEventListener("change", async (e) => {
      for (const file of e.target.files || []) {
        await uploadDocumentFile(file);
      }
      e.target.value = "";
    });
    const dz = $("rag-dropzone");
    dz.addEventListener("dragover", (e) => {
      e.preventDefault();
      dz.classList.add("drag-over");
    });
    dz.addEventListener("dragleave", () => dz.classList.remove("drag-over"));
    dz.addEventListener("drop", async (e) => {
      e.preventDefault();
      dz.classList.remove("drag-over");
      for (const file of e.dataTransfer?.files || []) {
        await uploadDocumentFile(file);
      }
    });

    $("chat-form").addEventListener("submit", handleChatSubmit);
    $("chat-input").addEventListener("keydown", (e) => {
      if (e.key === "Enter" && !e.shiftKey) {
        e.preventDefault();
        $("chat-form").requestSubmit();
      }
    });
    $("compare-form").addEventListener("submit", handleCompareSubmit);

    document.querySelectorAll(".tone-btn").forEach((btn) => {
      btn.addEventListener("click", () => {
        state.tone = btn.dataset.tone;
        document.querySelectorAll(".tone-btn").forEach((b) => b.classList.toggle("active", b === btn));
      });
    });

    $("btn-open-storage").addEventListener("click", () => openStorageDrawer(true));
    $("btn-close-storage").addEventListener("click", () => openStorageDrawer(false));
    $("storage-backdrop").addEventListener("click", () => openStorageDrawer(false));
    $("btn-cleanup-all").addEventListener("click", handleCleanupAll);
    $("btn-check-update").addEventListener("click", handleCheckUpdate);
    $("btn-apply-update").addEventListener("click", handleApplyUpdate);
    $("btn-banner-apply-update").addEventListener("click", handleApplyUpdate);
    $("btn-banner-dismiss").addEventListener("click", () => $("update-banner").classList.add("hidden"));
  }

  async function init() {
    applyI18n();
    bindEvents();
    try {
      await fetchStatus();
      connectEvents();
    } catch {
      $("hw-verdict").classList.add("verdict-error");
      $("hw-verdict").textContent =
        state.lang === "en"
          ? "Unable to reach the local locallmy service."
          : "Impossible de contacter le service local locallmy.";
    }
  }

  init();
})();
