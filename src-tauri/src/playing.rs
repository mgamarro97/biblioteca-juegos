//! Qué juegos del PC están abiertos ahora mismo, para actualizar sus horas al cerrarlos.
//!
//! Un juego está abierto si hay algún proceso cuyo ejecutable está dentro de su carpeta de
//! instalación (la de Steam o la de Epic). Así no hace falta saber el nombre de cada `.exe`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::installed::Installed;

/// Ruta en minúsculas y con `\`, para comparar sin fijarse en mayúsculas ni en el tipo de barra.
fn norm(p: &Path) -> String {
    let mut s = p.to_string_lossy().to_lowercase().replace('/', "\\");
    while s.ends_with('\\') {
        s.pop();
    }
    s
}

/// Juegos con algún proceso dentro de su carpeta.
pub fn running(folders: &[(Installed, PathBuf)], exes: &[PathBuf]) -> HashSet<Installed> {
    let exes: Vec<String> = exes.iter().map(|e| norm(e)).collect();
    folders
        .iter()
        .filter(|(_, dir)| {
            let dir = norm(dir);
            // Una carpeta vacía o la raíz de un disco lo abarcaría todo.
            dir.len() > 3
                && exes
                    .iter()
                    .any(|e| e.strip_prefix(&dir).is_some_and(|r| r.starts_with('\\')))
        })
        .map(|(g, _)| g.clone())
        .collect()
}

/// Recuerda qué estaba abierto en la vuelta anterior para saber qué se acaba de cerrar.
#[derive(Default)]
pub struct Watcher {
    open: HashSet<Installed>,
}

impl Watcher {
    /// Apunta lo que está abierto ahora y devuelve lo que estaba abierto antes y ya no.
    pub fn update(&mut self, now: HashSet<Installed>) -> Vec<Installed> {
        let closed = self.open.difference(&now).cloned().collect();
        self.open = now;
        closed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(platform: &str, id: &str) -> Installed {
        Installed {
            platform: platform.into(),
            external_id: id.into(),
        }
    }

    #[test]
    fn running_by_folder() {
        let folders = vec![
            (
                game("steam", "1145360"),
                PathBuf::from(r"D:\SteamLibrary\steamapps\common\Hades"),
            ),
            (
                game("steam", "1"),
                PathBuf::from(r"D:\SteamLibrary\steamapps\common\Hades II"),
            ),
            (game("epic", "abc"), PathBuf::from("C:/Games/Fortnite/")),
            (game("epic", "raiz"), PathBuf::from(r"C:\")),
        ];
        let exes = vec![
            PathBuf::from(r"d:\steamlibrary\steamapps\common\hades\x64\Hades.exe"),
            PathBuf::from(r"C:\Games\Fortnite\FortniteGame\Binaries\Win64\FortniteClient.exe"),
            PathBuf::from(r"C:\Windows\explorer.exe"),
        ];
        let open = running(&folders, &exes);
        assert_eq!(open.len(), 2);
        assert!(open.contains(&game("steam", "1145360")));
        assert!(open.contains(&game("epic", "abc")));
        // «Hades II» empieza igual que «Hades», pero es otra carpeta.
        assert!(!open.contains(&game("steam", "1")));
    }

    #[test]
    fn detects_closed_games() {
        let mut w = Watcher::default();
        let a = game("steam", "1");
        let b = game("epic", "b");
        assert!(w.update(HashSet::from([a.clone()])).is_empty());
        assert!(w.update(HashSet::from([a.clone(), b.clone()])).is_empty());
        assert_eq!(w.update(HashSet::from([b.clone()])), vec![a]);
        assert_eq!(w.update(HashSet::new()), vec![b]);
        assert!(w.update(HashSet::new()).is_empty());
    }
}
