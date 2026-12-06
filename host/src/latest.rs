//! At most one running job and one replacement. The worker exits as soon
//! as the queue drains, leaving no parked thread for an idle tray.
use std::sync::{Arc, Mutex};
#[derive(Default)]
struct Slot<T> {
    running: bool,
    next: Option<T>,
}
pub struct Latest<T>(Arc<Mutex<Slot<T>>>);
impl<T: Send + 'static> Latest<T> {
    pub fn new() -> Self {
        Self(Arc::new(Mutex::new(Slot {
            running: false,
            next: None,
        })))
    }
    pub fn submit(&self, job: T, run: impl Fn(T) + Send + 'static) -> std::io::Result<()> {
        let mut slot = self.0.lock().unwrap();
        slot.next = Some(job);
        if slot.running {
            return Ok(());
        }
        let shared = self.0.clone();
        std::thread::Builder::new().spawn(move || {
            loop {
                let next = {
                    let mut slot = shared.lock().unwrap();
                    let Some(job) = slot.next.take() else {
                        slot.running = false;
                        break;
                    };
                    job
                };
                run(next);
            }
        })?;
        slot.running = true;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drops_superseded_jobs() {
        let jobs = Latest::new();
        let (tx, rx) = std::sync::mpsc::channel();
        let (release, start) = std::sync::mpsc::channel();
        jobs.submit(0, move |n| {
            tx.send(n).unwrap();
            if n == 0 {
                start.recv().unwrap()
            }
        })
        .unwrap();
        assert_eq!(rx.recv().unwrap(), 0);
        for n in 1..=10 {
            jobs.submit(n, |_| unreachable!()).unwrap();
        }
        release.send(()).unwrap();
        assert_eq!(rx.recv().unwrap(), 10);
    }
}
