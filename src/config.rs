use crate::db::NotificationHub;
use sqlx::SqlitePool;
use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
    pub db_pool: SqlitePool,
    pub notification_hub: Arc<NotificationHub>,
    pub long_poll_timeout: u64,
    pub jwt_secret: String,
}

impl AppState {
    pub async fn new(database_url: &str, long_poll_timeout: u64) -> anyhow::Result<Self> {
        let db_pool = sqlx::SqlitePool::connect(database_url).await?;
        let notification_hub = Arc::new(NotificationHub::new());
        let jwt_secret = std::env::var("JWT_SECRET")
            .unwrap_or_else(|_| "config-hotswap-secret-key-change-in-production".to_string());

        Ok(Self {
            db_pool,
            notification_hub,
            long_poll_timeout,
            jwt_secret,
        })
    }
}
