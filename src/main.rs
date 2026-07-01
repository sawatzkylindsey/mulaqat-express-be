use std::net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs};
use std::time::Duration;
use axum::http::StatusCode;
use axum::{Json, Router, body::Body, http::Request, http::Response};
use blarg::{CommandLineParser, Parameter, Scalar, Switch, derive::BlargParser};
use tracing::{info, Span};
use serde::{Deserialize, Serialize};
use tower_http::trace::TraceLayer;

#[tokio::main]
async fn main() {
    let parameters = Parameters::blarg_parse();
    tracing_subscriber::fmt::init();
    info!("Running {} {parameters:?}.", env!("CARGO_CRATE_NAME"));
    run_server(parameters.port, parameters.server_key).await;
}

#[derive(Debug, PartialEq, Eq, BlargParser)]
pub struct Parameters {
    pub verbose: bool,
    pub port: u16,
    pub server_key: String,
}

impl Default for Parameters {
    fn default() -> Self {
        Self {
            verbose: false,
            port: 80,
            server_key: "moot".to_string(),
        }
    }
}

/// Run a corixidae server.
pub async fn run_server(port: u16, server_key: String) {
    // web::content::initialize();
    let app = application(server_key);

    let address = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)), port);
    axum::Server::bind(&address)
        .serve(app.into_make_service())
        .await
        .unwrap();
}

pub fn application(_server_key: String) -> Router {
    Router::new()
        .route("/hello-world", axum::routing::get(hello_world))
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

pub async fn hello_world() -> Result<Json<GetResponse>, StatusCode> {
    Ok(Json(GetResponse{ data: "hello world!".to_string()}))
}

#[derive(Debug, Deserialize, Serialize)]
pub struct GetResponse {
    pub data: String,
}
