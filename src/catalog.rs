//! Curated catalog of open-source LLMs suitable for consumer local execution.

/// High-level user intent rather than raw technical model names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UseCase {
    GeneralChat,
    Coding,
    DocumentSummary,
}

/// Curated entry describing an open-source model variant ready for local use.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelEntry {
    pub id: &'static str,
    pub display_name: &'static str,
    pub summary: &'static str,
    /// Approximate download / on-disk footprint in GiB (quantized GGUF).
    pub disk_size_gib: f64,
    /// Minimum effective memory (VRAM or usable RAM) required in GiB.
    pub min_memory_gib: f64,
    /// Relative quality score on a 1..=100 scale for ranking compatible models.
    pub quality_score: u8,
    pub primary_use_case: UseCase,
}

/// Returns the starter curated catalog of popular open-weight models.
///
/// Later milestones will load and refresh this catalog dynamically from a
/// versioned JSON manifest.
pub fn default_catalog() -> Vec<ModelEntry> {
    vec![
        ModelEntry {
            id: "gemma-4-4b-q4",
            display_name: "Gemma 4 (4B · Léger)",
            summary: "Très réactif, idéal pour tester l'IA locale sur un PC portable standard.",
            disk_size_gib: 2.8,
            min_memory_gib: 4.0,
            quality_score: 68,
            primary_use_case: UseCase::GeneralChat,
        },
        ModelEntry {
            id: "qwen-3-8b-q4",
            display_name: "Qwen 3 (8B · Polyvalent)",
            summary: "Excellent équilibre vitesse / qualité, à l'aise en français et en rédaction.",
            disk_size_gib: 5.0,
            min_memory_gib: 7.0,
            quality_score: 79,
            primary_use_case: UseCase::GeneralChat,
        },
        ModelEntry {
            id: "qwen-3-coder-14b-q4",
            display_name: "Qwen 3 Coder (14B · Code)",
            summary: "Spécialisé pour la programmation, la revue de code et le débogage hors-ligne.",
            disk_size_gib: 9.0,
            min_memory_gib: 12.0,
            quality_score: 86,
            primary_use_case: UseCase::Coding,
        },
        ModelEntry {
            id: "qwen-3.8-27b-q4",
            display_name: "Qwen 3.8 (27B · Haute qualité)",
            summary: "Niveau avancé en raisonnement et analyse pour machines bien dotées en mémoire.",
            disk_size_gib: 17.0,
            min_memory_gib: 22.0,
            quality_score: 94,
            primary_use_case: UseCase::DocumentSummary,
        },
    ]
}
