use crate::config::get_config_dir;
use crate::dns::DnsServer;
use crate::proxy::ProxyServer;
use crate::tls::CertificateManager;
use serde::{Deserialize, Serialize};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tracing::{info, error, debug, warn};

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
        
        self.cleanup_stale_pid_file().await;
        
        let ports_to_check = [
            (self.http_port, "HTTP"),
            (self.https_port, "HTTPS"),
            (53, "DNS"),
            (Self::get_control_port(), "Control"),
        ];
        
        for (port, name) in &ports_to_check {
            if *port == 53 {
                continue;
            }
            
            match TcpStream::connect_timeout(
                &SocketAddr::new(std::net::IpAddr::V4(std::net::Ipv4Addr::new(127, 0, 0, 1)), *port),
                Duration::from_millis(500)
            ) {
                Ok(_) => {
                    let error_msg = format!(
                        "FATAL: 端口 {} ({}) 已被占用。\n\
                         这意味着守护进程已经在运行，或其他程序占用了该端口。\n\
                         请检查端口占用情况，或停止已运行的守护进程。",
                        port, name
                    );
                    error!("{}", error_msg);
                    return Err(anyhow::anyhow!(error_msg));
                }
                Err(_) => {
                    info!("端口 {} ({}) 可用", port, name);
                }
            }
        }
        
        if let Err(e) = self.write_pid_file().await {
            error!("Failed to write PID file: {}", e);
        }
        
        let config_dir = get_config_dir()
            .ok_or_else(|| {
                let error_msg = "FATAL: 无法获取配置目录";
                error!("{}", error_msg);
                anyhow::anyhow!(error_msg)
            })?;
        
        let cert_manager = CertificateManager::new(config_dir.clone());
        
        let ca_cert_path = cert_manager.ca_cert_path();
        let server_cert_path = cert_manager.server_cert_path();
        let server_key_path = cert_manager.server_key_path();
        
        info!("检查证书文件...");
        if !ca_cert_path.exists() {
            let error_msg = format!(
                "FATAL: CA 证书不存在: {}\n请先运行 'r-dns trust' 命令。",
                ca_cert_path.to_string_lossy()
            );
            error!("{}", error_msg);
            return Err(anyhow::anyhow!(error_msg));
        }
        info!("CA 证书: {}", ca_cert_path.to_string_lossy());
        
        if !server_cert_path.exists() {
            let error_msg = format!(
                "FATAL: 服务器证书不存在: {}\n请先运行 'r-dns trust' 命令。",
                server_cert_path.to_string_lossy()
            );
            error!("{}", error_msg);
            return Err(anyhow::anyhow!(error_msg));
        }
        info!("服务器证书: {}", server_cert_path.to_string_lossy());
        
        if !server_key_path.exists() {
            let error_msg = format!(
                "FATAL: 服务器私钥不存在: {}\n请先运行 'r-dns trust' 命令。",
                server_key_path.to_string_lossy()
            );
            error!("{}", error_msg);
            return Err(anyhow::anyhow!(error_msg));
        }
        info!("服务器私钥: {}", server_key_path.to_string_lossy());
        
        let proxy_server = ProxyServer::new(self.http_port, self.https_port)
            .with_cert_manager(cert_manager);
        
        let dns_mappings = {
            use crate::config::load_config;
            let config = load_config().unwrap_or_default();
            info!("加载域名映射，共 {} 条", config.mappings.len());
            for (domain, mapping) in &config.mappings {
                info!("  {} -> http://localhost:{}", domain, mapping.port);
            }
            config.mappings.into_iter().map(|(domain, m)| (domain, m.port)).collect()
        };
        
        let dns_server = DnsServer::with_mappings(Default::default(), dns_mappings);
        
        let control_addr = SocketAddr::from(([127, 0, 0, 1], Self::get_control_port()));
        
        info!("启动代理服务器 (HTTP: {}, HTTPS: {})...", self.http_port, self.https_port);
        let mut proxy_handle = tokio::spawn(async move {
            if let Err(e) = proxy_server.run().await {
                error!("代理服务器错误: {}", e);
                Err(e)
            } else {
                Ok(())
            }
        });
        
        info!("启动 DNS 服务器 (UDP 53)...");
        let mut dns_handle = tokio::spawn(async move {
            if let Err(e) = dns_server.run().await {
                error!("DNS 服务器错误: {}", e);
                Err(e)
            } else {
                Ok(())
            }
        });
        
        info!("启动控制服务器 on {}...", control_addr);
        let listener = match TcpListener::bind(control_addr).await {
            Ok(l) => l,
            Err(e) => {
                let error_msg = format!(
                    "FATAL: 无法绑定控制端口 {}: {}\n\
                     请检查权限（绑定端口需要管理员权限）或端口是否被占用。",
                    control_addr.port(), e
                );
                error!("{}", error_msg);
                return Err(anyhow::anyhow!(error_msg));
            }
        };
        
        info!("守护进程启动成功！");
        info!("  - HTTP 端口: {}", self.http_port);
        info!("  - HTTPS 端口: {}", self.https_port);
        info!("  - DNS 端口: 53 (UDP)");
        info!("  - 控制端口: {}", Self::get_control_port());
        
        use std::pin::Pin;
        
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
                result = &mut proxy_handle => {
                    match result {
                        Ok(Err(e)) => error!("代理服务器已停止: {}", e),
                        Ok(Ok(())) => info!("代理服务器已正常停止"),
                        Err(e) => error!("代理服务器任务错误: {}", e),
                    }
                }
                result = &mut dns_handle => {
                    match result {
                        Ok(Err(e)) => error!("DNS 服务器已停止: {}", e),
                        Ok(Ok(())) => info!("DNS 服务器已正常停止"),
                        Err(e) => error!("DNS 服务器任务错误: {}", e),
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
    
    async fn cleanup_stale_pid_file(&self) {
        if let Some(pid_file) = crate::daemon::client::DaemonClient::get_pid_file() {
            if pid_file.exists() {
                if let Ok(pid_str) = tokio::fs::read_to_string(&pid_file).await {
                    if let Ok(pid) = pid_str.trim().parse::<u32>() {
                        if crate::daemon::client::is_process_running(pid) {
                            warn!("检测到 PID 文件存在，且进程 {} 可能仍在运行", pid);
                        } else {
                            info!("清理过期的 PID 文件 (进程 {} 已不存在)", pid);
                            let _ = tokio::fs::remove_file(&pid_file).await;
                        }
                    }
                }
            }
        }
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
