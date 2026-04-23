use std::process::Command;

#[derive(Debug, Clone)]
pub struct NrptManager;

impl NrptManager {
    pub fn new() -> Self {
        NrptManager
    }

    pub fn add_cli_rule(&self, dns_server: &str) -> anyhow::Result<()> {
        #[cfg(windows)]
        {
            let output = Command::new("powershell")
                .args([
                    "-Command",
                    &format!(
                        "Add-DnsClientNrptRule -Namespace \".cli\" -NameServers \"{}\" -ErrorAction Stop",
                        dns_server
                    ),
                ])
                .output()?;

            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                anyhow::bail!("Failed to add NRPT rule: {}", stderr);
            }

            Ok(())
        }

        #[cfg(not(windows))]
        {
            anyhow::bail!("NRPT is only supported on Windows")
        }
    }

    pub fn remove_cli_rule(&self) -> anyhow::Result<()> {
        #[cfg(windows)]
        {
            let get_output = Command::new("powershell")
                .args([
                    "-Command",
                    "Get-DnsClientNrptRule | Where-Object { $_.Namespace -contains '.cli' } | Select-Object -ExpandProperty Name",
                ])
                .output()?;

            if !get_output.status.success() {
                let stderr = String::from_utf8_lossy(&get_output.stderr);
                anyhow::bail!("Failed to get NRPT rules: {}", stderr);
            }

            let rule_names = String::from_utf8_lossy(&get_output.stdout);
            let rule_names: Vec<&str> = rule_names.lines().filter(|s| !s.is_empty()).collect();

            if rule_names.is_empty() {
                return Ok(());
            }

            for name in rule_names {
                let remove_output = Command::new("powershell")
                    .args([
                        "-Command",
                        &format!("Remove-DnsClientNrptRule -Name \"{}\" -Force -ErrorAction Stop", name),
                    ])
                    .output()?;

                if !remove_output.status.success() {
                    let stderr = String::from_utf8_lossy(&remove_output.stderr);
                    anyhow::bail!("Failed to remove NRPT rule '{}': {}", name, stderr);
                }
            }

            Ok(())
        }

        #[cfg(not(windows))]
        {
            anyhow::bail!("NRPT is only supported on Windows")
        }
    }

    pub fn has_cli_rule(&self) -> bool {
        #[cfg(windows)]
        {
            let output = match Command::new("powershell")
                .args([
                    "-Command",
                    "Get-DnsClientNrptRule | Where-Object { $_.Namespace -contains '.cli' } | Measure-Object | Select-Object -ExpandProperty Count",
                ])
                .output()
            {
                Ok(o) => o,
                Err(_) => return false,
            };

            if !output.status.success() {
                return false;
            }

            let count_str = String::from_utf8_lossy(&output.stdout);
            count_str.trim().parse::<u32>().unwrap_or(0) > 0
        }

        #[cfg(not(windows))]
        {
            false
        }
    }

    pub fn get_cli_rule_nameservers(&self) -> Option<Vec<String>> {
        #[cfg(windows)]
        {
            let output = match Command::new("powershell")
                .args([
                    "-Command",
                    "Get-DnsClientNrptRule | Where-Object { $_.Namespace -contains '.cli' } | Select-Object -ExpandProperty NameServers",
                ])
                .output()
            {
                Ok(o) => o,
                Err(_) => return None,
            };

            if !output.status.success() {
                return None;
            }

            let nameservers = String::from_utf8_lossy(&output.stdout);
            Some(
                nameservers
                    .lines()
                    .filter(|s| !s.is_empty())
                    .map(|s| s.trim().to_string())
                    .collect(),
            )
        }

        #[cfg(not(windows))]
        {
            None
        }
    }
}

impl Default for NrptManager {
    fn default() -> Self {
        Self::new()
    }
}

pub struct DnsConfigManager;

impl DnsConfigManager {
    pub fn enable_local_dns(dns_server: &str) -> anyhow::Result<()> {
        #[cfg(windows)]
        {
            let nrpt = NrptManager::new();
            
            if nrpt.has_cli_rule() {
                nrpt.remove_cli_rule()?;
            }
            
            nrpt.add_cli_rule(dns_server)?;
            
            Ok(())
        }

        #[cfg(target_os = "macos")]
        {
            use std::fs;
            
            let resolver_dir = "/etc/resolver";
            let resolver_file = format!("{}/cli", resolver_dir);
            
            fs::create_dir_all(resolver_dir)?;
            
            let content = format!(
                "nameserver {}\nport 53\n",
                dns_server
            );
            
            fs::write(&resolver_file, content)?;
            
            Ok(())
        }

        #[cfg(target_os = "linux")]
        {
            use std::fs;
            
            let resolv_conf = "/etc/resolv.conf";
            
            let content = if let Ok(existing) = fs::read_to_string(resolv_conf) {
                let mut lines: Vec<&str> = existing.lines().collect();
                
                lines.retain(|line| !line.contains("# r-dns"));
                
                let dns_line = format!("nameserver {} # r-dns", dns_server);
                
                let mut new_lines = vec![dns_line.as_str()];
                new_lines.extend(lines);
                
                new_lines.join("\n") + "\n"
            } else {
                format!("nameserver {}\n", dns_server)
            };
            
            fs::write(resolv_conf, content)?;
            
            Ok(())
        }

        #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
        {
            anyhow::bail!("Unsupported operating system")
        }
    }

    pub fn disable_local_dns() -> anyhow::Result<()> {
        #[cfg(windows)]
        {
            let nrpt = NrptManager::new();
            nrpt.remove_cli_rule()?;
            Ok(())
        }

        #[cfg(target_os = "macos")]
        {
            use std::fs;
            
            let resolver_file = "/etc/resolver/cli";
            
            if fs::metadata(resolver_file).is_ok() {
                fs::remove_file(resolver_file)?;
            }
            
            Ok(())
        }

        #[cfg(target_os = "linux")]
        {
            use std::fs;
            
            let resolv_conf = "/etc/resolv.conf";
            
            if let Ok(existing) = fs::read_to_string(resolv_conf) {
                let lines: Vec<&str> = existing
                    .lines()
                    .filter(|line| !line.contains("# r-dns"))
                    .collect();
                
                let content = lines.join("\n") + "\n";
                fs::write(resolv_conf, content)?;
            }
            
            Ok(())
        }

        #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
        {
            anyhow::bail!("Unsupported operating system")
        }
    }

    pub fn is_local_dns_enabled() -> bool {
        #[cfg(windows)]
        {
            let nrpt = NrptManager::new();
            nrpt.has_cli_rule()
        }

        #[cfg(target_os = "macos")]
        {
            std::path::Path::new("/etc/resolver/cli").exists()
        }

        #[cfg(target_os = "linux")]
        {
            if let Ok(content) = std::fs::read_to_string("/etc/resolv.conf") {
                content.contains("# r-dns")
            } else {
                false
            }
        }

        #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
        {
            false
        }
    }
}
