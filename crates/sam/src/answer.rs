//! Tier 3: an answer-only local model.
//!
//! A llama.cpp server is started on the first question and stopped after a
//! quiet minute. Its reply is plain text for the answer card: nothing here
//! parses it, and nothing it says can become an action. The server listens on
//! the loopback address with a fresh API key, and dies with Sam.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sam_linux::config::Config;

const SYSTEM: &str = "You are Sam's offline answer box on a Linux laptop. Answer \
general-knowledge, language and maths questions in one to three short sentences. You \
cannot see this computer, the internet or today's news: for those, say so in one \
sentence. If you are not sure, say so. Never suggest commands to run. When a \
formula helps, include it.";

/// How long a cold start may take: the first load reads gigabytes from disk.
const START_LIMIT: Duration = Duration::from_secs(90);
const ANSWER_LIMIT: Duration = Duration::from_secs(60);

#[derive(Clone)]
pub struct LocalAnswer {
    model: PathBuf,
    server: PathBuf,
    threads: usize,
    idle: Option<Duration>,
    state: Arc<Mutex<State>>,
}

struct State {
    server: Option<Running>,
    used: Instant,
}

struct Running {
    child: Child,
    port: u16,
    key: String,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl LocalAnswer {
    /// `None` unless a model and the server binary are both there.
    pub fn from_config(config: &Config) -> Option<LocalAnswer> {
        let answer = &config.answer;
        Some(LocalAnswer {
            model: answer.model_path()?,
            server: answer.server_path()?,
            threads: answer.threads(),
            idle: (answer.idle_unload_seconds > 0)
                .then(|| Duration::from_secs(answer.idle_unload_seconds)),
            state: Arc::new(Mutex::new(State {
                server: None,
                used: Instant::now(),
            })),
        })
    }

    /// The model's file name, for the row.
    pub fn model_name(&self) -> String {
        self.model
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// Whether the model is loaded, so the panel can say how long to wait.
    pub fn is_loaded(&self) -> bool {
        self.state
            .try_lock()
            .map(|state| state.server.is_some())
            .unwrap_or(true)
    }

    /// Blocks until the model is loaded, starting the server if needed, so
    /// the panel can tell loading from answering.
    pub fn warm(&self) -> Result<(), String> {
        let mut state = self.state.lock().map_err(|_| "the answer worker failed")?;
        state.used = Instant::now();
        let alive = state
            .server
            .as_mut()
            .is_some_and(|running| matches!(running.child.try_wait(), Ok(None)));
        if !alive {
            state.server = None;
            state.server = Some(self.start()?);
        }
        Ok(())
    }

    /// Blocks: starts the server if needed, then asks. Call it off the
    /// main thread.
    pub fn ask(&self, question: &str) -> Result<String, String> {
        let mut state = self.state.lock().map_err(|_| "the answer worker failed")?;
        state.used = Instant::now();
        let alive = state
            .server
            .as_mut()
            .is_some_and(|running| matches!(running.child.try_wait(), Ok(None)));
        if !alive {
            state.server = None;
            state.server = Some(self.start()?);
        }
        let running = state.server.as_ref().expect("started above");
        let reply = complete(running.port, &running.key, question);
        state.used = Instant::now();
        if reply.is_err() {
            state.server = None;
        }
        reply
    }

    /// Stop the server once it has been idle for the configured time. Never
    /// waits for a question in flight.
    pub fn unload_idle(&self) -> bool {
        let Some(limit) = self.idle else {
            return false;
        };
        let Ok(mut state) = self.state.try_lock() else {
            return false;
        };
        if state.server.is_none() || state.used.elapsed() < limit {
            return false;
        }
        state.server = None;
        true
    }

    fn start(&self) -> Result<Running, String> {
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .and_then(|listener| listener.local_addr())
            .map_err(|e| format!("no free local port: {e}"))?
            .port();
        let key = random_key()?;
        let mut command = Command::new(&self.server);
        command
            .arg("--model")
            .arg(&self.model)
            .args(["--host", "127.0.0.1", "--port", &port.to_string()])
            .args(["--api-key", &key])
            .args(["--parallel", "1", "--ctx-size", "2048"])
            .args(["--batch-size", "256", "--ubatch-size", "256"])
            .args(["--threads", &self.threads.to_string()])
            .args(["--reasoning", "off", "--reasoning-budget", "0", "--no-webui"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // SAFETY: prctl is async-signal-safe; it only asks the kernel to stop
        // the server when Sam exits, so a crash never leaves 2–4 GB behind.
        unsafe {
            command.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }
        let child = command
            .spawn()
            .map_err(|e| format!("could not start {}: {e}", self.server.display()))?;
        let mut running = Running { child, port, key };
        let started = Instant::now();
        loop {
            if let Ok(Some(status)) = running.child.try_wait() {
                return Err(format!("the model server stopped while loading ({status})"));
            }
            if health(port) {
                return Ok(running);
            }
            if started.elapsed() > START_LIMIT {
                return Err("the model took too long to load".into());
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    }
}

fn random_key() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .map_err(|e| format!("no randomness for the server key: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn health(port: u16) -> bool {
    matches!(
        request(port, "GET", "/health", None, "", Duration::from_secs(2)),
        Ok((200, _))
    )
}

fn complete(port: u16, key: &str, question: &str) -> Result<String, String> {
    let body = serde_json::json!({
        "messages": [
            {"role": "system", "content": SYSTEM},
            {"role": "user", "content": question},
        ],
        "max_tokens": 200,
        "temperature": 0.2,
        "cache_prompt": true,
    })
    .to_string();
    let (status, text) = request(
        port,
        "POST",
        "/v1/chat/completions",
        Some(key),
        &body,
        ANSWER_LIMIT,
    )?;
    if status != 200 {
        return Err(format!("the model server answered {status}"));
    }
    let value: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("unreadable reply: {e}"))?;
    let answer = value["choices"][0]["message"]["content"]
        .as_str()
        .unwrap_or_default();
    let answer = strip_thinking(answer).trim().to_owned();
    if answer.is_empty() {
        return Err("the model gave no answer".into());
    }
    Ok(answer)
}

/// Some chat templates still emit an empty or short thought block.
fn strip_thinking(text: &str) -> &str {
    match text.find("</think>") {
        Some(end) => &text[end + "</think>".len()..],
        None => text,
    }
}

/// One HTTP/1.1 exchange on the loopback address. The server is ours and
/// speaks plain HTTP, so this stays small rather than pulling in a client.
fn request(
    port: u16,
    method: &str,
    path: &str,
    key: Option<&str>,
    body: &str,
    limit: Duration,
) -> Result<(u16, String), String> {
    let mut stream =
        TcpStream::connect((Ipv4Addr::LOCALHOST, port)).map_err(|e| e.to_string())?;
    stream.set_read_timeout(Some(limit)).map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| e.to_string())?;
    let auth = key.map_or(String::new(), |key| format!("Authorization: Bearer {key}\r\n"));
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream
        .write_all(head.as_bytes())
        .and_then(|()| stream.write_all(body.as_bytes()))
        .map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).map_err(|e| match e.kind() {
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => {
            "the model took too long to answer".to_owned()
        }
        _ => e.to_string(),
    })?;
    parse_response(&raw)
}

fn parse_response(raw: &[u8]) -> Result<(u16, String), String> {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("a malformed reply")?;
    let head = String::from_utf8_lossy(&raw[..split]);
    let mut body = raw[split + 4..].to_vec();
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .ok_or("a malformed status line")?;
    let chunked = head.lines().any(|line| {
        let line = line.to_ascii_lowercase();
        line.starts_with("transfer-encoding:") && line.contains("chunked")
    });
    if chunked {
        body = dechunk(&body).ok_or("a malformed chunked reply")?;
    }
    Ok((status, String::from_utf8_lossy(&body).into_owned()))
}

fn dechunk(mut data: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let line_end = data.windows(2).position(|w| w == b"\r\n")?;
        let size_text = std::str::from_utf8(&data[..line_end]).ok()?;
        let size = usize::from_str_radix(size_text.split(';').next()?.trim(), 16).ok()?;
        data = &data[line_end + 2..];
        if size == 0 {
            return Some(out);
        }
        out.extend_from_slice(data.get(..size)?);
        data = data.get(size + 2..)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies_are_read_plain_or_chunked() {
        let plain = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhi";
        assert_eq!(parse_response(plain).unwrap(), (200, "hi".into()));
        let chunked =
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n";
        assert_eq!(parse_response(chunked).unwrap(), (200, "abcde".into()));
        assert!(parse_response(b"garbage").is_err());
    }

    #[test]
    fn a_thought_block_is_dropped() {
        assert_eq!(strip_thinking("<think>\n</think>\n\nEight."), "\n\nEight.");
        assert_eq!(strip_thinking("Eight."), "Eight.");
    }
}
