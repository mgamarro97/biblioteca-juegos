//! Ventana de inicio de sesión para tiendas sin código que copiar (EA, Ubisoft, GOG y Battle.net).
//!
//! La app abre la página de la tienda en una ventana propia; el usuario inicia sesión ahí y, al
//! volver a la página final, la app recoge lo que necesita de la dirección. Esas páginas no tienen
//! acceso a los comandos de la app: los permisos (`capabilities`) son solo de la ventana principal.

use std::time::Duration;

use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

use crate::error::{AppError, AppResult};

/// Dirección inventada a la que el JavaScript de la página manda los datos. Nunca llega a abrirse:
/// `.invalid` no existe y además la navegación se corta antes.
pub const CAPTURE: &str = "https://media-tracker.invalid/captura";

/// Cuánto se espera a que el usuario termine de iniciar sesión.
const WAIT: Duration = Duration::from_secs(15 * 60);
/// Lo mismo con la ventana oculta, donde no hay que escribir nada.
const WAIT_SILENT: Duration = Duration::from_secs(60);

/// Decide si una dirección es la que se espera.
pub type UrlCheck = fn(&Url) -> bool;

pub struct Login<'a> {
    pub label: &'a str,
    pub title: &'a str,
    pub url: String,
    /// Al terminar de cargar una página que empiece así, se ejecuta el JavaScript.
    pub scripts: Vec<(String, String)>,
    /// Decide si una dirección ya trae lo que se busca.
    pub done: fn(&Url) -> bool,
    /// Dirección que indica que ya se ha iniciado sesión: se corta esa navegación y se ejecuta
    /// `ready_js` en la página que sigue abierta (para sitios cuya página final no existe).
    pub ready: Option<(UrlCheck, String)>,
    /// Ventana oculta: para volver a leer algo con la sesión que ya está abierta.
    pub silent: bool,
}

enum Msg {
    Done(String),
    Ready,
    Closed,
}

pub fn is_capture(u: &Url) -> bool {
    u.as_str().starts_with(CAPTURE)
}

/// Abre la ventana y espera a la dirección final. Devuelve la ventana (para leer sus cookies y
/// cerrarla) y la dirección.
pub async fn open(app: &AppHandle, login: Login<'_>) -> AppResult<(WebviewWindow, String)> {
    use tauri::Manager;
    if let Some(old) = app.get_webview_window(login.label) {
        let _ = old.destroy();
    }
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Msg>();
    let url: Url = login
        .url
        .parse()
        .map_err(|_| AppError::Invalid("Dirección de inicio de sesión no válida".into()))?;
    let done = login.done;
    let (ready, ready_js) = match login.ready {
        Some((f, js)) => (Some(f), js),
        None => (None, String::new()),
    };
    let silent = login.silent;
    let nav_tx = tx.clone();
    let scripts = login.scripts;
    let window = WebviewWindowBuilder::new(app, login.label, WebviewUrl::External(url))
        .title(login.title)
        .inner_size(500.0, 760.0)
        .center()
        .visible(!silent)
        .skip_taskbar(silent)
        .on_navigation(move |u| {
            if done(u) {
                let _ = nav_tx.send(Msg::Done(u.to_string()));
                return false;
            }
            if ready.is_some_and(|f| f(u)) {
                let _ = nav_tx.send(Msg::Ready);
                return false;
            }
            true
        })
        .on_page_load(move |w, p| {
            if p.event() != PageLoadEvent::Finished {
                return;
            }
            let here = p.url().as_str();
            for (prefix, js) in &scripts {
                if here.starts_with(prefix.as_str()) {
                    let _ = w.eval(js.as_str());
                }
            }
        })
        .build()
        .map_err(|e| AppError::Invalid(format!("No se pudo abrir la ventana: {e}")))?;
    let close_tx = tx.clone();
    window.on_window_event(move |e| {
        if matches!(e, WindowEvent::Destroyed) {
            let _ = close_tx.send(Msg::Closed);
        }
    });
    let deadline = tokio::time::Instant::now() + if silent { WAIT_SILENT } else { WAIT };
    loop {
        match tokio::time::timeout_at(deadline, rx.recv()).await {
            Ok(Some(Msg::Done(u))) => return Ok((window, u)),
            Ok(Some(Msg::Ready)) => {
                // Fuera del aviso de navegación: ahí no se puede tocar la ventana.
                let _ = window.eval(ready_js.as_str());
            }
            Ok(_) => {
                return Err(AppError::Invalid(
                    "Has cerrado la ventana antes de terminar de iniciar sesión".into(),
                ));
            }
            Err(_) => {
                let _ = window.destroy();
                if silent {
                    return Err(AppError::Service(
                        "La página tardó demasiado en contestar. Prueba más tarde".into(),
                    ));
                }
                return Err(AppError::Invalid(
                    "Se acabó el tiempo para iniciar sesión: vuelve a intentarlo".into(),
                ));
            }
        }
    }
}

/// Cookies de una dirección como «nombre=valor; …». Hay que llamarla fuera del hilo principal
/// (en WebView2 se bloquea si no).
pub fn cookies(window: &WebviewWindow, url: &str) -> AppResult<String> {
    let url: Url = url
        .parse()
        .map_err(|_| AppError::Invalid("Dirección no válida".into()))?;
    let list = window
        .cookies_for_url(url)
        .map_err(|e| AppError::Invalid(format!("No se pudieron leer las cookies: {e}")))?;
    Ok(list
        .iter()
        .map(|c| format!("{}={}", c.name(), c.value()))
        .collect::<Vec<_>>()
        .join("; "))
}

/// Borra las cookies de un dominio y sus subdominios, para que «Desconectar» cierre la sesión de
/// verdad y se pueda entrar luego con otra cuenta. Fuera del hilo principal, como `cookies`.
pub fn forget_cookies(app: &AppHandle, domain: &str) -> AppResult<()> {
    use tauri::Manager;
    let Some(main) = app.get_webview_window("main") else {
        return Ok(());
    };
    let fail = |e: tauri::Error| AppError::Invalid(format!("No se pudo cerrar la sesión: {e}"));
    for c in main.cookies().map_err(fail)? {
        if c.domain().is_some_and(|d| in_domain(d, domain)) {
            main.delete_cookie(c).map_err(fail)?;
        }
    }
    Ok(())
}

fn in_domain(cookie: &str, domain: &str) -> bool {
    let c = cookie.trim_start_matches('.');
    c == domain
        || c.strip_suffix(domain)
            .is_some_and(|rest| rest.ends_with('.'))
}

#[cfg(test)]
mod tests {
    use super::in_domain;

    #[test]
    fn matches_only_that_domain() {
        assert!(in_domain(".battle.net", "battle.net"));
        assert!(in_domain("account.battle.net", "battle.net"));
        assert!(!in_domain("otrobattle.net", "battle.net"));
        assert!(!in_domain("gog.com", "battle.net"));
    }
}
