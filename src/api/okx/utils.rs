use chrono::{DateTime, Utc};
use std::collections::HashMap;
use eyre::Result;

pub fn headers_to_reqwest(
    headers: HashMap<String, String>,
) -> Result<reqwest::header::HeaderMap> {
    let mut header_map = reqwest::header::HeaderMap::new();

    for (key, value) in headers {
        let header_name = reqwest::header::HeaderName::from_bytes(key.as_bytes())?;
        let header_value = reqwest::header::HeaderValue::from_str(&value)?;
        header_map.insert(header_name, header_value);
    }

    Ok(header_map)
}

pub fn timestamp() -> String {
    let now: DateTime<Utc> = Utc::now();
    now.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_timestamp_format() {
        let ts = timestamp();
        println!("Generated timestamp: {}", ts);
        
        // Should match pattern like "2023-10-18T12:21:41.274Z"
        assert!(ts.ends_with('Z'));
        assert!(ts.contains('T'));
        assert!(ts.len() >= 20); // Minimum length for the format
    }
}