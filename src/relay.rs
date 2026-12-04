//! The CDP endpoint agents get (`bx ab`): a relay to Chrome that opens every tab an agent creates
//! in a window of its own. Chrome draws only the front tab of each window, so agents' tabs in one
//! shared window stalled in the background (no frames: screenshots timed out, clicks took ~5 s).
//! Alone in its window, a tab stays in front and keeps rendering even under other windows.
//! While Nand watches a handoff, it also holds back what would raise an agent's window over his
//! (a click, a tab switch): his keystrokes (a password, a code) would land in that page.

use anyhow::Result;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::StatusCode;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

pub struct Relay {
    /// What agents connect to, in place of Chrome's own `ws_url`.
    pub ws_url: String,
    /// Live views connected to this browser's screen; clicks are refused while above zero.
    pub watched: Arc<AtomicUsize>,
    task: JoinHandle<()>,
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.task.abort(); // open connections end with Chrome
    }
}

/// Bound before Chrome starts, so nothing can fail after it is running.
pub async fn bind() -> Result<TcpListener> {
    Ok(TcpListener::bind(("127.0.0.1", 0)).await?)
}

pub fn serve(listener: TcpListener, chrome_ws: &str) -> Relay {
    let port = listener.local_addr().map(|a| a.port()).unwrap_or_default();
    // ws://127.0.0.1:<chrome port>/devtools/browser/<id> -> same path on our port.
    let path = chrome_ws.split("://").nth(1).and_then(|r| r.find('/').map(|i| &r[i..])).unwrap_or("/");
    let ws_url = format!("ws://127.0.0.1:{port}{path}");
    let (upstream, path) = (chrome_ws.to_string(), path.to_string());
    let watched = Arc::new(AtomicUsize::new(0));
    let w = watched.clone();
    let task = tokio::spawn(async move {
        // Connections live in this task's set, so stopping the relay (Chrome closed) ends them too.
        let mut conns = tokio::task::JoinSet::new();
        loop {
            // An accept error (out of file handles) is temporary: never let it end the relay.
            let Ok((tcp, _)) = listener.accept().await else {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                continue;
            };
            while conns.try_join_next().is_some() {}
            let (upstream, path, w) = (upstream.clone(), path.clone(), w.clone());
            conns.spawn(async move {
                let _ = pipe(tcp, &upstream, &path, port, w).await;
            });
        }
    });
    Relay { ws_url, watched, task }
}

/// Chrome's own handshake checks, which the relay would otherwise bypass: the secret browser path,
/// no `Origin` (a web page's WebSocket always sends one), and a local `Host` (DNS rebinding).
fn allowed(req: &Request, path: &str, port: u16) -> bool {
    let host = req.headers().get("host").and_then(|h| h.to_str().ok()).unwrap_or_default();
    req.uri().path() == path
        && !req.headers().contains_key("origin")
        && [format!("127.0.0.1:{port}"), format!("localhost:{port}")].iter().any(|h| h == host)
}

async fn pipe(tcp: TcpStream, upstream: &str, path: &str, port: u16, watched: Arc<AtomicUsize>) -> Result<()> {
    // Full-page screenshots arrive as one large message; Chrome's own cap is 256 MB.
    let config = WebSocketConfig::default().max_message_size(Some(256 << 20)).max_frame_size(Some(256 << 20));
    let check = |req: &Request, resp: Response| {
        if allowed(req, path, port) {
            return Ok(resp);
        }
        let mut no = ErrorResponse::new(Some("forbidden".into()));
        *no.status_mut() = StatusCode::FORBIDDEN;
        Err(no)
    };
    let handshake = async {
        let agent = tokio_tungstenite::accept_hdr_async_with_config(tcp, check, Some(config)).await?;
        let (chrome, _) = tokio_tungstenite::connect_async_with_config(upstream, Some(config), false).await?;
        anyhow::Ok((agent, chrome))
    };
    let (agent, chrome) = tokio::time::timeout(std::time::Duration::from_secs(10), handshake).await??;
    let (to_agent, mut from_agent) = agent.split();
    let (mut to_chrome, mut from_chrome) = chrome.split();
    let to_agent = tokio::sync::Mutex::new(to_agent); // Chrome's replies and our refusals
    let up = async {
        while let Some(Ok(m)) = from_agent.next().await {
            if watched.load(Ordering::SeqCst) > 0 {
                if let Some(no) = refused(&m).or_else(|| kept_back(&m)) {
                    if to_agent.lock().await.send(no).await.is_err() {
                        break;
                    }
                    continue;
                }
            }
            if to_chrome.send(own_window(m)).await.is_err() {
                break;
            }
        }
        let _ = to_chrome.close().await;
    };
    let down = async {
        while let Some(Ok(m)) = from_chrome.next().await {
            if to_agent.lock().await.send(m).await.is_err() {
                break;
            }
        }
        let _ = to_agent.lock().await.close().await;
    };
    tokio::select! {
        _ = up => {}
        _ = down => {}
    }
    Ok(())
}

/// A click or touch that starts on a page (it raises that page's window) gets an error reply in
/// place of reaching Chrome.
fn refused(m: &Message) -> Option<Message> {
    let Message::Text(text) = m else { return None };
    if !text.contains("Input.dispatch") {
        return None;
    }
    let v: Value = serde_json::from_str(text).ok()?;
    let press = match (v["method"].as_str()?, v["params"]["type"].as_str()?) {
        ("Input.dispatchMouseEvent", "mousePressed") | ("Input.dispatchTouchEvent", "touchStart") => true,
        _ => false,
    };
    if !press {
        return None;
    }
    let message = "Nand is typing in a handoff on this browser, so clicks wait until he is done; retry in a minute";
    let mut no = json!({ "id": v["id"], "error": { "code": -32000, "message": message } });
    if let Some(s) = v.get("sessionId") {
        no["sessionId"] = s.clone();
    }
    Some(Message::text(no.to_string()))
}

/// Bringing a tab to the front (agent-browser's tab switch) gets an empty success in place of
/// reaching Chrome: each agent tab renders in its own window, so none needs to be in front, and
/// agent-browser tracks its current tab itself.
fn kept_back(m: &Message) -> Option<Message> {
    let Message::Text(text) = m else { return None };
    if !text.contains("activateTarget") && !text.contains("bringToFront") {
        return None;
    }
    let v: Value = serde_json::from_str(text).ok()?;
    match v["method"].as_str()? {
        "Target.activateTarget" | "Page.bringToFront" => {}
        _ => return None,
    }
    let mut ok = json!({ "id": v["id"], "result": {} });
    if let Some(s) = v.get("sessionId") {
        ok["sessionId"] = s.clone();
    }
    Some(Message::text(ok.to_string()))
}

/// `Target.createTarget` from an agent opens a new window instead of a tab in the focused one.
fn own_window(m: Message) -> Message {
    let Message::Text(text) = &m else { return m };
    if !text.contains("Target.createTarget") {
        return m;
    }
    let Ok(mut v) = serde_json::from_str::<Value>(text) else { return m };
    if v["method"] != "Target.createTarget" || v.get("sessionId").is_some() {
        return m;
    }
    v["params"]["newWindow"] = json!(true);
    Message::text(v.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_browser_level_create_target_is_rewritten() {
        let out = |s: &str| match own_window(Message::text(s)) {
            Message::Text(t) => serde_json::from_str::<Value>(&t).unwrap(),
            _ => unreachable!(),
        };
        assert_eq!(out(r#"{"id":1,"method":"Target.createTarget","params":{"url":"about:blank"}}"#)["params"]["newWindow"], true);
        assert_eq!(out(r#"{"id":2,"method":"Target.createTarget"}"#)["params"]["newWindow"], true);
        assert!(out(r#"{"id":3,"method":"Target.createTarget","params":{},"sessionId":"S"}"#)["params"].get("newWindow").is_none());
        assert!(out(r#"{"id":4,"method":"Runtime.evaluate","params":{"expression":"'Target.createTarget'"}}"#)["params"].get("newWindow").is_none());
    }

    #[test]
    fn only_presses_are_refused() {
        let no = |s: &str| refused(&Message::text(s)).map(|m| serde_json::from_str::<Value>(m.to_text().unwrap()).unwrap());
        let r = no(r#"{"id":7,"sessionId":"S","method":"Input.dispatchMouseEvent","params":{"type":"mousePressed","x":1,"y":2}}"#).unwrap();
        assert_eq!((r["id"].clone(), r["sessionId"].clone()), (json!(7), json!("S")));
        assert!(r["error"]["message"].as_str().unwrap().contains("handoff"));
        assert!(no(r#"{"id":8,"method":"Input.dispatchTouchEvent","params":{"type":"touchStart","touchPoints":[]}}"#).is_some());
        assert!(no(r#"{"id":9,"method":"Input.dispatchMouseEvent","params":{"type":"mouseMoved","x":1,"y":2}}"#).is_none());
        assert!(no(r#"{"id":10,"method":"Input.dispatchKeyEvent","params":{"type":"keyDown"}}"#).is_none());
        let kept = |s: &str| kept_back(&Message::text(s)).map(|m| serde_json::from_str::<Value>(m.to_text().unwrap()).unwrap());
        assert_eq!(kept(r#"{"id":11,"method":"Target.activateTarget","params":{"targetId":"T"}}"#).unwrap(), json!({ "id": 11, "result": {} }));
        assert_eq!(kept(r#"{"id":12,"sessionId":"S","method":"Page.bringToFront"}"#).unwrap()["sessionId"], "S");
        assert!(kept(r#"{"id":13,"method":"Runtime.evaluate","params":{"expression":"'Page.bringToFront'"}}"#).is_none());
    }

    #[test]
    fn only_local_clients_with_the_secret_path_get_in() {
        let req = |path: &str, host: &str, origin: Option<&str>| {
            let mut b = Request::builder().uri(path).header("host", host);
            if let Some(o) = origin {
                b = b.header("origin", o);
            }
            b.body(()).unwrap()
        };
        let p = "/devtools/browser/abc";
        assert!(allowed(&req(p, "127.0.0.1:9", None), p, 9));
        assert!(allowed(&req(p, "localhost:9", None), p, 9));
        assert!(!allowed(&req("/devtools/browser/x", "127.0.0.1:9", None), p, 9));
        assert!(!allowed(&req(p, "127.0.0.1:9", Some("https://evil.example")), p, 9));
        assert!(!allowed(&req(p, "evil.example:9", None), p, 9));
    }
}
