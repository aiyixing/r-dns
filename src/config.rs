use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use chrono::{DateTime, Utc};

use crate::output::MappingInfo;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Mapping {
    pub name: String,
    pub domain: String,
    pub port: u16,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub mappings: HashMap<String, Mapping>,
    pub version: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            mappings: HashMap::new(),
            version: env!("CARGO_PKG_VERSION").to_string(),
        }
    }
}

pub fn get_config_dir() -> Option<PathBuf> {
    dirs::home_dir().map(|home| home.join(".r-dns"))
}

pub fn get_config_path() -> Option<PathBuf> {
    get_config_dir().map(|dir| dir.join("config.json"))
}

pub fn ensure_config_dir() -> anyhow::Result<PathBuf> {
    let dir = get_config_dir()
        .ok_or_else(|| anyhow::anyhow!("无法获取用户主目录"))?;
    
    if !dir.exists() {
        std::fs::create_dir_all(&dir)?;
    }
    
    Ok(dir)
}

pub fn load_config() -> anyhow::Result<Config> {
    let config_path = get_config_path()
        .ok_or_else(|| anyhow::anyhow!("无法获取配置文件路径"))?;
    
    if !config_path.exists() {
        return Ok(Config::default());
    }
    
    let contents = std::fs::read_to_string(&config_path)?;
    let config: Config = serde_json::from_str(&contents)?;
    
    Ok(config)
}

pub fn save_config(config: &Config) -> anyhow::Result<()> {
    let config_path = get_config_path()
        .ok_or_else(|| anyhow::anyhow!("无法获取配置文件路径"))?;
    
    ensure_config_dir()?;
    
    let contents = serde_json::to_string_pretty(config)?;
    std::fs::write(&config_path, contents)?;
    
    Ok(())
}

pub fn add_mapping(name: &str, port: u16) -> anyhow::Result<Mapping> {
    let mut config = load_config()?;
    
    let domain = if name.ends_with(".cli") {
        name.to_string()
    } else {
        format!("{}.cli", name)
    };
    
    let mapping = Mapping {
        name: name.to_string(),
        domain: domain.clone(),
        port,
        created_at: Utc::now(),
    };
    
    config.mappings.insert(domain, mapping.clone());
    save_config(&config)?;
    
    Ok(mapping)
}

pub fn remove_mapping(name: &str) -> anyhow::Result<bool> {
    let mut config = load_config()?;
    
    let domain = if name.ends_with(".cli") {
        name.to_string()
    } else {
        format!("{}.cli", name)
    };
    
    let existed = config.mappings.remove(&domain).is_some();
    
    if existed {
        save_config(&config)?;
    }
    
    Ok(existed)
}

pub fn get_mappings() -> anyhow::Result<Vec<MappingInfo>> {
    let config = load_config()?;
    
    let mut mappings: Vec<MappingInfo> = config
        .mappings
        .values()
        .map(|m| MappingInfo {
            name: m.name.clone(),
            domain: m.domain.clone(),
            port: m.port,
            status: Some("configured".to_string()),
        })
        .collect();
    
    mappings.sort_by(|a, b| a.name.cmp(&b.name));
    
    Ok(mappings)
}

pub fn find_mapping_by_domain(domain: &str) -> anyhow::Result<Option<Mapping>> {
    let config = load_config()?;
    Ok(config.mappings.get(domain).cloned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_default() {
        let config = Config::default();
        assert!(config.mappings.is_empty());
        assert_eq!(config.version, env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn test_get_config_dir() {
        let dir = get_config_dir();
        assert!(dir.is_some());
    }

    #[test]
    fn test_mapping_creation() {
        let mapping = Mapping {
            name: "frontend".to_string(),
            domain: "frontend.cli".to_string(),
            port: 5173,
            created_at: Utc::now(),
        };
        
        assert_eq!(mapping.name, "frontend");
        assert_eq!(mapping.domain, "frontend.cli");
        assert_eq!(mapping.port, 5173);
    }
}
