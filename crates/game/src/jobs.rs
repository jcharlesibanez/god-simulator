//! Minimal background jobs on OS threads, polled from the UI each frame.
//! (World generation is CPU-bound and internally parallel via rayon.)

use std::sync::{Arc, Mutex};

pub struct Job<T> {
    progress: Arc<Mutex<(String, f32)>>,
    result: Arc<Mutex<Option<T>>>,
}

impl<T: Send + 'static> Job<T> {
    /// Runs `work` on a new thread. `work` receives a progress reporter.
    pub fn spawn(work: impl FnOnce(&mut dyn FnMut(&str, f32)) -> T + Send + 'static) -> Self {
        let progress = Arc::new(Mutex::new((String::from("Starting"), 0.0)));
        let result = Arc::new(Mutex::new(None));
        let (p, r) = (progress.clone(), result.clone());
        std::thread::spawn(move || {
            let mut report = |stage: &str, frac: f32| {
                *p.lock().unwrap() = (stage.to_string(), frac);
            };
            let out = work(&mut report);
            *r.lock().unwrap() = Some(out);
        });
        Job { progress, result }
    }

    pub fn progress(&self) -> (String, f32) {
        self.progress.lock().unwrap().clone()
    }

    /// Takes the result if the job has finished.
    pub fn poll(&self) -> Option<T> {
        self.result.lock().unwrap().take()
    }
}
