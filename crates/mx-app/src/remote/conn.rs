use std::collections::HashMap;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{self, Message};

use super::model::Host;

pub type Reply = Result<Value, String>;

pub enum Inbound {
    Online,
    Offline { why: String, unauthorized: bool },
    Event { name: String, data: Value },
}

struct Call {
    method: String,
    params: Value,
    reply: oneshot::Sender<Reply>,
}

pub struct Conn {
    calls: mpsc::UnboundedSender<Call>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Conn {
    fn drop(&mut self) {
        self.task.abort();
    }
}

const CALL_TIMEOUT: Duration = Duration::from_secs(75);

impl Conn {
    pub fn start(host: &Host, rt: &tokio::runtime::Handle, inbound: async_channel::Sender<Inbound>) -> Conn {
        let (calls, rx) = mpsc::unbounded_channel();
        let task = rt.spawn(run(host.address.clone(), host.token.clone(), rx, inbound));
        Conn { calls, task }
    }

    pub fn call(&self, method: &str, params: Value) -> oneshot::Receiver<Reply> {
        let (reply, rx) = oneshot::channel();
        let call = Call { method: method.to_owned(), params, reply };
        if let Err(mpsc::error::SendError(call)) = self.calls.send(call) {
            let _ = call.reply.send(Err("sem conexão com o computador".into()));
        }
        rx
    }
}

async fn run(address: String, token: String, mut calls: mpsc::UnboundedReceiver<Call>, inbound: async_channel::Sender<Inbound>) {
    let mut backoff = 1u64;
    loop {
        let why = match connect(&address, &token).await {
            Ok(ws) => {
                backoff = 1;
                if inbound.send(Inbound::Online).await.is_err() {
                    return;
                }
                if !serve(ws, &mut calls, &inbound).await {
                    return;
                }
                Inbound::Offline { why: "a conexão caiu".into(), unauthorized: false }
            }
            Err(e) => e,
        };
        let unauthorized = matches!(why, Inbound::Offline { unauthorized: true, .. });
        if inbound.send(why).await.is_err() {
            return;
        }
        let wait = tokio::time::sleep(Duration::from_secs(if unauthorized { 3600 } else { backoff }));
        tokio::pin!(wait);
        loop {
            tokio::select! {
                () = &mut wait => break,
                call = calls.recv() => match call {
                    Some(c) => { let _ = c.reply.send(Err("sem conexão com o computador".into())); }
                    None => return,
                },
            }
        }
        backoff = (backoff * 2).min(30);
    }
}

type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn connect(address: &str, token: &str) -> Result<Ws, Inbound> {
    let offline = |why: String| Inbound::Offline { why, unauthorized: false };
    let mut req = format!("ws://{address}/ws").into_client_request().map_err(|e| offline(e.to_string()))?;
    let auth = format!("Bearer {token}").parse().map_err(|_| offline("chave inválida".into()))?;
    req.headers_mut().insert("authorization", auth);
    let attempt = tokio::time::timeout(Duration::from_secs(8), tokio_tungstenite::connect_async(req)).await;
    match attempt {
        Err(_) => Err(offline(format!("{address} não respondeu"))),
        Ok(Ok((ws, _))) => Ok(ws),
        Ok(Err(tungstenite::Error::Http(r))) if r.status() == 401 => Err(Inbound::Offline {
            why: "este computador não está mais pareado: pareie de novo".into(),
            unauthorized: true,
        }),
        Ok(Err(e)) => Err(offline(format!("sem conexão com {address} ({e})"))),
    }
}

async fn serve(mut ws: Ws, calls: &mut mpsc::UnboundedReceiver<Call>, inbound: &async_channel::Sender<Inbound>) -> bool {
    let mut pending: HashMap<u64, (oneshot::Sender<Reply>, tokio::time::Instant)> = HashMap::new();
    let mut next = 0u64;
    let mut tick = tokio::time::interval(Duration::from_secs(5));
    let alive = loop {
        tokio::select! {
            msg = ws.next() => match msg {
                Some(Ok(Message::Text(text))) => {
                    let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
                    if let Some(id) = v.get("id").and_then(Value::as_u64) {
                        if let Some((reply, _)) = pending.remove(&id) {
                            let r = match v.get("error").filter(|e| !e.is_null()) {
                                Some(e) => Err(e.as_str().map_or_else(|| e.to_string(), str::to_owned)),
                                None => Ok(v.get("result").cloned().unwrap_or(Value::Null)),
                            };
                            let _ = reply.send(r);
                        }
                    } else if let Some(name) = v.get("event").and_then(Value::as_str) {
                        let data = v.get("data").cloned().unwrap_or(Value::Null);
                        if inbound.send(Inbound::Event { name: name.to_owned(), data }).await.is_err() {
                            break false;
                        }
                    }
                }
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break true,
                Some(Ok(_)) => {}
            },
            call = calls.recv() => {
                let Some(c) = call else { break false };
                next += 1;
                let frame = json!({ "id": next, "method": c.method, "params": c.params }).to_string();
                if ws.send(Message::text(frame)).await.is_err() {
                    let _ = c.reply.send(Err("a conexão caiu".into()));
                    break true;
                }
                pending.insert(next, (c.reply, tokio::time::Instant::now()));
            },
            _ = tick.tick() => {
                let late: Vec<u64> = pending.iter().filter(|(_, (_, at))| at.elapsed() > CALL_TIMEOUT).map(|(id, _)| *id).collect();
                for id in late {
                    if let Some((reply, _)) = pending.remove(&id) {
                        let _ = reply.send(Err("o computador demorou demais pra responder".into()));
                    }
                }
            },
        }
    };
    for (_, (reply, _)) in pending.drain() {
        let _ = reply.send(Err("a conexão caiu".into()));
    }
    alive
}

pub async fn pair(address: &str, code: &str, device: &str) -> Result<Host, String> {
    let client = reqwest::Client::builder().timeout(Duration::from_secs(6)).build().map_err(|e| e.to_string())?;
    let base = format!("http://{address}");
    let hello: Value = client
        .get(format!("{base}/hello"))
        .send()
        .await
        .map_err(|_| format!("não deu pra falar com {address}: confira o endereço, se a Maestria está aberta lá e a Tailscale"))?
        .json()
        .await
        .map_err(|_| "esse endereço não é a Maestria Remote".to_owned())?;
    if hello.get("service").and_then(Value::as_str) != Some("maestria-remote") {
        return Err("esse endereço não é a Maestria Remote".into());
    }
    let res = client
        .post(format!("{base}/pair"))
        .json(&json!({ "code": code, "device": device }))
        .send()
        .await
        .map_err(|e| format!("o pareamento falhou: {e}"))?;
    let ok = res.status().is_success();
    let body: Value = res.json().await.unwrap_or(Value::Null);
    let text = |k: &str| body.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
    if !ok {
        let e = text("error");
        return Err(if e.is_empty() { "o pareamento falhou".into() } else { e });
    }
    Ok(Host { address: address.to_owned(), token: text("token"), name: text("host"), app: text("app") })
}
