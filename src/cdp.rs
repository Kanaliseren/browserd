//! A small Chrome DevTools Protocol client over one WebSocket (from cloud-browser's sidecar).
//! It never sends `Runtime.enable`; `Runtime.evaluate` works without it.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::{Mutex, mpsc, oneshot};
use tokio_tungstenite::tungstenite::Message;

type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value>>>>>;

pub struct Cdp {
    out: mpsc::UnboundedSender<Message>,
    pending: Pending,
    next_id: AtomicU64,
}

impl Cdp {
    pub async fn connect(url: &str) -> Result<Arc<Self>> {
        let (ws, _) = tokio_tungstenite::connect_async(url).await?;
        let (mut sink, mut stream) = ws.split();
        let (out, mut out_rx) = mpsc::unbounded_channel::<Message>();
        let pending: Pending = Arc::default();
        tokio::spawn(async move {
            while let Some(msg) = out_rx.recv().await {
                if sink.send(msg).await.is_err() {
                    break;
                }
            }
        });
        let p = pending.clone();
        tokio::spawn(async move {
            while let Some(Ok(msg)) = stream.next().await {
                let Message::Text(text) = msg else { continue };
                let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
                let Some(id) = v.get("id").and_then(Value::as_u64) else { continue };
                if let Some(tx) = p.lock().await.remove(&id) {
                    let _ = tx.send(match v.get("error") {
                        Some(err) => Err(anyhow!("CDP error: {err}")),
                        None => Ok(v.get("result").cloned().unwrap_or(Value::Null)),
                    });
                }
            }
            for (_, tx) in p.lock().await.drain() {
                let _ = tx.send(Err(anyhow!("CDP connection closed")));
            }
        });
        Ok(Arc::new(Cdp { out, pending, next_id: AtomicU64::new(1) }))
    }

    pub async fn call(&self, method: &str, params: Value, session: Option<&str>) -> Result<Value> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let mut msg = json!({ "id": id, "method": method, "params": params });
        if let Some(s) = session {
            msg["sessionId"] = json!(s);
        }
        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(id, tx);
        self.out.send(Message::text(msg.to_string()))?;
        let reply = tokio::time::timeout(Duration::from_secs(20), rx).await;
        self.pending.lock().await.remove(&id);
        reply.map_err(|_| anyhow!("CDP {method} got no answer in 20 s"))??
    }

    /// Page targets (tabs) as `Target.getTargets` reports them.
    pub async fn pages(&self) -> Result<Vec<Value>> {
        let t = self.call("Target.getTargets", json!({}), None).await?;
        Ok(t["targetInfos"].as_array().into_iter().flatten().filter(|t| t["type"] == "page").cloned().collect())
    }

    /// Evaluates `expr` in a tab's main world and returns its value.
    pub async fn eval(&self, target_id: &str, expr: &str) -> Result<Value> {
        let a = self.call("Target.attachToTarget", json!({ "targetId": target_id, "flatten": true }), None).await?;
        let session = a["sessionId"].as_str().context("no session id")?.to_string();
        let r = self
            .call("Runtime.evaluate", json!({ "expression": expr, "returnByValue": true }), Some(&session))
            .await;
        let _ = self.call("Target.detachFromTarget", json!({ "sessionId": session }), None).await;
        Ok(r?["result"]["value"].clone())
    }
}
