use crate::auth::SdkAuth;
use crate::config::AppState;
use crate::errors::ApiResult;
use crate::models::ConfigSnapshot;
use axum::{
    extract::{Query, State},
    Json,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::Duration;

#[derive(Debug, Deserialize)]
pub struct LongPollQuery {
    pub namespace: Option<String>,
    pub version: Option<i64>,
    pub wait: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct LongPollResponse {
    pub updates: Vec<ConfigUpdateEvent>,
    pub current_version: i64,
    pub namespace: String,
    pub has_changes: bool,
}

#[derive(Debug, Serialize, Clone)]
pub struct ConfigUpdateEvent {
    pub key: String,
    pub value: serde_json::Value,
    pub version: i64,
    pub operation: String,
    pub timestamp: chrono::DateTime<chrono::Utc>,
}

pub async fn long_poll(
    State(state): State<AppState>,
    sdk_auth: SdkAuth,
    Query(params): Query<LongPollQuery>,
) -> ApiResult<Json<LongPollResponse>> {
    let namespace = params.namespace.unwrap_or_else(|| sdk_auth.namespace.clone());
    let wait_timeout = params.wait.unwrap_or(state.long_poll_timeout);
    let client_version = params.version.unwrap_or(0);

    let snapshot = crate::db::get_config_snapshot(&state.db_pool, &namespace).await?;

    let latest_version = snapshot.iter().map(|c| c.version).max().unwrap_or(0);

    if latest_version > client_version {
        let updates = snapshot
            .into_iter()
            .map(|c| ConfigUpdateEvent {
                key: c.key,
                value: c.value,
                version: c.version,
                operation: "update".to_string(),
                timestamp: c.updated_at,
            })
            .collect();

        return Ok(Json(LongPollResponse {
            updates,
            current_version: latest_version,
            namespace: namespace.clone(),
            has_changes: true,
        }));
    }

    let tx = state.notification_hub.get_or_create_sender(&namespace);
    let mut rx = tx.subscribe();

    let timeout = Duration::from_secs(wait_timeout);
    let start = std::time::Instant::now();

    let mut collected_updates: HashMap<String, ConfigUpdateEvent> = HashMap::new();
    let mut highest_version = latest_version;

    loop {
        if start.elapsed() >= timeout {
            break;
        }

        let remaining = timeout - start.elapsed();
        match tokio::time::timeout(remaining, rx.recv()).await {
            Ok(Ok(update)) => {
                highest_version = highest_version.max(update.version);
                collected_updates.insert(
                    update.key.clone(),
                    ConfigUpdateEvent {
                        key: update.key,
                        value: update.value,
                        version: update.version,
                        operation: update.operation,
                        timestamp: update.timestamp,
                    },
                );

                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            Ok(Err(_)) => break,
            Err(_) => break,
        }
    }

    if !collected_updates.is_empty() {
        let updates: Vec<_> = collected_updates.into_values().collect();
        Ok(Json(LongPollResponse {
            updates,
            current_version: highest_version,
            namespace: namespace.clone(),
            has_changes: true,
        }))
    } else {
        Ok(Json(LongPollResponse {
            updates: Vec::new(),
            current_version: latest_version,
            namespace: namespace.clone(),
            has_changes: false,
        }))
    }
}

pub async fn get_snapshot(
    State(state): State<AppState>,
    sdk_auth: SdkAuth,
    Query(params): Query<LongPollQuery>,
) -> ApiResult<Json<Vec<ConfigSnapshot>>> {
    let namespace = params.namespace.unwrap_or_else(|| sdk_auth.namespace.clone());
    let snapshot = crate::db::get_config_snapshot(&state.db_pool, &namespace).await?;
    Ok(Json(snapshot))
}
