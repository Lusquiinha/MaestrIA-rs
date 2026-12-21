mod common;

use std::sync::Arc;

use common::start;
use mx_claude::mcp::BoxFuture;
use mx_claude::{WatchOutcomes, new_watch_id, watch_url};
use serde_json::{Value, json};

struct Ready;

impl WatchOutcomes for Ready {
    fn outcome(&self, id: &str) -> Option<BoxFuture<'static, Value>> {
        let id = id.to_owned();
        (id != "gone").then(|| Box::pin(async move { json!({"status": "matched", "id": id}) }) as BoxFuture<'static, Value>)
    }
}

async fn get(url: &str) -> (u16, String) {
    let res = reqwest::get(url).await.expect("request");
    (res.status().as_u16(), res.text().await.expect("body"))
}

#[tokio::test]
async fn a_watch_url_answers_the_outcome_as_one_json_line() {
    let state = tempfile::tempdir().unwrap();
    let (server, _rx) = start(state.path()).await;
    let (status, _) = get(&watch_url(server.port(), "watch_00000000")).await;
    assert_eq!(status, 404);
    server.set_watches(Arc::new(Ready));
    let (status, body) = get(&watch_url(server.port(), "watch_1")).await;
    assert_eq!(status, 200);
    assert!(body.ends_with("}\n") && !body.trim_end().contains('\n'));
    assert_eq!(serde_json::from_str::<Value>(&body).unwrap(), json!({"status": "matched", "id": "watch_1"}));
    let (status, body) = get(&watch_url(server.port(), "gone")).await;
    assert_eq!(status, 404);
    assert!(body.contains("nenhuma espera"));
}

#[test]
fn watch_ids_are_short_and_distinct() {
    let (a, b) = (new_watch_id(), new_watch_id());
    assert!(a.starts_with("watch_") && a.len() == 14);
    assert_ne!(a, b);
}
