//! The engine's log entries: one JSON object on each line, whatever an error says (F-18).

/// Text as a JSON string, with its quotes. Rust's own `{:?}` writes some characters in a way that JSON doesn't know.
#[must_use]
pub fn quoted(text: &str) -> String {
    let mut quoted = String::from('"');
    for character in text.chars() {
        match character {
            '"' | '\\' => quoted.extend(['\\', character]),
            '\0'..='\u{1f}' => quoted.extend([format!("\\u{:04x}", u32::from(character))]),
            _ => quoted.push(character),
        }
    }
    quoted.push('"');
    quoted
}

/// One entry. `event` is the part of the program that wrote it, and `step` is what happened there.
#[must_use]
pub fn entry(alert_id: &str, event: &str, step: &str, error: &str) -> String {
    let [alert_id, event, step, error, version] = [alert_id, event, step, error, env!("CARGO_PKG_VERSION")].map(quoted);
    format!(r#"{{"alert_id":{alert_id},"event":{event},"step":{step},"error":{error},"version":{version}}}"#)
}
