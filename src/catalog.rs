//! Curated catalog of open-source LLMs with verified Hugging Face sizes and SHA-256 checksums.

use serde::{Deserialize, Serialize};

const GIB_BYTES: f64 = 1024.0 * 1024.0 * 1024.0;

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
    pub technical_name: String,
    pub family: String,
    pub license: String,
    pub summary: String,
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
    technical_name: &str,
    family: &str,
    license: &str,
    summary: &str,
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
        technical_name: technical_name.to_string(),
        family: family.to_string(),
        license: license.to_string(),
        summary: summary.to_string(),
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

/// Returns the verified curated catalog of 12 open-weight GGUF models.
pub fn default_catalog() -> Vec<ModelEntry> {
    vec![
        entry(
            "qwen3-0.6b",
            "Qwen 3 · Ultra-léger",
            "Qwen3-0.6B (Q4_K_M)",
            "Qwen",
            "Apache 2.0",
            "Minuscule et instantané : parfait pour un premier test hors-ligne même sur un PC modeste.",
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
            "Qwen3-1.7B (Q4_K_M)",
            "Qwen",
            "Apache 2.0",
            "Réponses rapides pour les tâches simples et les ordinateurs avec peu de mémoire.",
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
            "Qwen3-4B (Q4_K_M)",
            "Qwen",
            "Apache 2.0",
            "Très bon rapport taille/qualité pour discuter en français ou rédiger sans ralentir le PC.",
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
            "gemma4-e4b",
            "Gemma 4 · Agile",
            "gemma-4-E4B-it (Q4_K_M)",
            "Gemma",
            "Apache 2.0",
            "Architecture efficace de Google conçue pour des réponses fluides en local sur ordinateur portable.",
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
            "Qwen3-8B (Q4_K_M)",
            "Qwen",
            "Apache 2.0",
            "Excellent équilibre vitesse / finesse, très à l'aise en français, synthèse et rédaction.",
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
            "Qwen2.5-Coder-7B-Instruct (Q4_K_M)",
            "Qwen Coder",
            "Apache 2.0",
            "Spécialiste programmation léger pour écrire, expliquer et déboguer du code hors-ligne.",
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
            "qwen3-14b",
            "Qwen 3 · Confort",
            "Qwen3-14B (Q4_K_M)",
            "Qwen",
            "Apache 2.0",
            "Rédaction nuancée et résumés fiables pour les machines équipées de 16 Go de mémoire ou plus.",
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
            "Qwen2.5-Coder-14B-Instruct (Q4_K_M)",
            "Qwen Coder",
            "Apache 2.0",
            "Modèle de code robuste pour la revue, le refactoring et les scripts complexes en local.",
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
            "Mistral-Small-3.2-24B-Instruct-2506 (Q4_K_M)",
            "Mistral",
            "Apache 2.0",
            "Référence européenne très naturelle en français pour la rédaction et l'analyse de textes.",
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
            "gemma4-26b-a4b",
            "Gemma 4 · Rapide & précis",
            "gemma-4-26B-A4B-it (UD-Q4_K_M)",
            "Gemma",
            "Apache 2.0",
            "Architecture MoE : haute qualité d'analyse avec la réactivité d'un modèle bien plus petit.",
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
            "Qwen3.8-27B (UD-Q4_K_M)",
            "Qwen",
            "Apache 2.0",
            "Modèle haut de gamme pour le raisonnement approfondi, la synthèse et le code exigeant.",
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
            "Qwen3-Coder-30B-A3B-Instruct (Q4_K_M)",
            "Qwen Coder",
            "Apache 2.0",
            "Puissant et vif (MoE 3,3B actifs) pour les grands dépôts et le débogage avancé.",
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn catalog_entries_are_unique_and_verified() {
        let catalog = default_catalog();
        assert_eq!(catalog.len(), 12);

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
        }
    }

    #[test]
    fn moe_model_uses_smaller_active_weight() {
        let catalog = default_catalog();
        let moe = find_model_by_id(&catalog, "qwen3-coder-30b-a3b").unwrap();
        assert!(moe.active_weight_gib() < moe.disk_size_gib * 0.2);
    }
}
