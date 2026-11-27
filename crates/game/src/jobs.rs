//! Minimal background jobs on OS threads, polled from the UI each frame.
//! (World generation is CPU-bound and internally parallel via rayon.)

// Rust: Arc = atomically reference-counted pointer, so several threads can share ownership. Mutex = a lock that only lets one thread at a time access the data inside.
use std::sync::{Arc, Mutex};

// Rust: a generic struct: Job<World> holds a World result, Job<String> would hold a String, and so on.
pub struct Job<T> {
    // Shared between the worker thread and the UI: latest (stage, fraction) and the finished result.
    // Shared between the worker thread and the UI: latest (stage, fraction) and the finished result.
    progress: Arc<Mutex<(String, f32)>>,
    result: Arc<Mutex<Option<T>>>,
}

// Rust: trait bounds — T must be Send (safe to move to another thread) and 'static (contain no short-lived borrows). The compiler enforces these, which is how Rust prevents data races.
impl<T: Send + 'static> Job<T> {
    /// Runs `work` on a new thread. `work` receives a progress reporter.
    // Rust: FnOnce = a closure that may only be called once (it can consume what it captured). `+ Send + 'static` makes it safe to run on a new thread.
    pub fn spawn(work: impl FnOnce(&mut dyn FnMut(&str, f32)) -> T + Send + 'static) -> Self {
        let progress = Arc::new(Mutex::new((String::from("Starting"), 0.0)));
        let result = Arc::new(Mutex::new(None));
        // Clones of the shared handles for the worker thread.
        // Clones of the shared handles for the worker thread.
        // Rust: cloning an Arc copies the pointer and bumps the reference count; the data itself isn't copied.
        let (p, r) = (progress.clone(), result.clone());
        // Rust: `move ||` is a zero-argument closure that takes ownership of p, r and work, moving them to the new thread.
        std::thread::spawn(move || {
            // The progress callback just overwrites the shared value.
            // The progress callback just overwrites the shared value.
            let mut report = |stage: &str, frac: f32| {
                // Rust: lock() waits for the mutex and returns a guard; `*guard = ...` writes the data, and the lock is released when the guard goes out of scope at the end of the statement. unwrap() panics only if another thread crashed while holding the lock.
                *p.lock().unwrap() = (stage.to_string(), frac);
            };
            let out = work(&mut report);
            // Publish the result for poll() to pick up.
            // Publish the result for poll() to pick up.
            *r.lock().unwrap() = Some(out);
        });
        Job { progress, result }
    }

    // Rust: clone() the data out so the lock can be released immediately.
    pub fn progress(&self) -> (String, f32) {
        self.progress.lock().unwrap().clone()
    }

    /// Takes the result if the job has finished.
    pub fn poll(&self) -> Option<T> {
        // Rust: Option::take() moves the value out and leaves None behind, so the result is handed over exactly once.
        self.result.lock().unwrap().take()
    }
}
