use crate::auth::{login, AdminAuth, SdkAuth};
use crate::config::AppState;
use crate::errors::{ApiError, ApiResult};
use crate::long_polling::{get_snapshot, long_poll, LongPollQuery};
use crate::models::*;
use crate::sdk_generator::{SdkGenerator, SdkLanguage};
use crate::websocket::websocket_handler;
use axum::{
    extract::{Path, Query, State},
    http::HeaderMap,
    response::{sse::Event, IntoResponse, Response, Sse},
    routing::{get, post, delete},
    Json, Router,
};
use serde::Deserialize;
use std::convert::Infallible;
use std::time::Duration;

pub fn create_router(state: AppState) -> Router {
    let admin_routes = Router::new()
        .route("/namespaces", get(list_namespaces_handler).post(create_namespace_handler))
        .route("/namespaces/:namespace", delete(delete_namespace_handler))
        .route("/namespaces/:namespace/configs", get(list_configs_handler).post(create_config_handler))
        .route("/namespaces/:namespace/configs/:key", get(get_config_handler).put(update_config_handler).delete(delete_config_handler))
        .route("/namespaces/:namespace/configs/:key/versions", get(get_config_versions_handler))
        .route("/namespaces/:namespace/configs/:key/rollback", post(rollback_config_handler))
        .route("/namespaces/:namespace/tokens", get(list_tokens_handler).post(create_token_handler))
        .route("/namespaces/:namespace/tokens/:token_id", delete(revoke_token_handler))
        .route("/sdk/generate/:lang", get(generate_sdk_handler))
        .route_layer(axum::middleware::from_extractor_with_state::<AdminAuth, AppState>(state.clone()));

    let sdk_routes = Router::new()
        .route("/snapshot", get(get_snapshot))
        .route("/long-poll", get(long_poll))
        .route("/configs/:key", get(sdk_get_config_handler))
        .route("/configs", get(sdk_get_all_configs_handler))
        .route_layer(axum::middleware::from_extractor_with_state::<SdkAuth, AppState>(state.clone()));

    let api_v1_routes = Router::new()
        .route("/login", post(login))
        .route("/health", get(health_handler))
        .nest("/admin", admin_routes)
        .nest("/sdk", sdk_routes);

    Router::new()
        .route("/ws", get(websocket_handler))
        .route("/health", get(health_handler))
        .route("/sse/:namespace", get(sse_handler))
        .nest("/api/v1", api_v1_routes)
        .fallback(fallback_handler)
        .with_state(state)
}

async fn fallback_handler() -> impl IntoResponse {
    (
        axum::http::StatusCode::NOT_FOUND,
        Json(serde_json::json!({
            "error": "Not found",
            "code": 404,
            "message": "The requested resource does not exist"
        })),
    )
}

async fn health_handler() -> impl IntoResponse {
    Json(serde_json::json!({
        "status": "ok",
        "service": "config-hotswap",
        "version": env!("CARGO_PKG_VERSION")
    }))
}

async fn list_namespaces_handler(
    State(state): State<AppState>,
) -> ApiResult<Json<Vec<Namespace>>> {
    let namespaces = crate::db::list_namespaces(&state.db_pool).await?;
    Ok(Json(namespaces))
}

async fn create_namespace_handler(
    State(state): State<AppState>,
    Json(req): Json<NamespaceRequest>,
) -> ApiResult<Json<Namespace>> {
    if req.name.is_empty() {
        return Err(ApiError::ValidationError("Namespace name cannot be empty".to_string()));
    }

    let namespace = crate::db::create_namespace(
        &state.db_pool,
        &req.name,
        req.description.as_deref(),
    ).await?;

    Ok(Json(namespace))
}

async fn delete_namespace_handler(
    State(state): State<AppState>,
    Path(namespace): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let namespace_id = crate::db::get_namespace_id(&state.db_pool, &namespace).await?;

    sqlx::query("DELETE FROM namespaces WHERE id = ?")
        .bind(namespace_id.to_string())
        .execute(&state.db_pool)
        .await?;

    Ok(Json(serde_json::json!({
        "message": format!("Namespace '{}' deleted successfully", namespace)
    })))
}

async fn list_configs_handler(
    State(state): State<AppState>,
    Path(namespace): Path<String>,
) -> ApiResult<Json<Vec<ConfigEntry>>> {
    let configs = crate::db::get_all_configs(&state.db_pool, &namespace).await?;
    Ok(Json(configs))
}

async fn create_config_handler(
    State(state): State<AppState>,
    Path(namespace): Path<String>,
    Json(req): Json<CreateConfigRequest>,
) -> ApiResult<Json<ConfigEntry>> {
    if req.key.is_empty() {
        return Err(ApiError::ValidationError("Config key cannot be empty".to_string()));
    }

    let entry = crate::db::create_config(
        &state.db_pool,
        &state.notification_hub,
        &namespace,
        &req.key,
        &req.value,
        req.change_description.as_deref(),
        Some("admin"),
    ).await?;

    Ok(Json(entry))
}

async fn get_config_handler(
    State(state): State<AppState>,
    Path((namespace, key)): Path<(String, String)>,
) -> ApiResult<Json<ConfigEntry>> {
    let entry = crate::db::get_config(&state.db_pool, &namespace, &key).await?;
    Ok(Json(entry))
}

async fn update_config_handler(
    State(state): State<AppState>,
    Path((namespace, key)): Path<(String, String)>,
    Json(req): Json<UpdateConfigRequest>,
) -> ApiResult<Json<ConfigEntry>> {
    let entry = crate::db::update_config(
        &state.db_pool,
        &state.notification_hub,
        &namespace,
        &key,
        &req.value,
        req.change_description.as_deref(),
        Some("admin"),
    ).await?;

    Ok(Json(entry))
}

async fn delete_config_handler(
    State(state): State<AppState>,
    Path((namespace, key)): Path<(String, String)>,
) -> ApiResult<Json<serde_json::Value>> {
    crate::db::delete_config(&state.db_pool, &state.notification_hub, &namespace, &key).await?;

    Ok(Json(serde_json::json!({
        "message": format!("Config '{}' deleted successfully", key)
    })))
}

async fn get_config_versions_handler(
    State(state): State<AppState>,
    Path((namespace, key)): Path<(String, String)>,
) -> ApiResult<Json<Vec<ConfigVersion>>> {
    let versions = crate::db::get_config_versions(&state.db_pool, &namespace, &key).await?;
    Ok(Json(versions))
}

async fn rollback_config_handler(
    State(state): State<AppState>,
    Path((namespace, key)): Path<(String, String)>,
    Json(req): Json<RollbackRequest>,
) -> ApiResult<Json<ConfigEntry>> {
    let entry = crate::db::rollback_to_version(
        &state.db_pool,
        &state.notification_hub,
        &namespace,
        &key,
        req.target_version,
        Some("admin"),
    ).await?;

    Ok(Json(entry))
}

async fn list_tokens_handler(
    State(state): State<AppState>,
    Path(namespace): Path<String>,
) -> ApiResult<Json<Vec<SdkToken>>> {
    let namespace_id = crate::db::get_namespace_id(&state.db_pool, &namespace).await?;

    let rows: Vec<(String, String, String, String, String, bool, Option<chrono::DateTime<chrono::Utc>>, chrono::DateTime<chrono::Utc>)> = sqlx::query_as(
        r#"
        SELECT id, namespace_id, token, name, permissions, is_active, expires_at, created_at
        FROM sdk_tokens
        WHERE namespace_id = ?
        ORDER BY created_at DESC
        "#,
    )
    .bind(namespace_id.to_string())
    .fetch_all(&state.db_pool)
    .await?;

    let tokens = rows
        .into_iter()
        .map(|row| SdkToken {
            id: uuid::Uuid::parse_str(&row.0).unwrap(),
            namespace_id: uuid::Uuid::parse_str(&row.1).unwrap(),
            token: row.2,
            name: row.3,
            permissions: row.4,
            is_active: row.5,
            expires_at: row.6,
            created_at: row.7,
        })
        .collect();

    Ok(Json(tokens))
}

async fn create_token_handler(
    State(state): State<AppState>,
    Path(namespace): Path<String>,
    Json(req): Json<TokenRequest>,
) -> ApiResult<Json<SdkToken>> {
    let token = crate::db::create_token(
        &state.db_pool,
        &namespace,
        &req.name,
        &req.permissions,
        req.expires_at,
    ).await?;

    Ok(Json(token))
}

async fn revoke_token_handler(
    State(state): State<AppState>,
    Path((_namespace, token_id)): Path<(String, String)>,
) -> ApiResult<Json<serde_json::Value>> {
    let result = sqlx::query(
        "UPDATE sdk_tokens SET is_active = 0 WHERE id = ?"
    )
    .bind(&token_id)
    .execute(&state.db_pool)
    .await?;

    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound(format!("Token '{}' not found", token_id)));
    }

    Ok(Json(serde_json::json!({
        "message": "Token revoked successfully"
    })))
}

#[derive(Debug, Deserialize)]
struct SdkGenerateQuery {
    pub server_url: Option<String>,
    pub namespace: Option<String>,
    pub token: Option<String>,
}

async fn generate_sdk_handler(
    State(state): State<AppState>,
    Path(lang): Path<String>,
    Query(params): Query<SdkGenerateQuery>,
) -> ApiResult<Response> {
    let language = SdkLanguage::from_str(&lang)
        .ok_or_else(|| ApiError::ValidationError(format!("Unsupported language: {}", lang)))?;

    let server_url = params.server_url.unwrap_or_else(|| "http://localhost:8080".to_string());
    let namespace = params.namespace.unwrap_or_else(|| "default".to_string());

    let token = if let Some(token) = params.token {
        token
    } else {
        let sdk_token = crate::db::create_token(
            &state.db_pool,
            &namespace,
            &format!("sdk-{}-auto", lang),
            "read",
            None,
        ).await?;
        sdk_token.token
    };

    let generator = SdkGenerator::new(&server_url, &namespace, &token);
    let code = generator.generate(language);
    let filename = format!("config_hotswap_sdk.{}", language.file_extension());

    let mut headers = HeaderMap::new();
    headers.insert(
        axum::http::header::CONTENT_DISPOSITION,
        format!("attachment; filename=\"{}\"", filename).parse().unwrap(),
    );
    headers.insert(
        axum::http::header::CONTENT_TYPE,
        "text/plain; charset=utf-8".parse().unwrap(),
    );

    Ok((headers, code).into_response())
}

async fn sdk_get_config_handler(
    State(state): State<AppState>,
    sdk_auth: SdkAuth,
    Path(key): Path<String>,
) -> ApiResult<Json<ConfigEntry>> {
    let entry = crate::db::get_config(&state.db_pool, &sdk_auth.namespace, &key).await?;
    Ok(Json(entry))
}

async fn sdk_get_all_configs_handler(
    State(state): State<AppState>,
    sdk_auth: SdkAuth,
) -> ApiResult<Json<Vec<ConfigEntry>>> {
    let configs = crate::db::get_all_configs(&state.db_pool, &sdk_auth.namespace).await?;
    Ok(Json(configs))
}

async fn sse_handler(
    State(state): State<AppState>,
    Path(namespace): Path<String>,
    Query(params): Query<LongPollQuery>,
) -> Sse<std::pin::Pin<Box<dyn futures::Stream<Item = Result<Event, Infallible>> + Send>>> {
    use tokio_stream::wrappers::BroadcastStream;
    use tokio_stream::StreamExt as _;

    let tx = state.notification_hub.get_or_create_sender(&namespace);
    let rx = tx.subscribe();
    let stream = BroadcastStream::new(rx);

    let initial_snapshot = if let Some(0) = params.version {
        match crate::db::get_config_snapshot(&state.db_pool, &namespace).await {
            Ok(snapshot) => {
                let data = serde_json::json!({
                    "action": "init",
                    "payload": snapshot
                });
                Some(Event::default().data(data.to_string()).event("message"))
            }
            Err(_) => None,
        }
    } else {
        None
    };

    let stream = stream.filter_map(|result| {
        match result {
            Ok(update) => {
                let data = serde_json::json!({
                    "action": "update",
                    "payload": update
                });
                Some(Ok(Event::default().data(data.to_string()).event("message")))
            }
            Err(_) => None,
        }
    });

    let output_stream: std::pin::Pin<Box<dyn futures::Stream<Item = Result<Event, Infallible>> + Send>> =
        if let Some(initial) = initial_snapshot {
            let initial_stream = tokio_stream::once(Ok(initial));
            Box::pin(initial_stream.chain(stream))
        } else {
            Box::pin(stream)
        };

    Sse::new(output_stream).keep_alive(
        axum::response::sse::KeepAlive::new()
            .interval(Duration::from_secs(30))
            .text("ping"),
    )
}
