use crate::config::get_config_dir;
use crate::daemon::server::{DaemonCommand, DaemonResponse};
use serde::de::DeserializeOwned;
use std::net::SocketAddr;
use tokio::net::TcpStream;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tracing::debug;

pub struct DaemonClient;

impl DaemonClient {
    pub fn get_pid_file() -> Option<std::path::PathBuf> {
        get_config_dir().map(|dir| dir.join("daemon.pid"))
    }

    pub fn is_running() -> bool {
        if let Some(pid_file) = Self::get_pid_file() {
            if pid_file.exists() {
                if let Ok(pid_str) = std::fs::read_to_string(&pid_file) {
                    if let Ok(pid) = pid_str.trim().parse::<u32>() {
                        return is_process_running(pid);
                    }
                }
            }
        }
        false
    }

    pub fn get_pid() -> Option<u32> {
        if let Some(pid_file) = Self::get_pid_file() {
            if pid_file.exists() {
                if let Ok(pid_str) = std::fs::read_to_string(&pid_file) {
                    if let Ok(pid) = pid_str.trim().parse::<u32>() {
                        return Some(pid);
                    }
                }
            }
        }
        None
    }

    pub async fn send_command(cmd: DaemonCommand) -> anyhow::Result<DaemonResponse> {
        let addr = SocketAddr::from(([127, 0, 0, 1], crate::daemon::server::DaemonServer::get_control_port()));
        
        let mut stream = TcpStream::connect(&addr).await?;
        
        let cmd_json = serde_json::to_string(&cmd)?;
        stream.write_all(cmd_json.as_bytes()).await?;
        
        let mut buffer = [0u8; 4096];
        let n = stream.read(&mut buffer).await?;
        
        let response: DaemonResponse = serde_json::from_slice(&buffer[..n])?;
        
        Ok(response)
    }

    pub async fn ping() -> bool {
        match Self::send_command(DaemonCommand::Ping).await {
            Ok(DaemonResponse::Pong) => true,
            _ => false,
        }
    }

    pub async fn stop() -> anyhow::Result<()> {
        match Self::send_command(DaemonCommand::Stop).await {
            Ok(DaemonResponse::Stopped) => {
                if let Some(pid_file) = Self::get_pid_file() {
                    let _ = std::fs::remove_file(pid_file);
                }
                Ok(())
            }
            Ok(DaemonResponse::Error(e)) => anyhow::bail!(e),
            Err(e) => anyhow::bail!("Failed to communicate with daemon: {}", e),
            _ => anyhow::bail!("Unexpected response"),
        }
    }
}

#[cfg(windows)]
fn is_process_running(pid: u32) -> bool {
    use std::process::Command;
    
    let output = Command::new("tasklist")
        .args(["/FI", &format!("PID eq {}", pid), "/NH"])
        .output();
    
    match output {
        Ok(output) => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            stdout.contains(&pid.to_string())
        }
        Err(_) => false,
    }
}

#[cfg(unix)]
fn is_process_running(pid: u32) -> bool {
    use nix::sys::signal::{kill, Signal};
    use nix::unistd::Pid;
    
    kill(Pid::from_raw(pid as i32), None).is_ok()
}
