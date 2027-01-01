use axum::{
    body::Bytes,
    extract::{Path, State},
    http::{header::CONTENT_TYPE, HeaderMap, HeaderName, StatusCode},
};
use base64::{engine::general_purpose::STANDARD, Engine};

use super::guest_script::run_in_workload;
use super::ServerState;

const COMMANDS: [&str; 10] = [
    "status",
    "schema",
    "rows",
    "query",
    "insights",
    "switchover",
    "backup",
    "configure",
    "set-owner-password",
    "serve-certificate",
];
const MAX_ARGUMENT_BYTES: usize = 64 * 1024;
const TERMINAL_LINE_BYTES: usize = 1024;

fn script(command: &str, arguments: &[u8]) -> Result<String, (StatusCode, String)> {
    if !COMMANDS.contains(&command) {
        return Err((StatusCode::NOT_FOUND, "unknown database command".into()));
    }
    if arguments.len() > MAX_ARGUMENT_BYTES {
        return Err((
            StatusCode::PAYLOAD_TOO_LARGE,
            "database arguments are too long".into(),
        ));
    }
    let encoded = STANDARD.encode(arguments);
    let lines: Vec<&str> = (0..encoded.len())
        .step_by(TERMINAL_LINE_BYTES)
        .map(|start| &encoded[start..encoded.len().min(start + TERMINAL_LINE_BYTES)])
        .collect();
    Ok(format!("csfx-db {command} '{}'", lines.join("\n")))
}

fn decode(output: &str) -> Result<Vec<u8>, (StatusCode, String)> {
    let compact: String = output.split_whitespace().collect();
    STANDARD
        .decode(compact)
        .ok()
        .filter(|answer| !answer.is_empty())
        .ok_or((
            StatusCode::BAD_GATEWAY,
            "the database gave no answer".into(),
        ))
}

pub(super) async fn database_handler(
    State(state): State<ServerState>,
    Path((workload_id, command)): Path<(String, String)>,
    headers: HeaderMap,
    arguments: Bytes,
) -> Result<([(HeaderName, &'static str); 1], Vec<u8>), (StatusCode, String)> {
    let script = script(&command, &arguments)?;
    let output = run_in_workload(&state, &headers, &workload_id, &script).await?;
    Ok(([(CONTENT_TYPE, "application/json")], decode(&output)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_commands_with_encoded_arguments_reach_the_guest_shell() {
        let built = script("rows", b"{\"table\":\"a; reboot\"}").unwrap();
        assert!(!built.contains("reboot"));
        assert!(script("run-node", b"{}").is_err());
        assert!(script("status; reboot", b"{}").is_err());
        assert!(script("rows", &[b'a'; MAX_ARGUMENT_BYTES + 1]).is_err());
    }

    #[test]
    fn long_statements_fit_the_line_limit_of_the_guest_terminal() {
        let built = script("query", &[b'a'; 10_000]).unwrap();
        assert!(built.lines().all(|line| line.len() < 4096));
        assert!(built.ends_with('\''));
    }

    #[test]
    fn answers_are_decoded_and_noise_is_refused() {
        assert_eq!(decode("\nb2s=\n").unwrap(), b"ok");
        assert!(decode("\nsh: csfx-db: not found\n").is_err());
        assert!(decode("\n").is_err());
    }
}
