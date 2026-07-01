# mulaqat-express-be

> **Running locally & testing**
>
> 0. First time only — install Postgres and start a local server. Skip this if you
>    already have Postgres running.
>    ```sh
>    brew install postgresql   # macOS; use your package manager elsewhere
>    mkdir mydata              # a directory to hold this cluster's data files
>    initdb mydata             # initialize the cluster
>    pg_ctl -D mydata start    # start the server (stop later with: pg_ctl -D mydata stop)
>    ```
> 1. Create a database (adjust the URL to your setup):
>    ```sh
>    createdb mulaqat
>    export DATABASE_URL="postgres://localhost:5432/mulaqat"
>    ```
> 2. Start the server. Args are positional: `<PORT> <SERVER_KEY> <DATABASE_URL>`.
>    Migrations in `migrations/` are applied automatically on startup.
>    ```sh
>    cargo run -- 8080 my-secret "$DATABASE_URL"
>    ```
> 3. In another shell, load sample data (a login + two routes):
>    ```sh
>    psql "$DATABASE_URL" -f seed.sql
>    ```
> 4. Exercise the API:
>    ```sh
>    # Authenticate -> {"token_value":"...","token_type":"Bearer"}
>    TOKEN=$(curl -s http://localhost:8080/authorize \
>      -H 'content-type: application/json' \
>      -d '{"source":"headquarters","password":"buspass123"}' | jq -r .token_value)
>
>    # List routes with remaining seats (source is cross-checked against the token).
>    curl "http://localhost:8080/available-routes?source=headquarters" \
>      -H "authorization: Bearer $TOKEN" | jq
>
>    # Allocate 2 tickets against route id 1. Prints the response body (empty on success,
>    # a {"reason": ...} JSON on conflict) followed by the status code. -d implies POST.
>    curl -w '\n%{http_code}\n' -X POST http://localhost:8080/allocate \
>      -H "authorization: Bearer $TOKEN" \
>      -H 'content-type: application/json' \
>      -d '{"id":1,"passengers":[{"rfid":"04:A0:D2:02:A5:20:90","ticket_number":1},{"rfid":"04:A0:D2:02:A5:20:91","ticket_number":2}]}'
>    ```
>    Try allocating 3+ passengers against route id 2 (2 seats) to see a `409` with
>    `{"reason":"insufficient_seats"}`, or reuse a `ticket_number` to see
>    `{"reason":"duplicate_ticket_number"}`.

This is the backend system for the mulaqat express - an ad-hoc ticketing system for running shuttle buses.
While we say ticketing system, it may be more appropriate to call this is a "manifest system" - it does not transact money exchange itself.
That is assumed to happen externally (ex: volunteer with cash box in jamatkhana).
The business logic is:

* passengers pre-purchase tickets in jamatkhana.
Tickets are limited by the pre-programmed bus schedules.
* day-of marks passenger check-ins for tracking purposes
We also validate passengers are getting on the right buses this way.

Some notes:
* We don't need to model destination, bus duration, etc.
* We can use a semi-structured schema combined with "document store" approach.
In particular, this server runtime can package the business logic (ex: seats - current allocation = remaining seats).

### Database Schema (postgres)
For business logic, we have Routes and Tickets:

```
Route
- id (auto integer)
- source (string, ex: jamatkhana location)
- depature_time (datetime)
- info (jsonb, ex: {seats: 50, wheelchair_seats: 2, departure_window: 9am-9:30})  # this is the document store
- lock_version (integer)

indexed by source
```

```
Ticket
- rfid (string/hex, ex: 04:A0:D2:02:A5:20:90)
- ticket_number (integer)
- route (foreign key to Route)
- checked_in (boolean)
```

For access control, we have Logins:

```
Login
- source (string, ex: jamatkhana location)
- password (string, plaintext)
```

Please note, for password protection we do not need database level protection.
All passwords will be issued manually (ex: over whatsapp) to multiple volunteers per location.
The location will all use the same login.
The admins of this system are trusted to have access to the plaintext passwords.

The primary purpose of Logins is to protect against unintended access (ex: random internet access).
There is absolutely no PII in our system - it's a seat counting manifest.
No names, no addresses, nothing.


### Document Schema
This may change, but initially the document structure will be.
Ex: we'll add wheelchair seats later iff needed.

```
- seats (integer)
- window_start (datetime)  # start of the departure window
- window_end (datetime)    # end of the departure window
```

### Authentication Api
We'll use a HTTP Api.
JWT for access control, with 6 hour expiry (conducive of the volunteer in jamatkhana sales model).
Flow is authenticate, then re-use the `token_value` for subsequent Api requests.

```
POST /authorize request={source: string, password: string}
->
response={token_value: string, token_type: string}
```

### Ticket Sales Api
We do not need REST-style Apis for Route/Ticket/Login (ex: PUT /route, GET /route/{id}, PATCH /route/{id} are all UNNECESSARY).
Route and Login will be 100% managed in the backend manually (ex: psql connection, manual inserts, etc).
In terms of Ticket insertion, that will happen through a business level Api.

Flow:
1. request list of routes.
We use `source` in the request to cross-verify the JWT token.
```
GET /available-routes?source=<source (string, ex: jamatkhana location)>
->
response={routes=[{id: integer (the route ID), departure_time: datetime, window_start: datetime, window_end: datetime, seats_available: integer}]}
```
2. request a ticket allocation.
Notice, only one route can be allocated at a time.
```
POST /allocate request={id: integer (the route ID), passengers=[{rfid: string/hex, ticket_number: integer}]}
->
response=201 CREATED
  vs. 409 CONFLICT with body={reason: "insufficient_seats" | "duplicate_ticket_number" | "duplicate_rfid"}
```

A conflict comes in a few flavours, distinguished by `reason`:
* `insufficient_seats` — the route no longer has enough seats for the request. The front
  end should re-request the list of available routes and re-conduct the sale.
* `duplicate_ticket_number` — a requested ticket_number is already in use (ticket numbers
  are globally unique). Retrying will not help; the sale needs a different ticket_number.
* `duplicate_rfid` — a requested rfid is already in use (rfids are globally unique, so a
  card maps to exactly one ticket). Retrying will not help; the sale needs a different rfid.

In the backend, we'll manage the ticket allocation:
1. acquiring the lock_version for the route.
2. computing whether there's enough seats left (query Tickets and do the subtraction).
If there aren't, then return 409 CONFLICT
3. transactionally: updating the lock_version on Route and inserting the appropriate Tickets, iff lock_version matches the expected value (ex: optimistic locking)
If the transaction fails due to lock contention, then the backend can retry this workflow from step #1.
If the transaction succeeds, then return 201 OK.

### Check-in Api
To be determined.
Ignore this for the time being.

### Reporting Api
To be determined.
Ignore this for the time being.

### Code
We're using axum + sea-query-sqlx.
No ORM.
Database migrations are constructed manually: 
Let's use the same patterns as the following examples.
These are examples only from other projects to establish the patterns

```
# migrations/001_init.sql

CREATE TABLE media_index (
    id BIGSERIAL PRIMARY KEY,
    path TEXT,
    hash BYTEA NOT NULL,
    synced BOOLEAN NOT NULL,
    lost BOOLEAN NOT NULL
);

CREATE UNIQUE INDEX idx_unique_path ON media_index (path) WHERE (synced and not lost);
CREATE INDEX idx_path ON media_index (path);
CREATE INDEX idx_hash ON media_index (hash);
```

```
# various DB/sqlx examples

use crate::api::{Media, MediaId};
use sea_query::Iden;

#[derive(Iden)]
#[allow(dead_code)]
pub enum MediaIndex {
    Table,
    Id,
    Path,
    Hash,
    Synced,
    Lost,
}

#[derive(sqlx::FromRow, Debug)]
#[allow(dead_code)]
pub struct MediaIndexView {
    // BIGSERIAL is represented as an i64 (it truncates out the negative half of the id space).
    id: i64,
    path: Option<String>,
    hash: [u8; 32],
}

impl From<MediaIndexView> for Media {
    fn from(value: MediaIndexView) -> Self {
        Self {
            id: MediaId { value: value.id },
            path: value.path.unwrap().into(),
            hash: value.hash,
        }
    }
}


use crate::api::{Media, MediaId};
use crate::db::model::{MediaIndex, MediaIndexView};
use crate::fs::fsutil::FileHash;
use async_trait::async_trait;
use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{PgPool, Postgres};
use std::path::Path;

#[async_trait]
pub trait MediaDb {
    async fn media_lookup(&self, hash: FileHash) -> Result<Option<Media>, String>;
    async fn media_insert(&self, hash: &FileHash) -> Result<MediaId, String>;
    async fn media_sync(&self, id: MediaId, path: &Path) -> Result<(), String>;
}

pub struct MediaDatabase {
    pool: sqlx::Pool<Postgres>,
}

impl MediaDatabase {
    pub fn new(pool: sqlx::Pool<Postgres>) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl MediaDb for MediaDatabase {
    async fn media_lookup(&self, hash: FileHash) -> Result<Option<Media>, String> {
        let (sql, values) = Query::select()
            .from(MediaIndex::Table)
            .column(MediaIndex::Id)
            .column(MediaIndex::Path)
            .column(MediaIndex::Hash)
            .and_where(Expr::col(MediaIndex::Hash).eq(hash.as_slice()))
            .and_where(Expr::col(MediaIndex::Synced).eq(true))
            .and_where(Expr::col(MediaIndex::Lost).eq(false))
            .build_sqlx(PostgresQueryBuilder);

        let row = sqlx::query_as_with::<_, MediaIndexView, _>(&sql, values.clone())
            .fetch_one(&self.pool)
            .await;

        match row {
            Ok(miv) => Ok(Some(Media::from(miv))),
            Err(_) => Ok(None),
        }
    }

    async fn media_insert(&self, hash: &FileHash) -> Result<MediaId, String> {
        let (sql, values) = Query::insert()
            .into_table(MediaIndex::Table)
            .columns([MediaIndex::Hash, MediaIndex::Synced, MediaIndex::Lost])
            .values_panic([hash.as_ref().into(), false.into(), false.into()])
            .returning_col(MediaIndex::Id)
            .build_sqlx(PostgresQueryBuilder);

        sqlx::query_as_with::<_, (i64,), _>(&sql, values)
            .fetch_one(&self.pool)
            .await
            .map(|i| MediaId::new(i.0))
            .map_err(|e| e.to_string())
    }

    async fn media_sync(&self, id: MediaId, path: &Path) -> Result<(), String> {
        let (sql, values) = Query::update()
            .table(MediaIndex::Table)
            .values([
                (MediaIndex::Path, path.to_str().into()),
                (MediaIndex::Synced, true.into()),
            ])
            .and_where(Expr::col(MediaIndex::Id).eq(id.value))
            .build_sqlx(PostgresQueryBuilder);

        sqlx::query_with(&sql, values)
            .execute(&self.pool)
            .await
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}
```

```
# various API/axum examples
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct ParseAccountIdError(String);

#[derive(Debug, Clone, PartialEq, Eq, Hash, Deserialize, Serialize)]
pub struct AccountId(Uuid);

impl AccountId {
    pub fn new() -> Self {
        Self(Uuid::new_v4())
    }
}

impl std::fmt::Display for AccountId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::str::FromStr for AccountId {
    type Err = ParseAccountIdError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let uuid = Uuid::parse_str(s).map_err(|e| ParseAccountIdError(e.to_string()))?;
        Ok(AccountId(uuid))
    }
}


use crate::{AccountId, CorixidaeClient, CorixidaeError};

use hyper::http::{Method, Request, header};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
pub struct AuthResponse {
    pub token_value: String,
    pub token_type: String,
}

impl AuthResponse {
    pub fn as_authorization(&self) -> String {
        format!("{} {}", self.token_type, self.token_value)
    }
}

#[derive(Debug, Deserialize, Serialize)]
pub struct AuthRequest {
    pub account_id: AccountId,
    // TODO: add & check their secret - just want to proof of concept for now.
}

impl CorixidaeClient {
    async fn authorize(&self) -> Result<(), CorixidaeError> {
        let request = Request::builder()
            .method(Method::POST)
            .uri(format!(
                "http://{addr}/authorize",
                addr = self.server_address
            ))
            .header(header::CONTENT_TYPE, mime::APPLICATION_JSON.as_ref())
            .body(hyper::body::Body::from(
                serde_json::to_string(&AuthRequest {
                    account_id: self.account_id.clone(),
                })
                .expect("AuthRequest must serialize"),
            ))
            .expect("must create valid Request");
        match self.client.request(request).await {
            Ok(response) => {
                if response.status().is_success() {
                    let response: AuthResponse = serde_json::from_slice(
                        &hyper::body::to_bytes(response.into_body())
                            .await
                            .expect("response body must to_bytes"),
                    )
                    .expect("response body must deserialize as AuthResponse");
                    self.authorization
                        .borrow_mut()
                        .replace(response.as_authorization());
                    Ok(())
                } else {
                    Err(CorixidaeError::HttpError(response.status()))
                }
            }
            Err(e) => Err(CorixidaeError::ConnectionError(e.to_string())),
        }
    }

    pub(crate) async fn lazy_authorize(&self) -> Result<String, CorixidaeError> {
        if self.authorization.borrow().is_none() {
            self.authorize().await?;
        }

        let auth = self.authorization.borrow();
        Ok(auth.as_ref().expect("authorization must be set").clone())
    }
}


/// Build the authorize route.
pub fn router(server_key: String) -> Router {
    initialize(server_key);
    Router::new().route("/", axum::routing::post(authorize))
}

async fn authorize(Json(request): Json<AuthRequest>) -> Result<Json<AuthResponse>, StatusCode> {
    // Everyone is authenticated (as long as their request is valid).
    let expires = get_expiry();
    let jwt =
        encode_jwt(request.account_id, expires).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(AuthResponse {
        token_value: jwt,
        token_type: "Bearer".to_string(),
    }))
}

/// Claims expire after 1 minute.
const CLAIM_DURATION: Duration = Duration::from_secs(60 * 60);

/// Generate an expiry for the JWT token.
/// Currently, claims expire after 1 minute.
/// We'll do something more nuanced in the future.
fn get_expiry() -> u64 {
    SystemTime::now()
        .add(CLAIM_DURATION)
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

// Axum framework method to extract the claims from a request.
// Since we need "static" access to the decoding key, we need the once cell trick (documented earlier).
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
                warn!("Unable to extract token from request: {error:?}");
                StatusCode::BAD_REQUEST
            })?;
        decode_jwt(bearer.token()).map_err(|error| match error {
            ClaimError::Forbidden => StatusCode::FORBIDDEN,
            ClaimError::Invalid => StatusCode::BAD_REQUEST,
        })
    }
}

use crate::model::dashboard::DashboardStore;
use crate::{model::corix::CorixStore, web};

use axum::http::Response;
use axum::{Router, body::Body, http::Request};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tower_http::trace::TraceLayer;
use tracing::{Span, info};

/// Run a corixidae server.
pub async fn run_server(port: u16, server_key: String) {
    web::content::initialize();
    let app = application(server_key);

    let address = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)), port);
    axum::Server::bind(&address)
        .serve(app.into_make_service())
        .await
        .unwrap();
}

/// Build the root application router.
pub fn application(server_key: String) -> Router {
    let corix_store = Arc::new(CorixStore::in_memory());
    let dashboard_store = Arc::new(DashboardStore::in_memory());

    Router::new()
        .nest("/authorize", web::auth::router(server_key))
        .nest("/corixes", web::corix::router(Arc::clone(&corix_store)))
        .nest("/data-query", web::data::router(corix_store))
        .nest(
            "/dashboards",
            web::dashboard::router(Arc::clone(&dashboard_store)),
        )
        .nest(
            "/current-dashboard",
            web::dashboard::current_router(dashboard_store),
        )
        .fallback(web::content::static_content)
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
```
