use crate::config::AppState;
use crate::db::ConfigUpdate;
use crate::models::WsMessage;
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    response::IntoResponse,
};
use futures::{sink::SinkExt, stream::StreamExt};
use tokio::sync::broadcast;

pub async fn websocket_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
) -> impl IntoResponse {
    ws.on_upgrade(|socket| handle_socket(socket, state))
}

async fn handle_socket(socket: WebSocket, state: AppState) {
    let (mut sender, mut receiver) = socket.split();
    let mut rx: Option<broadcast::Receiver<ConfigUpdate>> = None;
    let mut current_namespace: Option<String> = None;

    while let Some(Ok(msg)) = receiver.next().await {
        match msg {
            Message::Text(text) => {
                if let Ok(ws_msg) = serde_json::from_str::<WsMessage>(&text) {
                    match ws_msg.action.as_str() {
                        "subscribe" => {
                            let token = ws_msg.payload
                                .get("token")
                                .and_then(|v| v.as_str());

                            if let Some(token) = token {
                                match crate::db::validate_token(&state.db_pool, token).await {
                                    Ok((ns, _)) => {
                                        let tx = state.notification_hub.get_or_create_sender(&ns);
                                        rx = Some(tx.subscribe());
                                        current_namespace = Some(ns.clone());

                                        let response = serde_json::json!({
                                            "action": "subscribed",
                                            "payload": { "namespace": ns }
                                        });
                                        let _ = sender.send(Message::Text(response.to_string())).await;

                                        let snapshot = crate::db::get_config_snapshot(
                                            &state.db_pool,
                                            &ns,
                                        ).await;

                                        if let Ok(snapshot) = snapshot {
                                            let init_msg = serde_json::json!({
                                                "action": "init",
                                                "payload": snapshot
                                            });
                                            let _ = sender.send(Message::Text(init_msg.to_string())).await;
                                        }
                                    }
                                    Err(e) => {
                                        let error = serde_json::json!({
                                            "action": "error",
                                            "payload": { "message": e.to_string() }
                                        });
                                        let _ = sender.send(Message::Text(error.to_string())).await;
                                    }
                                }
                            }
                        }
                        "unsubscribe" => {
                            rx = None;
                            current_namespace = None;
                            let response = serde_json::json!({
                                "action": "unsubscribed"
                            });
                            let _ = sender.send(Message::Text(response.to_string())).await;
                        }
                        "ping" => {
                            let _ = sender.send(Message::Text(
                                serde_json::json!({ "action": "pong" }).to_string(),
                            )).await;
                        }
                        _ => {}
                    }
                }
            }
            Message::Close(_) => break,
            _ => {}
        }

        if let Some(ref mut receiver) = rx {
            if let Ok(update) = receiver.try_recv() {
                let msg = serde_json::json!({
                    "action": "update",
                    "payload": update
                });
                if sender.send(Message::Text(msg.to_string())).await.is_err() {
                    break;
                }
            }
        }
    }

    tracing::debug!("WebSocket connection closed for namespace: {:?}", current_namespace);
}
