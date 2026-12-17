use serde::{Serialize, Serializer};

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("Error de base de datos: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("Error de red: {0}")]
    Http(#[from] reqwest::Error),
    #[error("Respuesta inesperada: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Steam(String),
    #[error("{0}")]
    Invalid(String),
}

// Tauri envía los errores al frontend serializados: basta con el mensaje.
impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

pub type AppResult<T> = Result<T, AppError>;
