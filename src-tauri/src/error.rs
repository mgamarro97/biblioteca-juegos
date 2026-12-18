use serde::{Serialize, Serializer};

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("Error de base de datos: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("Error de red: {}", with_causes(.0))]
    Http(#[from] reqwest::Error),
    #[error("Respuesta inesperada: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Steam(String),
    #[error("{0}")]
    Invalid(String),
    /// Fallo pasajero de un servicio externo (caído, saturado…): no cierra la sesión guardada.
    #[error("{0}")]
    Service(String),
}

// Tauri envía los errores al frontend serializados: basta con el mensaje.
impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

/// reqwest solo dice «error sending request»: el motivo real (DNS, TLS, tiempo agotado…)
/// está en la cadena de causas, y sin él no hay forma de saber qué ha fallado.
pub fn with_causes(e: &(dyn std::error::Error + 'static)) -> String {
    let mut out = e.to_string();
    let mut cause = e.source();
    while let Some(c) = cause {
        let msg = c.to_string();
        if !out.contains(&msg) {
            out.push_str(": ");
            out.push_str(&msg);
        }
        cause = c.source();
    }
    out
}

pub type AppResult<T> = Result<T, AppError>;
