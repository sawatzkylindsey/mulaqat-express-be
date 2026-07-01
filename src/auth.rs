//! JWT-based access control.
//!
//! The server is initialized once with a signing secret (the `server_key`). Tokens
//! carry the caller's `source` and expire after 6 hours, matching the volunteer
//! in-jamatkhana sales model.

use std::sync::OnceLock;

use axum::async_trait;
use axum::extract::FromRequestParts;
use axum::headers::{authorization::Bearer, Authorization};
use axum::http::request::Parts;
use axum::http::StatusCode;
use axum::{RequestPartsExt, TypedHeader};
use chrono::Utc;
use jsonwebtoken::{decode, encode, Algorithm, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use tracing::warn;

/// Tokens expire after 6 hours.
const TOKEN_TTL_SECONDS: i64 = 6 * 60 * 60;

struct Keys {
    encoding: EncodingKey,
    decoding: DecodingKey,
}

static KEYS: OnceLock<Keys> = OnceLock::new();

/// Initialize the signing/verification keys from the server secret.
///
/// Idempotent: only the first call takes effect (subsequent calls are ignored),
/// which keeps tests that spin up multiple routers from panicking.
pub fn initialize(server_key: &str) {
    let _ = KEYS.set(Keys {
        encoding: EncodingKey::from_secret(server_key.as_bytes()),
        decoding: DecodingKey::from_secret(server_key.as_bytes()),
    });
}

fn keys() -> &'static Keys {
    KEYS.get()
        .expect("auth::initialize must be called before issuing/verifying tokens")
}

/// Claims embedded in the JWT. `source` ties the token to a jamatkhana location.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Claims {
    pub source: String,
    /// Expiry, as a UNIX timestamp (seconds).
    pub exp: i64,
}

/// Issue a fresh token for the given source.
pub fn encode_jwt(source: &str) -> Result<String, jsonwebtoken::errors::Error> {
    let claims = Claims {
        source: source.to_string(),
        exp: Utc::now().timestamp() + TOKEN_TTL_SECONDS,
    };
    encode(&Header::default(), &claims, &keys().encoding)
}

/// Verify and decode a token, returning its claims.
pub fn decode_jwt(token: &str) -> Result<Claims, jsonwebtoken::errors::Error> {
    decode::<Claims>(token, &keys().decoding, &Validation::new(Algorithm::HS256))
        .map(|data| data.claims)
}

/// Extract [`Claims`] from the `Authorization: Bearer <token>` header of a request.
#[async_trait]
impl<S> FromRequestParts<S> for Claims
where
    S: Send + Sync,
{
    type Rejection = StatusCode;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let TypedHeader(Authorization(bearer)) = parts
            .extract::<TypedHeader<Authorization<Bearer>>>()
            .await
            .map_err(|error| {
                warn!("unable to extract bearer token: {error:?}");
                StatusCode::UNAUTHORIZED
            })?;

        decode_jwt(bearer.token()).map_err(|error| {
            warn!("invalid token: {error:?}");
            StatusCode::UNAUTHORIZED
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jwt_round_trips_the_source() {
        initialize("test-secret");
        let token = encode_jwt("headquarters").expect("encode");
        let claims = decode_jwt(&token).expect("decode");
        assert_eq!(claims.source, "headquarters");
        assert!(claims.exp > Utc::now().timestamp());
    }
}
