//! Fuente fija para el Excel: un fichero local (también dentro de Google Drive para escritorio)
//! o un enlace de Google Drive. La app lo vuelve a importar al abrirse si ha cambiado.

use std::io::Cursor;
use std::time::Duration;

use crate::error::{AppError, AppResult};
use crate::import_excel;
use crate::xlsx::{self, Sheet};

#[derive(Debug, PartialEq)]
pub enum Source {
    Local(String),
    /// URL de descarga directa del .xlsx.
    Remote(String),
}

/// Saca el id de un enlace de Google Drive o de Google Sheets.
fn drive_id(link: &str) -> Option<String> {
    let after = |marker: &str| {
        link.find(marker).map(|i| {
            link[i + marker.len()..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .collect::<String>()
        })
    };
    after("/d/").or_else(|| after("id=")).filter(|id| id.len() >= 10)
}

/// Interpreta lo que pega el usuario: una ruta o un enlace compartido de Drive.
pub fn parse(source: &str) -> AppResult<Source> {
    let s = source.trim().trim_matches('"');
    if s.is_empty() {
        return Err(AppError::Invalid("Falta la ruta o el enlace del Excel".into()));
    }
    if !s.starts_with("http://") && !s.starts_with("https://") {
        return Ok(Source::Local(s.to_owned()));
    }
    let google = s.contains("drive.google.com") || s.contains("docs.google.com") || s.contains("drive.usercontent.google.com");
    if !google {
        return Ok(Source::Remote(s.to_owned()));
    }
    let id = drive_id(s).ok_or_else(|| AppError::Invalid("No reconozco ese enlace de Google Drive".into()))?;
    Ok(Source::Remote(if s.contains("/spreadsheets/") {
        // Hoja de cálculo de Google: se exporta como .xlsx (conserva los colores de relleno).
        format!("https://docs.google.com/spreadsheets/d/{id}/export?format=xlsx")
    } else {
        format!("https://drive.usercontent.google.com/download?id={id}&export=download&confirm=t")
    }))
}

/// Descarga o lee el fichero.
pub async fn fetch(http: &reqwest::Client, source: &Source) -> AppResult<Vec<u8>> {
    let bytes = match source {
        Source::Local(path) => std::fs::read(path).map_err(|e| AppError::Invalid(format!("No puedo abrir {path}: {e}")))?,
        Source::Remote(url) => {
            let resp = http.get(url).timeout(Duration::from_secs(60)).send().await?;
            if !resp.status().is_success() {
                return Err(AppError::Invalid(format!(
                    "Google Drive respondió {}. Comprueba que el enlace sigue compartido.",
                    resp.status()
                )));
            }
            resp.bytes().await?.to_vec()
        }
    };
    // Un .xlsx es un zip: empieza por "PK". Si Drive devuelve una página es que pide iniciar sesión.
    if !bytes.starts_with(b"PK") {
        return Err(AppError::Invalid(
            "Lo descargado no es un Excel. En Drive, comparte el fichero como «Cualquier persona con el enlace» \
             (lector), o usa la ruta de Google Drive para escritorio."
                .into(),
        ));
    }
    Ok(bytes)
}

pub fn read_sheets(bytes: &[u8]) -> AppResult<Vec<Sheet>> {
    let sheets = xlsx::read_workbook(Cursor::new(bytes), import_excel::wants_sheet)?;
    if sheets.is_empty() {
        return Err(AppError::Invalid("El Excel no tiene hojas con un año como nombre".into()));
    }
    Ok(sheets)
}

/// Huella del contenido (FNV-1a de 64 bits) para saber si el fichero ha cambiado.
pub fn fingerprint(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}-{}", bytes.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drive_links() {
        assert_eq!(
            parse("https://drive.google.com/file/d/1AbCdEfGhIjKlMnOp_q-r/view?usp=sharing").unwrap(),
            Source::Remote("https://drive.usercontent.google.com/download?id=1AbCdEfGhIjKlMnOp_q-r&export=download&confirm=t".into())
        );
        assert_eq!(
            parse("https://drive.google.com/open?id=1AbCdEfGhIjKlMnOp").unwrap(),
            Source::Remote("https://drive.usercontent.google.com/download?id=1AbCdEfGhIjKlMnOp&export=download&confirm=t".into())
        );
        assert_eq!(
            parse("https://docs.google.com/spreadsheets/d/1XyZ0123456789abc/edit#gid=0").unwrap(),
            Source::Remote("https://docs.google.com/spreadsheets/d/1XyZ0123456789abc/export?format=xlsx".into())
        );
        assert!(parse("https://drive.google.com/drive/my-drive").is_err());
    }

    #[test]
    fn local_paths() {
        assert_eq!(parse(r#""G:\Mi unidad\CSIS.xlsx""#).unwrap(), Source::Local(r"G:\Mi unidad\CSIS.xlsx".into()));
        assert!(parse("  ").is_err());
    }

    #[test]
    fn fingerprint_changes() {
        assert_eq!(fingerprint(b"PK1"), fingerprint(b"PK1"));
        assert_ne!(fingerprint(b"PK1"), fingerprint(b"PK2"));
    }

    #[tokio::test]
    async fn rejects_html() {
        let dir = std::env::temp_dir().join("excel_source_test.html");
        std::fs::write(&dir, "<html>login</html>").unwrap();
        let err = fetch(&reqwest::Client::new(), &Source::Local(dir.to_string_lossy().into())).await.unwrap_err();
        assert!(err.to_string().contains("no es un Excel"));
    }

    /// EXCEL=/ruta/al/fichero.xlsx cargo test -- --ignored real_source
    #[tokio::test]
    #[ignore]
    async fn real_source() {
        let path = std::env::var("EXCEL").unwrap();
        let bytes = fetch(&reqwest::Client::new(), &parse(&path).unwrap()).await.unwrap();
        let sheets = read_sheets(&bytes).unwrap();
        println!("{} hojas, huella {}", sheets.len(), fingerprint(&bytes));
        assert!(!sheets.is_empty());
    }
}
