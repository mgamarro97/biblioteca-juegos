//! Los `#[tauri::command]` y lo que comparten, por áreas. Todo se reexporta en la raíz del
//! crate, así `generate_handler!` y los demás módulos los siguen nombrando igual.

mod ai_setup;
mod app;
mod chat;
mod copilot;
mod library;
mod metadata;
mod notifications;
mod refresh;
mod settings;
mod stores;
mod wishlist;

pub(crate) use ai_setup::*;
pub(crate) use app::*;
pub(crate) use chat::*;
pub(crate) use copilot::*;
pub(crate) use library::*;
pub(crate) use metadata::*;
pub(crate) use notifications::*;
pub(crate) use refresh::*;
pub(crate) use settings::*;
pub(crate) use stores::*;
pub(crate) use wishlist::*;
