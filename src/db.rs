use crate::errors::ApiError;
use crate::models::*;
use anyhow::Result;
use chrono::Utc;
use dashmap::DashMap;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use tokio::sync::broadcast;
use uuid::Uuid;

pub type NotificationTx = broadcast::Sender<ConfigUpdate>;

pub struct NotificationHub {
    pub senders: DashMap<String, NotificationTx>,
}

impl NotificationHub {
    pub fn new() -> Self {
        Self {
            senders: DashMap::new(),
        }
    }

    pub fn get_or_create_sender(&self, namespace: &str) -> NotificationTx {
        if let Some(sender) = self.senders.get(namespace) {
            sender.clone()
        } else {
            let (tx, _) = broadcast::channel(1000);
            self.senders.insert(namespace.to_string(), tx.clone());
            tx
        }
    }

    pub fn notify(&self, update: &ConfigUpdate) {
        if let Some(sender) = self.senders.get(&update.namespace) {
            let _ = sender.send(update.clone());
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigUpdate {
    pub key: String,
    pub value: serde_json::Value,
    pub version: i64,
    pub namespace: String,
    pub operation: String,
    pub timestamp: chrono::DateTime<chrono::Utc>,
}

pub async fn init_db(pool: &SqlitePool) -> Result<(), ApiError> {
    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS namespaces (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL UNIQUE,
            description TEXT,
            created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP
        );
        "#,
    )
    .execute(pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS config_entries (
            id TEXT PRIMARY KEY,
            namespace_id TEXT NOT NULL,
            key TEXT NOT NULL,
            value TEXT NOT NULL,
            version INTEGER NOT NULL DEFAULT 1,
            is_active INTEGER NOT NULL DEFAULT 1,
            created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
            UNIQUE(namespace_id, key),
            FOREIGN KEY (namespace_id) REFERENCES namespaces(id) ON DELETE CASCADE
        );
        "#,
    )
    .execute(pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS config_versions (
            id TEXT PRIMARY KEY,
            config_id TEXT NOT NULL,
            namespace_id TEXT NOT NULL,
            key TEXT NOT NULL,
            value TEXT NOT NULL,
            version INTEGER NOT NULL,
            change_description TEXT,
            changed_by TEXT,
            created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
            FOREIGN KEY (config_id) REFERENCES config_entries(id) ON DELETE CASCADE,
            FOREIGN KEY (namespace_id) REFERENCES namespaces(id) ON DELETE CASCADE
        );
        "#,
    )
    .execute(pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS sdk_tokens (
            id TEXT PRIMARY KEY,
            namespace_id TEXT NOT NULL,
            token TEXT NOT NULL UNIQUE,
            name TEXT NOT NULL,
            permissions TEXT NOT NULL,
            is_active INTEGER NOT NULL DEFAULT 1,
            expires_at DATETIME,
            created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
            FOREIGN KEY (namespace_id) REFERENCES namespaces(id) ON DELETE CASCADE
        );
        "#,
    )
    .execute(pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS users (
            id TEXT PRIMARY KEY,
            username TEXT NOT NULL UNIQUE,
            password_hash TEXT NOT NULL,
            role TEXT NOT NULL DEFAULT 'user',
            is_active INTEGER NOT NULL DEFAULT 1,
            created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP
        );
        "#,
    )
    .execute(pool)
    .await?;

    let admin_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE username = 'admin'")
        .fetch_one(pool)
        .await?;

    if admin_count == 0 {
        let password_hash = bcrypt::hash("admin123", bcrypt::DEFAULT_COST)
            .map_err(|e| ApiError::InternalError(e.to_string()))?;

        sqlx::query(
            r#"
            INSERT INTO users (id, username, password_hash, role, is_active)
            VALUES (?, ?, ?, 'admin', 1)
            "#,
        )
        .bind(Uuid::new_v4().to_string())
        .bind("admin")
        .bind(password_hash)
        .execute(pool)
        .await?;

        tracing::info!("Default admin user created: admin/admin123");
    }

    let ns_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM namespaces WHERE name = 'default'")
        .fetch_one(pool)
        .await?;

    if ns_count == 0 {
        sqlx::query(
            r#"
            INSERT INTO namespaces (id, name, description)
            VALUES (?, 'default', 'Default namespace')
            "#,
        )
        .bind(Uuid::new_v4().to_string())
        .execute(pool)
        .await?;

        tracing::info!("Default namespace created");
    }

    Ok(())
}

pub async fn get_namespace_id(pool: &SqlitePool, namespace: &str) -> Result<Uuid, ApiError> {
    let result: Option<(String,)> = sqlx::query_as(
        "SELECT id FROM namespaces WHERE name = ?"
    )
    .bind(namespace)
    .fetch_optional(pool)
    .await?;

    match result {
        Some((id,)) => Ok(Uuid::parse_str(&id).map_err(|e| ApiError::InternalError(e.to_string()))?),
        None => Err(ApiError::NotFound(format!("Namespace '{}' not found", namespace))),
    }
}

pub async fn create_config(
    pool: &SqlitePool,
    hub: &NotificationHub,
    namespace: &str,
    key: &str,
    value: &serde_json::Value,
    change_description: Option<&str>,
    changed_by: Option<&str>,
) -> Result<ConfigEntry, ApiError> {
    let namespace_id = get_namespace_id(pool, namespace).await?;
    let config_id = Uuid::new_v4();
    let now = Utc::now();
    let version = 1;

    let mut tx = pool.begin().await?;

    let value_str = serde_json::to_string(value)
        .map_err(|e| ApiError::InternalError(e.to_string()))?;

    sqlx::query(
        r#"
        INSERT INTO config_entries (id, namespace_id, key, value, version, is_active, created_at, updated_at)
        VALUES (?, ?, ?, ?, ?, 1, ?, ?)
        "#,
    )
    .bind(config_id.to_string())
    .bind(namespace_id.to_string())
    .bind(key)
    .bind(&value_str)
    .bind(version)
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        r#"
        INSERT INTO config_versions (id, config_id, namespace_id, key, value, version, change_description, changed_by, created_at)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(Uuid::new_v4().to_string())
    .bind(config_id.to_string())
    .bind(namespace_id.to_string())
    .bind(key)
    .bind(&value_str)
    .bind(version)
    .bind(change_description)
    .bind(changed_by)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    let entry = get_config(pool, namespace, key).await?;

    hub.notify(&ConfigUpdate {
        key: key.to_string(),
        value: value.clone(),
        version,
        namespace: namespace.to_string(),
        operation: "create".to_string(),
        timestamp: now,
    });

    Ok(entry)
}

pub async fn update_config(
    pool: &SqlitePool,
    hub: &NotificationHub,
    namespace: &str,
    key: &str,
    value: &serde_json::Value,
    change_description: Option<&str>,
    changed_by: Option<&str>,
) -> Result<ConfigEntry, ApiError> {
    let namespace_id = get_namespace_id(pool, namespace).await?;
    let now = Utc::now();

    let current: Option<(String, i64)> = sqlx::query_as(
        "SELECT id, version FROM config_entries WHERE namespace_id = ? AND key = ? AND is_active = 1"
    )
    .bind(namespace_id.to_string())
    .bind(key)
    .fetch_optional(pool)
    .await?;

    let (config_id, current_version) = current
        .ok_or_else(|| ApiError::NotFound(format!("Config '{}' not found in namespace '{}'", key, namespace)))?;

    let new_version = current_version + 1;
    let value_str = serde_json::to_string(value)
        .map_err(|e| ApiError::InternalError(e.to_string()))?;

    let mut tx = pool.begin().await?;

    sqlx::query(
        r#"
        UPDATE config_entries
        SET value = ?, version = ?, updated_at = ?
        WHERE id = ?
        "#,
    )
    .bind(&value_str)
    .bind(new_version)
    .bind(now)
    .bind(&config_id)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        r#"
        INSERT INTO config_versions (id, config_id, namespace_id, key, value, version, change_description, changed_by, created_at)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(Uuid::new_v4().to_string())
    .bind(&config_id)
    .bind(namespace_id.to_string())
    .bind(key)
    .bind(&value_str)
    .bind(new_version)
    .bind(change_description)
    .bind(changed_by)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    let entry = get_config(pool, namespace, key).await?;

    hub.notify(&ConfigUpdate {
        key: key.to_string(),
        value: value.clone(),
        version: new_version,
        namespace: namespace.to_string(),
        operation: "update".to_string(),
        timestamp: now,
    });

    Ok(entry)
}

pub async fn get_config(
    pool: &SqlitePool,
    namespace: &str,
    key: &str,
) -> Result<ConfigEntry, ApiError> {
    let namespace_id = get_namespace_id(pool, namespace).await?;

    let row: Option<(String, String, String, String, i64, bool, chrono::DateTime<chrono::Utc>, chrono::DateTime<chrono::Utc>)> = sqlx::query_as(
        r#"
        SELECT id, namespace_id, key, value, version, is_active, created_at, updated_at
        FROM config_entries
        WHERE namespace_id = ? AND key = ? AND is_active = 1
        "#,
    )
    .bind(namespace_id.to_string())
    .bind(key)
    .fetch_optional(pool)
    .await?;

    match row {
        Some((id, ns_id, key, value, version, is_active, created_at, updated_at)) => {
            let value_json: serde_json::Value = serde_json::from_str(&value)
                .map_err(|e| ApiError::InternalError(e.to_string()))?;

            Ok(ConfigEntry {
                id: Uuid::parse_str(&id).map_err(|e| ApiError::InternalError(e.to_string()))?,
                namespace_id: Uuid::parse_str(&ns_id).map_err(|e| ApiError::InternalError(e.to_string()))?,
                key,
                value: value_json,
                version,
                is_active,
                created_at,
                updated_at,
            })
        }
        None => Err(ApiError::NotFound(format!("Config '{}' not found", key))),
    }
}

pub async fn get_all_configs(
    pool: &SqlitePool,
    namespace: &str,
) -> Result<Vec<ConfigEntry>, ApiError> {
    let namespace_id = get_namespace_id(pool, namespace).await?;

    let rows: Vec<(String, String, String, String, i64, bool, chrono::DateTime<chrono::Utc>, chrono::DateTime<chrono::Utc>)> = sqlx::query_as(
        r#"
        SELECT id, namespace_id, key, value, version, is_active, created_at, updated_at
        FROM config_entries
        WHERE namespace_id = ? AND is_active = 1
        ORDER BY key ASC
        "#,
    )
    .bind(namespace_id.to_string())
    .fetch_all(pool)
    .await?;

    let mut configs = Vec::new();
    for row in rows {
        let value_json: serde_json::Value = serde_json::from_str(&row.3)
            .map_err(|e| ApiError::InternalError(e.to_string()))?;

        configs.push(ConfigEntry {
            id: Uuid::parse_str(&row.0).map_err(|e| ApiError::InternalError(e.to_string()))?,
            namespace_id: Uuid::parse_str(&row.1).map_err(|e| ApiError::InternalError(e.to_string()))?,
            key: row.2,
            value: value_json,
            version: row.4,
            is_active: row.5,
            created_at: row.6,
            updated_at: row.7,
        });
    }

    Ok(configs)
}

pub async fn get_config_snapshot(
    pool: &SqlitePool,
    namespace: &str,
) -> Result<Vec<ConfigSnapshot>, ApiError> {
    let configs = get_all_configs(pool, namespace).await?;
    Ok(configs
        .into_iter()
        .map(|c| ConfigSnapshot {
            key: c.key,
            value: c.value,
            version: c.version,
            updated_at: c.updated_at,
        })
        .collect())
}

pub async fn delete_config(
    pool: &SqlitePool,
    hub: &NotificationHub,
    namespace: &str,
    key: &str,
) -> Result<(), ApiError> {
    let namespace_id = get_namespace_id(pool, namespace).await?;
    let now = Utc::now();

    let result = sqlx::query(
        r#"
        UPDATE config_entries
        SET is_active = 0, updated_at = ?
        WHERE namespace_id = ? AND key = ? AND is_active = 1
        "#,
    )
    .bind(now)
    .bind(namespace_id.to_string())
    .bind(key)
    .execute(pool)
    .await?;

    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound(format!("Config '{}' not found", key)));
    }

    hub.notify(&ConfigUpdate {
        key: key.to_string(),
        value: serde_json::Value::Null,
        version: 0,
        namespace: namespace.to_string(),
        operation: "delete".to_string(),
        timestamp: now,
    });

    Ok(())
}

pub async fn get_config_versions(
    pool: &SqlitePool,
    namespace: &str,
    key: &str,
) -> Result<Vec<ConfigVersion>, ApiError> {
    let namespace_id = get_namespace_id(pool, namespace).await?;

    let rows: Vec<(String, String, String, String, String, i64, Option<String>, Option<String>, chrono::DateTime<chrono::Utc>)> = sqlx::query_as(
        r#"
        SELECT id, config_id, namespace_id, key, value, version, change_description, changed_by, created_at
        FROM config_versions
        WHERE namespace_id = ? AND key = ?
        ORDER BY version DESC
        "#,
    )
    .bind(namespace_id.to_string())
    .bind(key)
    .fetch_all(pool)
    .await?;

    let mut versions = Vec::new();
    for row in rows {
        let value_json: serde_json::Value = serde_json::from_str(&row.4)
            .map_err(|e| ApiError::InternalError(e.to_string()))?;

        versions.push(ConfigVersion {
            id: Uuid::parse_str(&row.0).map_err(|e| ApiError::InternalError(e.to_string()))?,
            config_id: Uuid::parse_str(&row.1).map_err(|e| ApiError::InternalError(e.to_string()))?,
            namespace_id: Uuid::parse_str(&row.2).map_err(|e| ApiError::InternalError(e.to_string()))?,
            key: row.3,
            value: value_json,
            version: row.5,
            change_description: row.6,
            changed_by: row.7,
            created_at: row.8,
        });
    }

    Ok(versions)
}

pub async fn rollback_to_version(
    pool: &SqlitePool,
    hub: &NotificationHub,
    namespace: &str,
    key: &str,
    target_version: i64,
    changed_by: Option<&str>,
) -> Result<ConfigEntry, ApiError> {
    let namespace_id = get_namespace_id(pool, namespace).await?;
    let now = Utc::now();

    let target_value: Option<(String,)> = sqlx::query_as(
        "SELECT value FROM config_versions WHERE namespace_id = ? AND key = ? AND version = ?"
    )
    .bind(namespace_id.to_string())
    .bind(key)
    .bind(target_version)
    .fetch_optional(pool)
    .await?;

    let (value_str,) = target_value
        .ok_or_else(|| ApiError::NotFound(format!("Version {} not found for '{}'", target_version, key)))?;

    let current: Option<(String, i64)> = sqlx::query_as(
        "SELECT id, version FROM config_entries WHERE namespace_id = ? AND key = ? AND is_active = 1"
    )
    .bind(namespace_id.to_string())
    .bind(key)
    .fetch_optional(pool)
    .await?;

    let (config_id, current_version) = current
        .ok_or_else(|| ApiError::NotFound(format!("Config '{}' not found", key)))?;

    let new_version = current_version + 1;

    let mut tx = pool.begin().await?;

    sqlx::query(
        r#"
        UPDATE config_entries
        SET value = ?, version = ?, updated_at = ?
        WHERE id = ?
        "#,
    )
    .bind(&value_str)
    .bind(new_version)
    .bind(now)
    .bind(&config_id)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        r#"
        INSERT INTO config_versions (id, config_id, namespace_id, key, value, version, change_description, changed_by, created_at)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(Uuid::new_v4().to_string())
    .bind(&config_id)
    .bind(namespace_id.to_string())
    .bind(key)
    .bind(&value_str)
    .bind(new_version)
    .bind(format!("Rollback to version {}", target_version))
    .bind(changed_by)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    let value_json: serde_json::Value = serde_json::from_str(&value_str)
        .map_err(|e| ApiError::InternalError(e.to_string()))?;

    hub.notify(&ConfigUpdate {
        key: key.to_string(),
        value: value_json,
        version: new_version,
        namespace: namespace.to_string(),
        operation: "rollback".to_string(),
        timestamp: now,
    });

    get_config(pool, namespace, key).await
}

pub async fn list_namespaces(pool: &SqlitePool) -> Result<Vec<Namespace>, ApiError> {
    let rows: Vec<(String, String, Option<String>, chrono::DateTime<chrono::Utc>, chrono::DateTime<chrono::Utc>)> = sqlx::query_as(
        "SELECT id, name, description, created_at, updated_at FROM namespaces ORDER BY name ASC"
    )
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|(id, name, description, created_at, updated_at)| Namespace {
            id: Uuid::parse_str(&id).unwrap(),
            name,
            description,
            created_at,
            updated_at,
        })
        .collect())
}

pub async fn create_namespace(
    pool: &SqlitePool,
    name: &str,
    description: Option<&str>,
) -> Result<Namespace, ApiError> {
    let id = Uuid::new_v4();
    let now = Utc::now();

    let result = sqlx::query(
        r#"
        INSERT INTO namespaces (id, name, description, created_at, updated_at)
        VALUES (?, ?, ?, ?, ?)
        "#,
    )
    .bind(id.to_string())
    .bind(name)
    .bind(description)
    .bind(now)
    .bind(now)
    .execute(pool)
    .await;

    if let Err(sqlx::Error::Database(db_err)) = result {
        if db_err.message().contains("UNIQUE constraint failed") {
            return Err(ApiError::ValidationError(format!(
                "Namespace '{}' already exists",
                name
            )));
        }
        return Err(ApiError::DatabaseError(sqlx::Error::Database(db_err)));
    }

    Ok(Namespace {
        id,
        name: name.to_string(),
        description: description.map(|s| s.to_string()),
        created_at: now,
        updated_at: now,
    })
}

pub async fn create_token(
    pool: &SqlitePool,
    namespace: &str,
    name: &str,
    permissions: &str,
    expires_at: Option<chrono::DateTime<chrono::Utc>>,
) -> Result<SdkToken, ApiError> {
    let namespace_id = get_namespace_id(pool, namespace).await?;
    let id = Uuid::new_v4();
    let token = format!("sk_{}", Uuid::new_v4().simple());
    let now = Utc::now();

    sqlx::query(
        r#"
        INSERT INTO sdk_tokens (id, namespace_id, token, name, permissions, expires_at, created_at)
        VALUES (?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(id.to_string())
    .bind(namespace_id.to_string())
    .bind(&token)
    .bind(name)
    .bind(permissions)
    .bind(expires_at)
    .bind(now)
    .execute(pool)
    .await?;

    Ok(SdkToken {
        id,
        namespace_id,
        token,
        name: name.to_string(),
        permissions: permissions.to_string(),
        is_active: true,
        expires_at,
        created_at: now,
    })
}

pub async fn validate_token(
    pool: &SqlitePool,
    token: &str,
) -> Result<(String, String), ApiError> {
    let result: Option<(String, String, String, i64, Option<chrono::DateTime<chrono::Utc>>, String)> = sqlx::query_as(
        r#"
        SELECT t.id, t.namespace_id, t.permissions, t.is_active, t.expires_at, n.name
        FROM sdk_tokens t
        JOIN namespaces n ON t.namespace_id = n.id
        WHERE t.token = ?
        "#,
    )
    .bind(token)
    .fetch_optional(pool)
    .await?;

    match result {
        Some((_, _namespace_id, permissions, is_active, expires_at, namespace_name)) => {
            if is_active != 1 {
                return Err(ApiError::AuthError("Token is inactive".to_string()));
            }

            if let Some(exp) = expires_at {
                if exp < Utc::now() {
                    return Err(ApiError::AuthError("Token has expired".to_string()));
                }
            }

            Ok((namespace_name, permissions))
        }
        None => Err(ApiError::AuthError("Invalid token".to_string())),
    }
}

pub async fn get_user(
    pool: &SqlitePool,
    username: &str,
) -> Result<User, ApiError> {
    let row: Option<(String, String, String, String, bool, chrono::DateTime<chrono::Utc>)> = sqlx::query_as(
        "SELECT id, username, password_hash, role, is_active, created_at FROM users WHERE username = ?"
    )
    .bind(username)
    .fetch_optional(pool)
    .await?;

    match row {
        Some((id, username, password_hash, role, is_active, created_at)) => Ok(User {
            id: Uuid::parse_str(&id).map_err(|e| ApiError::InternalError(e.to_string()))?,
            username,
            password_hash,
            role,
            is_active,
            created_at,
        }),
        None => Err(ApiError::NotFound("User not found".to_string())),
    }
}
