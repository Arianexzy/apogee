use chrono::{DateTime, Utc};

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