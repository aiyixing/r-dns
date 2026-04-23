use crate::config::load_config;
use crate::proxy::http::{self, ProxyState};
use crate::proxy::websocket::{self, WebSocketState};
use crate::tls::CertificateManager;
use axum::{
    body::Body,
    extract::{ws::WebSocketUpgrade, Extension, FromRequest, State},
    http::{header, Request, StatusCode},
    response::{IntoResponse, Response},
    Router,
};
use hyper::body::Incoming;
use hyper_util::rt::TokioExecutor;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::RwLock;
use tokio_rustls::TlsAcceptor;
use tower::{Service, ServiceExt};
use tracing::{info, debug, error};

#[cfg(feature = "rustls")]
use rustls_pemfile::{certs, pkcs8_private_keys};
#[cfg(feature = "rustls")]
use std::fs::File;
#[cfg(feature = "rustls")]
use std::io::BufReader;
#[cfg(feature = "rustls")]
use tokio_rustls::rustls::ServerConfig;
#[cfg(feature = "rustls")]
use rustls_pki_types::{CertificateDer, PrivateKeyDer};

#[derive(Clone)]
pub struct AppState {
    pub proxy: ProxyState,
    pub websocket: WebSocketState,
}

pub struct ProxyServer {
    http_port: u16,
    https_port: u16,
    cert_manager: Option<CertificateManager>,
    mappings: Arc<RwLock<HashMap<String, u16>>>,
}

impl ProxyServer {
    pub fn new(http_port: u16, https_port: u16) -> Self {
        Self {
            http_port,
            https_port,
            cert_manager: None,
            mappings: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub fn with_cert_manager(mut self, cert_manager: CertificateManager) -> Self {
        self.cert_manager = Some(cert_manager);
        self
    }

    pub async fn update_mappings_from_config(&self) -> anyhow::Result<()> {
        let config = load_config()?;
        let mut mappings = self.mappings.write().await;
        
        mappings.clear();
        for (domain, mapping) in config.mappings {
            mappings.insert(domain, mapping.port);
        }
        
        debug!("Updated mappings: {:?}", mappings);
        Ok(())
    }

    fn create_router(&self) -> Router {
        let proxy_state = ProxyState {
            mappings: self.mappings.clone(),
            ..Default::default()
        };
        
        let ws_state = WebSocketState {
            mappings: self.mappings.clone(),
        };

        let app_state = AppState {
            proxy: proxy_state.clone(),
            websocket: ws_state.clone(),
        };

        Router::new()
            .fallback(fallback_handler)
            .route("/health", axum::routing::get(http::health_handler))
            .layer(axum::extract::Extension(proxy_state))
            .layer(axum::extract::Extension(ws_state))
            .with_state(app_state)
    }

    pub async fn run(&self) -> anyhow::Result<()> {
        self.update_mappings_from_config().await?;
        
        let app = self.create_router();

        let http_addr = SocketAddr::from(([0, 0, 0, 0], self.http_port));
        let https_addr = SocketAddr::from(([0, 0, 0, 0], self.https_port));

        info!("Starting HTTP proxy on http://{}", http_addr);
        info!("Starting HTTPS proxy on https://{}", https_addr);

        let http_listener = TcpListener::bind(http_addr).await?;
        
        let http_app = app.clone();
        tokio::spawn(async move {
            if let Err(e) = axum::serve(http_listener, http_app).await {
                error!("HTTP server error: {}", e);
            }
        });

        if let Some(cert_manager) = &self.cert_manager {
            let tls_acceptor = match self.create_tls_acceptor(cert_manager).await {
                Ok(acceptor) => acceptor,
                Err(e) => {
                    error!("Failed to create TLS acceptor: {}", e);
                    info!("HTTPS server will not be available");
                    tokio::signal::ctrl_c().await?;
                    return Ok(());
                }
            };

            let https_listener = TcpListener::bind(https_addr).await?;
            
            info!("HTTPS server is ready");

            loop {
                tokio::select! {
                    result = https_listener.accept() => {
                        match result {
                            Ok((stream, peer_addr)) => {
                                debug!("New HTTPS connection from {}", peer_addr);
                                let acceptor = tls_acceptor.clone();
                                let app = app.clone();
                                
                                tokio::spawn(async move {
                                    if let Err(e) = handle_https_connection(stream, acceptor, app).await {
                                        debug!("HTTPS connection error: {}", e);
                                    }
                                });
                            }
                            Err(e) => {
                                error!("Accept error: {}", e);
                            }
                        }
                    }
                    _ = tokio::signal::ctrl_c() => {
                        info!("Shutting down...");
                        break;
                    }
                }
            }
        } else {
            info!("No certificate manager configured, HTTPS server disabled");
            tokio::signal::ctrl_c().await?;
        }

        Ok(())
    }

    #[cfg(feature = "rustls")]
    async fn create_tls_acceptor(&self, cert_manager: &CertificateManager) -> anyhow::Result<TlsAcceptor> {
        cert_manager.ensure_certificates()?;
        
        let certs: Vec<CertificateDer<'static>> = {
            let cert_file = File::open(cert_manager.server_cert_path())?;
            let mut reader = BufReader::new(cert_file);
            certs(&mut reader)
                .filter_map(|c| c.ok())
                .collect::<Vec<_>>()
        };
        
        let keys: Vec<PrivateKeyDer<'static>> = {
            let key_file = File::open(cert_manager.server_key_path())?;
            let mut reader = BufReader::new(key_file);
            pkcs8_private_keys(&mut reader)
                .filter_map(|k| k.ok())
                .map(|k| k.into())
                .collect::<Vec<_>>()
        };
        
        if keys.is_empty() {
            anyhow::bail!("No private keys found in server key file");
        }
        
        let config = ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(certs, keys[0].clone_key())?;
        
        Ok(TlsAcceptor::from(Arc::new(config)))
    }

    #[cfg(not(feature = "rustls"))]
    async fn create_tls_acceptor(&self, _cert_manager: &CertificateManager) -> anyhow::Result<TlsAcceptor> {
        anyhow::bail!("Rustls feature is not enabled");
    }
}

#[cfg(feature = "rustls")]
async fn handle_https_connection(
    stream: TcpStream,
    acceptor: TlsAcceptor,
    app: Router,
) -> anyhow::Result<()> {
    let tls_stream = acceptor.accept(stream).await?;
    
    let service = hyper::service::service_fn(move |req: Request<Incoming>| {
        let app = app.clone();
        async move {
            let (parts, body) = req.into_parts();
            let axum_body = Body::new(body);
            let axum_req = Request::from_parts(parts, axum_body);
            
            let mut make_service = app.into_make_service();
            let addr = std::net::SocketAddr::from(([127, 0, 0, 1], 0));
            let svc = Service::call(&mut make_service, &addr).await?;
            let result = svc.oneshot(axum_req).await;
            result.map_err(|e| anyhow::anyhow!(e))
        }
    });
    
    let builder = hyper_util::server::conn::auto::Builder::new(TokioExecutor::new());
    
    builder
        .serve_connection_with_upgrades(
            hyper_util::rt::TokioIo::new(tls_stream),
            service,
        )
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    
    Ok(())
}

async fn fallback_handler(
    State(state): State<AppState>,
    Extension(proxy_state): Extension<ProxyState>,
    Extension(ws_state): Extension<WebSocketState>,
    req: Request<Body>,
) -> Response<Body> {
    let is_websocket = req.headers()
        .get(header::CONNECTION)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_lowercase().contains("upgrade"))
        .unwrap_or(false);
    
    let has_upgrade = req.headers()
        .get(header::UPGRADE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_lowercase() == "websocket")
        .unwrap_or(false);
    
    if is_websocket && has_upgrade {
        debug!("Detected WebSocket upgrade request");
        
        let host = extract_host(&req).unwrap_or_default();
        let port = {
            let mappings = ws_state.mappings.read().await;
            mappings.get(&host).copied()
        };
        
        let port = match port {
            Some(p) => p,
            None => {
                error!("No mapping found for WebSocket host: {}", host);
                return Response::builder()
                    .status(StatusCode::NOT_FOUND)
                    .body(Body::from("No mapping found for this host"))
                    .unwrap();
            }
        };
        
        let path = req.uri().path().to_string();
        let query = req.uri().query().unwrap_or("");
        
        let ws_uri = if query.is_empty() {
            format!("ws://127.0.0.1:{}{}", port, path)
        } else {
            format!("ws://127.0.0.1:{}{}?{}", port, path, query)
        };
        
        match WebSocketUpgrade::from_request(req, &()).await {
            Ok(upgrade) => {
                return upgrade.on_upgrade(|socket| {
                    websocket::handle_websocket(socket, ws_uri)
                }).into_response();
            }
            Err(e) => {
                error!("Failed to extract WebSocket upgrade: {}", e);
                return Response::builder()
                    .status(StatusCode::BAD_REQUEST)
                    .body(Body::from("WebSocket upgrade required"))
                    .unwrap();
            }
        }
    }
    
    match http::proxy_handler(Extension(proxy_state), req).await {
        Ok(resp) => resp,
        Err(status) => {
            Response::builder()
                .status(status)
                .body(Body::from("Proxy error"))
                .unwrap()
        }
    }
}

fn extract_host<B>(req: &Request<B>) -> Option<String> {
    req.headers()
        .get("host")
        .and_then(|h| h.to_str().ok())
        .map(|s| {
            if let Some(pos) = s.find(':') {
                s[..pos].to_string()
            } else {
                s.to_string()
            }
        })
}
