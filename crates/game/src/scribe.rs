//! The scribe: a local language model (Ollama running a ~8B model from
//! sidecar/ollama) that names cultures, polities, settlements, materials and
//! inventions, and writes the chronicle's prose.
//!
//! The game starts it once civilisations exist (stopping the painter first,
//! so both don't need the GPU's memory at once), then sends it one request
//! at a time over HTTP on 127.0.0.1. Nothing leaves the machine. The
//! simulation never waits: everything already has a procedural name and
//! template text, which the scribe's answers replace as they come in. If it
//! can't start, history simply keeps its procedural names.

use crate::jobs::Job;
use crate::state::Game;
use civ::asks::Ask;
use serde::Deserialize;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Default port (not Ollama's usual 11434, so a system-wide Ollama is never disturbed).
const DEFAULT_PORT: u16 = 11435;
const DEFAULT_MODEL: &str = "qwen3:8b";
const START_TIMEOUT: Duration = Duration::from_secs(60);

/// Where the scribe is in its life.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Off,
    Starting(String),
    /// Ready; the text names the model.
    Ready(String),
    Failed(String),
}

/// One request being answered: what was asked, and the reply (field → text) or an error.
type Pending = (Ask, Job<Result<Vec<(String, String)>, String>>);

/// Handle to the scribe, kept in the game state.
pub struct Scribe {
    status: Arc<Mutex<Status>>,
    child: Arc<Mutex<Option<Child>>>,
    started: bool,
    port: u16,
    pub model: String,
    pending: Option<Pending>,
    /// Requests answered since the game started (shown in the chronicle window).
    pub answered: u64,
    /// Consecutive failures; after a few the scribe gives up for this session.
    failures: u32,
}

impl Default for Scribe {
    fn default() -> Self {
        // Rust: environment variables override the defaults; `.ok()` drops the error when they're unset.
        let port = std::env::var("GOD_SIM_LLM_PORT").ok().and_then(|s| s.parse().ok()).unwrap_or(DEFAULT_PORT);
        let model = std::env::var("GOD_SIM_LLM_MODEL").unwrap_or_else(|_| DEFAULT_MODEL.to_string());
        Scribe {
            status: Arc::new(Mutex::new(Status::Off)),
            child: Arc::new(Mutex::new(None)),
            started: false,
            port,
            model,
            pending: None,
            answered: 0,
            failures: 0,
        }
    }
}

// Shapes of Ollama's replies (only the fields we read).
#[derive(Deserialize)]
struct Tags {
    #[serde(default)]
    models: Vec<TagModel>,
}

#[derive(Deserialize)]
struct TagModel {
    name: String,
}

#[derive(Deserialize)]
struct ChatReply {
    message: Option<ChatMessage>,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Deserialize)]
struct ChatMessage {
    content: String,
}

// An HTTP client with a time limit per request.
fn agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(timeout)).http_status_as_error(false).build().new_agent()
}

/// The private Ollama folder: sidecar/ollama (see sidecar/setup_llm.sh).
fn ollama_dir() -> Option<PathBuf> {
    crate::painter::sidecar_dir().map(|d| d.join("ollama")).filter(|d| d.join("bin/ollama").is_file())
}

impl Scribe {
    pub fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }

    /// Whether a request is being answered right now.
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    /// Starts the scribe in the background, once. Stops the painter first to free GPU memory.
    pub fn ensure_started(&mut self, painter: &mut crate::painter::Painter) {
        if self.started {
            return;
        }
        self.started = true;
        painter.stop();
        *self.status.lock().unwrap() = Status::Starting("Waking the scribe".into());
        let (status, child, port, model) = (self.status.clone(), self.child.clone(), self.port, self.model.clone());
        std::thread::spawn(move || {
            let set = |s: Status| *status.lock().unwrap() = s;
            let base = format!("http://127.0.0.1:{port}");
            let quick = agent(Duration::from_secs(2));
            let up = || quick.get(&format!("{base}/api/version")).call().is_ok_and(|r| r.status() == 200);
            // An Ollama may already be listening there (an earlier game, or started by hand): use it.
            if !up() {
                let Some(dir) = ollama_dir() else {
                    return set(Status::Failed("it isn't set up yet: run sidecar/setup_llm.sh".into()));
                };
                let log = match std::fs::File::create(dir.join("scribe.log")) {
                    Ok(f) => f,
                    Err(e) => return set(Status::Failed(e.to_string())),
                };
                let log2 = log.try_clone().ok();
                // Ollama runs the model in a child process of its own. To be sure both go away with the
                // game (even if the game crashes), they run in their own process group under a tiny shell
                // watchdog: when the game's process is gone, it stops the whole group.
                let watchdog = r#""$GOD_SIM_OLLAMA" serve &
trap 'kill -TERM 0' EXIT
while kill -0 "$GOD_SIM_PARENT" 2>/dev/null; do sleep 2; done"#;
                // Rust: CommandExt adds Unix-only methods to Command, such as process_group.
                use std::os::unix::process::CommandExt;
                let spawned = Command::new("sh")
                    .arg("-c")
                    .arg(watchdog)
                    .env("GOD_SIM_OLLAMA", dir.join("bin/ollama"))
                    .env("GOD_SIM_PARENT", std::process::id().to_string())
                    .env("OLLAMA_HOST", format!("127.0.0.1:{port}"))
                    .env("OLLAMA_MODELS", dir.join("models"))
                    .env("OLLAMA_NUM_PARALLEL", "1")
                    .env("OLLAMA_MAX_LOADED_MODELS", "1")
                    // 0 = a new group whose id is the shell's own process id.
                    .process_group(0)
                    .stdin(Stdio::null())
                    .stdout(log)
                    // Rust: `map_or_else` picks Stdio::null() when the log couldn't be duplicated.
                    .stderr(log2.map_or_else(Stdio::null, Stdio::from))
                    .spawn();
                match spawned {
                    Ok(c) => *child.lock().unwrap() = Some(c),
                    Err(e) => return set(Status::Failed(format!("it couldn't be started: {e}"))),
                }
                let start = Instant::now();
                while !up() {
                    if start.elapsed() > START_TIMEOUT {
                        return set(Status::Failed("it took too long to start; see sidecar/ollama/scribe.log".into()));
                    }
                    std::thread::sleep(Duration::from_millis(300));
                }
            }
            // Is the model there?
            let tags: Option<Tags> = quick.get(&format!("{base}/api/tags")).call().ok().and_then(|mut r| r.body_mut().read_json().ok());
            // Rust: a model named "qwen3:8b" may be listed as "qwen3:8b" or with a ":latest"-style suffix; compare the start.
            let have = tags.is_some_and(|t| t.models.iter().any(|m| m.name == model || m.name.starts_with(&format!("{model}:"))));
            if !have {
                return set(Status::Failed(format!("the model {model} isn't downloaded: run sidecar/setup_llm.sh")));
            }
            set(Status::Ready(model));
        });
    }

    /// Sends the next request, and applies a finished answer. Call every frame.
    pub fn step(game: &mut Game) {
        let game = &mut *game;
        // Rust: let-else chains: nothing to do without a world, life and a civilisation.
        let (Some(world), Some(life), Some(civ)) = (game.world.as_ref(), game.life.as_ref(), game.civ.as_mut()) else { return };
        let scribe = &mut game.scribe;
        if !scribe.started {
            // Wake it once there are asks; and only once the painter is no longer needed.
            if !civ.asks.is_empty() && !game.designer.open {
                scribe.ensure_started(&mut game.painter);
            }
            return;
        }
        // A finished answer?
        if let Some((ask, job)) = &scribe.pending
            && let Some(result) = job.poll() {
                let ask = *ask;
                scribe.pending = None;
                match result {
                    Ok(fields) => {
                        civ.answer(ask, &fields);
                        scribe.answered += 1;
                        scribe.failures = 0;
                    }
                    Err(e) => {
                        bevy::log::warn!("scribe: {e}");
                        scribe.failures += 1;
                        if scribe.failures >= 5 {
                            *scribe.status.lock().unwrap() = Status::Failed(format!("it stopped answering ({e})"));
                        }
                    }
                }
            }
        if scribe.pending.is_some() || !matches!(scribe.status(), Status::Ready(_)) {
            return;
        }
        let Some(ask) = civ.next_ask() else { return };
        let Some(prompt) = civ.prompt(ask, world, life) else { return };
        let url = format!("http://127.0.0.1:{}/api/chat", scribe.port);
        let model = scribe.model.clone();
        // The reply must be a JSON object with exactly these string fields.
        let mut props = serde_json::Map::new();
        for (k, what) in &prompt.fields {
            props.insert(k.to_string(), serde_json::json!({ "type": "string", "description": what }));
        }
        let required: Vec<&str> = prompt.fields.iter().map(|f| f.0).collect();
        let body = serde_json::json!({
            "model": model,
            "stream": false,
            // Answer directly, without the model's step-by-step "thinking" (much faster).
            "think": false,
            "keep_alive": "30m",
            "options": { "temperature": 0.85, "num_predict": 220 },
            "format": { "type": "object", "properties": props, "required": required },
            "messages": [
                { "role": "system", "content": prompt.system },
                { "role": "user", "content": prompt.user },
            ],
        });
        let names: Vec<String> = prompt.fields.iter().map(|f| f.0.to_string()).collect();
        let job = Job::spawn(move |_| {
            // The first request also loads the model onto the GPU, which can take a minute.
            let mut resp = agent(Duration::from_secs(180)).post(&url).send_json(&body).map_err(|e| e.to_string())?;
            let reply: ChatReply = resp.body_mut().read_json().map_err(|e| e.to_string())?;
            if let Some(e) = reply.error {
                return Err(e);
            }
            let content = reply.message.ok_or("empty reply")?.content;
            let v: serde_json::Value = serde_json::from_str(&content).map_err(|e| format!("not JSON: {e}"))?;
            // Rust: filter_map keeps the fields that came back as strings.
            Ok(names.iter().filter_map(|k| v.get(k).and_then(|x| x.as_str()).map(|s| (k.clone(), s.to_string()))).collect())
        });
        scribe.pending = Some((ask, job));
    }
}

impl Scribe {
    /// Asks Ollama to unload the model from the GPU now (the painter needs the memory).
    /// It loads again by itself with the next request.
    pub fn unload(&self) {
        if !matches!(self.status(), Status::Ready(_)) {
            return;
        }
        let url = format!("http://127.0.0.1:{}/api/generate", self.port);
        let body = serde_json::json!({ "model": self.model, "keep_alive": 0 });
        // Rust: a detached thread, so the UI doesn't wait for the reply.
        std::thread::spawn(move || {
            let _ = agent(Duration::from_secs(10)).post(&url).send_json(&body);
        });
    }
}

impl Drop for Scribe {
    fn drop(&mut self) {
        // Rust: only the Ollama we started ourselves is stopped; one that was already running is left alone.
        if let Ok(mut guard) = self.child.lock()
            && let Some(mut c) = guard.take() {
                // A polite stop to the whole group (watchdog, Ollama and its model runner), so the runner doesn't linger.
                let _ = Command::new("kill").arg("-TERM").arg(format!("-{}", c.id())).status();
                let _ = c.wait();
            }
    }
}
