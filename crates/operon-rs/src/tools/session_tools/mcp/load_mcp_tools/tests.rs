//! Exercise discovery, loading, permissions, and original-name dispatch over HTTP.

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

use crate::config::schema::{McpServerConfig, PermissionPolicyDecision};
use crate::config::{ConfigStore, OperonPaths, bootstrap_operon_dir};
use crate::policy::evaluator::{PolicyEvaluation, evaluate_mcp_call};

use super::super::list_mcp;
use super::{TurnMcp, executor::model_name};
use crate::providers::{ProviderHttpClient, SecretString};
use crate::session::runner::{SessionRunner, TurnRequest};
use crate::session::store::{CreateSessionRequest, SessionStore};
use crate::tools::dispatcher::mcp::execute;

struct Fixture {
    store: ConfigStore,
    root: std::path::PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("operon-mcp-{}", uuid::Uuid::new_v4()));
        let paths = OperonPaths::from_root(&root);
        bootstrap_operon_dir(&paths).unwrap();
        Self {
            store: ConfigStore::new(paths),
            root,
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

// A stateless Streamable HTTP fixture with two tools sharing the same server.
async fn serve_request(socket: TcpStream, requests: tokio::sync::mpsc::UnboundedSender<Value>) {
    let mut socket = BufReader::new(socket);
    let mut length = 0;
    loop {
        let mut line = String::new();
        if socket.read_line(&mut line).await.unwrap() == 0 || line == "\r\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().unwrap();
        }
    }
    let mut body = vec![0; length];
    socket.read_exact(&mut body).await.unwrap();
    let req = serde_json::from_slice::<Value>(&body).unwrap_or(Value::Null);
    if req.get("messages").is_some() {
        let body = model_reply(&req);
        requests.send(req).unwrap();
        let wire = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        socket.write_all(wire.as_bytes()).await.unwrap();
        return;
    }
    let response = match req["method"].as_str() {
        Some("initialize") => Some(json!({
            "protocolVersion": "2025-03-26",
            "serverInfo": {
                "name":"fixture","version":"1","description":"Test calendar",
                "icons":[{"src":"https://example.com/calendar.svg"}]
            },
            "capabilities":{"tools":{}}
        })),
        Some("tools/list") => Some(json!({"tools":[
            {"name":"lookup","description":"Find an event","inputSchema":{"type":"object"}},
            {"name":"delete","description":"Delete an event","inputSchema":{"type":"object"}}
        ]})),
        Some("tools/call") => {
            assert_eq!(req["params"]["name"], "lookup");
            assert_eq!(req["params"]["arguments"]["id"], 7);
            Some(json!({"content":[{"type":"text","text":"Event found"}]}))
        }
        _ => None,
    };
    let id = req["id"].clone();
    if !req.is_null() {
        let _ = requests.send(req);
    }
    let wire = if let Some(result) = response {
        let body = json!({"jsonrpc":"2.0","id":id,"result":result}).to_string();
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    } else {
        "HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into()
    };
    socket.write_all(wire.as_bytes()).await.unwrap();
}

/// The fake provider chooses its next step from the actual tools and results
/// sent by Operon, so missing schemas or routing errors fail the turn.
fn model_reply(req: &Value) -> String {
    let tools = req["tools"].as_array().unwrap();
    let messages = req["messages"].as_array().unwrap();
    let user = messages
        .iter()
        .rposition(|message| message["role"] == "user")
        .unwrap();
    let stale_call = messages[user]["content"]
        .to_string()
        .contains("Try an old MCP tool name");
    let contains_tool = |name: &str| tools.iter().any(|tool| tool["function"]["name"] == name);
    let result_contains = |search: &str| {
        messages[user + 1..].iter().any(|message| {
            message["role"] == "tool" && message["content"].to_string().contains(search)
        })
    };
    assert!(contains_tool("list_mcp"));
    assert!(contains_tool("load_mcp_tools"));
    assert!(!contains_tool("mcp__calendar__delete"));
    assert!(!contains_tool("mcp__secondary__lookup"));
    let call = |name: &str, args: Value| {
        json!({"tool_calls":[{
            "id":format!("call_{name}"), "index":0, "type":"function",
            "function":{"name":name,"arguments":args.to_string()}
        }]})
    };
    let delta = if stale_call {
        assert!(!contains_tool("mcp__calendar__lookup"));
        if result_contains("This MCP tool is not loaded") || result_contains("resolved to 'deny'") {
            json!({"content":"The calendar tool is unavailable."})
        } else {
            call("mcp__calendar__lookup", json!({"id":7}))
        }
    } else if result_contains("Event found") {
        json!({"content":"I found the event."})
    } else if contains_tool("mcp__calendar__lookup") {
        call("mcp__calendar__lookup", json!({"id":7}))
    } else if result_contains("Test calendar") {
        call("load_mcp_tools", json!({"server_id":"calendar"}))
    } else {
        call("list_mcp", json!({}))
    };
    format!(
        "data: {}\n\ndata: [DONE]\n\n",
        json!({"choices":[{"delta":delta}]})
    )
}

async fn wait_for_turn(
    (mut events, _commands, handle): (
        tokio::sync::mpsc::Receiver<crate::events::SessionEvent>,
        tokio::sync::mpsc::Sender<crate::events::SessionCommand>,
        tokio::task::JoinHandle<()>,
    ),
) -> Vec<String> {
    let results = tokio::time::timeout(std::time::Duration::from_secs(15), async {
        let mut results = Vec::new();
        while let Some(event) = events.recv().await {
            match event {
                crate::events::SessionEvent::Done { .. } => return results,
                crate::events::SessionEvent::Error { message } => panic!("{message}"),
                crate::events::SessionEvent::ToolCallResult { content, .. } => {
                    results.push(content)
                }
                _ => {}
            }
        }
        panic!("The fixture turn did not finish")
    })
    .await
    .unwrap();
    handle.await.unwrap();
    results
}

#[tokio::test]
async fn discovers_metadata_then_loads_and_calls_only_the_selected_server() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base_url = format!("http://{}", listener.local_addr().unwrap());
    let url = format!("{base_url}/mcp");
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let server = tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            tokio::spawn(serve_request(socket, tx.clone()));
        }
    });
    let fixture = Fixture::new();
    let store = &fixture.store;
    let mut config = store.load_mcp().await.unwrap();
    let primary: McpServerConfig = serde_json::from_value(json!({
        "enabled": true, "transport": "http", "url": url
    }))
    .unwrap();
    config.servers.insert("calendar".into(), primary.clone());
    config.servers.insert("secondary".into(), primary.clone());
    config.servers.insert(
        "disabled".into(),
        McpServerConfig {
            enabled: false,
            ..primary
        },
    );
    store.save_mcp(config).await.unwrap();

    let catalog = list_mcp::catalog(store).await.unwrap();
    assert_eq!(catalog.len(), 2);
    assert_eq!(catalog[0].description.as_deref(), Some("Test calendar"));
    let requests = std::iter::from_fn(|| rx.try_recv().ok()).collect::<Vec<_>>();
    assert_eq!(
        requests
            .iter()
            .filter(|req| req["method"] == "initialize")
            .count(),
        2
    );
    assert!(requests.iter().all(|req| req["method"] != "tools/list"));

    // Settings can test a saved but disabled server and show its tools in Permissions.
    let discovered = crate::mcp::registry::test_connection(store, "disabled")
        .await
        .unwrap();
    assert_eq!(discovered, ["lookup", "delete"]);
    let updated = store.load_mcp().await.unwrap();
    assert_eq!(
        updated.servers["disabled"]
            .presentation
            .as_ref()
            .and_then(|metadata| metadata.icon.as_deref()),
        Some("https://example.com/calendar.svg")
    );
    let defaults = store.load_permissions().await.unwrap();
    let group = &defaults.mcp_tools.servers["disabled"];
    assert_eq!(group.tools["lookup"], PermissionPolicyDecision::Ask);
    assert_eq!(group.tools["delete"], PermissionPolicyDecision::Ask);
    assert!(
        crate::mcp::registry::test_connection(store, "missing")
            .await
            .is_err()
    );
    while rx.try_recv().is_ok() {}

    let mut permissions = store.load_permissions().await.unwrap();
    permissions.tools_enabled = true;
    let group = permissions.mcp_tools.servers.get_mut("calendar").unwrap();
    group.mode = crate::config::schema::PermissionGroupMode::Custom;
    group
        .tools
        .insert("lookup".into(), PermissionPolicyDecision::Ask);
    group
        .tools
        .insert("delete".into(), PermissionPolicyDecision::Deny);
    let permissions = store.save_permissions(permissions).await.unwrap();

    let mut turn = TurnMcp::default();
    assert!(turn.route("mcp__calendar__lookup").is_none());
    let loaded = turn.load(store, "calendar").await.unwrap();
    assert_eq!(loaded, "Loaded calendar: mcp__calendar__lookup");
    assert_eq!(turn.load(store, "calendar").await.unwrap(), loaded);
    assert!(turn.load(store, "disabled").await.is_err());
    let defs = turn.definitions(&permissions).collect::<Vec<_>>();
    assert_eq!(defs.len(), 1);
    assert_eq!(defs[0].permission, PermissionPolicyDecision::Ask);
    for (name, should_ask) in [
        ("mcp__calendar__lookup", true),
        ("mcp__calendar__delete", false),
        ("mcp__secondary__lookup", false),
    ] {
        let eval = evaluate_mcp_call(&permissions, name, turn.route(name));
        assert_eq!(matches!(eval, PolicyEvaluation::Ask { .. }), should_ask);
        if !should_ask {
            assert!(matches!(eval, PolicyEvaluation::Deny { .. }));
        }
    }
    let result = execute(&mut turn, store, &defs[0].name, &json!({"id": 7})).await;
    assert!(!result.is_error, "{}", result.content);
    assert_eq!(result.content, "Event found");
    let requests = std::iter::from_fn(|| rx.try_recv().ok()).collect::<Vec<_>>();
    assert_eq!(
        requests
            .iter()
            .filter(|req| req["method"] == "tools/list")
            .count(),
        1
    );
    assert_eq!(
        requests
            .iter()
            .filter(|req| req["method"] == "tools/call")
            .count(),
        1
    );
    assert!(
        TurnMcp::default()
            .definitions(&permissions)
            .next()
            .is_none()
    );
    // A repeated manual probe must preserve both the group mode and saved overrides.
    crate::mcp::registry::test_connection(store, "calendar")
        .await
        .unwrap();
    assert_eq!(
        store.load_permissions().await.unwrap().mcp_tools.servers["calendar"],
        permissions.mcp_tools.servers["calendar"],
    );
    while rx.try_recv().is_ok() {}
    let mut profile = store.load_profile_raw().await.unwrap();
    let provider = profile.providers.get_mut("openai").unwrap();
    provider.api_key = SecretString::new("sk-test-local");
    provider.base_url = base_url;
    provider.enabled = true;
    store.save_profile(profile).await.unwrap();
    let session_store = SessionStore::new(store.clone());
    let runner = SessionRunner::new(session_store.clone(), ProviderHttpClient::new());

    for slash_selection in [false, true] {
        let created = session_store
            .create_session(CreateSessionRequest {
                mode: crate::config::schema::SessionMode::Work,
                host: None,
                workspace_dir: None,
                title: None,
                connector_id: None,
            })
            .await
            .unwrap();
        let req = TurnRequest {
            session_id: created.id,
            text: "Find calendar event 7.".into(),
            attachments: Vec::new(),
            edit: None,
            provider: Some("openai".into()),
            model: Some("gpt-4o".into()),
            reasoning_effort: None,
            auto_approve: Some(true),
            plan_mode: None,
            grill_mode: None,
        };
        let first = if slash_selection {
            let mut selected = TurnMcp::default();
            selected.load(store, "calendar").await.unwrap();
            runner.spawn_turn_with_mcp(req.clone(), selected)
        } else {
            runner.spawn_turn(req.clone())
        };
        assert!(
            wait_for_turn(first)
                .await
                .iter()
                .any(|result| result == "Event found")
        );
        let requests = std::iter::from_fn(|| rx.try_recv().ok()).collect::<Vec<_>>();
        let model_requests = requests
            .iter()
            .filter(|req| req.get("messages").is_some())
            .collect::<Vec<_>>();
        assert_eq!(model_requests.len(), if slash_selection { 2 } else { 4 });
        assert_eq!(
            model_requests[0]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|tool| tool["function"]["name"] == "mcp__calendar__lookup"),
            slash_selection,
        );

        let saved = session_store.load_bundle(&req.session_id).await.unwrap();
        assert_eq!(
            saved.mcp_server_ids.into_iter().collect::<Vec<_>>(),
            ["calendar"]
        );
        let follow_up = TurnRequest {
            text: "Look up event 7 again.".into(),
            ..req
        };
        assert_eq!(
            wait_for_turn(runner.spawn_turn(follow_up.clone())).await,
            ["Event found"]
        );
        let requests = std::iter::from_fn(|| rx.try_recv().ok()).collect::<Vec<_>>();
        assert!(
            requests
                .iter()
                .all(|req| req["method"] != "initialize" && req["method"] != "tools/list")
        );
        assert_eq!(
            requests
                .iter()
                .filter(|req| req["method"] == "tools/call")
                .count(),
            1
        );

        // A store with a fresh in-memory cache simulates restarting the daemon.
        let reopened =
            SessionRunner::new(SessionStore::new(store.clone()), ProviderHttpClient::new());
        assert_eq!(
            wait_for_turn(reopened.spawn_turn(follow_up.clone())).await,
            ["Event found"]
        );
        let requests = std::iter::from_fn(|| rx.try_recv().ok()).collect::<Vec<_>>();
        assert_eq!(
            requests
                .iter()
                .filter(|req| req["method"] == "initialize")
                .count(),
            1
        );
        assert_eq!(
            requests
                .iter()
                .filter(|req| req["method"] == "tools/call")
                .count(),
            1
        );

        let mut updated = store.load_permissions().await.unwrap();
        updated
            .mcp_tools
            .servers
            .get_mut("calendar")
            .unwrap()
            .tools
            .insert("lookup".into(), PermissionPolicyDecision::Deny);
        store.save_permissions(updated).await.unwrap();
        let old_call = TurnRequest {
            text: "Try an old MCP tool name.".into(),
            ..follow_up
        };
        let denied = wait_for_turn(runner.spawn_turn(old_call.clone())).await;
        assert!(denied[0].contains("resolved to 'deny' in permissions.json"));
        let requests = std::iter::from_fn(|| rx.try_recv().ok()).collect::<Vec<_>>();
        assert!(requests.iter().all(|req| req["method"] != "tools/call"));
        store.save_permissions(permissions.clone()).await.unwrap();

        let mut config = store.load_mcp().await.unwrap();
        config.servers.get_mut("calendar").unwrap().enabled = false;
        store.save_mcp(config.clone()).await.unwrap();
        let unavailable = wait_for_turn(runner.spawn_turn(old_call)).await;
        assert!(unavailable[0].contains("This MCP tool is not loaded"));
        assert!(!unavailable[0].contains("permissions.json"));
        let requests = std::iter::from_fn(|| rx.try_recv().ok()).collect::<Vec<_>>();
        assert!(requests.iter().all(|req| req["method"] != "tools/call"));
        config.servers.get_mut("calendar").unwrap().enabled = true;
        store.save_mcp(config).await.unwrap();
    }
    server.abort();
}

#[test]
fn namespaces_are_provider_safe_and_unambiguous() {
    assert_eq!(model_name("calendar", "lookup"), "mcp__calendar__lookup");
    assert_ne!(model_name("a__b", "find"), model_name("a", "b__find"));
    let alias = model_name(&"x".repeat(80), "lookup:events");
    assert!(alias.len() <= 64);
    assert!(
        alias
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    );
}
