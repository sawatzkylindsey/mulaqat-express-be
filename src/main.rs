use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use blarg::{derive::BlargParser, CommandLineParser, Parameter, Scalar, Switch};
use sqlx::postgres::PgPoolOptions;
use tracing::info;

mod api;
mod auth;
mod db;
mod web;

#[tokio::main]
async fn main() {
    let parameters = Parameters::blarg_parse();
    tracing_subscriber::fmt::init();
    info!("Running {} {parameters:?}.", env!("CARGO_CRATE_NAME"));

    // The DATABASE_URL env var wins if set, otherwise fall back to the CLI parameter.
    let database_url =
        std::env::var("DATABASE_URL").unwrap_or_else(|_| parameters.database_url.clone());

    run_server(parameters.port, parameters.server_key, database_url).await;
}

#[derive(Debug, PartialEq, Eq, BlargParser)]
pub struct Parameters {
    pub verbose: bool,
    pub port: u16,
    /// Secret used to sign/verify JWTs.
    pub server_key: String,
    /// Postgres connection string (overridden by the DATABASE_URL env var).
    pub database_url: String,
}

impl Default for Parameters {
    fn default() -> Self {
        Self {
            verbose: false,
            port: 3000,
            server_key: "moot".to_string(),
            database_url: "postgres://localhost:5432/mulaqat".to_string(),
        }
    }
}

/// Run the mulaqat-express backend server.
pub async fn run_server(port: u16, server_key: String, database_url: String) {
    auth::initialize(&server_key);

    let pool = PgPoolOptions::new()
        .max_connections(8)
        .connect(&database_url)
        .await
        .expect("failed to connect to postgres");

    // Apply any migrations in ./migrations not yet recorded in sqlx's `_sqlx_migrations`
    // ledger. This reconciles against that ledger, NOT the live schema: a database whose
    // tables were created out-of-band (or under an earlier, since-edited migration) has no
    // ledger row, so sqlx re-runs 001 and fails with "relation already exists".
    sqlx::migrate!()
        .run(&pool)
        .await
        .expect("failed to run migrations");

    let app = web::application(pool);

    let address = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)), port);
    info!("listening on http://{address}");
    axum::Server::bind(&address)
        .serve(app.into_make_service())
        .await
        .unwrap();
}
