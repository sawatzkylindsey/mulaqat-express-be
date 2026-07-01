//! Wire types for the HTTP API (request / response bodies).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

// --- Authentication API ---

#[derive(Debug, Deserialize)]
pub struct AuthRequest {
    pub source: String,
    pub password: String,
}

#[derive(Debug, Serialize)]
pub struct AuthResponse {
    pub token_value: String,
    pub token_type: String,
}

// --- Ticket Sales API ---

#[derive(Debug, Deserialize)]
pub struct AvailableRoutesRequest {
    /// The caller's source, cross-verified against the JWT claim.
    pub source: String,
}

#[derive(Debug, Serialize)]
pub struct AvailableRoutesResponse {
    pub routes: Vec<RouteAvailability>,
}

#[derive(Debug, Serialize)]
pub struct RouteAvailability {
    pub id: i64,
    pub departure_time: DateTime<Utc>,
    pub window_start: DateTime<Utc>,
    pub window_end: DateTime<Utc>,
    pub seats_available: i64,
}

#[derive(Debug, Deserialize)]
pub struct AllocateRequest {
    /// The route ID to allocate against.
    pub id: i64,
    pub passengers: Vec<Passenger>,
}

#[derive(Debug, Deserialize)]
pub struct Passenger {
    pub rfid: String,
    pub ticket_number: i32,
}

/// Body returned with a 409 CONFLICT from `/allocate`, so the front end can tell the
/// two conflict cases apart and present the difference.
#[derive(Debug, Serialize)]
pub struct ConflictResponse {
    pub reason: ConflictReason,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictReason {
    /// The route no longer has enough seats for the request.
    InsufficientSeats,
    /// A requested ticket_number is already in use (they are globally unique).
    DuplicateTicketNumber,
    /// A requested rfid is already in use (they are globally unique).
    DuplicateRfid,
}
