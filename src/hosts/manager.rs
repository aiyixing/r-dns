use std::net::IpAddr;
use std::str::FromStr;

#[derive(Debug, Clone)]
pub struct HostsManager;

impl HostsManager {
    pub fn new() -> Self {
        HostsManager
    }

    pub fn get_hosts_path() -> std::path::PathBuf {
        #[cfg(windows)]
        {
            std::path::PathBuf::from(r"C:\Windows\System32\drivers\etc\hosts")
        }
        #[cfg(unix)]
        {
            std::path::PathBuf::from("/etc/hosts")
        }
    }

    pub fn add_entry(&self, hostname: &str) -> anyhow::Result<()> {
        self.add_entry_with_ip(hostname, "127.0.0.1")?;
        self.add_entry_with_ip(hostname, "::1")?;
        Ok(())
    }

    pub fn add_entry_with_ip(&self, hostname: &str, ip: &str) -> anyhow::Result<()> {
        let hosts_path = Self::get_hosts_path();
        
        let ip_addr = IpAddr::from_str(ip)?;
        
        if self.has_entry(hostname, ip) {
            return Ok(());
        }
        
        let entry = format!("{}\t{}", ip_addr, hostname);
        
        let mut content = if hosts_path.exists() {
            std::fs::read_to_string(&hosts_path)?
        } else {
            String::new()
        };
        
        if !content.ends_with('\n') {
            content.push('\n');
        }
        content.push_str(&entry);
        content.push('\n');
        
        std::fs::write(&hosts_path, content)?;
        
        Ok(())
    }

    pub fn remove_entry(&self, hostname: &str) -> anyhow::Result<()> {
        let hosts_path = Self::get_hosts_path();
        
        if !hosts_path.exists() {
            return Ok(());
        }
        
        let content = std::fs::read_to_string(&hosts_path)?;
        
        let lines: Vec<&str> = content.lines().collect();
        let mut new_lines = Vec::new();
        
        for line in lines {
            let trimmed = line.trim();
            
            if trimmed.is_empty() || trimmed.starts_with('#') {
                new_lines.push(line.to_string());
                continue;
            }
            
            let parts: Vec<&str> = trimmed.split_whitespace().collect();
            
            if parts.len() < 2 {
                new_lines.push(line.to_string());
                continue;
            }
            
            let has_hostname = parts[1..].iter().any(|&h| h == hostname);
            
            if !has_hostname {
                new_lines.push(line.to_string());
            }
        }
        
        let mut new_content = new_lines.join("\n");
        if !new_content.is_empty() {
            new_content.push('\n');
        }
        
        std::fs::write(&hosts_path, new_content)?;
        
        Ok(())
    }

    pub fn has_entry(&self, hostname: &str, ip: &str) -> bool {
        let hosts_path = Self::get_hosts_path();
        
        if !hosts_path.exists() {
            return false;
        }
        
        let content = match std::fs::read_to_string(&hosts_path) {
            Ok(c) => c,
            Err(_) => return false,
        };
        
        for line in content.lines() {
            let trimmed = line.trim();
            
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            
            let parts: Vec<&str> = trimmed.split_whitespace().collect();
            
            if parts.len() < 2 {
                continue;
            }
            
            if parts[0] == ip && parts[1..].contains(&hostname) {
                return true;
            }
        }
        
        false
    }

    pub fn list_entries(&self) -> anyhow::Result<Vec<(String, String)>> {
        let hosts_path = Self::get_hosts_path();
        
        if !hosts_path.exists() {
            return Ok(Vec::new());
        }
        
        let content = std::fs::read_to_string(&hosts_path)?;
        let mut entries = Vec::new();
        
        for line in content.lines() {
            let trimmed = line.trim();
            
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            
            let parts: Vec<&str> = trimmed.split_whitespace().collect();
            
            if parts.len() >= 2 {
                let ip = parts[0].to_string();
                for hostname in &parts[1..] {
                    if hostname.ends_with(".cli") {
                        entries.push((ip.clone(), hostname.to_string()));
                    }
                }
            }
        }
        
        Ok(entries)
    }
}

impl Default for HostsManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hosts_path() {
        let path = HostsManager::get_hosts_path();
        #[cfg(windows)]
        assert!(path.to_string_lossy().contains("hosts"));
        #[cfg(unix)]
        assert_eq!(path, std::path::PathBuf::from("/etc/hosts"));
    }

    #[test]
    fn test_manager_new() {
        let manager = HostsManager::new();
        assert!(true);
    }
}
