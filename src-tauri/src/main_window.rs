//! La ventana principal cuando no se usa: al cerrarla con la X se esconde y, a los 5 minutos, se
//! descarga entera (ella y WebView2, que son casi toda la memoria de la app). Los avisos y la
//! sincronización siguen, porque no dependen de ella. Al volver se crea otra igual, en el mismo sitio.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewWindow,
    WebviewWindowBuilder,
};

use crate::error::{AppError, AppResult};

const LABEL: &str = "main";
/// Tiempo escondida antes de descargarla: si vuelves antes, está tal como la dejaste.
const UNLOAD_AFTER: Duration = Duration::from_secs(5 * 60);
/// Si la interfaz tiene algo a medias no contesta, y se le vuelve a preguntar.
const ASK_AGAIN: Duration = Duration::from_secs(60);
/// Lo que dura el recorte al cambiar de pantalla.
const TRIM_FOR: Duration = Duration::from_secs(3);
/// Pregunta a la interfaz; si no tiene nada a medias, responde con el comando `unload_window`.
const ASK: &str = "unload-ask";

#[derive(Debug, Clone, Copy, PartialEq)]
struct Place {
    position: PhysicalPosition<i32>,
    size: PhysicalSize<u32>,
    maximized: bool,
}

#[derive(Default)]
pub struct MainWindow {
    /// Sube cada vez que se esconde o se muestra: la espera de una vez anterior deja de valer.
    turn: AtomicU64,
    /// Mostrar y descargar, de uno en uno. Nunca se coge en el hilo principal: quien lo tiene
    /// necesita ese hilo para mover la ventana.
    lock: Mutex<()>,
    place: Mutex<Option<Place>>,
    /// Si ya se ha pedido a WebView2 que gaste menos.
    low: AtomicBool,
}

fn unload_after() -> Duration {
    // Para probarlo sin esperar 5 minutos.
    #[cfg(debug_assertions)]
    if let Some(s) = std::env::var("MEDIA_TRACKER_UNLOAD_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
    {
        return Duration::from_secs(s);
    }
    UNLOAD_AFTER
}

/// Muestra la ventana, o la crea si estaba descargada. En otro hilo: crear una ventana desde un
/// clic en la bandeja bloquea la app en Windows.
pub fn show(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let state = app.state::<MainWindow>();
        let _one = state.lock.lock().unwrap_or_else(|e| e.into_inner());
        state.turn.fetch_add(1, Ordering::SeqCst);
        let window = match app.get_webview_window(LABEL) {
            Some(w) => w,
            None => match create(&app) {
                Ok(w) => w,
                Err(e) => return eprintln!("No se pudo volver a abrir la ventana: {e}"),
            },
        };
        let _ = window.unminimize();
        let _ = window.show();
        save_memory(&window, false);
        let _ = window.set_focus();
    });
}

fn create(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let state = app.state::<MainWindow>();
    state.low.store(false, Ordering::SeqCst);
    let mut config = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == LABEL)
        .cloned()
        .ok_or(tauri::Error::WindowNotFound)?;
    // Se enseña cuando ya está en su sitio.
    config.visible = false;
    let window = WebviewWindowBuilder::from_config(app, &config)?.build()?;
    let place = *state.place.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(p) = place {
        let monitors: Vec<_> = window
            .available_monitors()?
            .iter()
            .map(|m| (*m.position(), *m.size()))
            .collect();
        if on_screen(&p, &monitors) {
            let _ = window.set_position(p.position);
            if !p.maximized {
                let _ = window.set_size(p.size);
            }
        }
        if p.maximized {
            let _ = window.maximize();
        }
    }
    Ok(window)
}

/// Que la barra de título quede en alguna pantalla: la de antes puede estar ya desconectada.
fn on_screen(p: &Place, monitors: &[(PhysicalPosition<i32>, PhysicalSize<u32>)]) -> bool {
    let x = i64::from(p.position.x) + i64::from(p.size.width) / 2;
    let y = i64::from(p.position.y) + 10;
    monitors.iter().any(|(at, size)| {
        let (left, top) = (i64::from(at.x), i64::from(at.y));
        (left..left + i64::from(size.width)).contains(&x)
            && (top..top + i64::from(size.height)).contains(&y)
    })
}

/// La esconde y, si pasan 5 minutos sin volver, pide a la interfaz permiso para descargarla.
pub fn hide(app: &AppHandle) {
    let Some(window) = app.get_webview_window(LABEL) else {
        return;
    };
    let _ = window.hide();
    save_memory(&window, true);
    let turn = app
        .state::<MainWindow>()
        .turn
        .fetch_add(1, Ordering::SeqCst)
        + 1;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(unload_after()).await;
        while app.state::<MainWindow>().turn.load(Ordering::SeqCst) == turn
            && app.get_webview_window(LABEL).is_some()
        {
            let _ = app.emit_to(LABEL, ASK, ());
            tokio::time::sleep(ASK_AGAIN).await;
        }
    });
}

/// La interfaz no tiene nada a medias. Si mientras tanto la has vuelto a abrir, no se toca.
#[tauri::command(async)]
pub fn unload_window(app: AppHandle) -> AppResult<()> {
    let state = app.state::<MainWindow>();
    let _one = state.lock.lock().unwrap_or_else(|e| e.into_inner());
    let Some(window) = app.get_webview_window(LABEL) else {
        return Ok(());
    };
    let fail = |e: tauri::Error| AppError::Invalid(format!("No se pudo descargar la ventana: {e}"));
    if window.is_visible().map_err(fail)? {
        return Ok(());
    }
    *state.place.lock().unwrap_or_else(|e| e.into_inner()) = Some(Place {
        position: window.outer_position().map_err(fail)?,
        size: window.inner_size().map_err(fail)?,
        maximized: window.is_maximized().map_err(fail)?,
    });
    window.destroy().map_err(fail)?;
    // Hasta que no desaparece del todo no se puede crear otra con el mismo nombre.
    for _ in 0..100 {
        if app.get_webview_window(LABEL).is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

/// Al minimizarla gasta menos; al restaurarla, vuelve a lo normal.
pub fn on_resized_or_focused(app: &AppHandle) {
    let Some(window) = app.get_webview_window(LABEL) else {
        return;
    };
    let hidden = !window.is_visible().unwrap_or(true);
    save_memory(&window, hidden || window.is_minimized().unwrap_or(false));
}

/// Al cambiar de pantalla, con la app delante: un recorte corto para soltar las portadas de la que
/// se deja, que si no se acumulan. Luego se vuelve a lo normal, salvo que entretanto se haya
/// minimizado o escondido.
#[tauri::command]
pub async fn trim_memory(app: AppHandle) {
    let state = app.state::<MainWindow>();
    let Some(window) = app.get_webview_window(LABEL) else {
        return;
    };
    if state.low.load(Ordering::SeqCst) {
        return;
    }
    set_level(&window, true);
    tokio::time::sleep(TRIM_FOR).await;
    if !state.low.load(Ordering::SeqCst) {
        set_level(&window, false);
    }
}

/// Gasta menos mientras no se ve. Solo se pide al cambiar, no con cada aviso de la ventana.
fn save_memory(window: &WebviewWindow, low: bool) {
    let state = window.state::<MainWindow>();
    if state.low.swap(low, Ordering::SeqCst) != low {
        set_level(window, low);
    }
}

/// Pide a WebView2 que suelte lo que guarda por si acaso (sobre todo portadas). La página sigue
/// funcionando igual. Las versiones viejas de WebView2 no lo tienen: entonces no pasa nada.
#[cfg(windows)]
fn set_level(window: &WebviewWindow, low: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
        ICoreWebView2_19,
    };
    use windows_core::Interface;
    let level = if low {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
    } else {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
    };
    let _ = window.with_webview(move |webview| unsafe {
        if let Ok(core) = webview.controller().CoreWebView2()
            && let Ok(core) = core.cast::<ICoreWebView2_19>()
        {
            let _ = core.SetMemoryUsageTargetLevel(level);
        }
    });
}

#[cfg(not(windows))]
fn set_level(_: &WebviewWindow, _: bool) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(x: i32, y: i32) -> Place {
        Place {
            position: PhysicalPosition::new(x, y),
            size: PhysicalSize::new(1280, 800),
            maximized: false,
        }
    }

    #[test]
    fn returns_only_to_a_connected_screen() {
        let main = (PhysicalPosition::new(0, 0), PhysicalSize::new(1920, 1080));
        let left = (
            PhysicalPosition::new(-1920, 0),
            PhysicalSize::new(1920, 1080),
        );
        assert!(on_screen(&place(100, 50), &[main]));
        // Pegada al borde: Windows le da una posición algo negativa.
        assert!(on_screen(&place(-8, -8), &[main]));
        assert!(on_screen(&place(-1500, 50), &[main, left]));
        // La segunda pantalla ya no está, o se cerró minimizada (Windows la deja en -32000).
        assert!(!on_screen(&place(-1500, 50), &[main]));
        assert!(!on_screen(&place(-32000, -32000), &[main, left]));
    }
}
