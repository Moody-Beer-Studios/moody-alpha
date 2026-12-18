//! How `moody mcp` reaches the window that has its project open: the window listens on a
//! port of this computer's own (127.0.0.1) and writes it, with a token, to the project's
//! `.moody/window.json` (`Door`); `moody mcp` reads it, connects (`Link`) and sends each tool
//! call there, so the tools see the song as it is in the window, unsaved changes and all,
//! and `apply` is an undo step there. Without the window, `moody mcp` works from the files.
//!
//! A line of JSON each way. To the window: `{"token", "client", "call": {"name",
//! "arguments"}}`, or no `call` to say it is there (`hello`); back: `{"text", "failed"}`, or
//! `{"ok": true}` to a hello, or `{"closed": true}` when the window has let go of the project
//! and ran nothing. A line with the wrong token closes the connection.

use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

/// How long a link waits to connect: the window is on this computer or not there at all.
const CONNECT: Duration = Duration::from_millis(500);

/// What the window is told to do when a call comes in: repaint.
type Waker = Arc<Mutex<Option<Box<dyn Fn() + Send>>>>;

/// What `.moody/window.json` says.
#[derive(Clone, Debug, PartialEq)]
pub struct Door {
    pub port: u16,
    pub token: String,
    pub pid: u32,
}

impl Door {
    pub fn read(path: &Path) -> Option<Door> {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
        Some(Door {
            port: u16::try_from(v["port"].as_u64()?).ok()?,
            token: v["token"].as_str()?.to_string(),
            pid: u32::try_from(v["pid"].as_u64()?).ok()?,
        })
    }

    fn write(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, format!("{}\n", json!({ "port": self.port, "token": self.token, "pid": self.pid })))
    }
}

/// A secret no other program guesses: the random parts of two v7 ids, 148 bits.
fn token() -> String {
    format!("{}{}", uuid::Uuid::now_v7().simple(), uuid::Uuid::now_v7().simple())
}

/// A tool call that came to the window, to be answered with `answer`.
pub struct Asked {
    /// Which `moody mcp` asked: each keeps its own proposals.
    pub link: u64,
    pub client: String,
    pub name: String,
    pub input: Value,
    reply: mpsc::Sender<(String, bool)>,
}

impl Asked {
    pub fn answer(self, text: String, failed: bool) {
        let _ = self.reply.send((text, failed));
    }
}

/// The window's side: listening while it has the project open. Dropped, it stops, and the
/// door file goes if it is still its own.
pub struct Listener {
    file: PathBuf,
    door: Door,
    asked: mpsc::Receiver<Asked>,
    /// The client behind each link connected now.
    clients: Arc<Mutex<HashMap<u64, String>>>,
    waker: Waker,
    stop: Arc<AtomicBool>,
}

impl Listener {
    /// Listens on a free port of 127.0.0.1 and writes the door to `file`.
    pub fn open(file: &Path) -> io::Result<Listener> {
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))?;
        let door = Door { port: listener.local_addr()?.port(), token: token(), pid: std::process::id() };
        door.write(file)?;
        let (send, asked) = mpsc::channel();
        let clients = Arc::new(Mutex::new(HashMap::new()));
        let waker: Waker = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        let (token, shared, wake, stopped) = (door.token.clone(), clients.clone(), waker.clone(), stop.clone());
        std::thread::spawn(move || {
            let next = AtomicU64::new(1);
            for stream in listener.incoming() {
                if stopped.load(Ordering::Relaxed) {
                    break;
                }
                let Ok(stream) = stream else { continue };
                let link = next.fetch_add(1, Ordering::Relaxed);
                let (token, send, clients, wake) = (token.clone(), send.clone(), shared.clone(), wake.clone());
                std::thread::spawn(move || {
                    let _ = serve_link(link, stream, &token, &send, &clients, &wake);
                    lock(&clients).remove(&link);
                    wake_up(&wake);
                });
            }
        });
        Ok(Listener { file: file.to_path_buf(), door, asked, clients, waker, stop })
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    /// Called whenever a call comes in: the window repaints to answer it.
    pub fn set_waker(&self, wake: impl Fn() + Send + 'static) {
        *lock(&self.waker) = Some(Box::new(wake));
    }

    /// The calls that came in since.
    pub fn take(&self) -> Vec<Asked> {
        self.asked.try_iter().collect()
    }

    /// The clients connected now, by name, each once.
    pub fn clients(&self) -> Vec<String> {
        let mut names: Vec<String> = lock(&self.clients).values().cloned().collect();
        names.sort();
        names.dedup();
        names
    }

    /// Whether `link` is still connected.
    pub fn connected(&self, link: u64) -> bool {
        lock(&self.clients).contains_key(&link)
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // The accepting thread waits for a connection: one wakes it to see the stop.
        let _ = TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, self.door.port)), CONNECT);
        if Door::read(&self.file).is_some_and(|d| d.token == self.door.token) {
            let _ = std::fs::remove_file(&self.file);
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn wake_up(wake: &Mutex<Option<Box<dyn Fn() + Send>>>) {
    if let Some(wake) = lock(wake).as_ref() {
        wake();
    }
}

fn serve_link(
    link: u64,
    stream: TcpStream,
    token: &str,
    send: &mpsc::Sender<Asked>,
    clients: &Mutex<HashMap<u64, String>>,
    wake: &Mutex<Option<Box<dyn Fn() + Send>>>,
) -> io::Result<()> {
    let mut out = stream.try_clone()?;
    for line in BufReader::new(stream).lines() {
        let line = line?;
        let message: Value = serde_json::from_str(&line).unwrap_or_default();
        if message["token"].as_str() != Some(token) {
            writeln!(out, "{}", json!({ "text": "the token is not this window's", "failed": true }))?;
            return Ok(());
        }
        let client = message["client"].as_str().unwrap_or("MCP").to_string();
        lock(clients).insert(link, client.clone());
        let call = &message["call"];
        if call.is_null() {
            wake_up(wake);
            writeln!(out, "{}", json!({ "ok": true }))?;
            continue;
        }
        let (reply, answered) = mpsc::channel();
        let input = match &call["arguments"] {
            Value::Null => json!({}),
            args => args.clone(),
        };
        let name = call["name"].as_str().unwrap_or_default().to_string();
        if send.send(Asked { link, client, name, input, reply }).is_err() {
            writeln!(out, "{}", json!({ "closed": true }))?;
            return Ok(());
        }
        wake_up(wake);
        let (text, failed) = answered.recv().unwrap_or_else(|_| ("the window closed the project".into(), true));
        writeln!(out, "{}", json!({ "text": text, "failed": failed }))?;
    }
    Ok(())
}

/// `moody mcp`'s side: a connection to the window, if one has the project open.
pub struct Link {
    token: String,
    reader: BufReader<TcpStream>,
    writer: TcpStream,
}

impl Link {
    /// Connects to the window `file` names, and says who it is for.
    pub fn connect(file: &Path, client: &str) -> io::Result<Link> {
        let door = Door::read(file).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no window has the project open"))?;
        let stream = TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, door.port)), CONNECT)?;
        let mut link = Link { token: door.token, reader: BufReader::new(stream.try_clone()?), writer: stream };
        link.hello(client)?;
        Ok(link)
    }

    fn send(&mut self, message: Value) -> io::Result<Value> {
        writeln!(self.writer, "{message}")?;
        self.writer.flush()?;
        let mut line = String::new();
        if self.reader.read_line(&mut line)? == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "the window closed the link"));
        }
        serde_json::from_str(&line).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }

    /// Says it is still there, for `client`; fails once the window is gone.
    pub fn hello(&mut self, client: &str) -> io::Result<()> {
        let answer = self.send(json!({ "token": self.token, "client": client }))?;
        match answer["ok"].as_bool() {
            Some(true) => Ok(()),
            _ => Err(io::Error::new(io::ErrorKind::PermissionDenied, answer["text"].as_str().unwrap_or("refused").to_string())),
        }
    }

    /// A tool call, answered by the window: its words, and whether it failed; none when the
    /// window has let go of the project and ran nothing.
    pub fn call(&mut self, client: &str, name: &str, input: &Value) -> io::Result<Option<(String, bool)>> {
        let message = json!({ "token": self.token, "client": client, "call": { "name": name, "arguments": input } });
        let answer = self.send(message)?;
        if answer["closed"].as_bool() == Some(true) {
            return Ok(None);
        }
        Ok(Some((answer["text"].as_str().unwrap_or_default().to_string(), answer["failed"].as_bool().unwrap_or(true))))
    }
}
