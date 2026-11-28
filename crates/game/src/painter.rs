//! The painter sidecar: a local Python process (sidecar/painter.py) that turns
//! sketches into field-guide portraits with Stable Diffusion 1.5 + ControlNet.
//!
//! The game starts it the first time Your People opens, waits for it to load
//! its models, then sends it requests over HTTP on 127.0.0.1. Nothing leaves
//! the machine. If it can't start (not set up, no models), the designer falls
//! back to using the sketch itself as the portrait.

use crate::jobs::Job;
use base64::Engine;
// Rust: serde's derive macros generate the code that turns these structs into JSON and back.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Port the painter listens on (override with GOD_SIM_PAINTER_PORT).
const DEFAULT_PORT: u16 = 7861;
/// How long loading the models may take before we give up.
const START_TIMEOUT: Duration = Duration::from_secs(240);

/// Where the painter is in its life.
// Rust: Clone lets the UI take a copy of the status out of the Mutex and release the lock immediately.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// Not started yet.
    Off,
    /// Starting up or loading models; the text says which step.
    Loading(String),
    /// Ready; the text names the device (e.g. the GPU).
    Ready(String),
    /// Couldn't start; the text says why.
    Failed(String),
}

/// A request for portraits.
#[derive(Clone, Serialize)]
pub struct Request {
    /// The sketch as a base64-encoded PNG.
    pub sketch: String,
    pub description: String,
    /// How closely to follow the lines (ControlNet strength), 0.3–1.5.
    pub follow: f32,
    pub seed: u32,
    pub count: u32,
    pub steps: u32,
}

// Rust: Deserialize-only structs mirroring the JSON the painter sends back; unknown fields are ignored.
#[derive(Deserialize)]
struct Health {
    state: String,
    message: String,
    device: String,
}

#[derive(Deserialize)]
struct Generated {
    #[serde(default)]
    images: Vec<String>,
    #[serde(default)]
    error: Option<String>,
}

/// Handle to the sidecar, kept in the game state.
pub struct Painter {
    status: Arc<Mutex<Status>>,
    /// The process, if we started it ourselves (shared with the start-up thread).
    child: Arc<Mutex<Option<Child>>>,
    started: bool,
    port: u16,
}

impl Default for Painter {
    fn default() -> Self {
        // Rust: `.ok()` turns the Result of env::var into an Option, and `.and_then(|s| s.parse().ok())` parses it if present.
        let port = std::env::var("GOD_SIM_PAINTER_PORT").ok().and_then(|s| s.parse().ok()).unwrap_or(DEFAULT_PORT);
        Painter { status: Arc::new(Mutex::new(Status::Off)), child: Arc::new(Mutex::new(None)), started: false, port }
    }
}

// An HTTP client with a time limit on each request.
fn agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        // Hand us error responses (500 with a JSON message) instead of turning them into Err.
        .http_status_as_error(false)
        .build()
        .new_agent()
}

impl Painter {
    pub fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }


    /// Stops the painter if we started it, to free the GPU (the scribe needs it).
    /// It can be started again later.
    pub fn stop(&mut self) {
        if let Ok(mut guard) = self.child.lock()
            && let Some(mut c) = guard.take() {
                let _ = agent(Duration::from_secs(1)).post(&format!("http://127.0.0.1:{}/shutdown", self.port)).send_empty();
                let _ = c.kill();
                let _ = c.wait();
            }
        self.started = false;
        *self.status.lock().unwrap() = Status::Off;
    }

    /// Starts the sidecar in the background, once. Safe to call every frame.
    pub fn ensure_started(&mut self) {
        if self.started {
            return;
        }
        self.started = true;
        *self.status.lock().unwrap() = Status::Loading("Starting the painter".into());
        let (status, child, port) = (self.status.clone(), self.child.clone(), self.port);
        // Rust: the thread owns clones of the Arcs; both sides see the same Status and Child.
        std::thread::spawn(move || {
            let set = |s: Status| *status.lock().unwrap() = s;
            let health_url = format!("http://127.0.0.1:{port}/health");
            let quick = agent(Duration::from_secs(2));
            // Rust: a closure returning Option<Health>: None if nothing answers or the reply isn't valid JSON.
            let health = || -> Option<Health> { quick.get(&health_url).call().ok()?.body_mut().read_json().ok() };
            // A painter may already be running (from an earlier session, or started by hand): use it.
            if health().is_none() {
                match spawn_sidecar(port) {
                    Ok(c) => *child.lock().unwrap() = Some(c),
                    Err(e) => return set(Status::Failed(e)),
                }
            }
            let start = Instant::now();
            loop {
                if let Some(h) = health() {
                    match h.state.as_str() {
                        "ready" => return set(Status::Ready(h.device)),
                        "error" => return set(Status::Failed(h.message)),
                        _ => set(Status::Loading(h.message)),
                    }
                }
                // Rust: `if let Some(c) = guard.as_mut()` borrows the Child inside the locked Option; try_wait checks for exit without blocking.
                if let Some(c) = child.lock().unwrap().as_mut()
                    && let Ok(Some(code)) = c.try_wait() {
                        return set(Status::Failed(format!("it stopped unexpectedly ({code}); see sidecar/painter.log")));
                    }
                if start.elapsed() > START_TIMEOUT {
                    return set(Status::Failed("it took too long to start".into()));
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        });
    }

    /// Asks for portraits in the background. The job's result is the PNG
    /// bytes of each image, or an error message.
    pub fn generate(&self, req: Request) -> Job<Result<Vec<Vec<u8>>, String>> {
        let url = format!("http://127.0.0.1:{}/generate", self.port);
        Job::spawn(move |progress| {
            progress("Painting", 0.0);
            // Four portraits take ~15 s on a laptop GPU; allow plenty for slower machines.
            let mut resp = agent(Duration::from_secs(600)).post(&url).send_json(&req).map_err(|e| e.to_string())?;
            // Up to 64 MB of JSON (four PNGs as base64 are ~3 MB).
            let out: Generated = resp.body_mut().with_config().limit(64 << 20).read_json().map_err(|e| e.to_string())?;
            if let Some(e) = out.error {
                return Err(e);
            }
            // Rust: collect() into Result<Vec<_>, _> stops at the first decoding error and returns it.
            out.images
                .iter()
                .map(|b| base64::engine::general_purpose::STANDARD.decode(b).map_err(|e| e.to_string()))
                .collect()
        })
    }
}

// Rust: Drop runs when the Painter is destroyed (when the game closes), like a destructor.
impl Drop for Painter {
    fn drop(&mut self) {
        // Rust: `if let Ok(mut guard) = self.child.lock()` avoids panicking in a destructor if the lock is poisoned.
        if let Ok(mut guard) = self.child.lock()
            && let Some(mut c) = guard.take() {
                // Ask nicely first, then make sure. (The painter also exits by itself
                // when it notices the game is gone, in case we crash before this runs.)
                let _ = agent(Duration::from_secs(1)).post(&format!("http://127.0.0.1:{}/shutdown", self.port)).send_empty();
                let _ = c.kill();
                let _ = c.wait();
            }
    }
}

/// The sidecar folder: $GOD_SIM_SIDECAR, else a `sidecar` folder beside or
/// above the executable (target/release/god-simulator → the project), else
/// the source tree this was built from.
pub fn sidecar_dir() -> Option<PathBuf> {
    let ok = |p: &Path| p.join("painter.py").is_file();
    if let Ok(d) = std::env::var("GOD_SIM_SIDECAR") {
        return Some(PathBuf::from(d)).filter(|p| ok(p));
    }
    if let Ok(exe) = std::env::current_exe() {
        // Rust: ancestors() walks up the path: the file, its folder, that folder's parent, ...
        for a in exe.ancestors().skip(1) {
            let d = a.join("sidecar");
            if ok(&d) {
                return Some(d);
            }
        }
    }
    // Rust: env! reads an environment variable at compile time; Cargo sets CARGO_MANIFEST_DIR to this crate's folder.
    let built = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../sidecar");
    Some(built).filter(|p| ok(p))
}

// Launches sidecar/painter.py with the sidecar's own Python environment.
fn spawn_sidecar(port: u16) -> Result<Child, String> {
    let dir = sidecar_dir().ok_or("it isn't installed (no sidecar folder found)")?;
    let python = dir.join(".venv/bin/python");
    if !python.is_file() {
        return Err("it isn't set up yet: run sidecar/setup.sh".into());
    }
    // Its output goes to a log file, for when something goes wrong.
    let log = std::fs::File::create(dir.join("painter.log")).map_err(|e| e.to_string())?;
    let log2 = log.try_clone().map_err(|e| e.to_string())?;
    Command::new(python)
        .arg(dir.join("painter.py"))
        .args(["--port", &port.to_string(), "--parent-pid", &std::process::id().to_string()])
        .current_dir(&dir)
        .stdin(Stdio::null())
        .stdout(log)
        .stderr(log2)
        .spawn()
        .map_err(|e| format!("it couldn't be started: {e}"))
}

/// Base64 for a request.
pub fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}
