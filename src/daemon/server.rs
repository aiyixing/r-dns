use crate::config::get_config_dir;
use crate::dns::DnsServer;
use crate::proxy::ProxyServer;
use crate::tls::CertificateManager;
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use tokio::net::TcpListener;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tracing::{info, error, debug};

#[derive(Debug, Serialize, Deserialize)]
pub enum DaemonCommand {
    Status,
    Stop,
    Ping,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum DaemonResponse {
    Status { running: bool, pid: u32 },
    Stopped,
    Pong,
    Error(String),
}

pub struct DaemonServer {
    http_port: u16,
    https_port: u16,
}

impl DaemonServer {
    pub fn new(http_port: u16, https_port: u16) -> Self {
        Self {
            http_port,
            https_port,
        }
    }

    pub fn get_socket_path() -> std::path::PathBuf {
        #[cfg(unix)]
        {
            if let Some(config_dir) = get_config_dir() {
                return config_dir.join("daemon.sock");
            }
            std::path::PathBuf::from("/tmp/r-dns.sock")
        }
        #[cfg(windows)]
        {
            std::path::PathBuf::from("")
        }
    }

    pub fn get_control_port() -> u16 {
        19777
    }

    pub async fn run(&self) -> anyhow::Result<()> {
        info!("Starting r-dns daemon");
        
        let pid = std::process::id();
        info!("Daemon PID: {}", pid);
        
        if let Err(e) = self.write_pid_file().await {
            error!("Failed to write PID file: {}", e);
        }
        
        let config_dir = get_config_dir()
            .ok_or_else(|| anyhow::anyhow!("Cannot get config directory"))?;
        
        let cert_manager = CertificateManager::new(config_dir.clone());
        
        let proxy_server = ProxyServer::new(self.http_port, self.https_port)
            .with_cert_manager(cert_manager);
        
        let dns_mappings = {
            use crate::config::load_config;
            let config = load_config().unwrap_or_default();
            config.mappings.into_iter().map(|(domain, m)| (domain, m.port)).collect()
        };
        
        let dns_server = DnsServer::with_mappings(Default::default(), dns_mappings);
        
        let control_addr = SocketAddr::from(([127, 0, 0, 1], Self::get_control_port()));
        
        tokio::spawn(async move {
            if let Err(e) = proxy_server.run().await {
                error!("Proxy server error: {}", e);
            }
        });
        
        tokio::spawn(async move {
            if let Err(e) = dns_server.run().await {
                error!("DNS server error: {}", e);
            }
        });
        
        info!("Starting control server on {}", control_addr);
        
        let listener = TcpListener::bind(control_addr).await?;
        
        loop {
            tokio::select! {
                result = listener.accept() => {
                    match result {
                        Ok((mut stream, addr)) => {
                            debug!("Control connection from {}", addr);
                            
                            tokio::spawn(async move {
                                let mut buffer = [0u8; 1024];
                                
                                match stream.read(&mut buffer).await {
                                    Ok(n) if n > 0 => {
                                        let response = match serde_json::from_slice::<DaemonCommand>(&buffer[..n]) {
                                            Ok(cmd) => handle_command(cmd),
                                            Err(e) => DaemonResponse::Error(format!("Invalid command: {}", e)),
                                        };
                                        
                                        let response_json = serde_json::to_string(&response)
                                            .unwrap_or_else(|_| r#"{"error":"Serialization failed"}"#.to_string());
                                        
                                        let _ = stream.write_all(response_json.as_bytes()).await;
                                    }
                                    Ok(_) => debug!("Empty control message"),
                                    Err(e) => error!("Control read error: {}", e),
                                }
                            });
                        }
                        Err(e) => {
                            error!("Control accept error: {}", e);
                        }
                    }
                }
                _ = tokio::signal::ctrl_c() => {
                    info!("Received shutdown signal");
                    break;
                }
            }
        }
        
        let _ = self.cleanup_pid_file().await;
        info!("Daemon stopped");
        
        Ok(())
    }

    async fn write_pid_file(&self) -> anyhow::Result<()> {
        let config_dir = get_config_dir()
            .ok_or_else(|| anyhow::anyhow!("Cannot get config directory"))?;
        
        let pid_file = config_dir.join("daemon.pid");
        let pid = std::process::id().to_string();
        
        tokio::fs::write(pid_file, pid).await?;
        
        Ok(())
    }

    async fn cleanup_pid_file(&self) -> anyhow::Result<()> {
        let config_dir = get_config_dir()
            .ok_or_else(|| anyhow::anyhow!("Cannot get config directory"))?;
        
        let pid_file = config_dir.join("daemon.pid");
        
        if pid_file.exists() {
            tokio::fs::remove_file(pid_file).await?;
        }
        
        Ok(())
    }
}

fn handle_command(cmd: DaemonCommand) -> DaemonResponse {
    match cmd {
        DaemonCommand::Status => {
            DaemonResponse::Status {
                running: true,
                pid: std::process::id(),
            }
        }
        DaemonCommand::Stop => {
            tokio::spawn(async {
                tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
                std::process::exit(0);
            });
            DaemonResponse::Stopped
        }
        DaemonCommand::Ping => {
            DaemonResponse::Pong
        }
    }
}
