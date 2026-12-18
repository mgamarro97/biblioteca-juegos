//! Inteligencia artificial: ajustes de Ollama y Gemini y qué motor se usa.

use crate::*;

pub(crate) fn recommend_prefs(db: &Db) -> AppResult<assistant::RecommendPrefs> {
    Ok(assistant::RecommendPrefs::from_saved(
        db.get_setting(KEY_RECO_LANGUAGE)?,
    ))
}

/// Guarda el idioma en el que quiere ver o jugar lo que se le recomienda.
#[tauri::command(async)]
pub(crate) fn save_recommend_settings(
    state: State<'_, AppState>,
    language: String,
) -> AppResult<()> {
    let language = language.trim();
    if language.is_empty() {
        return Err(AppError::Invalid("Elige un idioma".into()));
    }
    state
        .db
        .set_setting(KEY_RECO_LANGUAGE, &language.to_lowercase())?;
    Ok(())
}

pub(crate) fn ollama_config(db: &Db) -> AppResult<(String, String)> {
    let url = db
        .get_setting(KEY_OLLAMA_URL)?
        .unwrap_or_else(|| ollama::DEFAULT_URL.into());
    let model = db
        .get_setting(KEY_OLLAMA_MODEL)?
        .unwrap_or_else(|| ollama::DEFAULT_MODEL.into());
    Ok((url, model))
}

/// Estado de Ollama: si responde, qué modelos tiene y si está el elegido.
#[tauri::command]
pub(crate) async fn ollama_status(state: State<'_, AppState>) -> AppResult<ollama::Status> {
    let (url, model) = ollama_config(&state.db)?;
    Ok(ollama::status(&state.http, &url, &model).await)
}

/// Guarda la dirección de Ollama y el modelo. Vacíos vuelven a los valores por defecto.
#[tauri::command]
pub(crate) async fn save_ollama_settings(
    state: State<'_, AppState>,
    url: String,
    model: String,
) -> AppResult<ollama::Status> {
    for (key, value) in [
        (KEY_OLLAMA_URL, url.trim()),
        (KEY_OLLAMA_MODEL, model.trim()),
    ] {
        if value.is_empty() {
            state.db.delete_setting(key)?;
        } else {
            state.db.set_setting(key, value)?;
        }
    }
    ollama_status(state).await
}

/// Descarga en Ollama el modelo elegido.
#[tauri::command]
pub(crate) async fn pull_ollama_model(state: State<'_, AppState>) -> AppResult<ollama::Status> {
    let (url, model) = ollama_config(&state.db)?;
    ollama::pull(&state.http, &url, &model).await?;
    Ok(ollama::status(&state.http, &url, &model).await)
}

/// Guarda la clave de búsqueda web de Ollama tras probarla. Vacía la borra.
#[tauri::command]
pub(crate) async fn save_ollama_search_key(
    state: State<'_, AppState>,
    key: String,
) -> AppResult<()> {
    let key = key.trim();
    if key.is_empty() {
        return state.db.delete_setting(KEY_OLLAMA_SEARCH);
    }
    ollama::web_search(&state.http, key, "Akira película").await?;
    state.db.set_setting(KEY_OLLAMA_SEARCH, key)
}

pub(crate) fn ai_provider(db: &Db) -> AppResult<String> {
    Ok(match db.get_setting(KEY_AI_PROVIDER)?.as_deref() {
        Some(ai::GOOGLE) => ai::GOOGLE.into(),
        _ => ai::OLLAMA.into(),
    })
}

/// El modelo elegido en Ajustes: Ollama en local o Google Gemini.
pub(crate) fn engine(db: &Db) -> AppResult<ai::Engine> {
    if ai_provider(db)? == ai::GOOGLE {
        let key = db.get_setting(KEY_GEMINI_KEY)?.ok_or_else(|| {
            AppError::Invalid("Pega tu clave de Google Gemini en Ajustes → Modelo de IA".into())
        })?;
        let model = db
            .get_setting(KEY_GEMINI_MODEL)?
            .unwrap_or_else(|| gemini::DEFAULT_MODEL.into());
        return Ok(ai::Engine::Gemini { key, model });
    }
    let (url, model) = ollama_config(db)?;
    Ok(ai::Engine::Ollama {
        url,
        model,
        search_key: db.get_setting(KEY_OLLAMA_SEARCH)?,
    })
}

/// Si el modelo elegido puede buscar en la web.
pub(crate) fn search_available(db: &Db) -> AppResult<bool> {
    Ok(match ai_provider(db)?.as_str() {
        ai::GOOGLE => db.get_setting(KEY_GEMINI_KEY)?.is_some(),
        _ => db.get_setting(KEY_OLLAMA_SEARCH)?.is_some(),
    })
}

/// Elige el proveedor del modelo: "ollama" o "google".
#[tauri::command(async)]
pub(crate) fn set_ai_provider(state: State<'_, AppState>, provider: String) -> AppResult<()> {
    match provider.as_str() {
        ai::OLLAMA | ai::GOOGLE => state.db.set_setting(KEY_AI_PROVIDER, &provider),
        _ => Err(AppError::Invalid("Proveedor desconocido".into())),
    }
}

/// Guarda la clave de Gemini (vacía = mantener la anterior) y el modelo. La clave se prueba
/// pidiendo la lista de modelos, que se devuelve para el selector.
#[tauri::command]
pub(crate) async fn save_gemini_settings(
    state: State<'_, AppState>,
    key: Option<String>,
    model: Option<String>,
) -> AppResult<Vec<gemini::Model>> {
    let key = match key.map(|k| k.trim().to_owned()).filter(|k| !k.is_empty()) {
        Some(k) => k,
        None => state.db.get_setting(KEY_GEMINI_KEY)?.ok_or_else(|| {
            AppError::Invalid(format!(
                "Falta la clave de Gemini. Créala gratis en {}",
                gemini::KEY_URL
            ))
        })?,
    };
    let models = gemini::list_models(&state.http, &key).await?;
    state.db.set_setting(KEY_GEMINI_KEY, &key)?;
    if let Some(m) = model.map(|m| m.trim().to_owned()).filter(|m| !m.is_empty()) {
        state.db.set_setting(KEY_GEMINI_MODEL, &m)?;
    } else if state.db.get_setting(KEY_GEMINI_MODEL)?.is_none() {
        // Sin elegir: el primero de la lista, que es el Flash-Lite más nuevo.
        if let Some(first) = models.first() {
            state.db.set_setting(KEY_GEMINI_MODEL, &first.id)?;
        }
    }
    Ok(models)
}

/// Uso de Gemini hoy, contado por la app, y los límites que Google ha indicado.
#[tauri::command(async)]
pub(crate) fn gemini_usage(state: State<'_, AppState>) -> AppResult<db::GeminiUsage> {
    let model = state
        .db
        .get_setting(KEY_GEMINI_MODEL)?
        .unwrap_or_else(|| gemini::DEFAULT_MODEL.into());
    state.db.gemini_usage(&model, db::now())
}

/// Modelos de Gemini disponibles con la clave guardada.
#[tauri::command]
pub(crate) async fn list_gemini_models(
    state: State<'_, AppState>,
) -> AppResult<Vec<gemini::Model>> {
    let key = state
        .db
        .get_setting(KEY_GEMINI_KEY)?
        .ok_or_else(|| AppError::Invalid("Guarda primero tu clave de Gemini".into()))?;
    gemini::list_models(&state.http, &key).await
}
