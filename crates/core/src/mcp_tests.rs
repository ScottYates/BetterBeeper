use super::*;
use crate::testing::FakeBeeper;

async fn fake() -> FakeBeeper {
    let fake = FakeBeeper::start().await;
    fake.seed_mcp_tool(json!({
        "name": "search_messages", "title": "Search messages", "description": "Find messages",
        "inputSchema": {"type": "object", "properties": {"query": {"type": "string"}}}
    }));
    fake.seed_mcp_tool(json!({"name": "list_chats"}));
    fake
}

fn mcp_for(fake: &FakeBeeper, token: Option<&str>) -> Mcp {
    let (url, token) = (fake.mcp_url(), token.map(str::to_owned));
    Mcp::new(move || Some(url.clone()), move || token.clone())
}

#[tokio::test]
async fn connecting_lists_the_tools_the_server_publishes() {
    let fake = fake().await;
    let mcp = mcp_for(&fake, Some("test-token"));
    assert_eq!(mcp.status(), (McpStatus::Idle, String::new()));
    let tools = mcp.connect().await.unwrap();
    assert_eq!(tools.len(), 2);
    assert_eq!(
        (
            tools[0].name.as_str(),
            tools[0].title.as_str(),
            tools[0].description.as_str()
        ),
        ("search_messages", "Search messages", "Find messages")
    );
    assert_eq!(
        tools[0].input_schema["properties"]["query"]["type"],
        "string"
    );
    // A tool that says little is filled in.
    assert_eq!(
        (tools[1].title.as_str(), tools[1].description.as_str()),
        ("list_chats", "")
    );
    assert_eq!(
        tools[1].input_schema,
        json!({"type": "object", "properties": {}})
    );
    assert_eq!(
        mcp.status(),
        (McpStatus::Connected, "2 tools available".into())
    );
    assert_eq!(mcp.tools(), tools);
}

#[tokio::test]
async fn the_handshake_is_initialize_then_initialized_then_the_list_with_the_session_repeated() {
    let fake = fake().await;
    let mcp = mcp_for(&fake, Some("test-token"));
    mcp.connect().await.unwrap();
    let requests = fake.requests_to("/v0/mcp");
    let methods: Vec<&str> = requests
        .iter()
        .map(|r| r.body["method"].as_str().unwrap())
        .collect();
    assert_eq!(
        methods,
        ["initialize", "notifications/initialized", "tools/list"]
    );
    assert_eq!(requests[0].body["jsonrpc"], "2.0");
    assert_eq!(
        requests[0].body["params"]["clientInfo"]["name"],
        "better-beeper"
    );
    assert!(
        requests[1].body.get("id").is_none(),
        "a notification carries no id"
    );
    assert_eq!(
        requests[0].authorization.as_deref(),
        Some("Bearer test-token")
    );

    // Connecting again does not shake hands again.
    mcp.connect().await.unwrap();
    assert_eq!(fake.requests_to("/v0/mcp").len(), 3);
}

#[tokio::test]
async fn an_answer_sent_as_an_event_stream_is_read() {
    let fake = fake().await;
    fake.mcp_answers_as_sse(true);
    let mcp = mcp_for(&fake, Some("test-token"));
    assert_eq!(mcp.connect().await.unwrap().len(), 2);
}

#[test]
fn the_message_for_a_request_is_found_among_other_events() {
    let stream = "event: message\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}\n\n\
                  : a comment\nevent: message\ndata: {\"jsonrpc\":\"2.0\",\ndata: \"id\":7,\"result\":{\"ok\":true}}\n\n";
    assert_eq!(message_for(stream, true, 7).unwrap()["result"]["ok"], true);
    assert_eq!(message_for(stream, true, 8), None);
    assert_eq!(
        message_for("{\"id\":1,\"result\":3}", false, 1).unwrap()["result"],
        3
    );
    assert_eq!(message_for("not json", false, 1), None);
}

/// A session that is open with no tools listed asks for them again. If
/// that fails, the failure is the answer: an empty list would say that
/// Beeper has no tools.
#[tokio::test]
async fn a_failed_listing_on_an_open_session_is_an_error_and_not_an_empty_list() {
    let fake = FakeBeeper::start().await;
    let mcp = mcp_for(&fake, Some("test-token"));
    assert!(mcp.connect().await.unwrap().is_empty());
    fake.mcp_rejects_the_token(true);
    let err = mcp.connect().await.unwrap_err();
    assert_eq!(err.code(), "http_401");
    // A server that has no tools is still no error.
    fake.mcp_rejects_the_token(false);
    assert!(mcp.connect().await.unwrap().is_empty());
}

#[tokio::test]
async fn a_rejected_token_is_an_error_status_and_not_a_panic() {
    let fake = fake().await;
    fake.mcp_rejects_the_token(true);
    let mcp = mcp_for(&fake, Some("test-token"));
    let err = mcp.connect().await.unwrap_err();
    assert_eq!(err.code(), "http_401");
    let (status, detail) = mcp.status();
    assert_eq!(status, McpStatus::Error);
    assert_eq!(detail, "Beeper's MCP server answered 401.");
    assert!(mcp.tools().is_empty());

    // It can be tried again once the token is accepted.
    fake.mcp_rejects_the_token(false);
    assert_eq!(mcp.connect().await.unwrap().len(), 2);
}

#[tokio::test]
async fn with_no_token_nothing_is_sent() {
    let fake = fake().await;
    let mcp = mcp_for(&fake, None);
    assert_eq!(
        mcp.connect().await.unwrap_err().to_string(),
        "Not connected to Beeper."
    );
    assert_eq!(
        mcp.status(),
        (
            McpStatus::Unauthenticated,
            "Connect to Beeper to reach its MCP server.".into()
        )
    );
    assert!(fake.requests_to("/v0/mcp").is_empty());
    assert!(mcp.refresh_tools().await.unwrap().is_empty());
}

#[tokio::test]
async fn a_tool_can_be_called_and_connects_first_if_need_be() {
    let fake = fake().await;
    let mcp = mcp_for(&fake, Some("test-token"));
    let result = mcp.call_tool("list_chats", Value::Null).await.unwrap();
    assert_eq!(
        result,
        ToolResult {
            is_error: false,
            text: "called list_chats".into()
        }
    );
    let call = fake.requests_to("/v0/mcp").pop().unwrap();
    assert_eq!(call.body["method"], "tools/call");
    assert_eq!(
        call.body["params"],
        json!({"name": "list_chats", "arguments": {}})
    );

    let unknown = mcp.call_tool("nope", json!({"a": 1})).await.unwrap();
    assert_eq!(
        unknown,
        ToolResult {
            is_error: true,
            text: "Unknown tool: nope".into()
        }
    );
}

#[tokio::test]
async fn disconnecting_forgets_the_session_and_the_tools() {
    let fake = fake().await;
    let mcp = mcp_for(&fake, Some("test-token"));
    mcp.connect().await.unwrap();
    let mut watching = mcp.watch_status();
    mcp.disconnect();
    assert!(watching.has_changed().unwrap());
    assert_eq!(watching.borrow_and_update().0, McpStatus::Idle);
    assert!(mcp.tools().is_empty());
    mcp.connect().await.unwrap();
    assert_eq!(
        fake.requests_to("/v0/mcp").len(),
        6,
        "a new session shakes hands again"
    );
}

#[test]
fn a_tool_result_becomes_one_block_of_text() {
    assert_eq!(
        normalize_tool_result(
            &json!({"content": [{"type": "text", "text": "one"}, {"type": "text", "text": "two"}]})
        ),
        ToolResult {
            is_error: false,
            text: "one\n\ntwo".into()
        }
    );
    let structured = normalize_tool_result(
        &json!({"structuredContent": {"n": 1}, "content": [{"type": "text", "text": "n is 1"}]}),
    );
    assert_eq!(structured.text, "{\n  \"n\": 1\n}\n\nn is 1");
    let mixed = normalize_tool_result(&json!({"isError": true, "content": [
        {"type": "image", "data": "..."},
        {"type": "resource", "resource": {"uri": "file:///a", "text": "body"}},
        {"type": "audio"}
    ]}));
    assert_eq!(
        mixed,
        ToolResult {
            is_error: true,
            text: "[image omitted]\n\n[resource] file:///a\nbody".into()
        }
    );
    assert_eq!(
        normalize_tool_result(&json!({"content": []})).text,
        "{\n  \"content\": []\n}"
    );
    assert_eq!(
        normalize_tool_result(&Value::Null),
        ToolResult {
            is_error: false,
            text: "{}".into()
        }
    );
}
