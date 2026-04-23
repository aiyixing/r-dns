use serde::{Deserialize, Serialize};
use serde_json::json;
use std::io::Write;

#[derive(Debug, Serialize, Deserialize)]
pub struct Output<T: Serialize> {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorDetail>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ErrorDetail {
    pub message: String,
    pub code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MappingInfo {
    pub name: String,
    pub domain: String,
    pub port: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DaemonStatus {
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
}

pub fn print_success<T: Serialize>(data: T) {
    let output = Output {
        success: true,
        data: Some(data),
        error: None,
    };
    print_json(&output);
}

pub fn print_error(message: &str, code: &str) {
    let output = Output::<()> {
        success: false,
        data: None,
        error: Some(ErrorDetail {
            message: message.to_string(),
            code: code.to_string(),
        }),
    };
    print_json(&output);
}

pub fn print_error_with_data<T: Serialize>(message: &str, code: &str, data: T) {
    let output = Output {
        success: false,
        data: Some(data),
        error: Some(ErrorDetail {
            message: message.to_string(),
            code: code.to_string(),
        }),
    };
    print_json(&output);
}

fn print_json<T: Serialize>(value: &T) {
    match serde_json::to_string_pretty(value) {
        Ok(json) => {
            let _ = writeln!(std::io::stdout(), "{}", json);
        }
        Err(e) => {
            let fallback = json!({
                "success": false,
                "error": {
                    "message": format!("Serialization error: {}", e),
                    "code": "SERIALIZATION_ERROR"
                }
            });
            let _ = writeln!(std::io::stdout(), "{}", fallback);
        }
    }
}

pub fn format_domain(name: &str) -> String {
    if name.ends_with(".cli") {
        name.to_string()
    } else {
        format!("{}.cli", name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_domain() {
        assert_eq!(format_domain("frontend"), "frontend.cli");
        assert_eq!(format_domain("frontend.cli"), "frontend.cli");
        assert_eq!(format_domain("api"), "api.cli");
    }

    #[test]
    fn test_output_serialization() {
        let info = MappingInfo {
            name: "frontend".to_string(),
            domain: "frontend.cli".to_string(),
            port: 5173,
            status: Some("active".to_string()),
        };
        
        let output = Output {
            success: true,
            data: Some(info),
            error: None,
        };
        
        let json = serde_json::to_string(&output).unwrap();
        assert!(json.contains("\"success\":true"));
        assert!(json.contains("\"domain\":\"frontend.cli\""));
    }
}
