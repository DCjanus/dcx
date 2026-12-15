use std::io::{Read, Write};

use anyhow::{Context, bail};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use comfy_table::{
    Attribute, Cell, Color, ContentArrangement, Table, presets::UTF8_FULL_CONDENSED,
};
use jiff::Timestamp;
use serde_json::{Map, Value};

use crate::AnyResult;

const MAX_TOKEN_SIZE: u64 = 1024 * 1024;

pub fn looks_like_token(input: &str) -> bool {
    let mut parts = input.split('.');
    matches!((parts.next(), parts.next(), parts.next(), parts.next()),
        (Some(header), Some(claims), Some(_), None) if !header.is_empty() && !claims.is_empty())
        && input
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

pub fn prompt_token() -> AnyResult<String> {
    use crossterm::terminal::{disable_raw_mode, enable_raw_mode};
    enable_raw_mode()?;
    eprint!("Paste JWT: ");
    let result = read_token_line();
    disable_raw_mode()?;
    eprintln!();
    result
}

fn read_token_line() -> AnyResult<String> {
    use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
    let mut input = String::new();
    loop {
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind == KeyEventKind::Release {
            continue;
        }
        match key.code {
            KeyCode::Enter => return Ok(input),
            KeyCode::Char('c' | 'd') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                bail!("cancelled")
            }
            KeyCode::Backspace => {
                input.pop();
            }
            KeyCode::Char(c) => input.push(c),
            _ => continue,
        }
        if input.len() as u64 > MAX_TOKEN_SIZE {
            bail!("JWT is too large: expected at most {MAX_TOKEN_SIZE} bytes");
        }
    }
}

/// 解码 JWT 的 header 与 claims，并明确提示签名未经验证。
pub fn inspect<R: Read, W: Write>(reader: R, mut writer: W) -> AnyResult {
    let mut input = String::new();
    reader
        .take(MAX_TOKEN_SIZE + 1)
        .read_to_string(&mut input)
        .context("failed to read JWT")?;
    if input.len() as u64 > MAX_TOKEN_SIZE {
        bail!("JWT is too large: expected at most {MAX_TOKEN_SIZE} bytes");
    }

    let token = input.trim();
    if token.is_empty() {
        bail!("JWT is empty");
    }
    let segments = token.split('.').collect::<Vec<_>>();
    if segments.len() != 3 {
        bail!(
            "invalid JWT: expected 3 dot-separated segments, got {}",
            segments.len()
        );
    }

    let header = decode_json_object(segments[0], "header")?;
    let claims = decode_json_object(segments[1], "claims")?;

    let status_rows = vec![(
        Cell::new("Signature"),
        Cell::new("NOT VERIFIED")
            .fg(Color::Yellow)
            .add_attribute(Attribute::Bold),
    )];
    write_table(&mut writer, "JWT", status_rows)?;

    let header_rows = display_rows(
        &header,
        &[("alg", "Algorithm"), ("typ", "Type"), ("kid", "Key ID")],
    );
    write_table(&mut writer, "Header", header_rows)?;

    let claim_rows = display_claim_rows(&claims);
    write_table(&mut writer, "Claims", claim_rows)?;
    Ok(())
}

fn decode_json_object(segment: &str, name: &str) -> AnyResult<Map<String, Value>> {
    let bytes = URL_SAFE_NO_PAD
        .decode(segment)
        .with_context(|| format!("invalid JWT {name}: expected unpadded Base64URL"))?;
    let value: Value = serde_json::from_slice(&bytes)
        .with_context(|| format!("invalid JWT {name}: expected UTF-8 JSON"))?;
    match value {
        Value::Object(object) => Ok(object),
        _ => bail!("invalid JWT {name}: expected a JSON object"),
    }
}

fn display_rows(object: &Map<String, Value>, known: &[(&str, &str)]) -> Vec<(Cell, Cell)> {
    let mut rows = Vec::new();
    for (name, label) in known {
        if let Some(value) = object.get(*name) {
            rows.push((Cell::new(*label), Cell::new(display_value(value))));
        }
    }
    for (name, value) in object {
        if !known.iter().any(|(known_name, _)| known_name == name) {
            rows.push((Cell::new(name), Cell::new(display_value(value))));
        }
    }
    rows
}

fn display_claim_rows(claims: &Map<String, Value>) -> Vec<(Cell, Cell)> {
    const KNOWN: &[(&str, &str)] = &[
        ("iss", "Issuer"),
        ("sub", "Subject"),
        ("aud", "Audience"),
        ("iat", "Issued at"),
        ("nbf", "Not before"),
        ("exp", "Expires at"),
        ("jti", "JWT ID"),
    ];
    let mut rows = Vec::new();
    for (name, label) in KNOWN {
        if let Some(value) = claims.get(*name) {
            let value = match *name {
                "iat" | "nbf" => display_numeric_date(value, None),
                "exp" => display_numeric_date(
                    value,
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .ok()
                        .map(|d| d.as_secs() as i64),
                ),
                _ => display_value(value),
            };
            rows.push((Cell::new(*label), Cell::new(value)));
        }
    }
    for (name, value) in claims {
        if !KNOWN.iter().any(|(known_name, _)| known_name == name) {
            rows.push((Cell::new(name), Cell::new(display_value(value))));
        }
    }
    rows
}

fn display_numeric_date(value: &Value, relative_to: Option<i64>) -> String {
    let Some(number) = value.as_number() else {
        return display_value(value);
    };
    let Some(seconds) = number.as_i64() else {
        return number.to_string();
    };
    match Timestamp::new(seconds, 0) {
        Ok(timestamp) => match relative_to {
            Some(now) => format!("{timestamp} ({})", relative_time(seconds - now)),
            None => timestamp.to_string(),
        },
        Err(_) => seconds.to_string(),
    }
}

fn relative_time(delta: i64) -> String {
    let seconds = delta.unsigned_abs();
    let (amount, unit) = match seconds {
        0 => return "now".into(),
        1..60 => (seconds, "s"),
        60..3600 => (seconds / 60, "m"),
        3600..86400 => (seconds / 3600, "h"),
        _ => (seconds / 86400, "d"),
    };
    if delta < 0 {
        format!("{amount}{unit} ago")
    } else {
        format!("in {amount}{unit}")
    }
}

#[test]
fn expiration_keeps_absolute_time_and_shows_relative_time() {
    for (delta, expected) in [
        (-86401, "1d ago"),
        (-60, "1m ago"),
        (0, "now"),
        (59, "in 59s"),
        (7200, "in 2h"),
    ] {
        assert_eq!(
            display_numeric_date(&Value::from(0), Some(-delta)),
            format!("1970-01-01T00:00:00Z ({expected})")
        );
    }
}

fn display_value(value: &Value) -> String {
    match value {
        Value::String(value) => value.clone(),
        Value::Array(values) if values.iter().all(Value::is_string) => values
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", "),
        value => serde_json::to_string_pretty(value).expect("serializing a JSON value cannot fail"),
    }
}

fn write_table<W: Write>(writer: &mut W, title: &str, rows: Vec<(Cell, Cell)>) -> AnyResult {
    let mut table = Table::new();
    table
        .load_style(UTF8_FULL_CONDENSED.with_rounded_corners())
        .set_truncation_indicator("...")
        .set_content_arrangement(ContentArrangement::Dynamic)
        .set_header(vec![
            Cell::new(title).add_attribute(Attribute::Bold),
            Cell::new("Value").add_attribute(Attribute::Bold),
        ]);
    for (label, value) in rows {
        table.add_row(vec![label, value]);
    }
    writeln!(writer, "{table}")?;
    writeln!(writer)?;
    Ok(())
}
