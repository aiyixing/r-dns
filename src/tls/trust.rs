use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct TrustManager {
    ca_cert_path: PathBuf,
}

impl TrustManager {
    pub fn new(ca_cert_path: PathBuf) -> Self {
        Self { ca_cert_path }
    }

    pub fn install_trust(&self) -> anyhow::Result<()> {
        if !self.ca_cert_path.exists() {
            anyhow::bail!("CA 证书不存在，请先生成证书");
        }

        #[cfg(windows)]
        {
            self.install_trust_windows()
        }
        #[cfg(target_os = "macos")]
        {
            self.install_trust_macos()
        }
        #[cfg(target_os = "linux")]
        {
            self.install_trust_linux()
        }
    }

    pub fn remove_trust(&self) -> anyhow::Result<()> {
        #[cfg(windows)]
        {
            self.remove_trust_windows()
        }
        #[cfg(target_os = "macos")]
        {
            self.remove_trust_macos()
        }
        #[cfg(target_os = "linux")]
        {
            self.remove_trust_linux()
        }
    }

    #[cfg(windows)]
    fn install_trust_windows(&self) -> anyhow::Result<()> {
        let cert_path = self.ca_cert_path.to_string_lossy();
        
        let status = std::process::Command::new("certutil")
            .args(["-addstore", "-f", "Root", &cert_path])
            .status()?;
        
        if !status.success() {
            anyhow::bail!("安装证书信任失败，请以管理员身份运行");
        }
        
        Ok(())
    }

    #[cfg(windows)]
    fn remove_trust_windows(&self) -> anyhow::Result<()> {
        let cert_path = self.ca_cert_path.to_string_lossy();
        
        let status = std::process::Command::new("certutil")
            .args(["-delstore", "Root", "r-dns Local CA"])
            .status()?;
        
        if !status.success() {
            anyhow::bail!("移除证书信任失败，请以管理员身份运行");
        }
        
        Ok(())
    }

    #[cfg(target_os = "macos")]
    fn install_trust_macos(&self) -> anyhow::Result<()> {
        let cert_path = self.ca_cert_path.to_string_lossy();
        
        let status = std::process::Command::new("sudo")
            .args([
                "security", "add-trusted-cert",
                "-d", "-r", "trustRoot",
                "-k", "/Library/Keychains/System.keychain",
                &cert_path,
            ])
            .status()?;
        
        if !status.success() {
            anyhow::bail!("安装证书信任失败，请以 sudo 运行");
        }
        
        Ok(())
    }

    #[cfg(target_os = "macos")]
    fn remove_trust_macos(&self) -> anyhow::Result<()> {
        let status = std::process::Command::new("sudo")
            .args([
                "security", "remove-trusted-cert",
                "-d", "r-dns Local CA",
            ])
            .status()?;
        
        if !status.success() {
            anyhow::bail!("移除证书信任失败，请以 sudo 运行");
        }
        
        Ok(())
    }

    #[cfg(target_os = "linux")]
    fn install_trust_linux(&self) -> anyhow::Result<()> {
        let cert_path = self.ca_cert_path.to_string_lossy();
        let dest_path = "/usr/local/share/ca-certificates/r-dns-ca.crt";
        
        std::fs::copy(&cert_path, dest_path)?;
        
        let status = std::process::Command::new("sudo")
            .args(["update-ca-certificates"])
            .status()?;
        
        if !status.success() {
            anyhow::bail!("安装证书信任失败，请以 sudo 运行");
        }
        
        Ok(())
    }

    #[cfg(target_os = "linux")]
    fn remove_trust_linux(&self) -> anyhow::Result<()> {
        let cert_path = "/usr/local/share/ca-certificates/r-dns-ca.crt";
        
        if std::path::Path::new(cert_path).exists() {
            std::fs::remove_file(cert_path)?;
        }
        
        let status = std::process::Command::new("sudo")
            .args(["update-ca-certificates", "--fresh"])
            .status()?;
        
        if !status.success() {
            anyhow::bail!("移除证书信任失败，请以 sudo 运行");
        }
        
        Ok(())
    }
}
