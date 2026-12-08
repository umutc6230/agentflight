use thiserror::Error;

#[derive(Debug, Error)]
pub enum AgentFlightError {
    #[error("Veritabani hatasi: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("Dosya sistemi hatasi: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON hatasi: {0}")]
    Json(#[from] serde_json::Error),

    #[error("Kayit bulunamadi: {0}")]
    NotFound(String),

    #[error("Guvenli geri alma engellendi: {0}")]
    RollbackConflict(String),

    #[error("Gecersiz parametre: {0}")]
    InvalidInput(String),
}

pub type Result<T> = std::result::Result<T, AgentFlightError>;
