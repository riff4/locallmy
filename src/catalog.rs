//! Curated catalog of open-source LLMs with verified Hugging Face sizes and SHA-256 checksums.

use std::collections::HashSet;
use std::fs;
use std::time::Duration;

use reqwest::Client;
use serde::{Deserialize, Serialize};

use crate::error::{LocallmyError, Result};
use crate::storage::StorageManager;

const GIB_BYTES: f64 = 1024.0 * 1024.0 * 1024.0;
pub const CATALOG_SCHEMA_VERSION: u32 = 1;
pub const DEFAULT_CATALOG_MANIFEST_URL: &str =
    "https://raw.githubusercontent.com/riff4/locallmy/main/catalog.json";
pub const DEFAULT_CATALOG_UPDATED_AT: &str = "2026-12-24";

/// Remote-refreshable catalog manifest JSON schema.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CatalogManifest {
    pub schema_version: u32,
    pub updated_at: String,
    pub models: Vec<ModelEntry>,
}

/// Metadata describing which catalog snapshot is currently active.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CatalogMetadata {
    pub source: String,
    pub updated_at: String,
    pub model_count: usize,
    pub manifest_url: String,
}

/// High-level user intent rather than raw technical model names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UseCase {
    GeneralChat,
    Coding,
    DocumentSummary,
}

impl UseCase {
    pub fn from_str_loose(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "general" | "general_chat" | "chat" | "discussion" => Some(UseCase::GeneralChat),
            "code" | "coding" | "dev" | "developpement" => Some(UseCase::Coding),
            "documents" | "document_summary" | "summary" | "docs" | "resume" => {
                Some(UseCase::DocumentSummary)
            }
            _ => None,
        }
    }

    pub fn label_fr(&self) -> &'static str {
        match self {
            UseCase::GeneralChat => "Discussion & rédaction",
            UseCase::Coding => "Code & développement",
            UseCase::DocumentSummary => "Analyser & résumer",
        }
    }

    pub fn description_fr(&self) -> &'static str {
        match self {
            UseCase::GeneralChat => {
                "Questions du quotidien, rédaction d'e-mails, traduction et brainstorming en français."
            }
            UseCase::Coding => {
                "Aide à la programmation, explication de code, correction de bugs et scripts locaux."
            }
            UseCase::DocumentSummary => {
                "Synthèse de textes longs, notes de réunion, extraction de points clés en privé."
            }
        }
    }

    pub fn starter_prompts_fr(&self) -> &'static [&'static str] {
        match self {
            UseCase::GeneralChat => &[
                "Rédige un e-mail court et poli pour reporter une réunion à jeudi matin.",
                "Explique-moi simplement comment fonctionne un modèle de langage local.",
                "Propose 5 idées de repas rapides pour la semaine avec des ingrédients simples.",
            ],
            UseCase::Coding => &[
                "Écris une fonction Rust qui vérifie si une chaîne est un palindrome sans allocations inutiles.",
                "Explique la différence entre `Mutex` et `RwLock` avec un exemple concret.",
                "Propose un script Bash qui trouve les 10 fichiers les plus volumineux d'un dossier.",
            ],
            UseCase::DocumentSummary => &[
                "Résume en 5 points clés un compte rendu que je vais te coller juste après.",
                "Transforme ces notes en liste d'actions avec responsable et priorité.",
                "Compare deux options techniques et liste les avantages et risques de chacune.",
            ],
        }
    }
}

/// Curated entry describing an open-source model variant ready for local execution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelEntry {
    pub id: String,
    pub display_name: String,
    #[serde(default)]
    pub display_name_en: String,
    pub technical_name: String,
    pub family: String,
    pub license: String,
    pub summary: String,
    #[serde(default)]
    pub summary_en: String,
    pub languages: Vec<String>,
    pub params_total_b: f64,
    pub params_active_b: f64,
    /// Exact download / on-disk file size in bytes.
    pub file_size_bytes: u64,
    /// Approximate download / on-disk footprint in GiB.
    pub disk_size_gib: f64,
    /// Minimum effective memory (VRAM or usable RAM) required in GiB.
    pub min_memory_gib: f64,
    /// Default context window size in tokens.
    pub recommended_ctx: u32,
    /// Relative quality score on a 1..=100 scale for ranking compatible models.
    pub quality_score: u8,
    pub primary_use_case: UseCase,
    pub supported_use_cases: Vec<UseCase>,
    pub hf_repo: String,
    pub hf_filename: String,
    pub download_url: String,
    pub sha256: String,
}

impl ModelEntry {
    /// Estimates the weight memory actively read per generated token (accounts for MoE sparsity).
    pub fn active_weight_gib(&self) -> f64 {
        (self.disk_size_gib * (self.params_active_b / self.params_total_b.max(0.1))).max(0.25)
    }

    /// Returns true if this model suits the requested use case.
    pub fn supports(&self, use_case: UseCase) -> bool {
        self.primary_use_case == use_case || self.supported_use_cases.contains(&use_case)
    }
}

#[allow(clippy::too_many_arguments)]
fn entry(
    id: &str,
    display_name: &str,
    display_name_en: &str,
    technical_name: &str,
    family: &str,
    license: &str,
    summary: &str,
    summary_en: &str,
    params_total_b: f64,
    params_active_b: f64,
    file_size_bytes: u64,
    min_memory_gib: f64,
    recommended_ctx: u32,
    quality_score: u8,
    primary_use_case: UseCase,
    supported_use_cases: &[UseCase],
    hf_repo: &str,
    hf_filename: &str,
    sha256: &str,
) -> ModelEntry {
    let download_url = format!("https://huggingface.co/{hf_repo}/resolve/main/{hf_filename}");
    let disk_size_gib = file_size_bytes as f64 / GIB_BYTES;
    ModelEntry {
        id: id.to_string(),
        display_name: display_name.to_string(),
        display_name_en: display_name_en.to_string(),
        technical_name: technical_name.to_string(),
        family: family.to_string(),
        license: license.to_string(),
        summary: summary.to_string(),
        summary_en: summary_en.to_string(),
        languages: vec![
            "FR".to_string(),
            "EN".to_string(),
            "Multilingue".to_string(),
        ],
        params_total_b,
        params_active_b,
        file_size_bytes,
        disk_size_gib,
        min_memory_gib,
        recommended_ctx,
        quality_score,
        primary_use_case,
        supported_use_cases: supported_use_cases.to_vec(),
        hf_repo: hf_repo.to_string(),
        hf_filename: hf_filename.to_string(),
        download_url,
        sha256: sha256.to_string(),
    }
}

/// Returns the verified curated catalog of 19 open-weight GGUF models.
pub fn default_catalog() -> Vec<ModelEntry> {
    vec![
        entry(
            "qwen3-0.6b",
            "Qwen 3 · Ultra-léger",
            "Qwen 3 · Ultra-light",
            "Qwen3-0.6B (Q4_K_M)",
            "Qwen",
            "Apache 2.0",
            "Minuscule et instantané : parfait pour un premier test hors-ligne même sur un PC modeste.",
            "Tiny and instant: ideal for a first offline test even on modest hardware.",
            0.6,
            0.6,
            396_705_472,
            1.2,
            4096,
            45,
            UseCase::GeneralChat,
            &[UseCase::GeneralChat],
            "unsloth/Qwen3-0.6B-GGUF",
            "Qwen3-0.6B-Q4_K_M.gguf",
            "ac2d97712095a558e31573f62f466a3f9d93990898b0ec79d7c974c1780d524a",
        ),
        entry(
            "qwen3-1.7b",
            "Qwen 3 · Poids plume",
            "Qwen 3 · Featherweight",
            "Qwen3-1.7B (Q4_K_M)",
            "Qwen",
            "Apache 2.0",
            "Réponses rapides pour les tâches simples et les ordinateurs avec peu de mémoire.",
            "Fast responses for everyday tasks and computers with limited memory.",
            1.7,
            1.7,
            1_107_409_472,
            2.2,
            4096,
            58,
            UseCase::GeneralChat,
            &[UseCase::GeneralChat],
            "unsloth/Qwen3-1.7B-GGUF",
            "Qwen3-1.7B-Q4_K_M.gguf",
            "b139949c5bd74937ad8ed8c8cf3d9ffb1e99c866c823204dc42c0d91fa181897",
        ),
        entry(
            "qwen3-4b",
            "Qwen 3 · Compact",
            "Qwen 3 · Compact",
            "Qwen3-4B (Q4_K_M)",
            "Qwen",
            "Apache 2.0",
            "Très bon rapport taille/qualité pour discuter en français ou rédiger sans ralentir le PC.",
            "Great size-to-quality ratio for chatting and writing locally without slowing down your PC.",
            4.0,
            4.0,
            2_497_280_256,
            4.0,
            8192,
            70,
            UseCase::GeneralChat,
            &[UseCase::GeneralChat, UseCase::Coding],
            "Qwen/Qwen3-4B-GGUF",
            "Qwen3-4B-Q4_K_M.gguf",
            "7485fe6f11af29433bc51cab58009521f205840f5b4ae3a32fa7f92e8534fdf5",
        ),
        entry(
            "ministral-3-3b",
            "Ministral 3 · Compact",
            "Ministral 3 · Compact",
            "Ministral-3-3B-Instruct-2512 (Q4_K_M)",
            "Mistral",
            "Apache 2.0",
            "Modèle français léger de Mistral AI : très vif sur portable ou PC modeste, excellent en français.",
            "Lightweight French model by Mistral AI: super snappy on laptops and modest PCs.",
            3.4,
            3.4,
            2_146_497_824,
            3.2,
            8192,
            68,
            UseCase::GeneralChat,
            &[UseCase::GeneralChat, UseCase::DocumentSummary],
            "unsloth/Ministral-3-3B-Instruct-2512-GGUF",
            "Ministral-3-3B-Instruct-2512-Q4_K_M.gguf",
            "fd46fc371ff0509bfa8657ac956b7de8534d7d9baaa4947975c0648c3aa397f4",
        ),
        entry(
            "amazon-mistrallite-7b",
            "Amazon MistralLite · Long contexte",
            "Amazon MistralLite · Long Context",
            "amazon/MistralLite 7B (Q4_K_M)",
            "Amazon",
            "Apache 2.0",
            "Modèle open-source d'Amazon optimisé pour les longs documents (32K tokens) et les synthèses.",
            "Amazon open-source model tuned for long documents (up to 32K tokens) and summaries.",
            7.2,
            7.2,
            4_368_456_032,
            6.0,
            16384,
            74,
            UseCase::DocumentSummary,
            &[UseCase::DocumentSummary, UseCase::GeneralChat],
            "TheBloke/MistralLite-7B-GGUF",
            "mistrallite.Q4_K_M.gguf",
            "14789fe0f3a1e9c7b1b92ef4d82d90e7d312f6fdda43b524067569c0795203d8",
        ),
        entry(
            "gemma4-e4b",
            "Gemma 4 · Agile",
            "Gemma 4 · Agile",
            "gemma-4-E4B-it (Q4_K_M)",
            "Gemma",
            "Apache 2.0",
            "Architecture efficace de Google conçue pour des réponses fluides en local sur ordinateur portable.",
            "Efficient Google architecture built for smooth local replies on laptops.",
            7.5,
            4.0,
            4_977_171_584,
            6.5,
            8192,
            77,
            UseCase::GeneralChat,
            &[UseCase::GeneralChat, UseCase::DocumentSummary],
            "unsloth/gemma-4-E4B-it-GGUF",
            "gemma-4-E4B-it-Q4_K_M.gguf",
            "85a896a047553e842f25297ee5b031d64ff30147d9c4af17b1e4b394cd1fab87",
        ),
        entry(
            "qwen3-8b",
            "Qwen 3 · Polyvalent",
            "Qwen 3 · All-rounder",
            "Qwen3-8B (Q4_K_M)",
            "Qwen",
            "Apache 2.0",
            "Excellent équilibre vitesse / finesse, très à l'aise en français, synthèse et rédaction.",
            "Excellent balance of speed and nuance for writing, reasoning, and summaries.",
            8.2,
            8.2,
            5_027_783_488,
            6.8,
            8192,
            80,
            UseCase::GeneralChat,
            &[UseCase::GeneralChat, UseCase::DocumentSummary],
            "Qwen/Qwen3-8B-GGUF",
            "Qwen3-8B-Q4_K_M.gguf",
            "d98cdcbd03e17ce47681435b5150e34c1417f50b5c0019dd560e4882c5745785",
        ),
        entry(
            "qwen2.5-coder-7b",
            "Qwen Coder · Compact",
            "Qwen Coder · Compact",
            "Qwen2.5-Coder-7B-Instruct (Q4_K_M)",
            "Qwen Coder",
            "Apache 2.0",
            "Spécialiste programmation léger pour écrire, expliquer et déboguer du code hors-ligne.",
            "Lightweight coding specialist for writing, explaining, and debugging code offline.",
            7.6,
            7.6,
            4_683_073_536,
            6.5,
            8192,
            78,
            UseCase::Coding,
            &[UseCase::Coding],
            "Qwen/Qwen2.5-Coder-7B-Instruct-GGUF",
            "qwen2.5-coder-7b-instruct-q4_k_m.gguf",
            "509287f78cb4d4cf6b3843734733b914b2c158e43e22a7f4bf5e963800894d3c",
        ),
        entry(
            "ministral-3-8b",
            "Ministral 3 · Polyvalent",
            "Ministral 3 · All-rounder",
            "Ministral-3-8B-Instruct-2512 (Q4_K_M)",
            "Mistral",
            "Apache 2.0",
            "Modèle européen équilibré de Mistral AI : rapide, naturel en français et idéal sur GPU 8 Go.",
            "Balanced European model by Mistral AI: fast, natural, and ideal for 8 GB GPUs.",
            8.4,
            8.4,
            5_198_386_720,
            6.8,
            8192,
            81,
            UseCase::GeneralChat,
            &[
                UseCase::GeneralChat,
                UseCase::DocumentSummary,
                UseCase::Coding,
            ],
            "unsloth/Ministral-3-8B-Instruct-2512-GGUF",
            "Ministral-3-8B-Instruct-2512-Q4_K_M.gguf",
            "5dbc3647eb563b9f8d3c70ec3d906cce84b86bb35c5e0b8a36e7df3937ab7174",
        ),
        entry(
            "amazon-lar-9b",
            "Amazon LAR · Code & Agent 9B",
            "Amazon LAR · Code & Agent 9B",
            "amazon/LAR-9B (Q4_K_M)",
            "Amazon",
            "Apache 2.0",
            "Modèle agentique d'Amazon entraîné pour l'ingénierie logicielle, le terminal et le débogage complexe.",
            "Amazon agentic model trained for software engineering, terminal workflows, and debugging.",
            9.0,
            9.0,
            5_629_109_344,
            7.2,
            8192,
            84,
            UseCase::Coding,
            &[UseCase::Coding, UseCase::GeneralChat],
            "prithivMLmods/amazon-LAR-9B-GGUF",
            "LAR-9B.Q4_K_M.gguf",
            "df6594475f0f8c1fe87df72ce1e9fa7f0a0976943947311935d447c8f98612f3",
        ),
        entry(
            "ministral-3-14b",
            "Ministral 3 · Confort",
            "Ministral 3 · Comfort",
            "Ministral-3-14B-Instruct-2512 (Q4_K_M)",
            "Mistral",
            "Apache 2.0",
            "Très solide en rédaction française, analyse et synthèse de documents sur PC 16 Go+.",
            "Strong writing, analysis, and document summarization for 16 GB+ machines.",
            14.0,
            14.0,
            8_239_067_840,
            10.5,
            8192,
            87,
            UseCase::DocumentSummary,
            &[UseCase::DocumentSummary, UseCase::GeneralChat],
            "unsloth/Ministral-3-14B-Instruct-2512-GGUF",
            "Ministral-3-14B-Instruct-2512-Q4_K_M.gguf",
            "76ce697c065f2e40f1e8e958118b02cab38e2c10a6015f7d7908036a292dc8c8",
        ),
        entry(
            "qwen3-14b",
            "Qwen 3 · Confort",
            "Qwen 3 · Comfort",
            "Qwen3-14B (Q4_K_M)",
            "Qwen",
            "Apache 2.0",
            "Rédaction nuancée et résumés fiables pour les machines équipées de 16 Go de mémoire ou plus.",
            "Nuanced writing and reliable summaries for machines with 16 GB of memory or more.",
            14.8,
            14.8,
            9_001_752_960,
            11.0,
            8192,
            86,
            UseCase::DocumentSummary,
            &[UseCase::DocumentSummary, UseCase::GeneralChat],
            "Qwen/Qwen3-14B-GGUF",
            "Qwen3-14B-Q4_K_M.gguf",
            "500a8806e85ee9c83f3ae08420295592451379b4f8cf2d0f41c15dffeb6b81f0",
        ),
        entry(
            "qwen2.5-coder-14b",
            "Qwen Coder · Confirmé",
            "Qwen Coder · Advanced",
            "Qwen2.5-Coder-14B-Instruct (Q4_K_M)",
            "Qwen Coder",
            "Apache 2.0",
            "Modèle de code robuste pour la revue, le refactoring et les scripts complexes en local.",
            "Robust coding model for code review, refactoring, and complex local scripts.",
            14.8,
            14.8,
            8_988_110_272,
            11.0,
            8192,
            87,
            UseCase::Coding,
            &[UseCase::Coding],
            "Qwen/Qwen2.5-Coder-14B-Instruct-GGUF",
            "qwen2.5-coder-14b-instruct-q4_k_m.gguf",
            "c1e659736d89ac1065fb495330fb824d94001974a4bfa78e7270e43476a8d940",
        ),
        entry(
            "mistral-small-3.2-24b",
            "Mistral Small · Français",
            "Mistral Small · European",
            "Mistral-Small-3.2-24B-Instruct-2506 (Q4_K_M)",
            "Mistral",
            "Apache 2.0",
            "Référence européenne très naturelle en français pour la rédaction et l'analyse de textes.",
            "European benchmark model with very natural prose for writing and text analysis.",
            24.0,
            24.0,
            14_333_922_848,
            17.5,
            8192,
            90,
            UseCase::GeneralChat,
            &[UseCase::GeneralChat, UseCase::DocumentSummary],
            "unsloth/Mistral-Small-3.2-24B-Instruct-2506-GGUF",
            "Mistral-Small-3.2-24B-Instruct-2506-Q4_K_M.gguf",
            "a3cc56310807ed0d145eaf9f018ccda9ae7ad8edb41ec870aa2454b0d4700b3c",
        ),
        entry(
            "devstral-small-2-24b",
            "Devstral Small 2 · Code",
            "Devstral Small 2 · Code",
            "Devstral-Small-2-24B-Instruct-2512 (Q4_K_M)",
            "Mistral",
            "Apache 2.0",
            "Spécialiste ingénierie logicielle et agents de code de Mistral AI pour les grands projets locaux.",
            "Mistral AI software engineering and coding agent specialist for large local projects.",
            24.0,
            24.0,
            14_334_446_752,
            17.5,
            8192,
            93,
            UseCase::Coding,
            &[UseCase::Coding],
            "unsloth/Devstral-Small-2-24B-Instruct-2512-GGUF",
            "Devstral-Small-2-24B-Instruct-2512-Q4_K_M.gguf",
            "d14ba9edee1bb4c4996a726deb81e49ae81800a3216f0774634238c380aee496",
        ),
        entry(
            "amazon-lar-27b",
            "Amazon LAR · Expert Code 27B",
            "Amazon LAR · Expert Code 27B",
            "amazon/LAR-27B (Q4_K_M)",
            "Amazon",
            "Apache 2.0",
            "Version grand format d'Amazon LAR pour le raisonnement formel, l'architecture et les tâches logicielles avancées.",
            "Large-scale Amazon LAR model for formal reasoning, architecture, and advanced engineering.",
            27.0,
            27.0,
            16_547_400_736,
            20.5,
            8192,
            94,
            UseCase::Coding,
            &[UseCase::Coding, UseCase::DocumentSummary],
            "prithivMLmods/amazon-LAR-27B-GGUF",
            "LAR-27B.Q4_K_M.gguf",
            "c401406174981808e0ae440a87f6a7d95ce7db0d24bf12743ba1c2b29400f0bd",
        ),
        entry(
            "gemma4-26b-a4b",
            "Gemma 4 · Rapide & précis",
            "Gemma 4 · Fast & Sharp",
            "gemma-4-26B-A4B-it (UD-Q4_K_M)",
            "Gemma",
            "Apache 2.0",
            "Architecture MoE : haute qualité d'analyse avec la réactivité d'un modèle bien plus petit.",
            "MoE architecture: high analytical quality with the responsiveness of a much smaller model.",
            26.0,
            4.0,
            16_947_541_728,
            19.5,
            8192,
            92,
            UseCase::DocumentSummary,
            &[UseCase::DocumentSummary, UseCase::GeneralChat],
            "unsloth/gemma-4-26B-A4B-it-GGUF",
            "gemma-4-26B-A4B-it-UD-Q4_K_M.gguf",
            "f2c28b3dc4776931ac6f879e11f203dec637ea0f14267a86ec8f6165f63f293f",
        ),
        entry(
            "qwen3.8-27b",
            "Qwen 3.8 · Qualité max",
            "Qwen 3.8 · Max Quality",
            "Qwen3.8-27B (UD-Q4_K_M)",
            "Qwen",
            "Apache 2.0",
            "Modèle haut de gamme pour le raisonnement approfondi, la synthèse et le code exigeant.",
            "Flagship local model for deep reasoning, synthesis, and demanding coding tasks.",
            27.0,
            27.0,
            16_564_259_744,
            20.5,
            8192,
            95,
            UseCase::DocumentSummary,
            &[
                UseCase::DocumentSummary,
                UseCase::GeneralChat,
                UseCase::Coding,
            ],
            "unsloth/Qwen3.8-27B-GGUF",
            "Qwen3.8-27B-UD-Q4_K_M.gguf",
            "1bce504dfecd84153666928a41d8a66706f0158d3a317bc5196b72819d7dc529",
        ),
        entry(
            "qwen3-coder-30b-a3b",
            "Qwen Coder · Expert rapide",
            "Qwen Coder · Fast Expert",
            "Qwen3-Coder-30B-A3B-Instruct (Q4_K_M)",
            "Qwen Coder",
            "Apache 2.0",
            "Puissant et vif (MoE 3,3B actifs) pour les grands dépôts et le débogage avancé.",
            "Powerful and nimble (3.3B active MoE) for large repositories and advanced debugging.",
            30.5,
            3.3,
            18_556_689_568,
            21.5,
            8192,
            94,
            UseCase::Coding,
            &[UseCase::Coding],
            "unsloth/Qwen3-Coder-30B-A3B-Instruct-GGUF",
            "Qwen3-Coder-30B-A3B-Instruct-Q4_K_M.gguf",
            "fadc3e5f8d42bf7e894a785b05082e47daee4df26680389817e2093056f088ad",
        ),
    ]
}

/// Finds a catalog entry by its stable identifier.
pub fn find_model_by_id<'a>(catalog: &'a [ModelEntry], id: &str) -> Option<&'a ModelEntry> {
    catalog.iter().find(|m| m.id == id)
}

/// Wraps the built-in curated catalog in a versioned manifest.
pub fn default_manifest() -> CatalogManifest {
    CatalogManifest {
        schema_version: CATALOG_SCHEMA_VERSION,
        updated_at: DEFAULT_CATALOG_UPDATED_AT.to_string(),
        models: default_catalog(),
    }
}

/// Validates schema version, IDs, URLs, sizes, and SHA-256 checksums of a catalog manifest.
pub fn validate_manifest(manifest: &CatalogManifest) -> Result<()> {
    if manifest.schema_version != CATALOG_SCHEMA_VERSION {
        return Err(LocallmyError::Other(format!(
            "Version de manifeste catalogue non supportée : {} (attendue : {CATALOG_SCHEMA_VERSION}).",
            manifest.schema_version
        )));
    }
    if manifest.models.is_empty() {
        return Err(LocallmyError::Other(
            "Le manifeste catalogue ne contient aucun modèle.".to_string(),
        ));
    }

    let mut seen_ids = HashSet::new();
    for model in &manifest.models {
        StorageManager::validate_safe_id(&model.id)?;
        if !seen_ids.insert(&model.id) {
            return Err(LocallmyError::Other(format!(
                "Identifiant de modèle dupliqué dans le catalogue : {}",
                model.id
            )));
        }
        if model.sha256.len() != 64 || !model.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(LocallmyError::Other(format!(
                "Empreinte SHA-256 invalide pour le modèle {}.",
                model.id
            )));
        }
        if !model.download_url.starts_with("https://") {
            return Err(LocallmyError::Other(format!(
                "URL de téléchargement non HTTPS refusée pour {}.",
                model.id
            )));
        }
        if model.file_size_bytes == 0 || model.min_memory_gib <= 0.0 {
            return Err(LocallmyError::Other(format!(
                "Taille ou mémoire minimale invalide pour {}.",
                model.id
            )));
        }
    }

    Ok(())
}

/// Loads the locally cached remote manifest if valid, otherwise falls back to the built-in catalog.
pub fn load_catalog_with_cache(
    storage: &StorageManager,
    manifest_url: &str,
) -> (Vec<ModelEntry>, CatalogMetadata) {
    let cache_path = storage.catalog_cache_path();
    if let Ok(raw) = fs::read_to_string(&cache_path)
        && let Ok(manifest) = serde_json::from_str::<CatalogManifest>(&raw)
        && validate_manifest(&manifest).is_ok()
    {
        let meta = CatalogMetadata {
            source: "cache".to_string(),
            updated_at: manifest.updated_at,
            model_count: manifest.models.len(),
            manifest_url: manifest_url.to_string(),
        };
        return (manifest.models, meta);
    }

    let models = default_catalog();
    let meta = CatalogMetadata {
        source: "builtin".to_string(),
        updated_at: DEFAULT_CATALOG_UPDATED_AT.to_string(),
        model_count: models.len(),
        manifest_url: manifest_url.to_string(),
    };
    (models, meta)
}

/// Fetches, validates, and caches a remote catalog JSON manifest without updating the binary.
pub async fn refresh_remote_catalog(
    client: &Client,
    storage: &StorageManager,
    manifest_url: &str,
) -> Result<(Vec<ModelEntry>, CatalogMetadata)> {
    let response = client
        .get(manifest_url)
        .timeout(Duration::from_secs(10))
        .send()
        .await?
        .error_for_status()?;

    let manifest: CatalogManifest = response.json().await?;
    validate_manifest(&manifest)?;

    storage.ensure_dirs()?;
    let serialized = serde_json::to_string_pretty(&manifest)?;
    fs::write(storage.catalog_cache_path(), serialized)?;

    let meta = CatalogMetadata {
        source: "remote".to_string(),
        updated_at: manifest.updated_at,
        model_count: manifest.models.len(),
        manifest_url: manifest_url.to_string(),
    };
    Ok((manifest.models, meta))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::Router;
    use axum::http::header;
    use axum::routing::get;
    use tempfile::TempDir;
    use tokio::net::TcpListener;

    #[test]
    fn catalog_entries_are_unique_and_verified() {
        let catalog = default_catalog();
        assert_eq!(catalog.len(), 19);

        let mistral_count = catalog.iter().filter(|m| m.family == "Mistral").count();
        let amazon_count = catalog.iter().filter(|m| m.family == "Amazon").count();
        assert_eq!(mistral_count, 5);
        assert_eq!(amazon_count, 3);

        let mut ids = HashSet::new();
        for model in &catalog {
            assert!(ids.insert(&model.id), "duplicate id {}", model.id);
            assert_eq!(model.sha256.len(), 64, "bad sha256 for {}", model.id);
            assert!(
                model.sha256.chars().all(|c| c.is_ascii_hexdigit()),
                "non-hex sha256 for {}",
                model.id
            );
            assert!(model.file_size_bytes > 100_000_000);
            assert!(model.disk_size_gib > 0.1);
            assert!(model.download_url.starts_with("https://huggingface.co/"));
            assert!(
                !model.display_name_en.is_empty(),
                "missing display_name_en for {}",
                model.id
            );
            assert!(
                !model.summary_en.is_empty(),
                "missing summary_en for {}",
                model.id
            );
        }
    }

    #[test]
    fn bundled_catalog_json_matches_builtin_manifest() {
        let raw = include_str!("../catalog.json");
        let parsed: CatalogManifest = serde_json::from_str(raw).unwrap();
        validate_manifest(&parsed).unwrap();
        let builtin = default_manifest();
        assert_eq!(parsed.models.len(), builtin.models.len());
        for (a, b) in parsed.models.iter().zip(builtin.models.iter()) {
            assert_eq!(a.id, b.id);
            assert_eq!(a.display_name_en, b.display_name_en);
            assert_eq!(a.summary_en, b.summary_en);
            assert_eq!(a.sha256, b.sha256);
            assert_eq!(a.file_size_bytes, b.file_size_bytes);
            assert_eq!(a.download_url, b.download_url);
        }
    }

    #[test]
    fn moe_model_uses_smaller_active_weight() {
        let catalog = default_catalog();
        let moe = find_model_by_id(&catalog, "qwen3-coder-30b-a3b").unwrap();
        assert!(moe.active_weight_gib() < moe.disk_size_gib * 0.2);
    }

    #[test]
    fn validates_manifest_and_rejects_bad_entries() {
        let valid = default_manifest();
        assert!(validate_manifest(&valid).is_ok());

        let mut bad_sha = valid.clone();
        bad_sha.models[0].sha256 = "not-a-sha".to_string();
        assert!(validate_manifest(&bad_sha).is_err());

        let mut bad_id = valid.clone();
        bad_id.models[0].id = "../escape".to_string();
        assert!(validate_manifest(&bad_id).is_err());

        let mut bad_url = valid.clone();
        bad_url.models[0].download_url = "http://insecure.example/model.gguf".to_string();
        assert!(validate_manifest(&bad_url).is_err());

        let mut bad_ver = valid;
        bad_ver.schema_version = 99;
        assert!(validate_manifest(&bad_ver).is_err());
    }

    #[test]
    fn loads_cached_manifest_and_falls_back_to_builtin() {
        let tmp = TempDir::new().unwrap();
        let storage = StorageManager::new(tmp.path().to_path_buf()).unwrap();

        let (models, meta) = load_catalog_with_cache(&storage, DEFAULT_CATALOG_MANIFEST_URL);
        assert_eq!(meta.source, "builtin");
        assert_eq!(models.len(), 19);

        let mut cached = default_manifest();
        cached.updated_at = "2026-12-30".to_string();
        cached.models.truncate(3);
        fs::write(
            storage.catalog_cache_path(),
            serde_json::to_string_pretty(&cached).unwrap(),
        )
        .unwrap();

        let (loaded, loaded_meta) = load_catalog_with_cache(&storage, DEFAULT_CATALOG_MANIFEST_URL);
        assert_eq!(loaded_meta.source, "cache");
        assert_eq!(loaded_meta.updated_at, "2026-12-30");
        assert_eq!(loaded.len(), 3);
    }

    #[tokio::test]
    async fn refreshes_manifest_from_remote_server() {
        let mut remote = default_manifest();
        remote.updated_at = "2027-01-01".to_string();
        remote.models.truncate(2);
        let body = serde_json::to_string(&remote).unwrap();

        let app = Router::new().route(
            "/catalog.json",
            get(move || {
                let payload = body.clone();
                async move { ([(header::CONTENT_TYPE, "application/json")], payload) }
            }),
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let tmp = TempDir::new().unwrap();
        let storage = StorageManager::new(tmp.path().to_path_buf()).unwrap();
        let url = format!("http://{addr}/catalog.json");
        let client = Client::builder().no_proxy().build().unwrap();

        let (models, meta) = refresh_remote_catalog(&client, &storage, &url)
            .await
            .unwrap();
        assert_eq!(meta.source, "remote");
        assert_eq!(meta.updated_at, "2027-01-01");
        assert_eq!(models.len(), 2);
        assert!(storage.catalog_cache_path().is_file());
    }
}
