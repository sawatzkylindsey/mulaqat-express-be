//! Database access layer built on sqlx + sea-query (no ORM).

use chrono::{DateTime, Utc};
use sea_query::{Expr, ExprTrait, Func, Iden, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use serde::Deserialize;
use sqlx::types::Json;
use sqlx::PgPool;

use crate::api::{Passenger, RouteAvailability};

// --- sea-query table identifiers ---

#[derive(Iden)]
enum Route {
    Table,
    Id,
    Source,
    DepartureTime,
    Info,
    LockVersion,
}

#[derive(Iden)]
enum Ticket {
    Table,
    Rfid,
    TicketNumber,
    RouteId,
    CheckedIn,
}

#[derive(Iden)]
enum Login {
    Table,
    Source,
    Password,
}

/// The document-store payload stored in `route.info`. Unknown fields are ignored so the
/// document can grow (e.g. wheelchair seats) without a migration.
#[derive(Debug, Deserialize)]
struct RouteInfo {
    seats: i64,
    window_start: DateTime<Utc>,
    window_end: DateTime<Utc>,
}

// --- row views ---

#[derive(sqlx::FromRow)]
struct RouteRow {
    id: i64,
    source: String,
    departure_time: DateTime<Utc>,
    info: Json<RouteInfo>,
    lock_version: i32,
}

/// Errors that can arise while allocating tickets.
#[derive(Debug)]
pub enum AllocError {
    /// No route with the requested id exists.
    NotFound,
    /// The token's source does not own the requested route.
    Forbidden,
    /// Not enough seats remain for the requested passengers.
    InsufficientSeats,
    /// A requested ticket_number is already in use (ticket numbers are globally unique).
    DuplicateTicket,
    /// A requested rfid is already in use (rfids are globally unique).
    DuplicateRfid,
    /// An unexpected database error.
    Db(String),
}

impl From<sqlx::Error> for AllocError {
    fn from(e: sqlx::Error) -> Self {
        AllocError::Db(e.to_string())
    }
}

/// Verify a login. Passwords are plaintext by design (see README).
pub async fn login_verify(pool: &PgPool, source: &str, password: &str) -> Result<bool, String> {
    let (sql, values) = Query::select()
        .from(Login::Table)
        .column(Login::Password)
        .and_where(Expr::col(Login::Source).eq(source))
        .build_sqlx(PostgresQueryBuilder);

    let stored: Option<(String,)> = sqlx::query_as_with::<_, (String,), _>(&sql, values)
        .fetch_optional(pool)
        .await
        .map_err(|e| e.to_string())?;

    Ok(stored.map(|(p,)| p == password).unwrap_or(false))
}

/// List routes for a source with their remaining seat counts.
pub async fn available_routes(
    pool: &PgPool,
    source: &str,
) -> Result<Vec<RouteAvailability>, String> {
    let (sql, values) = Query::select()
        .from(Route::Table)
        .columns([
            Route::Id,
            Route::Source,
            Route::DepartureTime,
            Route::Info,
            Route::LockVersion,
        ])
        .and_where(Expr::col(Route::Source).eq(source))
        .order_by(Route::DepartureTime, sea_query::Order::Asc)
        .build_sqlx(PostgresQueryBuilder);

    let routes: Vec<RouteRow> = sqlx::query_as_with::<_, RouteRow, _>(&sql, values)
        .fetch_all(pool)
        .await
        .map_err(|e| e.to_string())?;

    if routes.is_empty() {
        return Ok(Vec::new());
    }

    // One grouped query for the tickets already allocated across these routes.
    let route_ids: Vec<i64> = routes.iter().map(|r| r.id).collect();
    let (sql, values) = Query::select()
        .from(Ticket::Table)
        .column(Ticket::RouteId)
        .expr(Func::count(Expr::col(Ticket::RouteId)))
        .and_where(Expr::col(Ticket::RouteId).is_in(route_ids.clone()))
        .group_by_col(Ticket::RouteId)
        .build_sqlx(PostgresQueryBuilder);

    let counts: Vec<(i64, i64)> = sqlx::query_as_with::<_, (i64, i64), _>(&sql, values)
        .fetch_all(pool)
        .await
        .map_err(|e| e.to_string())?;

    let used = |id: i64| counts.iter().find(|(rid, _)| *rid == id).map(|(_, c)| *c).unwrap_or(0);

    Ok(routes
        .into_iter()
        .map(|r| RouteAvailability {
            seats_available: std::cmp::max(r.info.seats - used(r.id), 0),
            window_start: r.info.window_start,
            window_end: r.info.window_end,
            id: r.id,
            departure_time: r.departure_time,
        })
        .collect())
}

/// Allocate tickets against a route using optimistic locking.
///
/// Workflow (retried on lock contention, per the README):
/// 1. read the route's `lock_version` and seat document,
/// 2. count already-allocated tickets and check remaining seats,
/// 3. in a transaction, bump `lock_version` iff it still matches, then insert tickets.
///
/// `caller_source` is the source from the caller's JWT; a route belonging to another
/// source cannot be allocated against.
pub async fn allocate(
    pool: &PgPool,
    caller_source: &str,
    route_id: i64,
    passengers: &[Passenger],
) -> Result<(), AllocError> {
    let requested = passengers.len() as i64;

    // This loop is guaranteed to terminate: a retry happens only when a competing
    // transaction committed a `lock_version` bump between our read and write, and every
    // such commit consumes at least one seat from a finite pool. After at most
    // `free_seats` interfering commits we either succeed or observe `InsufficientSeats`.
    loop {
        // Step 1: read the route.
        let (sql, values) = Query::select()
            .from(Route::Table)
            .columns([
                Route::Id,
                Route::Source,
                Route::DepartureTime,
                Route::Info,
                Route::LockVersion,
            ])
            .and_where(Expr::col(Route::Id).eq(route_id))
            .build_sqlx(PostgresQueryBuilder);

        let route: Option<RouteRow> = sqlx::query_as_with::<_, RouteRow, _>(&sql, values)
            .fetch_optional(pool)
            .await?;

        let route = route.ok_or(AllocError::NotFound)?;
        if route.source != caller_source {
            return Err(AllocError::Forbidden);
        }
        let expected_version = route.lock_version;
        let seats = route.info.seats;

        // Step 2: count existing tickets and check availability.
        let (sql, values) = Query::select()
            .from(Ticket::Table)
            .expr(Func::count(Expr::col(Ticket::RouteId)))
            .and_where(Expr::col(Ticket::RouteId).eq(route_id))
            .build_sqlx(PostgresQueryBuilder);

        let (used,): (i64,) = sqlx::query_as_with::<_, (i64,), _>(&sql, values)
            .fetch_one(pool)
            .await?;

        if seats - used < requested {
            return Err(AllocError::InsufficientSeats);
        }

        // Step 3: transactionally bump the lock version and insert tickets.
        let mut tx = pool.begin().await?;

        let (sql, values) = Query::update()
            .table(Route::Table)
            .value(Route::LockVersion, expected_version + 1)
            .and_where(Expr::col(Route::Id).eq(route_id))
            .and_where(Expr::col(Route::LockVersion).eq(expected_version))
            .build_sqlx(PostgresQueryBuilder);

        let result = sqlx::query_with(&sql, values).execute(&mut *tx).await?;
        if result.rows_affected() == 0 {
            // Someone else allocated between our read and write; retry from step 1.
            tx.rollback().await?;
            continue;
        }

        if !passengers.is_empty() {
            let mut insert = Query::insert();
            insert.into_table(Ticket::Table).columns([
                Ticket::Rfid,
                Ticket::TicketNumber,
                Ticket::RouteId,
                Ticket::CheckedIn,
            ]);
            for p in passengers {
                insert.values_panic([
                    p.rfid.clone().into(),
                    p.ticket_number.into(),
                    route_id.into(),
                    false.into(),
                ]);
            }
            let (sql, values) = insert.build_sqlx(PostgresQueryBuilder);
            if let Err(e) = sqlx::query_with(&sql, values).execute(&mut *tx).await {
                // A unique-violation means a requested ticket_number or rfid is already
                // taken. This is a permanent conflict (retrying won't help), so roll back
                // and report which one distinctly rather than as a generic 500.
                let duplicate = match &e {
                    sqlx::Error::Database(db) if db.is_unique_violation() => {
                        // Distinguish by the violated constraint/index name.
                        match db.constraint() {
                            Some(c) if c.contains("rfid") => Some(AllocError::DuplicateRfid),
                            _ => Some(AllocError::DuplicateTicket),
                        }
                    }
                    _ => None,
                };
                tx.rollback().await?;
                return Err(duplicate.unwrap_or_else(|| e.into()));
            }
        }

        tx.commit().await?;
        return Ok(());
    }
}
