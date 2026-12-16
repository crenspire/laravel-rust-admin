use laravel::db::Value;
use laravel::model::Model;

use crate::fields::Kind;

/// Returns the database value of `model`'s column `name`, or `None` when the model has no such
/// column.
pub(crate) fn column_value<M: Model>(model: &M, name: &str) -> Option<Value<'static>> {
    M::META
        .columns
        .iter()
        .find(|field| field.name == name)
        .map(|field| (field.value)(model).into_owned())
}

/// Returns whether `M` has a column named `name`.
pub(crate) fn has_column<M: Model>(name: &str) -> bool {
    M::META.columns.iter().any(|field| field.name == name)
}

/// Returns the column's value as plain text, as a form submits it.
pub(crate) fn column_text<M: Model>(model: &M, name: &str) -> String {
    column_value(model, name).map(|value| text(&value)).unwrap_or_default()
}

/// Returns the column's value formatted for a table cell.
pub(crate) fn column_display<M: Model>(model: &M, name: &str) -> String {
    column_value(model, name)
        .map(|value| display(&value))
        .unwrap_or_default()
}

/// Returns a value as plain text, with `NULL` as an empty string.
pub(crate) fn text(value: &Value<'_>) -> String {
    match value {
        Value::Boolean(Some(value)) => if *value { "1" } else { "0" }.to_owned(),
        Value::SmallInteger(Some(value)) => value.to_string(),
        Value::Integer(Some(value)) => value.to_string(),
        Value::BigInteger(Some(value)) => value.to_string(),
        Value::UnsignedInteger(Some(value)) => value.to_string(),
        Value::Real(Some(value)) => value.to_string(),
        Value::Double(Some(value)) => value.to_string(),
        Value::Text(Some(value)) => value.to_string(),
        Value::Date(Some(value)) => value.to_string(),
        Value::Time(Some(value)) => value.to_string(),
        Value::DateTime(Some(value)) => value.to_string(),
        Value::Timestamp(Some(value)) => value.to_string(),
        Value::Decimal(Some(value)) => value.to_string(),
        Value::Uuid(Some(value)) => value.to_string(),
        Value::Ulid(Some(value)) => value.to_string(),
        _ => String::new(),
    }
}

/// Returns a value formatted for a table cell.
pub(crate) fn display(value: &Value<'_>) -> String {
    match value {
        Value::Boolean(Some(value)) => if *value { "Yes" } else { "No" }.to_owned(),
        Value::Timestamp(Some(value)) => value.strftime("%b %-d, %Y %H:%M").to_string(),
        Value::Date(Some(value)) => value.strftime("%b %-d, %Y").to_string(),
        Value::Json(Some(_)) => "{…}".to_owned(),
        Value::Binary(Some(_)) => "(binary)".to_owned(),
        other => text(other),
    }
}

/// Returns a value as a form input of `kind` shows it.
pub(crate) fn input(kind: Kind, value: &Value<'_>) -> String {
    match (kind, value) {
        (Kind::Password, _) => String::new(),
        (Kind::DateTime, Value::Timestamp(Some(value))) => value.strftime("%Y-%m-%dT%H:%M").to_string(),
        (Kind::Date, Value::Timestamp(Some(value))) => value.strftime("%Y-%m-%d").to_string(),
        _ => text(value),
    }
}

/// Splits a query string into decoded pairs, in order.
pub(crate) fn parse_query(query: Option<&str>) -> Vec<(String, String)> {
    query
        .unwrap_or_default()
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (decode(key), decode(value))
        })
        .collect()
}

/// Encodes pairs as a query string.
pub(crate) fn encode_query(pairs: &[(String, String)]) -> String {
    pairs
        .iter()
        .map(|(key, value)| format!("{}={}", encode(key), encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let escaped = bytes
            .get(i + 1..i + 3)
            .filter(|_| bytes[i] == b'%')
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match (bytes[i], escaped) {
            (_, Some(byte)) => {
                out.push(byte);
                i += 2;
            }
            (b'+', None) => out.push(b' '),
            (byte, None) => out.push(byte),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Percent-encodes text for a query string or a path segment.
pub(crate) fn encode_segment(text: &str) -> String {
    encode(text)
}

fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_strings_round_trip() {
        let pairs = parse_query(Some("filter%5Bstatus%5D=draft&search=hello+world&x=%E2%9C%93&bad=%zz"));
        assert_eq!(pairs[0], ("filter[status]".to_owned(), "draft".to_owned()));
        assert_eq!(pairs[1].1, "hello world");
        assert_eq!(pairs[2].1, "✓");
        assert_eq!(pairs[3].1, "%zz");
        assert_eq!(encode_query(&pairs[..2]), "filter%5Bstatus%5D=draft&search=hello+world");
    }
}
