//! Búsqueda de portadas para juegos que no vienen de una tienda (los importados del Excel).
//!
//! Se usa el buscador público de la tienda de Steam: si hay un juego con el mismo
//! título normalizado, se toma su imagen de cabecera. Los juegos que solo existen
//! en consola se quedan sin portada por ahora.

use serde::Deserialize;

use crate::error::AppResult;
use crate::import_excel::normalize_title;
use crate::steam;

#[derive(Deserialize)]
struct SearchResponse {
    #[serde(default)]
    items: Vec<SearchItem>,
}

#[derive(Deserialize)]
struct SearchItem {
    id: u64,
    name: String,
}

pub fn pick_cover(title: &str, body: &str) -> Option<String> {
    let r: SearchResponse = serde_json::from_str(body).ok()?;
    let key = normalize_title(title);
    r.items
        .iter()
        .find(|i| normalize_title(&i.name) == key)
        .map(|i| steam::cover_url(i.id))
}

pub async fn find_cover(client: &reqwest::Client, title: &str) -> AppResult<Option<String>> {
    let body = client
        .get("https://store.steampowered.com/api/storesearch/")
        .query(&[("term", title), ("l", "spanish"), ("cc", "ES")])
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    Ok(pick_cover(title, &body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_title_only() {
        let body = r#"{"total":2,"items":[{"type":"app","name":"Hades II","id":1145350},{"type":"app","name":"Hades","id":1145360}]}"#;
        assert_eq!(
            pick_cover("Hades 2", body).unwrap(),
            steam::cover_url(1145350)
        );
        assert_eq!(
            pick_cover("Hades", body).unwrap(),
            steam::cover_url(1145360)
        );
        assert_eq!(pick_cover("Hades 3", body), None);
        assert_eq!(pick_cover("x", "no json"), None);
    }
}
