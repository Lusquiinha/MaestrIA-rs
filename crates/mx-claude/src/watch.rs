use rand::RngCore;
use serde_json::Value;

use crate::mcp::BoxFuture;

pub trait WatchOutcomes: Send + Sync {
    fn outcome(&self, id: &str) -> Option<BoxFuture<'static, Value>>;
}

pub struct NoWatches;

impl WatchOutcomes for NoWatches {
    fn outcome(&self, _: &str) -> Option<BoxFuture<'static, Value>> {
        None
    }
}

pub fn new_watch_id() -> String {
    let mut bytes = [0u8; 4];
    rand::rng().fill_bytes(&mut bytes);
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!("watch_{hex}")
}

pub fn watch_url(port: u16, id: &str) -> String {
    format!("http://127.0.0.1:{port}/watch/{id}")
}
