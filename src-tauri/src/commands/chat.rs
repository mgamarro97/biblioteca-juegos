//! Chats de recomendaciones («¿Cuál me pillo?» y el de la Biblioteca) con su historial.

use crate::*;

/// Mensajes que se mandan al modelo: los últimos, para no gastar de más (el cupo de Gemini
/// cuenta tokens) ni pasarse del contexto de un modelo local. En pantalla se ve todo.
pub(crate) const CHAT_CONTEXT_MESSAGES: usize = 20;

pub(crate) fn chat_context(history: &[ollama::ChatMessage]) -> &[ollama::ChatMessage] {
    let mut from = history.len().saturating_sub(CHAT_CONTEXT_MESSAGES);
    // Gemini quiere que la conversación empiece por el usuario.
    while from < history.len() && history[from].role != "user" {
        from += 1;
    }
    &history[from..]
}

pub(crate) fn chat_mode(mode: Option<String>) -> String {
    match mode.as_deref() {
        Some("deseados") => "deseados".into(),
        _ => "backlog".into(),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ChatReply {
    pub(crate) chat_id: i64,
    pub(crate) reply: String,
}

/// Una vuelta del chat: guarda la pregunta, pide la respuesta y la guarda también. Se guarda aquí y
/// no en la ventana para que la respuesta no se pierda si se cambia de pestaña mientras piensa.
#[tauri::command]
pub(crate) async fn backlog_chat(
    state: State<'_, AppState>,
    mode: Option<String>,
    chat_id: Option<i64>,
    content: String,
) -> AppResult<ChatReply> {
    let mode = chat_mode(mode);
    let question = ollama::ChatMessage {
        role: "user".into(),
        content: content.trim().to_owned(),
    };
    let chat_id = state
        .db
        .append_chat_message(&mode, chat_id, &question, db::now())?;
    let history = state.db.chat_messages(chat_id)?;
    let engine = engine(&state.db)?;
    let games = state.db.list_games()?;
    // "deseados": ayuda a elegir qué comprar; si no, qué jugar del backlog.
    let system = if mode == "deseados" {
        let today = igdb::date_from_unix(db::now());
        ollama::wishlist_prompt(&games, &state.db.list_wishlist()?, &today)
    } else {
        ollama::system_prompt(&games, &recommend_prefs(&state.db)?)
    };
    let reply = engine
        .chat(&state.http, &system, chat_context(&history))
        .await?;
    let answer = ollama::ChatMessage {
        role: "assistant".into(),
        content: reply.clone(),
    };
    state
        .db
        .append_chat_message(&mode, Some(chat_id), &answer, db::now())?;
    Ok(ChatReply { chat_id, reply })
}

/// Conversación de un chat: la indicada (y pasa a ser la de en curso) o, sin indicar, la de en curso.
#[tauri::command(async)]
pub(crate) fn chat_load(
    state: State<'_, AppState>,
    mode: Option<String>,
    chat_id: Option<i64>,
) -> AppResult<db::ChatThread> {
    let mode = chat_mode(mode);
    if let Some(id) = chat_id {
        state.db.set_current_chat(&mode, Some(id))?;
    }
    let id = state.db.current_chat(&mode)?;
    let messages = match id {
        Some(id) => state.db.chat_messages(id)?,
        None => Vec::new(),
    };
    Ok(db::ChatThread { id, messages })
}

#[tauri::command(async)]
pub(crate) fn chat_list(
    state: State<'_, AppState>,
    mode: Option<String>,
) -> AppResult<Vec<db::ChatSummary>> {
    state.db.list_chats(&chat_mode(mode))
}

/// «Empezar de cero»: la conversación actual se queda entre las anteriores.
#[tauri::command(async)]
pub(crate) fn chat_new(state: State<'_, AppState>, mode: Option<String>) -> AppResult<()> {
    state.db.set_current_chat(&chat_mode(mode), None)
}

#[tauri::command(async)]
pub(crate) fn chat_delete(
    state: State<'_, AppState>,
    mode: Option<String>,
    chat_id: i64,
) -> AppResult<()> {
    let mode = chat_mode(mode);
    if state.db.current_chat(&mode)? == Some(chat_id) {
        state.db.set_current_chat(&mode, None)?;
    }
    state.db.delete_chat(chat_id)
}

/// Pasa a la base la conversación que guardaban versiones anteriores solo en la ventana.
#[tauri::command(async)]
pub(crate) fn chat_import(
    state: State<'_, AppState>,
    mode: Option<String>,
    messages: Vec<ollama::ChatMessage>,
) -> AppResult<db::ChatThread> {
    let mode = chat_mode(mode);
    if state.db.current_chat(&mode)?.is_none() {
        let now = db::now();
        let mut id = None;
        for m in messages.iter().filter(|m| !m.content.trim().is_empty()) {
            id = Some(state.db.append_chat_message(&mode, id, m, now)?);
        }
    }
    chat_load(state, Some(mode), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_context_keeps_last_messages_starting_with_user() {
        let msgs: Vec<ollama::ChatMessage> = (0..25)
            .map(|i| ollama::ChatMessage {
                role: if i % 2 == 0 { "user" } else { "assistant" }.into(),
                content: i.to_string(),
            })
            .collect();
        let ctx = chat_context(&msgs);
        // 25 - 20 = 5, que es del modelo: empieza en el 6, del usuario.
        assert_eq!(ctx.len(), 19);
        assert_eq!(ctx[0].content, "6");
        assert_eq!(chat_context(&msgs[..3]).len(), 3);
    }
}
