//! Ritmo de peticiones a un servicio: como mucho `max_open` a la vez y una cada `gap`.
//! Así «Actualizar» con muchas fichas seleccionadas no supera los límites de IGDB o TMDB.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use tokio::sync::{Semaphore, SemaphorePermit};
use tokio::time::Instant;

pub struct Throttle {
    open: Semaphore,
    next: Mutex<Option<Instant>>,
    gap: Duration,
    sent: AtomicUsize,
}

impl Throttle {
    pub fn new(per_second: u32, max_open: usize) -> Self {
        Self {
            open: Semaphore::new(max_open),
            next: Mutex::new(None),
            gap: Duration::from_secs(1) / per_second.max(1),
            sent: AtomicUsize::new(0),
        }
    }

    /// Espera turno. El permiso se suelta al terminar la petición (cuenta como abierta hasta entonces).
    pub async fn wait(&self) -> SemaphorePermit<'_> {
        let permit = self
            .open
            .acquire()
            .await
            .expect("el semáforo nunca se cierra");
        let at = {
            let mut next = self.next.lock().unwrap_or_else(|e| e.into_inner());
            let now = Instant::now();
            let at = next.map_or(now, |n| n.max(now));
            *next = Some(at + self.gap);
            at
        };
        tokio::time::sleep_until(at).await;
        self.sent.fetch_add(1, Ordering::Relaxed);
        permit
    }

    /// Peticiones hechas desde que se abrió la app.
    pub fn sent(&self) -> usize {
        self.sent.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::Throttle;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;
    use tokio::time::Instant;

    #[tokio::test(start_paused = true)]
    async fn spaces_requests_and_caps_open_ones() {
        let t = Arc::new(Throttle::new(4, 2));
        let open = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let start = Instant::now();
        let mut starts = Vec::new();
        let tasks: Vec<_> = (0..8)
            .map(|_| {
                let (t, open, peak) = (t.clone(), open.clone(), peak.clone());
                tokio::spawn(async move {
                    let _p = t.wait().await;
                    let began = Instant::now();
                    let now = open.fetch_add(1, Ordering::SeqCst) + 1;
                    peak.fetch_max(now, Ordering::SeqCst);
                    // Una petición lenta: ocupa su hueco más de lo que tarda en llegar la siguiente.
                    tokio::time::sleep(Duration::from_millis(600)).await;
                    open.fetch_sub(1, Ordering::SeqCst);
                    began
                })
            })
            .collect();
        for task in tasks {
            starts.push(task.await.unwrap() - start);
        }
        starts.sort();
        assert_eq!(peak.load(Ordering::SeqCst), 2);
        // Nunca dos peticiones con menos de 250 ms entre ellas (4 por segundo).
        for w in starts.windows(2) {
            assert!(w[1] - w[0] >= Duration::from_millis(250), "{starts:?}");
        }
    }
}
