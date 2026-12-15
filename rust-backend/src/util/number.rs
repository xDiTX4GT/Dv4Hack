use serde_json::Value;

/// Port of `number_or_zero`: tolerant integer conversion used for the
/// CheatNetwork usage snapshot.
pub fn number_or_zero(value: &Value) -> i64 {
    match value {
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_u64().map(|n| n as i64))
            .or_else(|| number.as_f64().map(|n| n as i64))
            .unwrap_or(0),
        Value::String(text) => text.trim().parse::<i64>().unwrap_or(0),
        Value::Bool(flag) => i64::from(*flag),
        _ => 0,
    }
}

/// Converts a JSON scalar to the string form Python would produce for a
/// database column, while keeping nulls as `None`.
pub fn value_to_string(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        other => Some(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::number_or_zero;

    #[test]
    fn converts_like_python() {
        assert_eq!(number_or_zero(&json!(12)), 12);
        assert_eq!(number_or_zero(&json!(12.9)), 12);
        assert_eq!(number_or_zero(&json!("12")), 12);
        assert_eq!(number_or_zero(&json!("12.9")), 0);
        assert_eq!(number_or_zero(&json!(null)), 0);
    }
}
