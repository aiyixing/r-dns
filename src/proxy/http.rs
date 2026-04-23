use axum::{
    body::Body,
    http::{Request, Response, StatusCode, HeaderMap},
    response::IntoResponse,
    Extension,
};
use hyper::body::Incoming;
use hyper_util::{
    client::legacy::{connect::HttpConnector, Client as HyperClient},
    rt::TokioExecutor,
};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::{info, debug, error};

#[derive(Clone)]
pub struct ProxyState {
    pub mappings: Arc<RwLock<HashMap<String, u16>>>,
    pub client: HyperClient<HttpConnector, Body>,
}

impl ProxyState {
    pub fn new() -> Self {
        let connector = HttpConnector::new();
        let client = HyperClient::builder(TokioExecutor::new())
            .build(connector);
        
        Self {
            mappings: Arc::new(RwLock::new(HashMap::new())),
            client,
        }
    }

    pub async fn update_mappings(&self, mappings: HashMap<String, u16>) {
        let mut state = self.mappings.write().await;
        *state = mappings;
    }
}

impl Default for ProxyState {
    fn default() -> Self {
        Self::new()
    }
}

pub async fn proxy_handler(
    Extension(state): Extension<ProxyState>,
    req: Request<Body>,
) -> Result<Response<Body>, StatusCode> {
    let host = extract_host(&req)
        .ok_or(StatusCode::BAD_REQUEST)?;
    
    debug!("Proxy request for host: {}", host);
    
    let port = {
        let mappings = state.mappings.read().await;
        mappings.get(&host).copied()
    };
    
    let port = port.ok_or_else(|| {
        error!("No mapping found for host: {}", host);
        StatusCode::NOT_FOUND
    })?;
    
    let method = req.method().clone();
    let uri = req.uri().clone();
    let headers = req.headers().clone();
    
    info!("Proxying {} {} -> localhost:{}", method, uri, port);
    
    let target_uri = format!("http://127.0.0.1:{}{}", port, uri);
    
    let mut proxy_req = Request::builder()
        .method(method)
        .uri(&target_uri)
        .body(req.into_body())
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    
    *proxy_req.headers_mut() = filter_proxy_headers(headers);
    
    let response = state.client
        .request(proxy_req)
        .await
        .map_err(|e| {
            error!("Proxy error: {}", e);
            StatusCode::BAD_GATEWAY
        })?;
    
    let response = convert_response(response).await?;
    
    Ok(response)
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

fn filter_proxy_headers(headers: HeaderMap) -> HeaderMap {
    let mut filtered = HeaderMap::new();
    
    for (key, value) in headers.iter() {
        let key_str = key.as_str().to_lowercase();
        
        if key_str == "connection" || 
           key_str == "keep-alive" || 
           key_str == "proxy-connection" ||
           key_str == "proxy-authenticate" ||
           key_str == "proxy-authorization" ||
           key_str == "te" ||
           key_str == "trailer" ||
           key_str == "transfer-encoding" ||
           key_str == "upgrade" {
            continue;
        }
        
        filtered.insert(key.clone(), value.clone());
    }
    
    filtered
}

async fn convert_response(res: Response<Incoming>) -> Result<Response<Body>, StatusCode> {
    let (parts, body) = res.into_parts();
    
    let body = Body::new(body);
    
    Ok(Response::from_parts(parts, body))
}

pub async fn health_handler() -> impl IntoResponse {
    (StatusCode::OK, "OK")
}
