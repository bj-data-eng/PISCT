use std::io::BufRead;

use serde_json::Value;

use super::error::{FailureClass, HarnessError};

pub(super) const MAX_PROTOCOL_LINE_BYTES: usize = 2 * 1024 * 1024;
const MAX_DIAGNOSTIC_BYTES: usize = 64 * 1024;

pub(super) fn validate_outgoing_protocol_line(line: &str) -> Result<(), HarnessError> {
    if line.len() > MAX_PROTOCOL_LINE_BYTES {
        return Err(HarnessError::new(
            FailureClass::Protocol,
            format!("MCP request line exceeded {MAX_PROTOCOL_LINE_BYTES} bytes"),
        ));
    }
    if line.bytes().any(|byte| matches!(byte, b'\r' | b'\n')) {
        return Err(HarnessError::new(
            FailureClass::Protocol,
            "MCP request line contains an embedded line delimiter",
        ));
    }
    Ok(())
}

pub(crate) fn parse_protocol_line(line: &str) -> Result<Value, HarnessError> {
    let value = serde_json::from_str::<Value>(line).map_err(|error| {
        HarnessError::new(
            FailureClass::Protocol,
            format!("stdout contained non-JSON protocol data: {error}"),
        )
    })?;
    let object = value.as_object().ok_or_else(|| {
        HarnessError::new(
            FailureClass::Protocol,
            "stdout JSON-RPC message is not an object",
        )
    })?;
    if object.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Err(HarnessError::new(
            FailureClass::Protocol,
            "stdout message omitted jsonrpc 2.0",
        ));
    }
    if let Some(method) = object.get("method") {
        if method.as_str().is_none_or(str::is_empty)
            || object.contains_key("id")
            || object.contains_key("result")
            || object.contains_key("error")
            || object
                .get("params")
                .is_some_and(|params| !params.is_object() && !params.is_array())
        {
            return Err(HarnessError::new(
                FailureClass::Protocol,
                "stdout notification has an invalid method, params, or response field",
            ));
        }
        return Ok(value);
    }

    let has_result = object.contains_key("result");
    let has_error = object.contains_key("error");
    if has_result == has_error {
        return Err(HarnessError::new(
            FailureClass::Protocol,
            "stdout response must contain exactly one of result or error",
        ));
    }
    let error_code = if has_error {
        let error = object
            .get("error")
            .and_then(Value::as_object)
            .ok_or_else(|| {
                HarnessError::new(
                    FailureClass::Protocol,
                    "stdout protocol error is not an object",
                )
            })?;
        let code = error.get("code").and_then(Value::as_i64).ok_or_else(|| {
            HarnessError::new(
                FailureClass::Protocol,
                "stdout protocol error lacks a numeric code or message",
            )
        })?;
        if error
            .get("message")
            .and_then(Value::as_str)
            .is_none_or(str::is_empty)
        {
            return Err(HarnessError::new(
                FailureClass::Protocol,
                "stdout protocol error lacks a numeric code or message",
            ));
        }
        Some(code)
    } else {
        None
    };
    match object.get("id") {
        Some(Value::Number(id)) if id.as_u64().is_some() => {}
        Some(Value::Null) | None
            if error_code.is_some_and(|code| matches!(code, -32700 | -32600)) => {}
        _ => {
            return Err(HarnessError::new(
                FailureClass::Protocol,
                "stdout response ID is not an unsigned request ID",
            ));
        }
    }
    Ok(value)
}

pub(super) fn read_protocol_message(
    reader: &mut impl BufRead,
) -> Result<Option<(Value, usize)>, HarnessError> {
    let Some((line, wire_bytes)) = read_bounded_line(reader)? else {
        return Ok(None);
    };
    parse_protocol_line(&line).map(|value| Some((value, wire_bytes)))
}

pub(super) fn bounded_json(value: &Value) -> String {
    const TRUNCATED: &str = "\n<truncated>";

    let encoded = value.to_string();
    let mut bounded = String::with_capacity(encoded.len().min(MAX_DIAGNOSTIC_BYTES));
    append_bounded(&mut bounded, &encoded);
    if bounded.len() < encoded.len() {
        while bounded.len() + TRUNCATED.len() > MAX_DIAGNOSTIC_BYTES {
            bounded.pop();
        }
        bounded.push_str(TRUNCATED);
    }
    bounded
}

pub(super) fn append_bounded(output: &mut String, input: &str) {
    for character in input.chars() {
        if output.len() + character.len_utf8() > MAX_DIAGNOSTIC_BYTES {
            break;
        }
        output.push(character);
    }
}

fn read_bounded_line(reader: &mut impl BufRead) -> Result<Option<(String, usize)>, HarnessError> {
    let mut line = Vec::new();
    loop {
        let (consumed, complete) = {
            let available = reader.fill_buf().map_err(|error| {
                HarnessError::new(
                    FailureClass::Process,
                    format!("failed to read MCP stdout: {error}"),
                )
            })?;
            if available.is_empty() {
                if line.is_empty() {
                    return Ok(None);
                }
                return Err(HarnessError::new(
                    FailureClass::Protocol,
                    "MCP stdout ended with an unterminated message",
                ));
            }
            let newline = available.iter().position(|byte| *byte == b'\n');
            let count = newline.unwrap_or(available.len());
            if line.len() + count > MAX_PROTOCOL_LINE_BYTES {
                return Err(HarnessError::new(
                    FailureClass::Protocol,
                    format!("MCP stdout line exceeded {MAX_PROTOCOL_LINE_BYTES} bytes"),
                ));
            }
            line.extend_from_slice(
                available
                    .get(..count)
                    .expect("bounded line count remains inside the read buffer"),
            );
            (count + usize::from(newline.is_some()), newline.is_some())
        };
        reader.consume(consumed);
        if complete {
            let wire_bytes = line.len() + 1;
            return String::from_utf8(line)
                .map(|line| Some((line, wire_bytes)))
                .map_err(|error| {
                    HarnessError::new(
                        FailureClass::Protocol,
                        format!("MCP stdout line is not UTF-8: {error}"),
                    )
                });
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use serde_json::json;

    use super::*;

    #[test]
    fn p04_c02_t01_protocol_reader_rejects_an_oversized_line_before_parsing() {
        let input = vec![b'x'; MAX_PROTOCOL_LINE_BYTES + 1];
        let error = read_bounded_line(&mut Cursor::new(input)).expect_err("oversized line");
        assert_eq!(error.class, FailureClass::Protocol);
        assert!(error.detail.contains("exceeded"));
    }

    #[test]
    fn p04_c02_t01_outgoing_transport_rejects_oversized_or_multiline_input() {
        let oversized = "x".repeat(MAX_PROTOCOL_LINE_BYTES + 1);
        let oversized_error =
            validate_outgoing_protocol_line(&oversized).expect_err("oversized request");
        assert_eq!(oversized_error.class, FailureClass::Protocol);
        assert!(oversized_error.detail.contains("exceeded"));

        let multiline_error =
            validate_outgoing_protocol_line("{}\n{}").expect_err("multiline request");
        assert_eq!(multiline_error.class, FailureClass::Protocol);
        assert!(multiline_error.detail.contains("line delimiter"));
    }

    #[test]
    fn p04_c02_t01_protocol_parser_rejects_non_json_or_malformed_stdout() {
        let non_json = parse_protocol_line("production log on stdout").expect_err("non-JSON");
        assert_eq!(non_json.class, FailureClass::Protocol);
        assert!(non_json.detail.contains("non-JSON"));

        let malformed =
            parse_protocol_line(r#"{"jsonrpc":"2.0","id":1}"#).expect_err("missing result");
        assert_eq!(malformed.class, FailureClass::Protocol);
        assert!(malformed.detail.contains("exactly one"));
    }

    #[test]
    fn retained_protocol_diagnostic_never_exceeds_its_bound() {
        let value = json!({"body": "x".repeat(MAX_DIAGNOSTIC_BYTES * 2)});
        let diagnostic = bounded_json(&value);
        assert!(diagnostic.len() <= MAX_DIAGNOSTIC_BYTES);
        assert!(diagnostic.ends_with("<truncated>"));
    }

    #[test]
    fn p04_c02_t01_parser_confines_idless_errors_and_rejects_scalar_notification_params() {
        parse_protocol_line(
            r#"{"jsonrpc":"2.0","error":{"code":-32600,"message":"invalid request"}}"#,
        )
        .expect("invalid request may omit an unrecoverable ID");

        let missing_id = parse_protocol_line(
            r#"{"jsonrpc":"2.0","error":{"code":-32601,"message":"unknown method"}}"#,
        )
        .expect_err("method error without an ID");
        assert_eq!(missing_id.class, FailureClass::Protocol);
        assert!(missing_id.detail.contains("unsigned request ID"));

        let scalar_params =
            parse_protocol_line(r#"{"jsonrpc":"2.0","method":"notice","params":"invalid"}"#)
                .expect_err("notification with scalar params");
        assert_eq!(scalar_params.class, FailureClass::Protocol);
        assert!(scalar_params.detail.contains("invalid method, params"));
    }
}
