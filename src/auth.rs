use crate::config::AppState;
use crate::errors::{ApiError, ApiResult};
use crate::models::{LoginRequest, LoginResponse, UserInfo};
use async_trait::async_trait;
use axum::{
    extract::{FromRef, FromRequestParts, State},
    http::request::Parts,
    Json,
};
use chrono::{Duration, Utc};
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub struct Claims {
    pub sub: String,
    pub exp: usize,
    pub username: String,
    pub role: String,
    pub token_type: String,
}

pub struct AdminAuth;

#[async_trait]
impl<S> FromRequestParts<S> for AdminAuth
where
    AppState: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let app_state = AppState::from_ref(state);

        let auth_header = parts
            .headers
            .get("Authorization")
            .and_then(|h| h.to_str().ok())
            .ok_or_else(|| ApiError::AuthError("Missing authorization header".to_string()))?;

        let token = auth_header
            .strip_prefix("Bearer ")
            .ok_or_else(|| ApiError::AuthError("Invalid authorization format".to_string()))?;

        let claims = decode_jwt(token, &app_state.jwt_secret)?;

        if claims.role != "admin" && claims.role != "user" {
            return Err(ApiError::AuthError("Insufficient permissions".to_string()));
        }

        Ok(AdminAuth)
    }
}

pub struct SdkAuth {
    pub namespace: String,
    pub permissions: String,
}

#[async_trait]
impl<S> FromRequestParts<S> for SdkAuth
where
    AppState: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let app_state = AppState::from_ref(state);

        let token = parts
            .headers
            .get("X-Config-Token")
            .and_then(|h| h.to_str().ok())
            .or_else(|| {
                parts
                    .headers
                    .get("Authorization")
                    .and_then(|h| h.to_str().ok())
                    .and_then(|h| h.strip_prefix("Bearer "))
            })
            .ok_or_else(|| ApiError::AuthError("Missing config token".to_string()))?;

        let (namespace, permissions) = crate::db::validate_token(&app_state.db_pool, token)
            .await
            .map_err(|e| match e {
                ApiError::DatabaseError(_) => ApiError::AuthError("Token validation failed".to_string()),
                other => other,
            })?;

        Ok(SdkAuth {
            namespace,
            permissions,
        })
    }
}

pub fn encode_jwt(
    user_id: &str,
    username: &str,
    role: &str,
    secret: &str,
) -> Result<String, ApiError> {
    let exp = (Utc::now() + Duration::hours(24)).timestamp() as usize;

    let claims = Claims {
        sub: user_id.to_string(),
        exp,
        username: username.to_string(),
        role: role.to_string(),
        token_type: "admin".to_string(),
    };

    encode(&Header::default(), &claims, &EncodingKey::from_secret(secret.as_bytes()))
        .map_err(|e| ApiError::InternalError(format!("JWT encode error: {}", e)))
}

pub fn decode_jwt(token: &str, secret: &str) -> Result<Claims, ApiError> {
    let data = decode::<Claims>(
        token,
        &DecodingKey::from_secret(secret.as_bytes()),
        &Validation::default(),
    )
    .map_err(|e| ApiError::AuthError(format!("Invalid token: {}", e)))?;

    Ok(data.claims)
}

pub async fn login(
    State(state): State<AppState>,
    Json(req): Json<LoginRequest>,
) -> ApiResult<Json<LoginResponse>> {
    let user = crate::db::get_user(&state.db_pool, &req.username).await?;

    if !user.is_active {
        return Err(ApiError::AuthError("User is inactive".to_string()));
    }

    let valid = bcrypt::verify(&req.password, &user.password_hash)
        .map_err(|e| ApiError::InternalError(format!("Password verify error: {}", e)))?;

    if !valid {
        return Err(ApiError::AuthError("Invalid credentials".to_string()));
    }

    let token = encode_jwt(&user.id.to_string(), &user.username, &user.role, &state.jwt_secret)?;

    Ok(Json(LoginResponse {
        token,
        user: UserInfo {
            id: user.id,
            username: user.username,
            role: user.role,
        },
    }))
}
