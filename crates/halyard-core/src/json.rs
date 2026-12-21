//! Reading JSON that may be missing fields, without a type for every message.

use serde_json::Value;

static EMPTY: Vec<Value> = Vec::new();

pub trait Json {
    fn s(&self, key: &str) -> &str;
    fn n(&self, key: &str) -> f64;
    fn b(&self, key: &str) -> bool;
    fn list(&self, key: &str) -> &[Value];
    /// Whether the field is there and not null.
    fn has(&self, key: &str) -> bool;
}

impl Json for Value {
    fn s(&self, key: &str) -> &str {
        self.get(key).and_then(Value::as_str).unwrap_or("")
    }
    fn n(&self, key: &str) -> f64 {
        self.get(key).and_then(Value::as_f64).unwrap_or(0.0)
    }
    fn b(&self, key: &str) -> bool {
        self.get(key).and_then(Value::as_bool).unwrap_or(false)
    }
    fn list(&self, key: &str) -> &[Value] {
        self.get(key).and_then(Value::as_array).unwrap_or(&EMPTY)
    }
    fn has(&self, key: &str) -> bool {
        self.get(key).is_some_and(|v| !v.is_null())
    }
}
