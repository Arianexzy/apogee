#[must_use]
pub fn timestamp() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamp_uses_utc_millisecond_format() {
        let timestamp = timestamp();
        assert!(timestamp.ends_with('Z'));
        assert!(timestamp.contains('T'));
    }
}
