//! HTTP routing and handlers.

use std::time::Duration;

use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{Request, Response, StatusCode};
use axum::response::IntoResponse;
use axum::{Json, Router};
use sqlx::PgPool;
use tower_http::trace::TraceLayer;
use tracing::{info, Span};

use crate::api::{
    AllocateRequest, AuthRequest, AuthResponse, AvailableRoutesRequest, AvailableRoutesResponse,
    ConflictReason, ConflictResponse,
};
use crate::auth::{self, Claims};
use crate::db::{self, AllocError};

/// Shared application state handed to every handler.
#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
}

/// Build the root application router.
pub fn application(pool: PgPool) -> Router {
    let state = AppState { pool };

    Router::new()
        .route("/authorize", axum::routing::post(authorize))
        .route("/available-routes", axum::routing::get(available_routes))
        .route("/allocate", axum::routing::post(allocate))
        .with_state(state)
        .layer(
            TraceLayer::new_for_http()
                .on_request(|request: &Request<Body>, _span: &Span| {
                    info!("started {} {}", request.method(), request.uri().path())
                })
                .on_response(|response: &Response<_>, latency: Duration, _span: &Span| {
                    info!("response {} in {:?}", response.status(), latency)
                }),
        )
}

/// `POST /authorize` — exchange source + password for a bearer token.
async fn authorize(
    State(state): State<AppState>,
    Json(request): Json<AuthRequest>,
) -> Result<Json<AuthResponse>, StatusCode> {
    let valid = db::login_verify(&state.pool, &request.source, &request.password)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    if !valid {
        return Err(StatusCode::UNAUTHORIZED);
    }

    let token = auth::encode_jwt(&request.source).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(AuthResponse {
        token_value: token,
        token_type: "Bearer".to_string(),
    }))
}

/// `GET /available-routes` — routes and remaining seats for the caller's source.
async fn available_routes(
    claims: Claims,
    State(state): State<AppState>,
    Query(request): Query<AvailableRoutesRequest>,
) -> Result<Json<AvailableRoutesResponse>, StatusCode> {
    // Cross-verify the requested source against the token.
    if claims.source != request.source {
        return Err(StatusCode::FORBIDDEN);
    }

    let routes = db::available_routes(&state.pool, &request.source)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(AvailableRoutesResponse { routes }))
}

/// `POST /allocate` — allocate tickets against a route. 201 on success, 409 on conflict
/// (with a `reason` body so the caller can tell the conflict cases apart).
async fn allocate(
    claims: Claims,
    State(state): State<AppState>,
    Json(request): Json<AllocateRequest>,
) -> axum::response::Response {
    match db::allocate(&state.pool, &claims.source, request.id, &request.passengers).await {
        Ok(()) => StatusCode::CREATED.into_response(),
        // A conflict tells the front end to re-request routes and retry the sale.
        Err(AllocError::InsufficientSeats) => conflict(ConflictReason::InsufficientSeats),
        Err(AllocError::DuplicateTicket) => conflict(ConflictReason::DuplicateTicketNumber),
        Err(AllocError::DuplicateRfid) => conflict(ConflictReason::DuplicateRfid),
        Err(AllocError::NotFound) => StatusCode::NOT_FOUND.into_response(),
        Err(AllocError::Forbidden) => StatusCode::FORBIDDEN.into_response(),
        Err(AllocError::Db(e)) => {
            tracing::error!("allocate failed: {e}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

/// Build a 409 CONFLICT response carrying the machine-readable reason.
fn conflict(reason: ConflictReason) -> axum::response::Response {
    (StatusCode::CONFLICT, Json(ConflictResponse { reason })).into_response()
}
