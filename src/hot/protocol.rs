//! The devserver protocol of `dx` 0.7, the part hot-patching needs.
//!
//! The app finds the devserver through two environment variables, opens a websocket at
//! `ws://<ip>:<port>/_dioxus` with its ASLR reference, build id, and pid in the query, and reads
//! JSON messages. A message is either a bare string (`"HotPatchStart"`) or an object with one key
//! (`{"HotReload": {...}}`); only a `HotReload` that carries a jump table for this pid patches code.
//! Everything else in the protocol (templates, assets, logs) belongs to Dioxus and is ignored.

use std::fmt;
use std::net::SocketAddr;

use serde_json::Value;
pub use subsecond::JumpTable;

/// The devserver's IP address, set by `dx` on the process it launches.
pub const DEVSERVER_IP_ENV: &str = "DIOXUS_DEVSERVER_IP";
/// The devserver's port.
pub const DEVSERVER_PORT_ENV: &str = "DIOXUS_DEVSERVER_PORT";
/// Which build of the app this process is; a patch names the build it is for.
pub const BUILD_ID_ENV: &str = "DIOXUS_BUILD_ID";

/// The devserver's websocket endpoint, from the environment `lookup` reads, or `None` when the
/// app was not launched by a devserver.
pub fn endpoint(lookup: impl Fn(&str) -> Option<String>) -> Option<String> {
    let ip = lookup(DEVSERVER_IP_ENV)?;
    let port = lookup(DEVSERVER_PORT_ENV)?;
    let addr: SocketAddr = format!("{}:{}", ip.trim(), port.trim())
        .parse()
        .or_else(|_| format!("[{}]:{}", ip.trim(), port.trim()).parse())
        .ok()?;
    Some(format!("ws://{addr}/_dioxus"))
}

/// This process's build id, `0` when unset or unreadable.
pub fn build_id(lookup: impl Fn(&str) -> Option<String>) -> u64 {
    lookup(BUILD_ID_ENV)
        .and_then(|id| id.trim().parse().ok())
        .unwrap_or(0)
}

/// The URI the client connects to: the endpoint and what the devserver needs to build patches
/// for this process.
pub fn handshake_uri(endpoint: &str, aslr_reference: u64, build_id: u64, pid: u32) -> String {
    format!("{endpoint}?aslr_reference={aslr_reference}&build_id={build_id}&pid={pid}")
}

/// A devserver message that matters to hot reload.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// A change was seen; a patch is being compiled.
    PatchStarted,
    /// A patch for this process, ready to apply.
    Patch(Box<JumpTable>),
    /// The change needs a full rebuild; the devserver will restart the app.
    RebuildStarted,
    /// The full rebuild failed.
    RebuildFailed,
    /// The devserver asks the app to reload completely.
    ReloadRequested,
    /// The devserver is shutting down.
    Shutdown,
}

/// A message that is not JSON, or a `HotReload` whose jump table does not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError(pub String);

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "devserver message: {}", self.0)
    }
}

impl std::error::Error for ParseError {}

/// Reads one text frame. `Ok(None)` is a message hot reload does not act on: a template or asset
/// update, a patch for another process, or a message this version does not know.
pub fn parse(text: &str, pid: u32) -> Result<Option<Event>, ParseError> {
    let value: Value = serde_json::from_str(text).map_err(|err| ParseError(err.to_string()))?;
    match value {
        Value::String(name) => Ok(unit_event(&name)),
        Value::Object(map) if map.len() == 1 => {
            let (name, body) = map.into_iter().next().expect("one entry");
            if name == "HotReload" {
                hot_reload(body, pid)
            } else {
                Ok(None)
            }
        }
        _ => Ok(None),
    }
}

fn unit_event(name: &str) -> Option<Event> {
    match name {
        "HotPatchStart" => Some(Event::PatchStarted),
        "FullReloadStart" => Some(Event::RebuildStarted),
        "FullReloadFailed" => Some(Event::RebuildFailed),
        "FullReloadCommand" => Some(Event::ReloadRequested),
        "Shutdown" => Some(Event::Shutdown),
        _ => None,
    }
}

fn hot_reload(mut body: Value, pid: u32) -> Result<Option<Event>, ParseError> {
    let table = match body.get_mut("jump_table").map(Value::take) {
        None | Some(Value::Null) => return Ok(None),
        Some(table) => table,
    };
    // A patch is linked against one process's addresses; another process must not load it.
    if body.get("for_pid").and_then(Value::as_u64) != Some(u64::from(pid)) {
        return Ok(None);
    }
    let table: JumpTable =
        serde_json::from_value(table).map_err(|err| ParseError(format!("jump table: {err}")))?;
    Ok(Some(Event::Patch(Box::new(table))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |key| map.get(key).cloned()
    }

    #[test]
    fn endpoint_needs_both_variables() {
        assert_eq!(endpoint(env(&[])), None);
        assert_eq!(endpoint(env(&[(DEVSERVER_IP_ENV, "127.0.0.1")])), None);
        assert_eq!(endpoint(env(&[(DEVSERVER_PORT_ENV, "8080")])), None);
    }

    #[test]
    fn endpoint_reads_ipv4_and_ipv6() {
        let v4 = env(&[
            (DEVSERVER_IP_ENV, "127.0.0.1"),
            (DEVSERVER_PORT_ENV, "8080"),
        ]);
        assert_eq!(endpoint(v4).as_deref(), Some("ws://127.0.0.1:8080/_dioxus"));
        let v6 = env(&[(DEVSERVER_IP_ENV, "::1"), (DEVSERVER_PORT_ENV, " 9000 ")]);
        assert_eq!(endpoint(v6).as_deref(), Some("ws://[::1]:9000/_dioxus"));
    }

    #[test]
    fn endpoint_rejects_garbage() {
        let bad_port = env(&[
            (DEVSERVER_IP_ENV, "127.0.0.1"),
            (DEVSERVER_PORT_ENV, "http"),
        ]);
        assert_eq!(endpoint(bad_port), None);
        let bad_ip = env(&[
            (DEVSERVER_IP_ENV, "localhost"),
            (DEVSERVER_PORT_ENV, "8080"),
        ]);
        assert_eq!(endpoint(bad_ip), None);
    }

    #[test]
    fn build_id_defaults_to_zero() {
        assert_eq!(build_id(env(&[])), 0);
        assert_eq!(build_id(env(&[(BUILD_ID_ENV, "nope")])), 0);
        assert_eq!(build_id(env(&[(BUILD_ID_ENV, "7")])), 7);
    }

    #[test]
    fn handshake_carries_what_the_devserver_needs() {
        assert_eq!(
            handshake_uri("ws://127.0.0.1:8080/_dioxus", 4305873280, 0, 24926),
            "ws://127.0.0.1:8080/_dioxus?aslr_reference=4305873280&build_id=0&pid=24926"
        );
    }

    #[test]
    fn unit_messages() {
        assert_eq!(parse("\"HotPatchStart\"", 1), Ok(Some(Event::PatchStarted)));
        assert_eq!(
            parse("\"FullReloadStart\"", 1),
            Ok(Some(Event::RebuildStarted))
        );
        assert_eq!(
            parse("\"FullReloadFailed\"", 1),
            Ok(Some(Event::RebuildFailed))
        );
        assert_eq!(
            parse("\"FullReloadCommand\"", 1),
            Ok(Some(Event::ReloadRequested))
        );
        assert_eq!(parse("\"Shutdown\"", 1), Ok(Some(Event::Shutdown)));
        assert_eq!(parse("\"SomethingNew\"", 1), Ok(None));
    }

    fn patch_message(pid: u32) -> String {
        format!(
            r#"{{"HotReload":{{"templates":[{{"anything":1}}],"assets":[],"ms_elapsed":3072,
            "jump_table":{{"lib":"/tmp/libapp-patch-1.dylib","map":{{"4096":8192,"12288":16384}},
            "aslr_reference":4305873280,"new_base_address":0,"ifunc_count":0}},
            "for_build_id":0,"for_pid":{pid}}}}}"#
        )
    }

    #[test]
    fn patch_for_this_process() {
        let Ok(Some(Event::Patch(table))) = parse(&patch_message(42), 42) else {
            panic!("expected a patch");
        };
        assert_eq!(table.lib.to_str(), Some("/tmp/libapp-patch-1.dylib"));
        assert_eq!(table.map.get(&4096), Some(&8192));
        assert_eq!(table.map.get(&12288), Some(&16384));
        assert_eq!(table.aslr_reference, 4305873280);
    }

    #[test]
    fn patch_for_another_process_is_ignored() {
        assert_eq!(parse(&patch_message(42), 43), Ok(None));
        let no_pid = patch_message(42).replace(r#""for_pid":42"#, r#""for_pid":null"#);
        assert_eq!(parse(&no_pid, 42), Ok(None));
    }

    #[test]
    fn hot_reload_without_a_jump_table_is_ignored() {
        let templates_only = r#"{"HotReload":{"templates":[],"assets":["a.png"],"ms_elapsed":1,
            "jump_table":null,"for_build_id":null,"for_pid":42}}"#;
        assert_eq!(parse(templates_only, 42), Ok(None));
        assert_eq!(parse(r#"{"HotReload":{}}"#, 42), Ok(None));
    }

    #[test]
    fn broken_messages_are_errors_or_ignored() {
        assert!(parse("not json", 1).is_err());
        let bad_table = r#"{"HotReload":{"jump_table":{"lib":3},"for_pid":1}}"#;
        assert!(parse(bad_table, 1).is_err());
        assert_eq!(parse("42", 1), Ok(None));
        assert_eq!(parse(r#"{"Log":{},"Other":{}}"#, 1), Ok(None));
        assert_eq!(parse(r#"{"Unknown":{}}"#, 1), Ok(None));
    }
}
