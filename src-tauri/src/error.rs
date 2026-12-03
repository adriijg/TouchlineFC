use serde::Serialize;

/// Error unificado de la aplicación.
/// Al implementar `Serialize`, Tauri puede devolver `Result<T, AppError>` directamente al frontend React.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("Error de base de datos: {0}")]
    Db(#[from] rusqlite::Error),

    #[error("Error de E/S: {0}")]
    Io(#[from] std::io::Error),

    #[error("Error leyendo CSV: {0}")]
    Csv(#[from] csv::Error),

    #[error("No hay ninguna partida abierta actualmente")]
    NoCareerOpen,

    #[error("{0}")]
    Message(String),
}

impl Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}
