use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use percent_encoding::percent_decode_str;
use serde_json::{Map, Value};
use tokio::net::TcpListener;
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::JoinHandle;

use crate::launch::{mcp_config_for, settings_with_tools};
use crate::mcp::{self, NoSink, NoTools, PluginTools, SuggestionSink};
use crate::watch::{NoWatches, WatchOutcomes};

pub const STATUS_LINE_SCRIPT: &str = include_str!("statusline.sh");

#[derive(Debug, Clone, PartialEq)]
pub enum ServerEvent {
    Hook {
        tab_id: String,
        name: String,
        payload: Map<String, Value>,
    },
    Status {
        tab_id: String,
        payload: Map<String, Value>,
    },
}

pub const MAX_BODY_BYTES: usize = 64 * 1024 * 1024;

pub fn port_file(state_dir: &Path) -> PathBuf {
    state_dir.join("hook-port")
}

pub fn past_ports_file(state_dir: &Path) -> PathBuf {
    state_dir.join("hook-ports-past")
}

pub fn status_line_file(state_dir: &Path) -> PathBuf {
    state_dir.join("statusline.sh")
}

const LAUNCH_FILE_AGE: std::time::Duration = std::time::Duration::from_secs(30 * 24 * 3600);

fn launch_dir(state_dir: &Path) -> PathBuf {
    state_dir.join("launch")
}

pub fn launch_file(state_dir: &Path, tab_id: &str, kind: &str, json: &str) -> io::Result<String> {
    let safe: String = tab_id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    let dir = launch_dir(state_dir);
    let path = dir.join(format!("{safe}-{kind}.json"));
    std::fs::create_dir_all(&dir)?;
    std::fs::write(&path, json)?;
    path.into_os_string().into_string().map_err(|_| io::Error::other("launch file path is not UTF-8"))
}

pub fn prune_launch_files(state_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(launch_dir(state_dir)) else { return };
    for entry in entries.flatten() {
        let old = entry.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
        if old.is_some_and(|age| age > LAUNCH_FILE_AGE) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

type SharedSink = Arc<RwLock<Arc<dyn SuggestionSink>>>;
type SharedTools = Arc<RwLock<Arc<dyn PluginTools>>>;
type SharedWatches = Arc<RwLock<Arc<dyn WatchOutcomes>>>;

#[derive(Clone)]
struct Shared {
    port: u16,
    events: UnboundedSender<ServerEvent>,
    sink: SharedSink,
    tools: SharedTools,
    watches: SharedWatches,
}

pub struct HookServer {
    port: u16,
    state_dir: PathBuf,
    sink: SharedSink,
    tools: SharedTools,
    watches: SharedWatches,
    tasks: Vec<JoinHandle<()>>,
}

const PAST_PORTS_KEPT: usize = 16;

impl HookServer {
    pub async fn start(state_dir: &Path, events: UnboundedSender<ServerEvent>) -> io::Result<Self> {
        let listener = bind(state_dir).await?;
        let port = listener.local_addr()?.port();
        let past = remember(state_dir, port);
        write_status_line(state_dir);
        prune_launch_files(state_dir);

        let sink: SharedSink = Arc::new(RwLock::new(Arc::new(NoSink)));
        let tools: SharedTools = Arc::new(RwLock::new(Arc::new(NoTools)));
        let watches: SharedWatches = Arc::new(RwLock::new(Arc::new(NoWatches)));
        let shared = Shared {
            port,
            events,
            sink: sink.clone(),
            tools: tools.clone(),
            watches: watches.clone(),
        };
        let mut tasks = vec![serve(listener, shared.clone())];
        for old in past {
            if let Ok(listener) = TcpListener::bind(("127.0.0.1", old)).await {
                tasks.push(serve(
                    listener,
                    Shared {
                        port: old,
                        ..shared.clone()
                    },
                ));
            }
        }
        Ok(Self {
            port,
            state_dir: state_dir.to_owned(),
            sink,
            tools,
            watches,
            tasks,
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn running(&self) -> bool {
        !self.tasks.is_empty()
    }

    pub fn set_sink(&self, sink: Arc<dyn SuggestionSink>) {
        *self.sink.write().unwrap_or_else(|e| e.into_inner()) = sink;
    }

    pub fn set_plugin_tools(&self, tools: Arc<dyn PluginTools>) {
        *self.tools.write().unwrap_or_else(|e| e.into_inner()) = tools;
    }

    pub fn set_watches(&self, watches: Arc<dyn WatchOutcomes>) {
        *self.watches.write().unwrap_or_else(|e| e.into_inner()) = watches;
    }

    fn plugin_tools(&self) -> Arc<dyn PluginTools> {
        self.tools.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub async fn stop(&mut self) {
        for task in std::mem::take(&mut self.tasks) {
            task.abort();
            let _ = task.await;
        }
        self.port = 0;
    }

    pub fn status_line_file(&self) -> PathBuf {
        status_line_file(&self.state_dir)
    }

    pub fn settings_for(&self, tab_id: &str, cwd: Option<&str>, home: Option<&str>) -> String {
        let tools = self.plugin_tools();
        let asking = tools.asking();
        let extra: Vec<String> = tools
            .list()
            .iter()
            .filter_map(|t| t.get("name").and_then(Value::as_str).map(str::to_owned))
            .filter(|name| !asking.contains(name))
            .collect();
        let json = settings_with_tools(self.port, &self.status_line_file(), tab_id, cwd, home, &extra);
        self.windows_arg(tab_id, "settings", json)
    }

    pub fn mcp_config_for(&self, tab_id: &str) -> String {
        self.windows_arg(tab_id, "mcp", mcp_config_for(self.port, tab_id))
    }

    // Quotes inside a JSON argument do not survive Git Bash's hand-off to claude on Windows; a file path does.
    fn windows_arg(&self, tab_id: &str, kind: &str, json: String) -> String {
        if !cfg!(windows) {
            return json;
        }
        launch_file(&self.state_dir, tab_id, kind, &json).unwrap_or_else(|err| {
            log::warn!("claude {kind} for {tab_id} stays inline: {err}");
            json
        })
    }
}

impl Drop for HookServer {
    fn drop(&mut self) {
        for task in self.tasks.drain(..) {
            task.abort();
        }
    }
}

fn saved(state_dir: &Path) -> Option<u16> {
    let text = std::fs::read_to_string(port_file(state_dir)).ok()?;
    let port: u32 = text.trim().parse().ok()?;
    (port > 1024 && port < 65536).then_some(port as u16)
}

async fn bind(state_dir: &Path) -> io::Result<TcpListener> {
    if let Some(preferred) = saved(state_dir)
        && let Ok(listener) = TcpListener::bind(("127.0.0.1", preferred)).await
    {
        return Ok(listener);
    }
    TcpListener::bind(("127.0.0.1", 0)).await
}

fn serve(listener: TcpListener, shared: Shared) -> JoinHandle<()> {
    let app = Router::new()
        .fallback(route)
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(shared);
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    })
}

fn past_ports(state_dir: &Path) -> Vec<u16> {
    std::fs::read_to_string(past_ports_file(state_dir))
        .unwrap_or_default()
        .split_whitespace()
        .filter_map(|p| p.parse::<u16>().ok())
        .filter(|p| *p > 1024)
        .collect()
}

fn remember(state_dir: &Path, port: u16) -> Vec<u16> {
    let mut past = past_ports(state_dir);
    let previous = saved(state_dir);
    if let Some(previous) = previous.filter(|p| *p != port && !past.contains(p)) {
        past.insert(0, previous);
    }
    past.retain(|p| *p != port);
    past.truncate(PAST_PORTS_KEPT);
    let _ = std::fs::create_dir_all(state_dir);
    if previous != Some(port) {
        let _ = std::fs::write(port_file(state_dir), format!("{port}\n"));
    }
    if past != past_ports(state_dir) {
        let text: String = past.iter().map(|p| format!("{p}\n")).collect();
        let _ = std::fs::write(past_ports_file(state_dir), text);
    }
    past
}

fn write_status_line(state_dir: &Path) {
    let _ = std::fs::create_dir_all(state_dir);
    let _ = std::fs::write(status_line_file(state_dir), STATUS_LINE_SCRIPT);
}

fn segments(path: &str) -> Vec<String> {
    let path = path.strip_prefix('/').unwrap_or(path);
    if path.is_empty() {
        return Vec::new();
    }
    path.split('/')
        .map(|s| percent_decode_str(s).decode_utf8_lossy().into_owned())
        .collect()
}

fn json_response(status: StatusCode, body: String) -> Response {
    let mut res = (status, body).into_response();
    res.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    res
}

fn empty(status: StatusCode) -> Response {
    status.into_response()
}

fn trusted(headers: &HeaderMap, port: u16) -> bool {
    if headers.contains_key(header::ORIGIN) {
        return false;
    }
    let Some(host) = headers.get(header::HOST).and_then(|h| h.to_str().ok()) else {
        return false;
    };
    let port = port.to_string();
    ["127.0.0.1", "localhost"].iter().any(|name| {
        host.strip_prefix(name)
            .and_then(|rest| rest.strip_prefix(':'))
            .is_some_and(|p| p == port)
    })
}

async fn route(
    State(shared): State<Shared>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !trusted(&headers, shared.port) {
        return empty(StatusCode::FORBIDDEN);
    }
    let segments = segments(uri.path());
    let tab_id = segments.get(1).cloned().unwrap_or_default();
    let first = segments.first().map(String::as_str);
    if first == Some("mcp") {
        return mcp_route(&shared, &method, &tab_id, &body).await;
    }
    if first == Some("watch") {
        return watch_route(&shared, &method, &tab_id).await;
    }
    if let Some(payload) = payload_of(&body) {
        let name = payload
            .get("hook_event_name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        if first == Some("status") {
            if !tab_id.is_empty() {
                let _ = shared.events.send(ServerEvent::Status { tab_id, payload });
            }
        } else if !tab_id.is_empty() && !name.is_empty() {
            let _ = shared.events.send(ServerEvent::Hook {
                tab_id,
                name,
                payload,
            });
        }
    }
    json_response(StatusCode::OK, "{}".to_owned())
}

fn payload_of(body: &[u8]) -> Option<Map<String, Value>> {
    let text = std::str::from_utf8(body).ok()?;
    if text.is_empty() {
        return Some(Map::new());
    }
    match serde_json::from_str(text).ok()? {
        Value::Object(map) => Some(map),
        _ => None,
    }
}

async fn mcp_route(shared: &Shared, method: &Method, tab_id: &str, body: &[u8]) -> Response {
    if method != Method::POST {
        return empty(StatusCode::METHOD_NOT_ALLOWED);
    }
    let sink = shared
        .sink
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let tools = shared
        .tools
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    match mcp::handle_body(body, tab_id, sink.as_ref(), tools.as_ref()).await {
        None => empty(StatusCode::ACCEPTED),
        Some(answer) => json_response(StatusCode::OK, answer.to_string()),
    }
}

async fn watch_route(shared: &Shared, method: &Method, id: &str) -> Response {
    if method != Method::GET {
        return empty(StatusCode::METHOD_NOT_ALLOWED);
    }
    let watches = shared.watches.read().unwrap_or_else(|e| e.into_inner()).clone();
    match watches.outcome(id) {
        Some(outcome) => json_response(StatusCode::OK, format!("{}\n", outcome.await)),
        None => json_response(
            StatusCode::NOT_FOUND,
            format!("{}\n", serde_json::json!({"status": "unknown", "error": format!("nenhuma espera \"{id}\"")})),
        ),
    }
}

#[cfg(test)]
mod tests {
    use axum::http::{HeaderMap, HeaderValue, header};

    use super::{segments, trusted};

    fn headers(host: Option<&'static str>, origin: Option<&'static str>) -> HeaderMap {
        let mut h = HeaderMap::new();
        if let Some(host) = host {
            h.insert(header::HOST, HeaderValue::from_static(host));
        }
        if let Some(origin) = origin {
            h.insert(header::ORIGIN, HeaderValue::from_static(origin));
        }
        h
    }

    #[test]
    fn only_loopback_host_on_our_port_without_origin_is_trusted() {
        assert!(trusted(&headers(Some("127.0.0.1:4321"), None), 4321));
        assert!(trusted(&headers(Some("localhost:4321"), None), 4321));
        assert!(!trusted(&headers(Some("127.0.0.1:4322"), None), 4321));
        assert!(!trusted(&headers(Some("127.0.0.1"), None), 4321));
        assert!(!trusted(&headers(Some("evil.example:4321"), None), 4321));
        assert!(!trusted(&headers(Some("localhost.evil:4321"), None), 4321));
        assert!(!trusted(&headers(None, None), 4321));
        assert!(!trusted(
            &headers(Some("127.0.0.1:4321"), Some("https://evil.example")),
            4321
        ));
        assert!(!trusted(&headers(Some("127.0.0.1:4321"), Some("null")), 4321));
    }

    #[test]
    fn path_segments_follow_dart_uri_semantics() {
        assert!(segments("/").is_empty());
        assert_eq!(segments("/hook/tab1"), ["hook", "tab1"]);
        assert_eq!(segments("/hook"), ["hook"]);
        assert_eq!(segments("/hook/tab%201/"), ["hook", "tab 1", ""]);
    }
}
