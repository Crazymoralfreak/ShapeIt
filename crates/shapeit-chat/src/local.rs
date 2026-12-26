//! The local model (plan Д-29): llama.cpp's `llama-server` with a small
//! open model, shipped as the "Local AI" component next to the program.
//! It runs as a separate process on 127.0.0.1, started when the chat first
//! needs it and stopped after a while without use; it speaks the same
//! OpenAI-compatible API as any other address, and never the network.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::{ChatError, Endpoint};

/// The folder of the component, next to the program.
pub const FOLDER: &str = "local-ai";

/// After this long without a message the model's process stops, giving
/// back its memory (MY-82 rule 24).
pub const IDLE: Duration = Duration::from_secs(10 * 60);

/// How long loading the model may take.
const LOADING: Duration = Duration::from_secs(180);

/// The files of the component.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalFiles {
    pub server: PathBuf,
    pub model: PathBuf,
}

/// The component next to the running program, or in the folder
/// `SHAPEIT_LOCAL_AI` names. `None` if it is not installed.
pub fn locate(exe: &Path) -> Option<LocalFiles> {
    let dir = std::env::var_os("SHAPEIT_LOCAL_AI")
        .map(PathBuf::from)
        .or_else(|| exe.parent().map(|d| d.join(FOLDER)))?;
    files_in(&dir)
}

/// The server and the first model (`*.gguf`, by name) in `dir`.
pub fn files_in(dir: &Path) -> Option<LocalFiles> {
    let server = dir.join(if cfg!(windows) {
        "llama-server.exe"
    } else {
        "llama-server"
    });
    if !server.is_file() {
        return None;
    }
    let mut models: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("gguf"))
        })
        .collect();
    models.sort();
    Some(LocalFiles {
        server,
        model: models.into_iter().next()?,
    })
}

/// How the model's process is started; a trait so tests need no model.
pub trait Launcher: Send + Sync {
    /// Starts the server on `port` of 127.0.0.1, answering only requests
    /// that carry `key`.
    fn launch(&self, files: &LocalFiles, port: u16, key: &str) -> std::io::Result<Child>;
    /// Whether the server on `port` has loaded its model.
    fn ready(&self, port: u16) -> bool;
}

/// The real `llama-server`.
pub struct LlamaServer;

impl Launcher for LlamaServer {
    fn launch(&self, files: &LocalFiles, port: u16, key: &str) -> std::io::Result<Child> {
        let mut command = Command::new(&files.server);
        // In the environment, not the arguments, where other users of the
        // computer could read it.
        command.env("LLAMA_API_KEY", key);
        command
            .arg("--model")
            .arg(&files.model)
            .args(["--host", "127.0.0.1", "--port", &port.to_string()])
            // Tool calls need the model's own chat template.
            .arg("--jinja")
            .args(["--ctx-size", "8192"])
            // Layers go to the graphics card when the build has Vulkan or
            // Metal; a CPU build ignores this.
            .args(["--n-gpu-layers", "99"])
            .arg("--no-webui")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        command.spawn()
    }

    fn ready(&self, port: u16) -> bool {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(2)))
            .http_status_as_error(false)
            .build()
            .into();
        agent
            .get(&format!("http://127.0.0.1:{port}/health"))
            .call()
            .is_ok_and(|r| r.status() == 200)
    }
}

struct State {
    child: Option<Child>,
    port: u16,
    /// The key of the running process: other programs on the computer
    /// cannot use the model.
    key: String,
    /// Turns under way.
    in_use: usize,
    last_used: Instant,
    /// The idle watcher of the running process.
    watching: bool,
}

/// The local model: started on demand, stopped when idle or dropped.
pub struct LocalModel {
    files: LocalFiles,
    launcher: Box<dyn Launcher>,
    state: Mutex<State>,
    idle: Duration,
}

/// Holds the model in use for a turn; the idle time counts from its end.
pub struct InUse {
    model: Arc<LocalModel>,
}

impl Drop for InUse {
    fn drop(&mut self) {
        let mut state = self.model.lock();
        state.in_use = state.in_use.saturating_sub(1);
        state.last_used = Instant::now();
    }
}

impl LocalModel {
    pub fn new(files: LocalFiles) -> Arc<Self> {
        Self::with_launcher(files, Box::new(LlamaServer), IDLE)
    }

    pub fn with_launcher(
        files: LocalFiles,
        launcher: Box<dyn Launcher>,
        idle: Duration,
    ) -> Arc<Self> {
        Arc::new(Self {
            files,
            launcher,
            state: Mutex::new(State {
                child: None,
                port: 0,
                key: String::new(),
                in_use: 0,
                last_used: Instant::now(),
                watching: false,
            }),
            idle,
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn files(&self) -> &LocalFiles {
        &self.files
    }

    /// Whether the process is running now.
    pub fn running(&self) -> bool {
        let mut state = self.lock();
        match &mut state.child {
            Some(child) => matches!(child.try_wait(), Ok(None)),
            None => false,
        }
    }

    /// The endpoint of the running model, starting it and waiting for it
    /// to load if it is not running. The model stays in use until the
    /// returned guard is dropped.
    pub fn start(self: &Arc<Self>, cancel: &AtomicBool) -> Result<(Endpoint, InUse), ChatError> {
        let (port, key) = {
            let mut state = self.lock();
            state.in_use += 1;
            state.last_used = Instant::now();
            let alive = match &mut state.child {
                Some(child) => matches!(child.try_wait(), Ok(None)),
                None => false,
            };
            if !alive {
                let launched = free_port().and_then(|port| {
                    let key = new_key()?;
                    let child = self.launcher.launch(&self.files, port, &key)?;
                    Ok((child, port, key))
                });
                match launched {
                    Ok((child, port, key)) => {
                        state.child = Some(child);
                        state.port = port;
                        state.key = key;
                    }
                    Err(e) => {
                        state.in_use -= 1;
                        return Err(ChatError::Local(e.to_string()));
                    }
                }
            }
            (state.port, state.key.clone())
        };
        let in_use = InUse {
            model: self.clone(),
        };
        self.watch();
        let started = Instant::now();
        while !self.launcher.ready(port) {
            if cancel.load(Ordering::Relaxed) {
                return Err(ChatError::Cancelled);
            }
            {
                let mut state = self.lock();
                let exited = match &mut state.child {
                    Some(child) => child.try_wait().ok().flatten(),
                    None => None,
                };
                if let Some(status) = exited {
                    state.child = None;
                    return Err(ChatError::Local(format!(
                        "the model's process ended ({status})"
                    )));
                }
            }
            if started.elapsed() > LOADING {
                self.stop();
                return Err(ChatError::Local("the model did not load in time".into()));
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        let endpoint = Endpoint {
            address: format!("http://127.0.0.1:{port}/v1"),
            model: self
                .files
                .model
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "local".into()),
            key: Some(key),
        };
        Ok((endpoint, in_use))
    }

    /// Stops the process if it has been idle for `idle`; `true` if it did.
    pub fn stop_if_idle(&self, idle: Duration) -> bool {
        let idle_now = {
            let state = self.lock();
            state.child.is_some() && state.in_use == 0 && state.last_used.elapsed() >= idle
        };
        if idle_now {
            self.stop();
        }
        idle_now
    }

    /// Stops the process now.
    pub fn stop(&self) {
        let mut state = self.lock();
        if let Some(mut child) = state.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// A thread that stops the process once it has been idle long enough,
    /// and ends with it.
    fn watch(self: &Arc<Self>) {
        {
            let mut state = self.lock();
            if state.watching {
                return;
            }
            state.watching = true;
        }
        let model = Arc::downgrade(self);
        let tick = (self.idle / 4).clamp(Duration::from_millis(10), Duration::from_secs(30));
        let spawned = std::thread::Builder::new()
            .name("shapeit-local-ai".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(tick);
                    let Some(model) = model.upgrade() else {
                        return;
                    };
                    let idle = model.idle;
                    if model.stop_if_idle(idle) || !model.running() {
                        model.lock().watching = false;
                        return;
                    }
                }
            });
        if spawned.is_err() {
            self.lock().watching = false;
        }
    }
}

impl Drop for LocalModel {
    fn drop(&mut self) {
        self.stop();
    }
}

fn new_key() -> std::io::Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn free_port() -> std::io::Result<u16> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    Ok(listener.local_addr()?.port())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    /// Starts a process that only waits, and is "ready" after some checks.
    struct Fake {
        launches: Arc<AtomicUsize>,
        checks_until_ready: usize,
        checks: AtomicUsize,
    }

    fn sleeper() -> Command {
        if cfg!(windows) {
            let mut c = Command::new("cmd");
            c.args(["/C", "ping -n 60 127.0.0.1 > NUL"]);
            c
        } else {
            let mut c = Command::new("sleep");
            c.arg("60");
            c
        }
    }

    impl Launcher for Fake {
        fn launch(&self, _: &LocalFiles, _: u16, key: &str) -> std::io::Result<Child> {
            assert_eq!(key.len(), 64);
            self.launches.fetch_add(1, Ordering::SeqCst);
            sleeper()
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
        }
        fn ready(&self, _: u16) -> bool {
            self.checks.fetch_add(1, Ordering::SeqCst) + 1 >= self.checks_until_ready
        }
    }

    fn files() -> LocalFiles {
        LocalFiles {
            server: "llama-server".into(),
            model: "qwen3-1.7b-q4_k_m.gguf".into(),
        }
    }

    #[test]
    fn the_component_is_found_with_its_model() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(files_in(dir.path()), None);
        let server = dir.path().join(if cfg!(windows) {
            "llama-server.exe"
        } else {
            "llama-server"
        });
        std::fs::write(&server, b"").unwrap();
        assert_eq!(files_in(dir.path()), None, "a server without a model");
        std::fs::write(dir.path().join("b.gguf"), b"").unwrap();
        std::fs::write(dir.path().join("a.GGUF"), b"").unwrap();
        let found = files_in(dir.path()).unwrap();
        assert_eq!(found.server, server);
        assert_eq!(found.model, dir.path().join("a.GGUF"));
    }

    #[test]
    fn it_starts_once_on_demand_and_stops_when_idle() {
        let launches = Arc::new(AtomicUsize::new(0));
        let model = LocalModel::with_launcher(
            files(),
            Box::new(Fake {
                launches: launches.clone(),
                checks_until_ready: 3,
                checks: AtomicUsize::new(0),
            }),
            Duration::from_millis(300),
        );
        assert!(!model.running());
        let cancel = AtomicBool::new(false);
        let (endpoint, in_use) = model.start(&cancel).unwrap();
        assert!(endpoint.address.starts_with("http://127.0.0.1:"));
        assert!(endpoint.address.ends_with("/v1"));
        assert_eq!(endpoint.model, "qwen3-1.7b-q4_k_m");
        let key = endpoint.key.clone().unwrap();
        let (again_endpoint, second) = model.start(&cancel).unwrap();
        assert_eq!(
            again_endpoint.key,
            Some(key),
            "the same process, the same key"
        );
        assert_eq!(launches.load(Ordering::SeqCst), 1, "started once");

        // In use, it is never idle, however long it takes.
        std::thread::sleep(Duration::from_millis(600));
        assert!(model.running());
        drop((in_use, second));
        let started = Instant::now();
        while model.running() && started.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!model.running(), "stopped after being idle");

        // The next message starts it again.
        let (_, again) = model.start(&cancel).unwrap();
        assert_eq!(launches.load(Ordering::SeqCst), 2);
        drop(again);
        model.stop();
    }

    #[test]
    fn a_model_that_cannot_start_is_an_error() {
        struct Broken;
        impl Launcher for Broken {
            fn launch(&self, _: &LocalFiles, _: u16, _: &str) -> std::io::Result<Child> {
                Err(std::io::Error::other("no such program"))
            }
            fn ready(&self, _: u16) -> bool {
                false
            }
        }
        let model = LocalModel::with_launcher(files(), Box::new(Broken), IDLE);
        let error = model.start(&AtomicBool::new(false)).err().unwrap();
        assert!(matches!(error, ChatError::Local(_)));
        assert_eq!(error.message_key().0, "chat-error-local");
    }
}
