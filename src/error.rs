//! Shared error types for `locallmy`.

use thiserror::Error;

/// Unified error type returned across `locallmy` modules.
#[derive(Debug, Error)]
pub enum LocallmyError {
    #[error("Erreur d'entrée/sortie : {0}")]
    Io(#[from] std::io::Error),

    #[error("Erreur réseau : {0}")]
    Http(#[from] reqwest::Error),

    #[error("Erreur JSON : {0}")]
    Json(#[from] serde_json::Error),

    #[error("Identifiant de modèle invalide : {0}")]
    InvalidModelId(String),

    #[error("Modèle introuvable dans le catalogue : {0}")]
    ModelNotFound(String),

    #[error(
        "Espace disque insuffisant ({free_gib:.1} GiB libres, {required_gib:.1} GiB requis avec la marge de sécurité)."
    )]
    InsufficientDisk { free_gib: f64, required_gib: f64 },

    #[error(
        "Vérification d'intégrité SHA-256 échouée (attendu : {expected}, obtenu : {actual}). Le fichier a été supprimé par sécurité."
    )]
    ChecksumMismatch { expected: String, actual: String },

    #[error("Opération annulée par l'utilisateur.")]
    Cancelled,

    #[error("Moteur local introuvable : {0}")]
    RuntimeNotFound(String),

    #[error("Impossible de démarrer le moteur local : {0}")]
    RuntimeStartFailed(String),

    #[error("Erreur d'extraction d'archive : {0}")]
    Archive(String),

    #[error("{0}")]
    Other(String),
}

/// Convenience result alias using [`LocallmyError`].
pub type Result<T> = std::result::Result<T, LocallmyError>;
