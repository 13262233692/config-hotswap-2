use futures_util::{StreamExt, SinkExt};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_tungstenite::{connect_async, tungstenite::protocol::Message};

const DEFAULT_SERVER_URL: &str = "http://localhost:8080";
const DEFAULT_NAMESPACE: &str = "default";
const DEFAULT_TOKEN: &str = "sk_bd52b1edab9145afb5f2ed3da535d498";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigEntry {
    pub key: String,
    pub value: serde_json::Value,
    pub version: i64,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigUpdate {
    pub key: String,
    pub value: serde_json::Value,
    pub version: i64,
    pub operation: String,
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct WsMessage {
    action: String,
    payload: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SubscribePayload {
    namespace: String,
    token: String,
}

pub type ChangeCallback = Arc<dyn Fn(&str, &serde_json::Value, &str) + Send + Sync>;

pub struct ConfigHotswap {
    server_url: String,
    namespace: String,
    token: String,
    config: Arc<Mutex<HashMap<String, serde_json::Value>>>,
    version: Arc<Mutex<i64>>,
    listeners: Arc<Mutex<HashMap<String, Vec<ChangeCallback>>>>,
    shutdown_tx: Option<mpsc::Sender<()>>,
}

impl ConfigHotswap {
    pub fn new(
        server_url: String,
        namespace: String,
        token: String,
    ) -> Self {
        Self {
            server_url,
            namespace,
            token,
            config: Arc::new(Mutex::new(HashMap::new())),
            version: Arc::new(Mutex::new(0)),
            listeners: Arc::new(Mutex::new(HashMap::new())),
            shutdown_tx: None,
        }
    }

    pub async fn init(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.load_snapshot().await?;
        self.start_websocket().await?;
        Ok(())
    }

    async fn load_snapshot(&self) -> Result<(), Box<dyn std::error::Error>> {
        let client = reqwest::Client::new();
        let url = format!("{}/api/v1/sdk/snapshot", self.server_url);

        let response = client
            .get(&url)
            .header("X-Config-Token", &self.token)
            .header("X-Namespace", &self.namespace)
            .query(&[("namespace", &self.namespace)])
            .send()
            .await?;

        let entries: Vec<ConfigEntry> = response.json().await?;

        let mut config = self.config.lock().unwrap();
        let mut version = self.version.lock().unwrap();

        for entry in entries {
            config.insert(entry.key.clone(), entry.value.clone());
            if entry.version > *version {
                *version = entry.version;
            }
        }

        println!("[ConfigHotswap] Loaded {} config entries", entries.len());
        Ok(())
    }

    async fn start_websocket(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let ws_url = self.server_url
            .replace("http://", "ws://")
            .replace("https://", "wss://");
        let ws_url = format!("{}/ws", ws_url);

        let config = self.config.clone();
        let version = self.version.clone();
        let listeners = self.listeners.clone();
        let namespace = self.namespace.clone();
        let token = self.token.clone();
        let server_url = self.server_url.clone();

        let (shutdown_tx, mut shutdown_rx) = mpsc::channel::<()>(1);
        self.shutdown_tx = Some(shutdown_tx);

        tokio::spawn(async move {
            let mut reconnect_attempts = 0;
            let max_attempts = 10;

            loop {
                tokio::select! {
                    _ = shutdown_rx.recv() => {
                        println!("[ConfigHotswap] Shutting down WebSocket");
                        break;
                    }
                    result = connect_async(&ws_url) => {
                        match result {
                            Ok((ws_stream, _)) => {
                                println!("[ConfigHotswap] WebSocket connected");
                                reconnect_attempts = 0;

                                let (mut write, mut read) = ws_stream.split();

                                let subscribe_msg = WsMessage {
                                    action: "subscribe".to_string(),
                                    payload: serde_json::to_value(SubscribePayload {
                                        namespace: namespace.clone(),
                                        token: token.clone(),
                                    }).unwrap(),
                                };

                                let _ = write.send(Message::Text(
                                    serde_json::to_string(&subscribe_msg).unwrap()
                                )).await;

                                loop {
                                    tokio::select! {
                                        _ = shutdown_rx.recv() => break,
                                        msg = read.next() => {
                                            match msg {
                                                Some(Ok(Message::Text(text))) => {
                                                    if let Ok(ws_msg) = serde_json::from_str::<WsMessage>(&text) {
                                                        Self::handle_message(
                                                            ws_msg,
                                                            &config,
                                                            &version,
                                                            &listeners,
                                                        ).await;
                                                    }
                                                }
                                                Some(Ok(Message::Close(_))) => break,
                                                Some(Err(e)) => {
                                                    println!("[ConfigHotswap] WebSocket error: {}", e);
                                                    break;
                                                }
                                                None => break,
                                                _ => {}
                                            }
                                        }
                                    }
                                }
                            }
                            Err(e) => {
                                println!("[ConfigHotswap] WebSocket connect error: {}", e);
                            }
                        }

                        reconnect_attempts += 1;
                        if reconnect_attempts >= max_attempts {
                            println!("[ConfigHotswap] Max reconnect attempts reached, falling back to long polling");
                            Self::start_long_polling(
                                &server_url,
                                &namespace,
                                &token,
                                &config,
                                &version,
                                &listeners,
                            ).await;
                            break;
                        }

                        let delay = Duration::from_millis(
                            std::cmp::min(1000 * (1 << reconnect_attempts), 30000) as u64
                        );
                        println!("[ConfigHotswap] Reconnecting in {:?} (attempt {})", delay, reconnect_attempts);
                        tokio::sleep(delay).await;
                    }
                }
            }
        });

        Ok(())
    }

    async fn handle_message(
        msg: WsMessage,
        config: &Arc<Mutex<HashMap<String, serde_json::Value>>>,
        version: &Arc<Mutex<i64>>,
        listeners: &Arc<Mutex<HashMap<String, Vec<ChangeCallback>>>>,
    ) {
        match msg.action.as_str() {
            "init" => {
                if let Ok(entries) = serde_json::from_value::<Vec<ConfigEntry>>(msg.payload) {
                    let mut cfg = config.lock().unwrap();
                    let mut ver = version.lock().unwrap();
                    for entry in entries {
                        cfg.insert(entry.key.clone(), entry.value);
                        if entry.version > *ver {
                            *ver = entry.version;
                        }
                    }
                }
            }
            "update" => {
                if let Ok(update) = serde_json::from_value::<ConfigUpdate>(msg.payload) {
                    let mut cfg = config.lock().unwrap();
                    let mut ver = version.lock().unwrap();

                    if update.operation == "delete" {
                        cfg.remove(&update.key);
                    } else {
                        cfg.insert(update.key.clone(), update.value.clone());
                    }

                    if update.version > *ver {
                        *ver = update.version;
                    }

                    println!("[ConfigHotswap] Config updated: {} (v{})", update.key, update.version);

                    let listeners_map = listeners.lock().unwrap();
                    if let Some(cbs) = listeners_map.get(&update.key) {
                        for cb in cbs {
                            cb(&update.key, &update.value, &update.operation);
                        }
                    }
                    if let Some(cbs) = listeners_map.get("*") {
                        for cb in cbs {
                            cb(&update.key, &update.value, &update.operation);
                        }
                    }
                }
            }
            "subscribed" => {
                println!("[ConfigHotswap] Subscribed to namespace");
            }
            "error" => {
                println!("[ConfigHotswap] Server error: {:?}", msg.payload);
            }
            _ => {}
        }
    }

    async fn start_long_polling(
        server_url: &str,
        namespace: &str,
        token: &str,
        config: &Arc<Mutex<HashMap<String, serde_json::Value>>>,
        version: &Arc<Mutex<i64>>,
        listeners: &Arc<Mutex<HashMap<String, Vec<ChangeCallback>>>>,
    ) {
        println!("[ConfigHotswap] Starting long polling");
        let client = reqwest::Client::new();
        let url = format!("{}/api/v1/sdk/long-poll", server_url);

        loop {
            let current_version = *version.lock().unwrap();
            let result = client
                .get(&url)
                .header("X-Config-Token", token)
                .header("X-Namespace", namespace)
                .query(&[
                    ("namespace", namespace),
                    ("version", &current_version.to_string()),
                    ("wait", "300"),
                ])
                .timeout(Duration::from_secs(310))
                .send()
                .await;

            match result {
                Ok(resp) => {
                    if let Ok(data) = resp.json::<serde_json::Value>().await {
                        if data.get("has_changes").and_then(|v| v.as_bool()).unwrap_or(false) {
                            if let Some(updates) = data.get("updates").and_then(|v| v.as_array()) {
                                for update in updates {
                                    if let (Some(key), Some(value), Some(operation), Some(ver)) = (
                                        update.get("key").and_then(|v| v.as_str()),
                                        update.get("value"),
                                        update.get("operation").and_then(|v| v.as_str()),
                                        update.get("version").and_then(|v| v.as_i64()),
                                    ) {
                                        let mut cfg = config.lock().unwrap();
                                        let mut current_ver = version.lock().unwrap();

                                        if operation == "delete" {
                                            cfg.remove(key);
                                        } else {
                                            cfg.insert(key.to_string(), value.clone());
                                        }

                                        if ver > *current_ver {
                                            *current_ver = ver;
                                        }

                                        let listeners_map = listeners.lock().unwrap();
                                        if let Some(cbs) = listeners_map.get(key) {
                                            for cb in cbs {
                                                cb(key, value, operation);
                                            }
                                        }
                                        if let Some(cbs) = listeners_map.get("*") {
                                            for cb in cbs {
                                                cb(key, value, operation);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                Err(e) => {
                    println!("[ConfigHotswap] Long poll error: {}", e);
                    tokio::sleep(Duration::from_secs(5)).await;
                }
            }
        }
    }

    pub fn get(&self, key: &str) -> Option<serde_json::Value> {
        self.config.lock().unwrap().get(key).cloned()
    }

    pub fn get_or_default(&self, key: &str, default: serde_json::Value) -> serde_json::Value {
        self.config.lock().unwrap().get(key).cloned().unwrap_or(default)
    }

    pub fn get_all(&self) -> HashMap<String, serde_json::Value> {
        self.config.lock().unwrap().clone()
    }

    pub fn get_version(&self) -> i64 {
        *self.version.lock().unwrap()
    }

    pub fn on_change<F>(&self, key: &str, callback: F)
    where
        F: Fn(&str, &serde_json::Value, &str) + Send + Sync + 'static,
    {
        let mut listeners = self.listeners.lock().unwrap();
        listeners
            .entry(key.to_string())
            .or_insert_with(Vec::new)
            .push(Arc::new(callback));
    }

    pub fn on_any_change<F>(&self, callback: F)
    where
        F: Fn(&str, &serde_json::Value, &str) + Send + Sync + 'static,
    {
        self.on_change("*", callback);
    }

    pub fn close(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.try_send(());
        }
    }
}
