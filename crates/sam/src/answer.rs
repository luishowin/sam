//! Tier 3: an answer-only local model.
//!
//! A llama.cpp server is started on the first question and stopped after a
//! quiet minute. Its reply is plain text for the answer card, streamed as it
//! is written: nothing here parses it, and nothing it says can become an
//! action. The server listens on the loopback address with a fresh API key,
//! and dies with Sam.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

use sam_linux::config::Config;

const SYSTEM: &str = "You are Sam's offline answer box on a Linux laptop. Answer \
general-knowledge, language and maths questions in one to three short sentences. You \
cannot see this computer, the internet or today's news: for those, say so in one \
sentence. If you are not sure, say so. Never suggest commands to run. When a \
formula helps, include it.";

/// How long a cold start may take: the first load reads gigabytes from disk.
const START_LIMIT: Duration = Duration::from_secs(90);
/// The longest wait for the next piece of an answer, the first included.
const ANSWER_LIMIT: Duration = Duration::from_secs(60);
/// The longest a whole answer may take.
const ANSWER_TOTAL: Duration = Duration::from_secs(180);

/// The error when the caller stopped the answer: not the server's fault,
/// so the server stays.
pub const STOPPED: &str = "stopped";

/// A finished answer and how it arrived.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Answered {
    pub text: String,
    /// From the request to the first visible word.
    pub first: Option<Duration>,
    pub total: Duration,
    /// As the server counted them, when it said.
    pub tokens: Option<u64>,
    pub tokens_per_second: Option<f64>,
    pub prompt_ms: Option<f64>,
}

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

    /// Blocks: starts the server if needed, then asks, calling `on_text`
    /// with the answer so far each time it grows. When `on_text` returns
    /// false the connection is dropped, which stops the server writing.
    /// Call it off the main thread.
    pub fn ask_streaming(
        &self,
        question: &str,
        on_text: impl FnMut(&str) -> bool,
    ) -> Result<Answered, String> {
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
        let reply = complete(running.port, &running.key, question, on_text);
        state.used = Instant::now();
        if reply.as_ref().is_err_and(|e| e != STOPPED) {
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
        stop_with_sam(&mut command);
        let child = spawn_kept(command)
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

/// Asks the kernel to stop the child when its parent goes, so a crash never
/// leaves 2–4 GB behind.
fn stop_with_sam(command: &mut Command) {
    // SAFETY: prctl is async-signal-safe and touches nothing but the child.
    unsafe {
        command.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        });
    }
}

type Launch = (Command, mpsc::Sender<std::io::Result<Child>>);

/// Spawns from one thread that lives as long as Sam. The "parent" of
/// `PR_SET_PDEATHSIG` is the thread that spawned the child, not the
/// process: spawned from one of GLib's pool threads, the server was killed
/// whenever the pool retired that thread, often in the middle of an answer.
fn spawn_kept(command: Command) -> std::io::Result<Child> {
    static LAUNCHER: OnceLock<mpsc::Sender<Launch>> = OnceLock::new();
    let launcher = LAUNCHER.get_or_init(|| {
        let (sender, requests) = mpsc::channel::<Launch>();
        std::thread::Builder::new()
            .name("sam-launcher".into())
            .spawn(move || {
                for (mut command, reply) in requests {
                    let _ = reply.send(command.spawn());
                }
            })
            .expect("a thread for starting model servers");
        sender
    });
    let (reply, spawned) = mpsc::channel();
    let gone = || std::io::Error::other("the launcher thread is gone");
    launcher.send((command, reply)).map_err(|_| gone())?;
    spawned.recv().map_err(|_| gone())?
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

fn complete(
    port: u16,
    key: &str,
    question: &str,
    mut on_text: impl FnMut(&str) -> bool,
) -> Result<Answered, String> {
    let body = serde_json::json!({
        "messages": [
            {"role": "system", "content": SYSTEM},
            {"role": "user", "content": question},
        ],
        "max_tokens": 200,
        "temperature": 0.2,
        "cache_prompt": true,
        "stream": true,
    })
    .to_string();
    let started = Instant::now();
    let mut stream = open(port, "POST", "/v1/chat/completions", Some(key), &body)?;
    let mut reader = Streamed::new();
    let mut text = String::new();
    let mut shown = String::new();
    let mut answered = Answered::default();
    // The server said it was done: a finish reason or `[DONE]`. A reply
    // that ends without one was cut off, not finished.
    let mut finished = false;
    let mut buf = [0u8; 4096];
    'read: loop {
        if started.elapsed() > ANSWER_TOTAL {
            return Err("the model took too long to answer".into());
        }
        let n = stream.read(&mut buf).map_err(|e| match e.kind() {
            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => {
                "the model took too long to answer".to_owned()
            }
            _ => e.to_string(),
        })?;
        if n == 0 {
            if !finished {
                return Err("the answer was cut off".into());
            }
            break;
        }
        for event in reader.feed(&buf[..n])? {
            match event {
                Event::Status(200) => {}
                Event::Status(status) => {
                    return Err(format!("the model server answered {status}"));
                }
                Event::Data(data) if data.trim() == "[DONE]" => break 'read,
                Event::Data(data) => {
                    let Ok(value) = serde_json::from_str::<serde_json::Value>(&data) else {
                        continue;
                    };
                    if let Some(piece) = value["choices"][0]["delta"]["content"].as_str() {
                        text.push_str(piece);
                    }
                    if value["choices"][0]["finish_reason"].is_string() {
                        finished = true;
                    }
                    let timings = &value["timings"];
                    if timings.is_object() {
                        answered.tokens = timings["predicted_n"].as_u64();
                        answered.tokens_per_second = timings["predicted_per_second"].as_f64();
                        answered.prompt_ms = timings["prompt_ms"].as_f64();
                    }
                    if let Some(now) = visible(&text)
                        && !now.is_empty()
                        && now != shown
                    {
                        answered.first.get_or_insert_with(|| started.elapsed());
                        shown = now.to_owned();
                        if !on_text(&shown) {
                            return Err(STOPPED.into());
                        }
                    }
                }
            }
        }
    }
    if reader.status.is_none_or(|status| status != 200) {
        return Err("the model server gave no reply".into());
    }
    answered.total = started.elapsed();
    answered.text = visible(&text).unwrap_or_default().trim().to_owned();
    if answered.text.is_empty() {
        return Err("the model gave no answer".into());
    }
    Ok(answered)
}

/// The answer as far as it can be shown: nothing while a thought block is
/// still open, and the text after it once it closes.
fn visible(text: &str) -> Option<&str> {
    let trimmed = text.trim_start();
    if trimmed.starts_with("<think>") {
        return trimmed
            .find("</think>")
            .map(|end| trimmed[end + "</think>".len()..].trim_start());
    }
    // A tag still arriving: "<thi".
    if !trimmed.is_empty() && "<think>".starts_with(trimmed) {
        return None;
    }
    Some(trimmed)
}

/// What a streamed reply has said so far.
#[derive(Debug, PartialEq)]
enum Event {
    Status(u16),
    /// One server-sent event's `data:`.
    Data(String),
}

/// Reads an HTTP/1.1 reply as it arrives: the status line, then a chunked
/// or plain body of server-sent events.
struct Streamed {
    status: Option<u16>,
    chunked: bool,
    head: Vec<u8>,
    /// Raw body bytes not yet decoded.
    raw: Vec<u8>,
    chunk: Chunk,
    /// Decoded body text not yet split into events.
    body: Vec<u8>,
}

impl Streamed {
    fn new() -> Streamed {
        Streamed {
            status: None,
            chunked: false,
            head: Vec::new(),
            raw: Vec::new(),
            chunk: Chunk::Size,
            body: Vec::new(),
        }
    }

    fn feed(&mut self, data: &[u8]) -> Result<Vec<Event>, String> {
        let mut events = Vec::new();
        if self.status.is_none() {
            self.head.extend_from_slice(data);
            let Some(split) = self.head.windows(4).position(|w| w == b"\r\n\r\n") else {
                return Ok(events);
            };
            let head = String::from_utf8_lossy(&self.head[..split]).into_owned();
            let status = head
                .split_whitespace()
                .nth(1)
                .and_then(|code| code.parse().ok())
                .ok_or("a malformed status line")?;
            self.chunked = head.lines().any(|line| {
                let line = line.to_ascii_lowercase();
                line.starts_with("transfer-encoding:") && line.contains("chunked")
            });
            self.status = Some(status);
            events.push(Event::Status(status));
            let rest = self.head.split_off(split + 4);
            self.head.clear();
            self.take_body(&rest)?;
        } else {
            self.take_body(data)?;
        }
        // Events end with a blank line; a partial one waits for more.
        loop {
            let text = &self.body;
            let Some((end, len)) = text
                .windows(2)
                .position(|w| w == b"\n\n")
                .map(|at| (at, 2))
                .or_else(|| text.windows(4).position(|w| w == b"\r\n\r\n").map(|at| (at, 4)))
            else {
                break;
            };
            let block = String::from_utf8_lossy(&self.body[..end]).into_owned();
            self.body.drain(..end + len);
            let data: Vec<&str> = block
                .lines()
                .filter_map(|line| line.strip_prefix("data:"))
                .map(|line| line.strip_prefix(' ').unwrap_or(line))
                .collect();
            if !data.is_empty() {
                events.push(Event::Data(data.join("\n")));
            } else if self.status != Some(200) && !block.trim().is_empty() {
                // An error reply is a plain JSON body, not an event.
                events.push(Event::Data(block));
            }
        }
        Ok(events)
    }

    fn take_body(&mut self, data: &[u8]) -> Result<(), String> {
        if !self.chunked {
            self.body.extend_from_slice(data);
            return Ok(());
        }
        self.raw.extend_from_slice(data);
        loop {
            match self.chunk {
                Chunk::Size => {
                    let Some(end) = self.raw.windows(2).position(|w| w == b"\r\n") else {
                        return Ok(());
                    };
                    let line = String::from_utf8_lossy(&self.raw[..end]).into_owned();
                    let size = usize::from_str_radix(
                        line.split(';').next().unwrap_or_default().trim(),
                        16,
                    )
                    .map_err(|_| "a malformed chunked reply".to_owned())?;
                    self.raw.drain(..end + 2);
                    self.chunk = if size == 0 { Chunk::Done } else { Chunk::Data(size) };
                }
                Chunk::Data(left) => {
                    if self.raw.is_empty() {
                        return Ok(());
                    }
                    let take = left.min(self.raw.len());
                    self.body.extend(self.raw.drain(..take));
                    self.chunk = if take == left {
                        Chunk::End
                    } else {
                        Chunk::Data(left - take)
                    };
                }
                Chunk::End => {
                    if self.raw.len() < 2 {
                        return Ok(());
                    }
                    if &self.raw[..2] != b"\r\n" {
                        return Err("a malformed chunked reply".into());
                    }
                    self.raw.drain(..2);
                    self.chunk = Chunk::Size;
                }
                Chunk::Done => {
                    self.raw.clear();
                    return Ok(());
                }
            }
        }
    }
}

/// Where a chunked body is up to.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Chunk {
    /// Reading a size line.
    Size,
    /// This many bytes of data still to come.
    Data(usize),
    /// The CRLF after a chunk's data.
    End,
    /// The last, empty chunk has arrived.
    Done,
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
    let mut stream = open(port, method, path, key, body)?;
    stream.set_read_timeout(Some(limit)).map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).map_err(|e| match e.kind() {
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => {
            "the model took too long to answer".to_owned()
        }
        _ => e.to_string(),
    })?;
    parse_response(&raw)
}

/// Connects and sends one request; the reply is the caller's to read.
fn open(
    port: u16,
    method: &str,
    path: &str,
    key: Option<&str>,
    body: &str,
) -> Result<TcpStream, String> {
    let mut stream =
        TcpStream::connect((Ipv4Addr::LOCALHOST, port)).map_err(|e| e.to_string())?;
    stream
        .set_read_timeout(Some(ANSWER_LIMIT))
        .map_err(|e| e.to_string())?;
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
    Ok(stream)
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

    /// The cause of answers cut off in the panel: a child started from a
    /// thread that then exits is killed, unless the launcher started it.
    #[test]
    fn a_server_outlives_the_thread_that_asked_for_it() {
        let start = |kept: bool| {
            std::thread::spawn(move || {
                let mut command = Command::new("sleep");
                command.arg("30");
                stop_with_sam(&mut command);
                if kept {
                    spawn_kept(command).unwrap()
                } else {
                    command.spawn().unwrap()
                }
            })
            .join()
            .unwrap()
        };
        let mut direct = start(false);
        let mut kept = start(true);
        std::thread::sleep(Duration::from_millis(300));
        let died = direct.try_wait().unwrap();
        let alive = kept.try_wait().unwrap().is_none();
        let _ = kept.kill();
        let _ = kept.wait();
        let _ = direct.kill();
        let _ = direct.wait();
        assert!(died.is_some(), "the thread's exit should have killed the direct child");
        assert!(alive, "the launcher's child must outlive the asking thread");
    }

    #[test]
    fn a_thought_block_is_hidden_until_it_closes() {
        assert_eq!(visible("<think>\n</think>\n\nEight."), Some("Eight."));
        assert_eq!(visible("<think>\nhmm"), None);
        assert_eq!(visible("<thi"), None);
        assert_eq!(visible("  Eight."), Some("Eight."));
        assert_eq!(visible("<b>Eight</b>"), Some("<b>Eight</b>"));
    }

    /// A streamed reply, cut at every possible point, gives the same events.
    #[test]
    fn a_streamed_reply_reads_the_same_however_it_arrives() {
        let events = [
            r#"{"choices":[{"delta":{"content":"Eig"}}]}"#,
            r#"{"choices":[{"delta":{"content":"ht."}}],"timings":{"predicted_n":3}}"#,
            "[DONE]",
        ];
        let body: String = events.iter().map(|e| format!("data: {e}\n\n")).collect();
        // Two chunks, split mid-event.
        let (a, b) = body.split_at(30);
        let raw = format!(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{a}\r\n{:x}\r\n{b}\r\n0\r\n\r\n",
            a.len(),
            b.len()
        );
        let raw = raw.as_bytes();
        let whole = Streamed::new().feed(raw).unwrap();
        assert_eq!(whole[0], Event::Status(200));
        assert_eq!(
            whole[1..],
            events.map(|e| Event::Data(e.to_owned()))[..],
            "all at once"
        );
        for cut in 1..raw.len() {
            let mut reader = Streamed::new();
            let mut got = reader.feed(&raw[..cut]).unwrap();
            got.extend(reader.feed(&raw[cut..]).unwrap());
            assert_eq!(got, whole, "cut at {cut}");
        }
        // Byte by byte.
        let mut reader = Streamed::new();
        let got: Vec<Event> = raw
            .iter()
            .flat_map(|b| reader.feed(std::slice::from_ref(b)).unwrap())
            .collect();
        assert_eq!(got, whole);
    }

    #[test]
    fn an_error_reply_is_read_as_an_error() {
        let raw = b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 30\r\n\r\n{\"error\":\"loading model\"}\n\n";
        let events = Streamed::new().feed(raw).unwrap();
        assert_eq!(events[0], Event::Status(503));
    }
}

#[cfg(test)]
mod live {
    use super::*;

    /// `SAM_ANSWER_MODEL=… SAM_ANSWER_SERVER=… cargo test -p sam answer::live -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn two_answers_in_a_row_both_finish() {
        let model = std::env::var("SAM_ANSWER_MODEL").expect("SAM_ANSWER_MODEL");
        let server = std::env::var("SAM_ANSWER_SERVER").expect("SAM_ANSWER_SERVER");
        let mut config = Config::default();
        config.answer.model = model;
        config.answer.server = server;
        let answer = LocalAnswer::from_config(&config).expect("model and server exist");
        for question in ["what is a prime number", "why is the sky blue"] {
            let mut pieces = 0;
            let answered = answer
                .ask_streaming(question, |_| {
                    pieces += 1;
                    true
                })
                .unwrap();
            println!("{question}: {pieces} pieces, {answered:?}");
            assert!(answered.tokens.is_some(), "the stream ended before its timings");
        }
    }
}
