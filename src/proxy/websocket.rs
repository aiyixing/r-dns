use axum::{
    body::Body,
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{Request, StatusCode},
    response::IntoResponse,
    Extension,
};
use futures_util::{
    sink::SinkExt,
    stream::StreamExt,
};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;
use tokio_tungstenite::{
    connect_async,
    tungstenite::protocol::Message as TungsteniteMessage,
};
use tracing::{info, debug, error};

#[derive(Clone)]
pub struct WebSocketState {
    pub mappings: Arc<RwLock<HashMap<String, u16>>>,
}

impl WebSocketState {
    pub fn new() -> Self {
        Self {
            mappings: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub async fn update_mappings(&self, mappings: HashMap<String, u16>) {
        let mut state = self.mappings.write().await;
        *state = mappings;
    }
}

impl Default for WebSocketState {
    fn default() -> Self {
        Self::new()
    }
}

pub async fn websocket_handler(
    ws: WebSocketUpgrade,
    Extension(state): Extension<WebSocketState>,
    req: Request<Body>,
) -> Result<impl IntoResponse, StatusCode> {
    let host = extract_host(&req)
        .ok_or(StatusCode::BAD_REQUEST)?;
    
    debug!("WebSocket upgrade request for host: {}", host);
    
    let port = {
        let mappings = state.mappings.read().await;
        mappings.get(&host).copied()
    };
    
    let port = port.ok_or_else(|| {
        error!("No mapping found for WebSocket host: {}", host);
        StatusCode::NOT_FOUND
    })?;
    
    let path = req.uri().path().to_string();
    let query = req.uri().query().unwrap_or("");
    
    let ws_uri = if query.is_empty() {
        format!("ws://127.0.0.1:{}{}", port, path)
    } else {
        format!("ws://127.0.0.1:{}{}?{}", port, path, query)
    };
    
    info!("WebSocket proxy to: {}", ws_uri);
    
    Ok(ws.on_upgrade(move |socket| handle_websocket(socket, ws_uri)))
}

pub async fn handle_websocket(mut client_ws: WebSocket, target_uri: String) {
    debug!("Starting WebSocket proxy to: {}", target_uri);
    
    let (mut server_ws, _response) = match connect_async(&target_uri).await {
        Ok((ws, resp)) => {
            debug!("Connected to upstream WebSocket: {:?}", resp.status());
            (ws, resp)
        }
        Err(e) => {
            error!("Failed to connect to upstream WebSocket: {}", e);
            let _ = client_ws.close().await;
            return;
        }
    };
    
    loop {
        tokio::select! {
            msg = client_ws.recv() => {
                match msg {
                    Some(Ok(msg)) => {
                        let is_close = matches!(&msg, Message::Close(_));
                        let is_ping = matches!(&msg, Message::Ping(_));
                        let is_pong = matches!(&msg, Message::Pong(_));
                        
                        if is_close {
                            debug!("Client sent close frame");
                            let _ = server_ws.send(convert_message_to_tungstenite(msg)).await;
                            break;
                        }
                        
                        if is_ping || is_pong {
                            let _ = server_ws.send(convert_message_to_tungstenite(msg)).await;
                            continue;
                        }
                        
                        if let Err(e) = server_ws.send(convert_message_to_tungstenite(msg)).await {
                            error!("Failed to send message to server: {}", e);
                            break;
                        }
                    }
                    Some(Err(e)) => {
                        error!("Client WebSocket error: {}", e);
                        break;
                    }
                    None => {
                        debug!("Client WebSocket closed");
                        break;
                    }
                }
            }
            msg = server_ws.next() => {
                match msg {
                    Some(Ok(msg)) => {
                        let converted = match convert_message_from_tungstenite(msg) {
                            Ok(m) => m,
                            Err(e) => {
                                error!("Message conversion error: {}", e);
                                continue;
                            }
                        };
                        
                        let is_close = matches!(&converted, Message::Close(_));
                        
                        if is_close {
                            debug!("Server sent close frame");
                            let _ = client_ws.send(converted).await;
                            break;
                        }
                        
                        if let Err(e) = client_ws.send(converted).await {
                            error!("Failed to send message to client: {}", e);
                            break;
                        }
                    }
                    Some(Err(e)) => {
                        error!("Server WebSocket error: {}", e);
                        break;
                    }
                    None => {
                        debug!("Server WebSocket closed");
                        break;
                    }
                }
            }
        }
    }
    
    let _ = client_ws.close().await;
    let _ = server_ws.close(None).await;
    
    debug!("WebSocket proxy connection closed");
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

fn convert_message_to_tungstenite(msg: Message) -> TungsteniteMessage {
    match msg {
        Message::Text(t) => TungsteniteMessage::Text(t.into()),
        Message::Binary(b) => TungsteniteMessage::Binary(b.into()),
        Message::Ping(p) => TungsteniteMessage::Ping(p.into()),
        Message::Pong(p) => TungsteniteMessage::Pong(p.into()),
        Message::Close(c) => {
            let frame = c.map(|f| tokio_tungstenite::tungstenite::protocol::CloseFrame {
                code: tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode::from(f.code),
                reason: f.reason.to_string().into(),
            });
            TungsteniteMessage::Close(frame)
        }
    }
}

fn convert_message_from_tungstenite(msg: TungsteniteMessage) -> Result<Message, String> {
    match msg {
        TungsteniteMessage::Text(t) => Ok(Message::Text(t.to_string())),
        TungsteniteMessage::Binary(b) => Ok(Message::Binary(b.to_vec())),
        TungsteniteMessage::Ping(p) => Ok(Message::Ping(p.to_vec())),
        TungsteniteMessage::Pong(p) => Ok(Message::Pong(p.to_vec())),
        TungsteniteMessage::Close(c) => {
            let frame = c.map(|f| axum::extract::ws::CloseFrame {
                code: f.code.into(),
                reason: f.reason.to_string().into(),
            });
            Ok(Message::Close(frame))
        }
        TungsteniteMessage::Frame(_) => Err("Raw frames not supported".to_string()),
    }
}
