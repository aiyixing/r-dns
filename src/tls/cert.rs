use rcgen::{
    Certificate, CertificateParams, DistinguishedName, DnType,
    KeyPair,
    PKCS_ECDSA_P256_SHA256,
};
use std::path::PathBuf;
use time::Duration;
use time::OffsetDateTime;

#[derive(Debug, Clone)]
pub struct CertificateManager {
    config_dir: PathBuf,
}

impl CertificateManager {
    pub fn new(config_dir: PathBuf) -> Self {
        Self { config_dir }
    }

    pub fn ca_cert_path(&self) -> PathBuf {
        self.config_dir.join("ca.crt")
    }

    pub fn ca_key_path(&self) -> PathBuf {
        self.config_dir.join("ca.key")
    }

    pub fn server_cert_path(&self) -> PathBuf {
        self.config_dir.join("server.crt")
    }

    pub fn server_key_path(&self) -> PathBuf {
        self.config_dir.join("server.key")
    }

    pub fn ca_exists(&self) -> bool {
        self.ca_cert_path().exists() && self.ca_key_path().exists()
    }

    pub fn server_cert_exists(&self) -> bool {
        self.server_cert_path().exists() && self.server_key_path().exists()
    }

    fn create_ca_params() -> CertificateParams {
        let mut params = CertificateParams::default();
        
        let mut dn = DistinguishedName::new();
        dn.push(DnType::CommonName, "r-dns Local CA");
        dn.push(DnType::OrganizationName, "r-dns");
        params.distinguished_name = dn;
        
        params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
        params.key_usages = vec![
            rcgen::KeyUsagePurpose::KeyCertSign,
            rcgen::KeyUsagePurpose::CrlSign,
        ];
        params.not_before = OffsetDateTime::now_utc() - Duration::days(1);
        params.not_after = OffsetDateTime::now_utc() + Duration::days(365 * 10);
        
        params
    }

    fn load_ca_from_files(&self) -> anyhow::Result<(Certificate, KeyPair)> {
        let ca_cert_pem = std::fs::read_to_string(self.ca_cert_path())?;
        let ca_key_pem = std::fs::read_to_string(self.ca_key_path())?;
        
        let ca_key_pair = KeyPair::from_pem(&ca_key_pem)?;
        
        let ca_params = CertificateParams::from_ca_cert_pem(&ca_cert_pem)?;
        let ca_cert = ca_params.self_signed(&ca_key_pair)?;
        
        Ok((ca_cert, ca_key_pair))
    }

    pub fn generate_ca(&self) -> anyhow::Result<(Vec<u8>, Vec<u8>)> {
        let key_pair = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?;
        
        let params = Self::create_ca_params();
        
        let cert = params.self_signed(&key_pair)?;
        
        let cert_pem = cert.pem();
        let key_pem = key_pair.serialize_pem();
        
        std::fs::write(self.ca_cert_path(), cert_pem.as_bytes())?;
        std::fs::write(self.ca_key_path(), key_pem.as_bytes())?;
        
        Ok((cert_pem.into_bytes(), key_pem.into_bytes()))
    }

    pub fn generate_server_cert(&self) -> anyhow::Result<(Vec<u8>, Vec<u8>)> {
        if !self.ca_exists() {
            self.generate_ca()?;
        }
        
        let (ca_cert, ca_key_pair) = self.load_ca_from_files()?;
        
        let subject_alt_names = vec![
            "localhost".to_string(),
            "cli".to_string(),
            "*.cli".to_string(),
        ];
        
        let mut params = CertificateParams::new(subject_alt_names)?;
        
        let mut dn = DistinguishedName::new();
        dn.push(DnType::CommonName, "r-dns Local Server");
        dn.push(DnType::OrganizationName, "r-dns");
        params.distinguished_name = dn;
        
        params.key_usages = vec![
            rcgen::KeyUsagePurpose::DigitalSignature,
            rcgen::KeyUsagePurpose::KeyEncipherment,
        ];
        params.extended_key_usages = vec![
            rcgen::ExtendedKeyUsagePurpose::ServerAuth,
        ];
        params.not_before = OffsetDateTime::now_utc() - Duration::days(1);
        params.not_after = OffsetDateTime::now_utc() + Duration::days(365);
        
        params.use_authority_key_identifier_extension = true;
        
        let server_key_pair = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?;
        
        let cert = params.signed_by(&server_key_pair, &ca_cert, &ca_key_pair)?;
        
        let cert_pem = cert.pem();
        let key_pem = server_key_pair.serialize_pem();
        
        std::fs::write(self.server_cert_path(), cert_pem.as_bytes())?;
        std::fs::write(self.server_key_path(), key_pem.as_bytes())?;
        
        Ok((cert_pem.into_bytes(), key_pem.into_bytes()))
    }

    pub fn ensure_certificates(&self) -> anyhow::Result<()> {
        if !self.server_cert_exists() {
            self.generate_server_cert()?;
        }
        Ok(())
    }

    pub fn load_certs(&self) -> anyhow::Result<Vec<u8>> {
        let mut certs = Vec::new();
        
        if self.server_cert_path().exists() {
            certs.extend(std::fs::read(self.server_cert_path())?);
        }
        
        if self.ca_cert_path().exists() {
            certs.push(b'\n');
            certs.extend(std::fs::read(self.ca_cert_path())?);
        }
        
        Ok(certs)
    }

    pub fn load_key(&self) -> anyhow::Result<Vec<u8>> {
        let key = std::fs::read(self.server_key_path())?;
        Ok(key)
    }
}
