mod cli;
mod config;
mod output;
mod proxy;
mod tls;
mod hosts;
mod daemon;

use cli::{Cli, Commands};
use clap::Parser;
use config::{add_mapping, remove_mapping, get_mappings, get_config_dir};
use output::{print_success, print_error, MappingInfo, DaemonStatus, format_domain};
use tls::{CertificateManager, TrustManager};
use hosts::HostsManager;
use daemon::{DaemonClient, DaemonServer};

use serde_json::json;
use std::process::Command;

#[tokio::main]
async fn main() {
    init_logging();
    
    let cli = Cli::parse();
    
    let result = match cli.command {
        Commands::Add { name, port } => handle_add(name, port).await,
        Commands::Remove { name } => handle_remove(name).await,
        Commands::List => handle_list().await,
        Commands::Start => handle_start().await,
        Commands::Stop => handle_stop().await,
        Commands::Status => handle_status().await,
        Commands::Trust => handle_trust().await,
        Commands::Untrust => handle_untrust().await,
        Commands::CertGenerate => handle_cert_generate().await,
        Commands::HostsAdd { domain } => handle_hosts_add(domain).await,
        Commands::HostsRemove { domain } => handle_hosts_remove(domain).await,
        Commands::Daemon => handle_daemon().await,
    };
    
    if let Err(e) = result {
        print_error(&e.to_string(), "COMMAND_ERROR");
        std::process::exit(1);
    }
}

fn init_logging() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .try_init();
}

async fn handle_add(name: String, port: u16) -> anyhow::Result<()> {
    let domain = format_domain(&name);
    
    let mapping = add_mapping(&name, port)?;
    
    let hosts_manager = HostsManager::new();
    if let Err(e) = hosts_manager.add_entry(&domain) {
        println!(r#"{{"success":true,"domain":"{}","port":{},"note":"需要管理员权限修改 hosts 文件，请手动添加或重新以管理员身份运行"}}"#, domain, port);
        return Ok(());
    }
    
    let info = MappingInfo {
        name: mapping.name,
        domain: mapping.domain,
        port: mapping.port,
        status: Some("added".to_string()),
    };
    
    print_success(info);
    
    Ok(())
}

async fn handle_remove(name: String) -> anyhow::Result<()> {
    let domain = format_domain(&name);
    
    let existed = remove_mapping(&name)?;
    
    if !existed {
        print_error("Mapping not found", "NOT_FOUND");
        return Ok(());
    }
    
    let hosts_manager = HostsManager::new();
    let _ = hosts_manager.remove_entry(&domain);
    
    print_success(json!({
        "removed": true,
        "domain": domain
    }));
    
    Ok(())
}

async fn handle_list() -> anyhow::Result<()> {
    let mappings = get_mappings()?;
    
    print_success(json!({
        "mappings": mappings,
        "count": mappings.len()
    }));
    
    Ok(())
}

async fn handle_start() -> anyhow::Result<()> {
    if DaemonClient::is_running() {
        if let Some(pid) = DaemonClient::get_pid() {
            print_success(DaemonStatus {
                status: "already_running".to_string(),
                pid: Some(pid),
            });
            return Ok(());
        }
    }
    
    let exe = std::env::current_exe()?;
    
    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("powershell");
        c.args(["-Command", "Start-Process", "-FilePath", &exe.to_string_lossy(), "-ArgumentList", "daemon", "-WindowStyle", "Hidden"]);
        c
    } else {
        let mut c = Command::new(exe);
        c.arg("daemon");
        c
    };
    
    let status = cmd.spawn()?;
    
    tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;
    
    if DaemonClient::is_running() {
        let pid = DaemonClient::get_pid();
        print_success(DaemonStatus {
            status: "started".to_string(),
            pid,
        });
    } else {
        print_error("Failed to start daemon", "START_FAILED");
    }
    
    Ok(())
}

async fn handle_stop() -> anyhow::Result<()> {
    if !DaemonClient::is_running() {
        print_success(DaemonStatus {
            status: "not_running".to_string(),
            pid: None,
        });
        return Ok(());
    }
    
    let pid = DaemonClient::get_pid();
    
    match DaemonClient::stop().await {
        Ok(_) => {
            print_success(DaemonStatus {
                status: "stopped".to_string(),
                pid,
            });
        }
        Err(e) => {
            print_error(&format!("Stop command failed: {}", e), "STOP_FAILED");
        }
    }
    
    Ok(())
}

async fn handle_status() -> anyhow::Result<()> {
    let running = DaemonClient::is_running();
    let pid = DaemonClient::get_pid();
    
    let status = if running {
        "running"
    } else {
        "stopped"
    };
    
    print_success(DaemonStatus {
        status: status.to_string(),
        pid,
    });
    
    Ok(())
}

async fn handle_trust() -> anyhow::Result<()> {
    let config_dir = get_config_dir()
        .ok_or_else(|| anyhow::anyhow!("Cannot get config directory"))?;
    
    let cert_manager = CertificateManager::new(config_dir.clone());
    cert_manager.ensure_certificates()?;
    
    let trust_manager = TrustManager::new(cert_manager.ca_cert_path());
    
    match trust_manager.install_trust() {
        Ok(_) => {
            print_success(json!({
                "trusted": true,
                "ca_cert": cert_manager.ca_cert_path().to_string_lossy()
            }));
        }
        Err(e) => {
            print_error(&format!("Failed to install trust: {}\n请尝试以管理员/root身份运行", e), "TRUST_FAILED");
        }
    }
    
    Ok(())
}

async fn handle_untrust() -> anyhow::Result<()> {
    let config_dir = get_config_dir()
        .ok_or_else(|| anyhow::anyhow!("Cannot get config directory"))?;
    
    let cert_manager = CertificateManager::new(config_dir.clone());
    
    let trust_manager = TrustManager::new(cert_manager.ca_cert_path());
    
    match trust_manager.remove_trust() {
        Ok(_) => {
            print_success(json!({
                "untrusted": true
            }));
        }
        Err(e) => {
            print_error(&format!("Failed to remove trust: {}\n请尝试以管理员/root身份运行", e), "UNTRUST_FAILED");
        }
    }
    
    Ok(())
}

async fn handle_cert_generate() -> anyhow::Result<()> {
    let config_dir = get_config_dir()
        .ok_or_else(|| anyhow::anyhow!("Cannot get config directory"))?;
    
    let cert_manager = CertificateManager::new(config_dir.clone());
    
    cert_manager.generate_ca()?;
    cert_manager.generate_server_cert()?;
    
    print_success(json!({
        "generated": true,
        "ca_cert": cert_manager.ca_cert_path().to_string_lossy(),
        "server_cert": cert_manager.server_cert_path().to_string_lossy()
    }));
    
    Ok(())
}

async fn handle_hosts_add(domain: String) -> anyhow::Result<()> {
    let hosts_manager = HostsManager::new();
    
    match hosts_manager.add_entry(&domain) {
        Ok(_) => {
            print_success(json!({
                "added": true,
                "domain": domain
            }));
        }
        Err(e) => {
            print_error(&format!("Failed to add hosts entry: {}\n请以管理员/root身份运行", e), "HOSTS_ADD_FAILED");
        }
    }
    
    Ok(())
}

async fn handle_hosts_remove(domain: String) -> anyhow::Result<()> {
    let hosts_manager = HostsManager::new();
    
    match hosts_manager.remove_entry(&domain) {
        Ok(_) => {
            print_success(json!({
                "removed": true,
                "domain": domain
            }));
        }
        Err(e) => {
            print_error(&format!("Failed to remove hosts entry: {}\n请以管理员/root身份运行", e), "HOSTS_REMOVE_FAILED");
        }
    }
    
    Ok(())
}

async fn handle_daemon() -> anyhow::Result<()> {
    let daemon = DaemonServer::new(80, 443);
    daemon.run().await?;
    
    Ok(())
}
