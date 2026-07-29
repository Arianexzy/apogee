//! Authenticated GraphQL client for The Graph gateway.
//!
//! Handles Bearer auth, timeouts, retries, response envelopes, and `_meta`
//! structural validation. Protocol-specific entity queries live in sibling
//! modules (e.g. Uniswap V3 hourly data).

use eyre::{Context, Result};
use reqwest::{
    StatusCode,
    header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderValue},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::{
    api::the_graph::constants::{
        CONNECT_TIMEOUT, ERROR_BODY_CHARS, INITIAL_BACKOFF, MAX_ATTEMPTS, REQUEST_TIMEOUT,
        SUBGRAPH_META_QUERY,
    },
    config::the_graph::TheGraphConfig,
};

/// Validated Subgraph indexing metadata from `_meta`.
///
/// Produced only after structural checks succeed (deployment present, indexing
/// errors false, block number/timestamp parseable). RPC lag comparison is left
/// to the discovery service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubgraphMeta {
    /// Latest block number the Subgraph has indexed.
    pub block_number: u64,
    /// Hash of that indexed block (when provided by the Subgraph).
    pub block_hash: String,
    /// Indexed block timestamp as Unix seconds.
    pub block_timestamp_unix: i64,
    /// Subgraph deployment id; must remain stable across paginated pages.
    pub deployment: String,
    /// Always `false` on successful parse (true is rejected earlier).
    pub has_indexing_errors: bool,
}

/// HTTP client for GraphQL POSTs against a single gateway configuration.
#[derive(Clone)]
pub struct TheGraphClient {
    config: TheGraphConfig,
    http: reqwest::Client,
}

impl TheGraphClient {
    /// Build a client with connect/request timeouts from shared constants.
    ///
    /// # Errors
    ///
    /// Returns an error if the underlying `reqwest` client cannot be constructed.
    pub fn new(config: TheGraphConfig) -> Result<Self> {
        let http = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .build()
            .wrap_err("failed to build The Graph HTTP client")?;
        Ok(Self { config, http })
    }

    /// Execute a GraphQL operation and return the decoded `data` payload.
    ///
    /// The request is sent to `gateway_url` + `subgraph_id` with
    /// `Authorization: Bearer <api_key>`. Retries transport failures, HTTP 429,
    /// HTTP 5xx, and **transient GraphQL indexer/gateway errors** (for example
    /// Network `bad indexers` / empty-indexer responses) up to
    /// [`MAX_ATTEMPTS`]. Permanent GraphQL errors (auth, schema validation)
    /// fail without GraphQL-level retry.
    ///
    /// # Errors
    ///
    /// Invalid subgraph id, HTTP failure, malformed JSON, GraphQL errors,
    /// missing `data`, or null `data`. API keys are redacted from error text.
    pub async fn graphql<T, V>(
        &self,
        subgraph_id: &str,
        operation_name: &str,
        query: &str,
        variables: &V,
    ) -> Result<T>
    where
        T: DeserializeOwned,
        V: Serialize + ?Sized,
    {
        let subgraph_id = validate_subgraph_id(subgraph_id)?;
        let url = self
            .config
            .gateway_url
            .join(subgraph_id)
            .wrap_err("failed to construct The Graph request URL")?;
        // Defense in depth: absolute-ID join must not leave the configured host.
        if url.host_str() != self.config.gateway_url.host_str() {
            eyre::bail!("The Graph request URL host does not match the configured gateway");
        }
        let host = url.host_str().unwrap_or("unknown").to_string();
        let body = GraphQlRequest {
            query,
            variables,
            operation_name,
        };
        let body_value =
            serde_json::to_value(&body).wrap_err("failed to serialize GraphQL request")?;

        // GraphQL-level attempts: when the gateway returns HTTP 200 with a
        // transient indexer error, send_post returns immediately (status not
        // HTTP-retryable), so this loop costs ~MAX_ATTEMPTS POSTs, not nested
        // MAX_ATTEMPTS². HTTP 5xx still exhaust inside send_post alone.
        let mut gql_attempt = 1_u32;
        loop {
            let (status, response_body) = self
                .send_post(&url, &host, operation_name, &body_value)
                .await?;

            if !status.is_success() {
                return Err(eyre::eyre!(
                    "The Graph HTTP error {status} host={host} operation={operation_name}: {}",
                    sanitize_for_error(&response_body, &self.config.api_key)
                ));
            }

            match classify_graphql_body::<T>(&response_body, operation_name, &self.config.api_key) {
                GraphqlDecodeOutcome::Ok(data) => return Ok(data),
                GraphqlDecodeOutcome::Retryable { messages } if gql_attempt < MAX_ATTEMPTS => {
                    retry_delay(
                        gql_attempt,
                        &host,
                        operation_name,
                        &format!("transient GraphQL: {messages}"),
                    )
                    .await;
                    gql_attempt += 1;
                }
                GraphqlDecodeOutcome::Retryable { messages } => {
                    return Err(eyre::eyre!(
                        "The Graph GraphQL error for operation={operation_name} after {MAX_ATTEMPTS} attempts (transient indexer failures may clear on retry): {messages}"
                    ));
                }
                GraphqlDecodeOutcome::Fatal(error) => return Err(error),
            }
        }
    }

    /// Query `_meta` and return a structurally validated [`SubgraphMeta`].
    ///
    /// Rejects indexing errors, missing deployment, and unparseable block
    /// fields. Does not compare lag against an RPC head.
    ///
    /// # Errors
    ///
    /// Propagates transport/GraphQL failures and meta validation errors.
    pub async fn subgraph_meta(&self, subgraph_id: &str) -> Result<SubgraphMeta> {
        let data: MetaData = self
            .graphql(subgraph_id, "SubgraphMeta", SUBGRAPH_META_QUERY, &())
            .await?;
        parse_meta(data)
    }

    /// POST with retry; rebuilds the request builder on every attempt.
    async fn send_post(
        &self,
        url: &reqwest::Url,
        host: &str,
        operation_name: &str,
        body: &Value,
    ) -> Result<(StatusCode, String)> {
        let mut attempt = 1;
        loop {
            let headers = auth_headers(&self.config.api_key)?;
            // Fresh builder each attempt so the JSON body is not consumed twice.
            match self
                .http
                .post(url.clone())
                .headers(headers)
                .json(body)
                .send()
                .await
            {
                Ok(response) => {
                    let status = response.status();
                    match response.text().await {
                        Ok(response_body) => {
                            if attempt < MAX_ATTEMPTS && is_retryable_status(status) {
                                retry_delay(attempt, host, operation_name, status.as_str()).await;
                                attempt += 1;
                                continue;
                            }
                            return Ok((status, response_body));
                        }
                        Err(error) if attempt < MAX_ATTEMPTS => {
                            // Body read timeouts/disconnects are transient transport failures.
                            retry_delay(attempt, host, operation_name, &error.to_string()).await;
                            attempt += 1;
                        }
                        Err(error) => {
                            return Err(error).wrap_err_with(|| {
                                format!(
                                    "failed to read The Graph response body host={host} operation={operation_name}"
                                )
                            });
                        }
                    }
                }
                Err(error) if attempt < MAX_ATTEMPTS && is_retryable_transport(&error) => {
                    retry_delay(attempt, host, operation_name, &error.to_string()).await;
                    attempt += 1;
                }
                Err(error) => {
                    return Err(error).wrap_err_with(|| {
                        format!("The Graph transport error host={host} operation={operation_name}")
                    });
                }
            }
        }
    }
}

#[derive(Serialize)]
struct GraphQlRequest<'a, V: Serialize + ?Sized> {
    query: &'a str,
    variables: &'a V,
    #[serde(rename = "operationName")]
    operation_name: &'a str,
}

#[derive(Debug, Deserialize)]
struct GraphQlResponse<T> {
    data: Option<T>,
    #[serde(default)]
    errors: Option<Vec<GraphQlError>>,
}

#[derive(Debug, Deserialize)]
struct GraphQlError {
    message: String,
}

#[derive(Debug, Deserialize)]
struct MetaData {
    #[serde(rename = "_meta")]
    meta: Option<MetaWire>,
}

#[derive(Debug, Deserialize)]
struct MetaWire {
    block: Option<MetaBlockWire>,
    deployment: Option<String>,
    #[serde(rename = "hasIndexingErrors")]
    has_indexing_errors: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct MetaBlockWire {
    number: Option<Value>,
    hash: Option<String>,
    timestamp: Option<Value>,
}

fn auth_headers(api_key: &str) -> Result<HeaderMap> {
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    let value = format!("Bearer {api_key}");
    headers.insert(
        AUTHORIZATION,
        HeaderValue::from_str(&value).wrap_err("invalid Authorization header value")?,
    );
    Ok(headers)
}

/// Restrict subgraph ids to one safe path segment.
///
/// Prevents absolute URLs or `../` segments from hijacking `Url::join` and
/// sending the Bearer token to an unintended host.
fn validate_subgraph_id(subgraph_id: &str) -> Result<&str> {
    let subgraph_id = subgraph_id.trim();
    if subgraph_id.is_empty() {
        eyre::bail!("subgraph id is empty");
    }
    if subgraph_id == "." || subgraph_id == ".." {
        eyre::bail!("subgraph id must be a single path segment");
    }
    if !subgraph_id
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
    {
        eyre::bail!(
            "subgraph id must be a single path segment of ASCII letters, digits, '-' or '_'"
        );
    }
    Ok(subgraph_id)
}

/// Result of classifying a GraphQL response body for success / retry / fail.
enum GraphqlDecodeOutcome<T> {
    Ok(T),
    /// Transient Graph Network indexer/gateway failure; safe to re-POST.
    Retryable {
        messages: String,
    },
    Fatal(eyre::Report),
}

/// Classify a GraphQL body once: success, retryable indexer failure, or fatal.
fn classify_graphql_body<T: DeserializeOwned>(
    body: &str,
    operation_name: &str,
    api_key: &str,
) -> GraphqlDecodeOutcome<T> {
    let response: GraphQlResponse<T> = match serde_json::from_str(body) {
        Ok(response) => response,
        Err(error) => {
            return GraphqlDecodeOutcome::Fatal(eyre::eyre!(
                "invalid The Graph JSON for operation={operation_name}: {error}; body: {}",
                sanitize_for_error(body, api_key)
            ));
        }
    };

    if let Some(errors) = response.errors.as_ref()
        && !errors.is_empty()
    {
        let messages = errors
            .iter()
            .map(|error| sanitize_secret(&error.message, api_key))
            .collect::<Vec<_>>()
            .join("; ");
        let all_retryable = errors
            .iter()
            .all(|error| is_retryable_graphql_message(&error.message));
        // Only retry when there is no usable payload and every error is transient.
        // Mixed permanent+retryable errors stay fatal so schema/auth bugs surface.
        let data_missing = response.data.is_none();
        if all_retryable && data_missing {
            return GraphqlDecodeOutcome::Retryable { messages };
        }
        return GraphqlDecodeOutcome::Fatal(eyre::eyre!(
            "The Graph GraphQL error for operation={operation_name}: {messages}"
        ));
    }

    match response.data {
        Some(data) => GraphqlDecodeOutcome::Ok(data),
        None => GraphqlDecodeOutcome::Fatal(eyre::eyre!(
            "The Graph response missing data for operation={operation_name}"
        )),
    }
}

/// True when a GraphQL error message looks like a transient Network failure.
///
/// Matches The Graph gateway wording such as `bad indexers: … BadResponse(…)`.
/// Does **not** match permanent auth/schema errors.
#[must_use]
fn is_retryable_graphql_message(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    if lower.contains("bad indexers") {
        return true;
    }
    if lower.contains("no indexer") || lower.contains("no indexers") {
        return true;
    }
    if lower.contains("indexer")
        && (lower.contains("timeout")
            || lower.contains("timed out")
            || lower.contains("unavailable"))
    {
        return true;
    }
    if lower.contains("gateway error") {
        return true;
    }
    // e.g. "failed to get responses from any indexers"
    if lower.contains("failed to get") && lower.contains("indexer") {
        return true;
    }
    false
}

/// Redact secrets and truncate untrusted text before placing it in errors.
fn sanitize_for_error(value: &str, api_key: &str) -> String {
    truncate(&sanitize_secret(value, api_key), ERROR_BODY_CHARS)
}

/// Remove the API key (and `Bearer <key>`) from server-controlled strings.
fn sanitize_secret(value: &str, api_key: &str) -> String {
    if api_key.is_empty() {
        return value.to_string();
    }
    // Replace the longer Bearer form first so partial leftovers are not left behind.
    value
        .replace(&format!("Bearer {api_key}"), "Bearer [redacted]")
        .replace(api_key, "[redacted]")
}

/// Validate `_meta` wire data into a typed [`SubgraphMeta`].
fn parse_meta(data: MetaData) -> Result<SubgraphMeta> {
    let meta = data
        .meta
        .ok_or_else(|| eyre::eyre!("Subgraph _meta is missing"))?;

    if meta.has_indexing_errors.unwrap_or(true) {
        eyre::bail!("Subgraph reports indexing errors");
    }

    let deployment = meta
        .deployment
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| eyre::eyre!("Subgraph deployment is missing"))?;

    let block = meta
        .block
        .ok_or_else(|| eyre::eyre!("Subgraph _meta.block is missing"))?;

    let block_number = parse_u64_value(block.number.as_ref(), "block.number")?;
    let block_hash = block
        .hash
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| eyre::eyre!("Subgraph _meta.block.hash is missing"))?;
    let block_timestamp_unix = parse_i64_value(block.timestamp.as_ref(), "block.timestamp")?;

    Ok(SubgraphMeta {
        block_number,
        block_hash,
        block_timestamp_unix,
        deployment,
        has_indexing_errors: false,
    })
}

fn parse_u64_value(value: Option<&Value>, field: &str) -> Result<u64> {
    let value = value.ok_or_else(|| eyre::eyre!("Subgraph _meta.{field} is missing"))?;
    match value {
        Value::Number(number) => number
            .as_u64()
            .ok_or_else(|| eyre::eyre!("Subgraph _meta.{field} is not a u64: {number}")),
        Value::String(text) => text
            .trim()
            .parse::<u64>()
            .wrap_err_with(|| format!("Subgraph _meta.{field} is not a u64: {text}")),
        other => eyre::bail!("Subgraph _meta.{field} has unsupported type: {other}"),
    }
}

fn parse_i64_value(value: Option<&Value>, field: &str) -> Result<i64> {
    let value = value.ok_or_else(|| eyre::eyre!("Subgraph _meta.{field} is missing"))?;
    match value {
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_u64().and_then(|n| i64::try_from(n).ok()))
            .ok_or_else(|| eyre::eyre!("Subgraph _meta.{field} is not an i64: {number}")),
        Value::String(text) => text
            .trim()
            .parse::<i64>()
            .wrap_err_with(|| format!("Subgraph _meta.{field} is not an i64: {text}")),
        other => eyre::bail!("Subgraph _meta.{field} has unsupported type: {other}"),
    }
}

#[must_use]
fn is_retryable_status(status: StatusCode) -> bool {
    status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error()
}

#[must_use]
fn is_retryable_transport(error: &reqwest::Error) -> bool {
    error.is_timeout() || error.is_connect() || error.is_request()
}

#[must_use]
fn truncate(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

async fn retry_delay(attempt: u32, host: &str, operation_name: &str, reason: &str) {
    let delay = INITIAL_BACKOFF * 2_u32.pow(attempt - 1);
    tracing::warn!(
        attempt,
        host,
        operation_name,
        ?delay,
        reason,
        "The Graph request failed; retrying"
    );
    tokio::time::sleep(delay).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const TEST_KEY: &str = "test-api-key-secret";

    /// Test helper: map classification to `Result` (retryable treated as GraphQL error).
    fn decode_graphql_data<T: DeserializeOwned>(
        body: &str,
        operation_name: &str,
        api_key: &str,
    ) -> Result<T> {
        match classify_graphql_body(body, operation_name, api_key) {
            GraphqlDecodeOutcome::Ok(data) => Ok(data),
            GraphqlDecodeOutcome::Retryable { messages } => Err(eyre::eyre!(
                "The Graph GraphQL error for operation={operation_name}: {messages}"
            )),
            GraphqlDecodeOutcome::Fatal(error) => Err(error),
        }
    }

    fn sample_meta_json() -> Value {
        json!({
            "data": {
                "_meta": {
                    "block": {
                        "number": 12_345_678,
                        "hash": "0xabc",
                        "timestamp": 1_700_000_000
                    },
                    "deployment": "QmDeployment",
                    "hasIndexingErrors": false
                }
            }
        })
    }

    #[test]
    fn decodes_successful_metadata_response() {
        let body = sample_meta_json().to_string();
        let data: MetaData = decode_graphql_data(&body, "SubgraphMeta", TEST_KEY).expect("decode");
        let meta = parse_meta(data).expect("parse");
        assert_eq!(
            meta,
            SubgraphMeta {
                block_number: 12_345_678,
                block_hash: "0xabc".to_string(),
                block_timestamp_unix: 1_700_000_000,
                deployment: "QmDeployment".to_string(),
                has_indexing_errors: false,
            }
        );
    }

    #[test]
    fn accepts_string_encoded_block_fields() {
        let body = json!({
            "data": {
                "_meta": {
                    "block": {
                        "number": "99",
                        "hash": "0xdef",
                        "timestamp": "1700000001"
                    },
                    "deployment": "QmX",
                    "hasIndexingErrors": false
                }
            }
        })
        .to_string();
        let data: MetaData = decode_graphql_data(&body, "SubgraphMeta", TEST_KEY).expect("decode");
        let meta = parse_meta(data).expect("parse");
        assert_eq!(meta.block_number, 99);
        assert_eq!(meta.block_timestamp_unix, 1_700_000_001);
    }

    #[test]
    fn graphql_errors_return_error() {
        let body = json!({
            "data": null,
            "errors": [{"message": "auth failed"}]
        })
        .to_string();
        let error =
            decode_graphql_data::<MetaData>(&body, "SubgraphMeta", TEST_KEY).expect_err("errors");
        let message = format!("{error:#}");
        assert!(message.contains("auth failed"));
        assert!(!message.contains("Bearer"));
    }

    #[test]
    fn missing_data_returns_error() {
        let body = json!({ "data": null }).to_string();
        let error =
            decode_graphql_data::<MetaData>(&body, "SubgraphMeta", TEST_KEY).expect_err("missing");
        assert!(format!("{error:#}").contains("missing data"));
    }

    #[test]
    fn partial_data_with_graphql_errors_returns_error() {
        let body = json!({
            "data": {
                "_meta": {
                    "block": { "number": 1, "hash": "0x1", "timestamp": 1 },
                    "deployment": "Qm",
                    "hasIndexingErrors": false
                }
            },
            "errors": [{"message": "field error"}]
        })
        .to_string();
        let error =
            decode_graphql_data::<MetaData>(&body, "SubgraphMeta", TEST_KEY).expect_err("partial");
        assert!(format!("{error:#}").contains("field error"));
    }

    #[test]
    fn malformed_json_returns_parse_error() {
        let error = decode_graphql_data::<MetaData>("{not-json", "SubgraphMeta", TEST_KEY)
            .expect_err("bad");
        assert!(format!("{error:#}").contains("invalid The Graph JSON"));
    }

    #[test]
    fn rejects_absolute_and_path_like_subgraph_ids() {
        assert!(validate_subgraph_id("https://evil.example/steal").is_err());
        assert!(validate_subgraph_id("/absolute").is_err());
        assert!(validate_subgraph_id("../escape").is_err());
        assert!(validate_subgraph_id("id/with/slash").is_err());
        assert!(validate_subgraph_id("id?query=1").is_err());
        assert!(validate_subgraph_id("").is_err());
        assert_eq!(
            validate_subgraph_id("43Hwfi3dJSoGpyas9VwNoDAv55yjgGrPpNSmbQZArzMG").expect("ok"),
            "43Hwfi3dJSoGpyas9VwNoDAv55yjgGrPpNSmbQZArzMG"
        );
    }

    #[test]
    fn redacts_api_key_from_server_provided_error_text() {
        let body = format!(r#"{{"errors":[{{"message":"invalid Bearer {TEST_KEY}"}}]}}"#);
        let error =
            decode_graphql_data::<MetaData>(&body, "SubgraphMeta", TEST_KEY).expect_err("errors");
        let message = format!("{error:#}");
        assert!(!message.contains(TEST_KEY));
        assert!(message.contains("[redacted]"));

        let leaked_body = format!("upstream echoed {TEST_KEY} in body");
        let sanitized = sanitize_for_error(&leaked_body, TEST_KEY);
        assert!(!sanitized.contains(TEST_KEY));
        assert!(sanitized.contains("[redacted]"));
    }

    #[test]
    fn rejects_indexing_errors() {
        let data: MetaData = serde_json::from_value(json!({
            "_meta": {
                "block": { "number": 1, "hash": "0x1", "timestamp": 1 },
                "deployment": "Qm",
                "hasIndexingErrors": true
            }
        }))
        .expect("wire");
        let error = parse_meta(data).expect_err("indexing errors");
        assert!(format!("{error:#}").contains("indexing errors"));
    }

    #[test]
    fn rejects_missing_deployment() {
        let data: MetaData = serde_json::from_value(json!({
            "_meta": {
                "block": { "number": 1, "hash": "0x1", "timestamp": 1 },
                "deployment": "",
                "hasIndexingErrors": false
            }
        }))
        .expect("wire");
        let error = parse_meta(data).expect_err("deployment");
        assert!(format!("{error:#}").contains("deployment"));
    }

    #[test]
    fn rejects_missing_meta() {
        let data: MetaData = serde_json::from_value(json!({ "_meta": null })).expect("wire");
        let error = parse_meta(data).expect_err("missing meta");
        assert!(format!("{error:#}").contains("_meta"));
    }

    #[test]
    fn rejects_malformed_timestamp() {
        let data: MetaData = serde_json::from_value(json!({
            "_meta": {
                "block": { "number": 1, "hash": "0x1", "timestamp": "not-a-number" },
                "deployment": "Qm",
                "hasIndexingErrors": false
            }
        }))
        .expect("wire");
        let error = parse_meta(data).expect_err("timestamp");
        assert!(format!("{error:#}").contains("timestamp"));
    }

    #[test]
    fn classifies_retryable_http_statuses() {
        assert!(is_retryable_status(StatusCode::TOO_MANY_REQUESTS));
        assert!(is_retryable_status(StatusCode::INTERNAL_SERVER_ERROR));
        assert!(is_retryable_status(StatusCode::BAD_GATEWAY));
        assert!(!is_retryable_status(StatusCode::BAD_REQUEST));
        assert!(!is_retryable_status(StatusCode::UNAUTHORIZED));
        assert!(!is_retryable_status(StatusCode::FORBIDDEN));
        assert!(!is_retryable_status(StatusCode::OK));
    }

    #[test]
    fn classifies_retryable_graphql_messages() {
        assert!(is_retryable_graphql_message(
            "bad indexers: {0xf92f430dd8567b0d466358c79594ab58d919a6d4: BadResponse(expected value at line 1 column 1)}"
        ));
        assert!(is_retryable_graphql_message("Bad Indexers: something"));
        assert!(is_retryable_graphql_message(
            "no indexers available for subgraph"
        ));
        assert!(is_retryable_graphql_message("indexer request timed out"));
        assert!(is_retryable_graphql_message(
            "failed to get responses from any indexers"
        ));
        assert!(is_retryable_graphql_message("gateway error while querying"));
        assert!(!is_retryable_graphql_message("auth failed"));
        assert!(!is_retryable_graphql_message(
            "Cannot query field \"foo\" on type \"Query\""
        ));
        assert!(!is_retryable_graphql_message(
            "validation error: bad argument"
        ));
    }

    #[test]
    fn retryable_graphql_errors_without_data_are_classified_retryable() {
        let body = json!({
            "data": null,
            "errors": [{
                "message": "bad indexers: {0xabc: BadResponse(expected value at line 1 column 1)}"
            }]
        })
        .to_string();
        match classify_graphql_body::<MetaData>(&body, "PoolHourDatas", TEST_KEY) {
            GraphqlDecodeOutcome::Retryable { messages } => {
                assert!(messages.contains("bad indexers"));
                assert!(!messages.contains(TEST_KEY));
            }
            GraphqlDecodeOutcome::Ok(_) | GraphqlDecodeOutcome::Fatal(_) => {
                panic!("expected Retryable, got non-retryable outcome")
            }
        }
        // Public decode still surfaces a normal GraphQL error for callers.
        let error =
            decode_graphql_data::<MetaData>(&body, "PoolHourDatas", TEST_KEY).expect_err("err");
        assert!(format!("{error:#}").contains("bad indexers"));
    }

    #[test]
    fn mixed_retryable_and_permanent_graphql_errors_are_fatal() {
        let body = json!({
            "data": null,
            "errors": [
                { "message": "bad indexers: {0xabc: BadResponse}" },
                { "message": "auth failed" }
            ]
        })
        .to_string();
        match classify_graphql_body::<MetaData>(&body, "PoolHourDatas", TEST_KEY) {
            GraphqlDecodeOutcome::Fatal(error) => {
                let message = format!("{error:#}");
                assert!(message.contains("auth failed"));
                assert!(message.contains("bad indexers"));
            }
            GraphqlDecodeOutcome::Retryable { .. } => {
                panic!("mixed errors must not be retryable")
            }
            GraphqlDecodeOutcome::Ok(_) => panic!("expected Fatal"),
        }
    }

    #[test]
    fn partial_data_with_retryable_errors_is_fatal() {
        // Keep existing partial-data policy: any errors reject the payload.
        let body = json!({
            "data": {
                "_meta": {
                    "block": { "number": 1, "hash": "0x1", "timestamp": 1 },
                    "deployment": "Qm",
                    "hasIndexingErrors": false
                }
            },
            "errors": [{
                "message": "bad indexers: {0xabc: BadResponse}"
            }]
        })
        .to_string();
        match classify_graphql_body::<MetaData>(&body, "SubgraphMeta", TEST_KEY) {
            GraphqlDecodeOutcome::Fatal(error) => {
                assert!(format!("{error:#}").contains("bad indexers"));
            }
            GraphqlDecodeOutcome::Retryable { .. } => {
                panic!("partial data + errors must not retry (would mask bad partials)")
            }
            GraphqlDecodeOutcome::Ok(_) => panic!("expected Fatal"),
        }
    }

    #[test]
    fn retry_eligibility_respects_attempt_budget() {
        assert!(is_retryable_status(StatusCode::TOO_MANY_REQUESTS));
        // Attempt budget is enforced in send_post / graphql; helpers only classify.
        assert_eq!(MAX_ATTEMPTS, 5);
        assert_eq!(INITIAL_BACKOFF.as_millis(), 200);
    }

    #[test]
    fn truncates_error_bodies_to_limit() {
        let long = "x".repeat(2_000);
        assert_eq!(truncate(&long, ERROR_BODY_CHARS).chars().count(), 1_000);
    }
}
