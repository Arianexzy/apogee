use super::utils::helpers;
use crate::config::{
    okx_api_key, okx_api_passphrase, okx_base_url, okx_project_id, okx_secret_key,
};
use base64::{Engine as _, engine::general_purpose};
use eyre::Result;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::collections::HashMap;

pub struct OkxConfig {
    pub api_key: String,
    pub secret_key: String,
    pub api_passphrase: String,
    pub project_id: String,
}

impl OkxConfig {
    pub fn new() -> Self {
        Self {
            api_key: okx_api_key(),
            secret_key: okx_secret_key(),
            api_passphrase: okx_api_passphrase(),
            project_id: okx_project_id(),
        }
    }

    pub fn okx_base_url(&self) -> String {
        okx_base_url()
    }

    pub fn get_headers(
        &self,
        method: &str,
        request_path: &str,
        query_string: Option<&str>,
    ) -> Result<HashMap<String, String>> {
        let timestamp = helpers::timestamp();

        // For GET requests, query parameters are included in the request path for signature
        let full_path = if let Some(query) = query_string {
            if query.is_empty() {
                request_path.to_string()
            } else {
                format!("{}?{}", request_path, query)
            }
        } else {
            request_path.to_string()
        };

        let signature = self.signature(&timestamp, method, &full_path, "")?;

        Ok(HashMap::from([
            ("Content-Type".to_string(), "application/json".to_string()),
            ("OK-ACCESS-KEY".to_string(), self.api_key.clone()),
            ("OK-ACCESS-SIGN".to_string(), signature),
            ("OK-ACCESS-TIMESTAMP".to_string(), timestamp),
            (
                "OK-ACCESS-PASSPHRASE".to_string(),
                self.api_passphrase.clone(),
            ),
            ("OK-ACCESS-PROJECT".to_string(), self.project_id.clone()),
        ]))
    }

    fn signature(
        &self,
        timestamp: &str,
        method: &str,
        request_path: &str,
        body: &str,
    ) -> Result<String> {
        let message = format!("{}{}{}{}", timestamp, method, request_path, body);

        let mut mac = Hmac::<Sha256>::new_from_slice(self.secret_key.as_bytes())
            .map_err(|e| eyre::eyre!("Invalid secret key: {}", e))?;
        mac.update(message.as_bytes());
        let signature = mac.finalize().into_bytes();

        let signature_b64 = general_purpose::STANDARD.encode(signature);
        Ok(signature_b64)
    }
}
