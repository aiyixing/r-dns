use clap::Parser;

#[derive(Parser, Debug)]
#[command(name = "r-dns")]
#[command(author, version, about, long_about = None)]
#[command(arg_required_else_help = true)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(clap::Subcommand, Debug)]
pub enum Commands {
    /// 添加域名映射
    /// 
    /// 示例: r-dns add frontend 5173
    ///       r-dns add api 8000
    Add {
        /// 服务名称 (如 frontend, api)
        name: String,
        
        /// 本地端口 (如 5173, 8000)
        port: u16,
    },
    
    /// 移除域名映射
    /// 
    /// 示例: r-dns remove frontend
    Remove {
        /// 服务名称
        name: String,
    },
    
    /// 列出所有域名映射
    /// 
    /// 示例: r-dns list
    List,
    
    /// 启动代理服务
    /// 
    /// 示例: r-dns start
    Start,
    
    /// 停止代理服务
    /// 
    /// 示例: r-dns stop
    Stop,
    
    /// 查看服务状态
    /// 
    /// 示例: r-dns status
    Status,
    
    /// 安装并信任证书
    /// 
    /// 示例: r-dns trust
    Trust,
    
    /// 移除证书信任
    /// 
    /// 示例: r-dns untrust
    Untrust,
    
    /// 生成 TLS 证书 (开发用)
    /// 
    /// 示例: r-dns cert-generate
    #[command(name = "cert-generate")]
    CertGenerate,
    
    /// 添加 hosts 条目
    /// 
    /// 示例: r-dns hosts-add frontend.cli
    #[command(name = "hosts-add")]
    HostsAdd {
        /// 域名
        domain: String,
    },
    
    /// 移除 hosts 条目
    /// 
    /// 示例: r-dns hosts-remove frontend.cli
    #[command(name = "hosts-remove")]
    HostsRemove {
        /// 域名
        domain: String,
    },
    
    /// 以守护进程模式运行 (内部使用)
    /// 
    /// 示例: r-dns daemon
    #[command(hide = true)]
    Daemon,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cli_parsing_add() {
        let args = Cli::parse_from(["r-dns", "add", "frontend", "5173"]);
        match args.command {
            Commands::Add { name, port } => {
                assert_eq!(name, "frontend");
                assert_eq!(port, 5173);
            }
            _ => panic!("Expected Add command"),
        }
    }

    #[test]
    fn test_cli_parsing_remove() {
        let args = Cli::parse_from(["r-dns", "remove", "frontend"]);
        match args.command {
            Commands::Remove { name } => {
                assert_eq!(name, "frontend");
            }
            _ => panic!("Expected Remove command"),
        }
    }

    #[test]
    fn test_cli_parsing_list() {
        let args = Cli::parse_from(["r-dns", "list"]);
        match args.command {
            Commands::List => (),
            _ => panic!("Expected List command"),
        }
    }

    #[test]
    fn test_cli_parsing_start() {
        let args = Cli::parse_from(["r-dns", "start"]);
        match args.command {
            Commands::Start => (),
            _ => panic!("Expected Start command"),
        }
    }

    #[test]
    fn test_cli_parsing_status() {
        let args = Cli::parse_from(["r-dns", "status"]);
        match args.command {
            Commands::Status => (),
            _ => panic!("Expected Status command"),
        }
    }
}
