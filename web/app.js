(() => {
  const state = {
    status: null,
    currentStep: 1,
    useCase: "general_chat",
    showAllModels: false,
    messages: [],
    tone: "balanced",
    isStreaming: false,
    eventSource: null,
  };

  const USE_CASE_PROMPTS = {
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
      "Résume en 5 points clés le texte que je vais te coller juste après.",
      "Transforme ces notes de réunion en liste d'actions avec priorités.",
      "Compare deux options techniques en listant avantages et limites.",
    ],
  };

  const $ = (id) => document.getElementById(id);

  function formatBytes(bytes) {
    if (!bytes || bytes <= 0) return "0 Mo";
    const gib = bytes / (1024 * 1024 * 1024);
    if (gib >= 1) return `${gib.toFixed(1).replace(".", ",")} Go`;
    const mib = bytes / (1024 * 1024);
    return `${Math.max(1, Math.round(mib))} Mo`;
  }

  function formatGib(gib) {
    if (typeof gib !== "number" || Number.isNaN(gib)) return "—";
    return `${gib.toFixed(1).replace(".", ",")} Go`;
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
      const idx = codeBlocks.push(
        `<pre><button type="button" class="copy-code-btn">Copier</button><code>${code.trimEnd()}</code></pre>`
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
  }

  function backendLabel(backend) {
    const map = {
      cpu: "Processeur (CPU)",
      metal: "Apple Silicon (Metal)",
      cuda: "NVIDIA (CUDA)",
      vulkan: "Carte graphique (Vulkan)",
      rocm: "AMD (ROCm)",
    };
    return map[backend] || backend || "CPU";
  }

  function tierLabel(tier) {
    const map = {
      fast: "Rapide",
      recommended: "Recommandé pour votre PC",
      max_quality: "Qualité max",
    };
    return map[tier] || "Compatible";
  }

  function installedIds() {
    const list = state.status?.storage?.installed_models || [];
    return new Set(list.filter((m) => !m.is_partial).map((m) => m.id));
  }

  function renderHardware() {
    const hw = state.status.hardware;
    const usableMem = state.status.effective_memory_gib;
    $("top-mem").textContent = formatGib(usableMem);
    $("top-disk").textContent = formatGib(hw.free_disk_gib);

    $("hw-mem-usable").textContent = formatGib(usableMem);
    const gpuMemNote = hw.gpu_vram_gib
      ? `Mémoire dédiée / unifiée : ${formatGib(hw.gpu_vram_gib)} · RAM : ${formatGib(hw.total_ram_gib)}`
      : `Sur ${formatGib(hw.total_ram_gib)} de RAM totale (marge réservée au système)`;
    $("hw-mem-detail").textContent = gpuMemNote;
    const memRatio = hw.total_ram_gib > 0 ? Math.min(100, (usableMem / Math.max(usableMem, hw.total_ram_gib)) * 100) : 0;
    $("hw-mem-bar").style.width = `${memRatio}%`;

    $("hw-disk-free").textContent = formatGib(hw.free_disk_gib);
    const diskTotal = hw.total_disk_gib || 0;
    const diskFreePct = diskTotal > 0 ? Math.min(100, (hw.free_disk_gib / diskTotal) * 100) : 50;
    $("hw-disk-bar").style.width = `${diskFreePct}%`;
    $("hw-disk-detail").textContent = diskTotal > 0
      ? `Sur ${formatGib(diskTotal)} au total · marge de sécurité de 2 Go préservée`
      : "Marge de sécurité de 2 Go préservée";

    $("hw-accel-name").textContent = hw.gpu_name || backendLabel(hw.recommended_backend);
    $("hw-cpu-detail").textContent = `${hw.cpu_brand} · ${hw.cpu_logical_cores} cœurs logiques`;
    $("hw-backend-badge").textContent = backendLabel(hw.recommended_backend);

    const verdict = $("hw-verdict");
    const rec = state.status.recommendations?.[state.useCase];
    if (rec && rec.profiles && rec.profiles.length > 0) {
      verdict.classList.remove("verdict-error");
      const hasGpu = hw.gpu_kind && hw.gpu_kind !== "none";
      verdict.textContent = hasGpu
        ? `Excellente nouvelle : votre accélération graphique est détectée. ${rec.all_compatible.length} modèles open-source sont compatibles avec votre PC.`
        : `Votre PC est prêt pour l'IA locale en mode processeur : ${rec.all_compatible.length} modèles légers et équilibrés sont compatibles.`;
    } else if (rec && rec.reason === "insufficient_disk") {
      verdict.classList.add("verdict-error");
      verdict.textContent = `Espace disque insuffisant (${formatGib(rec.free_gib)} libres, il faut au moins ${formatGib(rec.min_needed_gib)} avec la marge de sécurité).`;
    } else if (rec && rec.reason === "insufficient_memory") {
      verdict.classList.add("verdict-error");
      verdict.textContent = `Mémoire disponible insuffisante (${formatGib(rec.available_gib)} utilisables, minimum requis : ${formatGib(rec.min_needed_gib)}).`;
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
      errBox.textContent = rec?.reason === "insufficient_disk"
        ? `Espace disque insuffisant (${formatGib(rec.free_gib)} libres, minimum ${formatGib(rec.min_needed_gib)}).`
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
          ? "Ouvrir le chat"
          : isInstalled
          ? "Démarrer et tester"
          : "Installer et tester";
        return `
          <article class="profile-card ${isRec ? "recommended" : ""}">
            <div class="profile-top">
              <span class="pill ${isRec ? "" : "pill-subtle"}">${escapeHtml(tierLabel(item.tier))}</span>
              ${isInstalled ? '<span class="pill pill-success">Déjà installé</span>' : ""}
            </div>
            <h3>${escapeHtml(m.display_name)}</h3>
            <p class="profile-summary">${escapeHtml(m.summary)}</p>
            <div class="profile-badges">
              <span class="pill pill-subtle">${escapeHtml(item.disk_usage_label)}</span>
              <span class="pill pill-subtle">${escapeHtml(item.estimated_speed_label)}</span>
            </div>
            <details class="tech-details">
              <summary>Détails techniques</summary>
              <p>${escapeHtml(m.technical_name)} · Licence ${escapeHtml(m.license)}<br>${escapeHtml(m.hf_repo)}<br>Contexte : ${m.recommended_ctx} tokens</p>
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
              <strong>${escapeHtml(m.display_name)}</strong>
              ${isInstalled ? '<span class="pill pill-success">Installé</span>' : ""}
              <div class="small muted">${escapeHtml(item.disk_usage_label)} · ${escapeHtml(item.estimated_speed_label)}</div>
            </div>
            <button class="btn btn-secondary btn-sm" data-action="prepare" data-model-id="${escapeHtml(m.id)}" type="button">
              ${isInstalled ? "Lancer" : "Installer"}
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
    const panel = $("prep-panel");
    if (!job || job.phase === "completed" || job.phase === "cancelled") {
      if (job && job.phase === "completed") {
        panel.classList.add("hidden");
      } else if (job && job.phase === "cancelled") {
        panel.classList.add("hidden");
      }
      return;
    }

    panel.classList.remove("hidden");
    $("prep-title").textContent = job.model_name
      ? `Préparation de ${job.model_name}`
      : "Préparation du modèle…";
    $("prep-message").textContent = job.message || "En cours…";
    $("prep-bar").style.width = `${Math.round(job.percent || 0)}%`;
    $("prep-percent").textContent = `${Math.round(job.percent || 0)} %`;
    $("prep-speed").textContent = job.speed_bytes_per_sec > 0
      ? `${(job.speed_bytes_per_sec / (1024 * 1024)).toFixed(1).replace(".", ",")} Mo/s`
      : job.total_bytes
      ? `${formatBytes(job.downloaded_bytes)} / ${formatBytes(job.total_bytes)}`
      : "";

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

  function renderChatHeader() {
    const session = state.status.active_session;
    const dot = $("chat-status-dot");
    if (session) {
      dot.classList.add("online");
      $("chat-model-name").textContent = session.model_name;
      $("chat-backend-pill").textContent = backendLabel(session.backend);
      $("chat-model-meta").textContent = `Exécuté en local sur votre machine · Mémoire contexte ${session.ctx_size} tokens · 0 donnée envoyée sur Internet`;
      $("btn-stop-session").disabled = false;
      $("btn-delete-active").disabled = false;
      $("btn-send-chat").disabled = state.isStreaming;
    } else {
      dot.classList.remove("online");
      $("chat-model-name").textContent = "Aucun modèle actif";
      $("chat-backend-pill").textContent = "Arrêté";
      $("chat-model-meta").textContent = "Choisissez un modèle à l'étape 2 pour commencer une discussion privée.";
      $("btn-stop-session").disabled = true;
      $("btn-delete-active").disabled = true;
      $("btn-send-chat").disabled = true;
    }

    const prompts = USE_CASE_PROMPTS[state.useCase] || USE_CASE_PROMPTS.general_chat;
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
        const body = msg.role === "user" ? escapeHtml(msg.content).replace(/\n/g, "<br>") : renderMarkdownSafe(msg.content || "…");
        const meta = msg.meta ? `<div class="msg-meta">${escapeHtml(msg.meta)}</div>` : "";
        return `<div class="${cls}"><div class="msg-content">${body}</div>${meta}</div>`;
      })
      .join("");

    container.querySelectorAll(".copy-code-btn").forEach((btn) => {
      btn.addEventListener("click", async () => {
        const code = btn.nextElementSibling?.textContent || "";
        try {
          await navigator.clipboard.writeText(code);
          btn.textContent = "Copié !";
          setTimeout(() => (btn.textContent = "Copier"), 1500);
        } catch {
          btn.textContent = "Erreur";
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
    $("storage-total-size").textContent = formatBytes(storage.total_bytes);

    const listEl = $("storage-models-list");
    if (!storage.installed_models || storage.installed_models.length === 0) {
      listEl.innerHTML = '<p class="muted small">Aucun modèle téléchargé sur votre disque.</p>';
      return;
    }

    listEl.innerHTML = storage.installed_models
      .map(
        (m) => `
          <div class="storage-item">
            <div>
              <strong>${escapeHtml(m.id)}</strong>
              ${m.is_partial ? '<span class="pill pill-subtle">Partiel</span>' : ""}
              <div class="small muted">${formatBytes(m.size_bytes)}</div>
            </div>
            <button class="btn btn-danger-outline btn-sm" data-delete-id="${escapeHtml(m.id)}" type="button">
              Supprimer (${formatBytes(m.size_bytes)})
            </button>
          </div>
        `
      )
      .join("");

    listEl.querySelectorAll("[data-delete-id]").forEach((btn) => {
      btn.addEventListener("click", () => handleDeleteModel(btn.dataset.deleteId));
    });
  }

  function renderAll() {
    if (!state.status) return;
    renderHardware();
    renderModels();
    renderJob(state.status.active_job);
    renderChatHeader();
    renderStorage();
  }

  async function fetchStatus() {
    const res = await fetch("/api/status");
    if (!res.ok) throw new Error("Impossible de lire le statut local");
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
      showToast("Analyse matérielle mise à jour.");
    } catch {
      showToast("Impossible de réanalyser le matériel.");
    } finally {
      btn.disabled = false;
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
        showToast("Une préparation est déjà en cours.");
        return;
      }
      if (!res.ok) {
        const err = await res.json().catch(() => ({}));
        showToast(err.error || "Impossible de préparer ce modèle.");
        return;
      }
      $("prep-panel").classList.remove("hidden");
    } catch {
      showToast("Erreur réseau lors du lancement de la préparation.");
    }
  }

  async function handleCancelJob() {
    await fetch("/api/jobs/cancel", { method: "POST" });
    showToast("Annulation demandée (le téléchargement pourra reprendre plus tard).");
  }

  async function handleStopSession() {
    const res = await fetch("/api/session/stop", { method: "POST" });
    if (res.ok) {
      await fetchStatus();
      showToast("Moteur arrêté — la mémoire vive est libérée.");
    }
  }

  async function handleDeleteModel(modelId) {
    if (!confirm(`Supprimer le modèle "${modelId}" et libérer son espace disque ?`)) {
      return;
    }
    const res = await fetch(`/api/models/${encodeURIComponent(modelId)}`, {
      method: "DELETE",
    });
    if (res.ok) {
      const data = await res.json();
      await fetchStatus();
      showToast(`Modèle supprimé — ${formatBytes(data.freed_bytes)} libérés.`);
    }
  }

  async function handleCleanupAll() {
    const includeRuntime = $("chk-include-runtime").checked;
    const msg = includeRuntime
      ? "Supprimer tous les modèles, fichiers temporaires ET le moteur local ?"
      : "Supprimer tous les modèles et téléchargements partiels ?";
    if (!confirm(msg)) return;

    const res = await fetch("/api/storage/cleanup", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ include_runtime: includeRuntime }),
    });
    if (res.ok) {
      const data = await res.json();
      await fetchStatus();
      showToast(`Nettoyage terminé — ${formatBytes(data.freed_bytes)} libérés.`);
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
    const assistantMsg = { role: "assistant", content: "", meta: "Génération locale…" };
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
        }),
      });

      if (!res.ok || !res.body) {
        const err = await res.json().catch(() => ({}));
        assistantMsg.content = err.error || "Erreur lors de la communication avec le moteur local.";
        assistantMsg.meta = "Échec";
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
            assistantMsg.content += `\n\n[Erreur : ${evt.error}]`;
            assistantMsg.meta = "Erreur";
          } else if (evt.delta) {
            assistantMsg.content += evt.delta;
          }
          if (evt.done && evt.stats) {
            const wps = evt.stats.words_per_sec.toFixed(1).replace(".", ",");
            assistantMsg.meta = `~${wps} mots/sec · exécuté sur votre PC`;
          }
          renderMessages();
        }
      }
    } catch {
      assistantMsg.content = "Connexion interrompue avec le serveur local.";
      assistantMsg.meta = "Erreur";
    } finally {
      state.isStreaming = false;
      renderChatHeader();
      renderMessages();
    }
  }

  function connectEvents() {
    if (state.eventSource) {
      state.eventSource.close();
    }
    const es = new EventSource("/api/events");
    es.onmessage = async (event) => {
      try {
        const payload = JSON.parse(event.data);
        if (payload.type === "job_progress") {
          renderJob(payload.job);
          if (payload.job.phase === "failed") {
            showToast(payload.job.message || "Échec de la préparation.", 6000);
          }
        } else if (payload.type === "session_started") {
          await fetchStatus();
          showToast(`Modèle prêt : ${payload.session.model_name}`);
          setStep(3);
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
    document.querySelectorAll(".step-item").forEach((btn) => {
      btn.addEventListener("click", () => setStep(Number(btn.dataset.step)));
    });
    $("btn-goto-step-2").addEventListener("click", () => setStep(2));
    $("btn-refresh-hw").addEventListener("click", handleRefreshHardware);

    document.querySelectorAll(".tab").forEach((tab) => {
      tab.addEventListener("click", () => {
        state.useCase = tab.dataset.usecase;
        document.querySelectorAll(".tab").forEach((t) => t.classList.toggle("active", t === tab));
        renderAll();
      });
    });

    $("btn-toggle-all").addEventListener("click", () => {
      state.showAllModels = !state.showAllModels;
      $("all-models-list").classList.toggle("hidden", !state.showAllModels);
      $("btn-toggle-all").textContent = state.showAllModels
        ? "Masquer la liste complète"
        : "Voir tous les autres modèles compatibles";
    });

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

    $("chat-form").addEventListener("submit", handleChatSubmit);
    $("chat-input").addEventListener("keydown", (e) => {
      if (e.key === "Enter" && !e.shiftKey) {
        e.preventDefault();
        $("chat-form").requestSubmit();
      }
    });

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
  }

  async function init() {
    bindEvents();
    try {
      await fetchStatus();
      connectEvents();
    } catch {
      $("hw-verdict").classList.add("verdict-error");
      $("hw-verdict").textContent = "Impossible de contacter le service local locallmy.";
    }
  }

  init();
})();
