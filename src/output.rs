//! Stdout output formatting for JSON mode and request previews.

use serde_json::{Map, Value};

use crate::agent_loop::JsonCollector;
use crate::provider::openai_compat::PreparedRequest;

pub(crate) fn usage_value(c: &JsonCollector) -> Value {
    let mut map = Map::new();
    if let Some(v) = c.prompt_tokens {
        map.insert("prompt_tokens".into(), Value::from(v));
    }
    if let Some(v) = c.completion_tokens {
        map.insert("completion_tokens".into(), Value::from(v));
    }
    if let Some(v) = c.cache_hit_tokens {
        map.insert("prompt_cache_hit_tokens".into(), Value::from(v));
    }
    if let Some(v) = c.cache_miss_tokens {
        map.insert("prompt_cache_miss_tokens".into(), Value::from(v));
    }
    if map.is_empty() {
        Value::Null
    } else {
        Value::Object(map)
    }
}

pub(crate) fn print_json_output(collector: &JsonCollector, metadata: bool) {
    let mut map = Map::new();
    let messages =
        serde_json::to_value(&collector.messages).unwrap_or_else(|_| Value::Array(vec![]));
    map.insert("messages".into(), messages);
    if metadata {
        map.insert("usage".into(), usage_value(collector));
    }
    println!("{}", Value::Object(map));
}


/// Print a prepared request for `--print-request` (headers masked).
pub(crate) fn print_prepared_request(prepared: &PreparedRequest) {
    println!("POST {}", prepared.url);
    for (name, value) in &prepared.headers {
        println!("{name}: {}", mask_header_value(name, value));
    }
    println!();
    match serde_json::to_string_pretty(&prepared.body) {
        Ok(text) => println!("{text}"),
        Err(_) => println!("{}", prepared.body),
    }
}

/// Mask sensitive header values while keeping the auth scheme visible.
///
/// Pure function: `Authorization: Bearer sk-...` -> `Bearer ***`; other
/// sensitive-looking header names (keys, tokens, secrets, cookies) -> `***`.
pub(crate) fn mask_header_value(name: &str, value: &str) -> String {
    let lower = name.to_ascii_lowercase();
    if lower == "authorization" {
        if value.ends_with("<unset>") {
            return value.to_string();
        }
        return match value.split_once(' ') {
            Some((scheme, _)) => format!("{scheme} ***"),
            None => "***".to_string(),
        };
    }
    if lower == "cookie"
        || lower.contains("key")
        || lower.contains("token")
        || lower.contains("secret")
    {
        return "***".to_string();
    }
    value.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_header_value_masks_sensitive_names_only() {
        assert_eq!(mask_header_value("Authorization", "Bearer sk-123"), "Bearer ***");
        assert_eq!(mask_header_value("authorization", "Bearer sk-123"), "Bearer ***");
        assert_eq!(mask_header_value("Authorization", "raw"), "***");
        assert_eq!(mask_header_value("Authorization", "Bearer <unset>"), "Bearer <unset>");
        assert_eq!(mask_header_value("x-api-key", "abc"), "***");
        assert_eq!(mask_header_value("X-Auth-Token", "abc"), "***");
        assert_eq!(mask_header_value("Cookie", "a=b"), "***");
        assert_eq!(mask_header_value("Content-Type", "application/json"), "application/json");
        assert_eq!(mask_header_value("X-Custom", "visible"), "visible");
    }
}
