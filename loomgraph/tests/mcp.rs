//! `loomgraph mcp`: the protocol, and the tools answering as the commands
//! do.

mod common;

use std::io::{Cursor, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use common::Scratch;
use serde_json::{Value, json};

/// The replies to `requests`, one per line, served from `start`.
fn serve(start: &Path, requests: &[Value]) -> Vec<Value> {
    let input = requests.iter().fold(String::new(), |mut all, r| {
        all.push_str(&r.to_string());
        all.push('\n');
        all
    });
    let mut output = vec![];
    loomgraph::mcp::serve(Cursor::new(input), &mut output, start).unwrap();
    String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn request(id: u64, method: &str, params: Value) -> Value {
    let mut message = json!({ "jsonrpc": "2.0", "id": id, "method": method });
    message["params"] = params;
    message
}

fn call(id: u64, tool: &str, arguments: Value) -> Value {
    let mut params = json!({ "name": tool });
    params["arguments"] = arguments;
    request(id, "tools/call", params)
}

fn repo() -> Scratch {
    let repo = Scratch::new();
    repo.save(
        "src/store.rs",
        "pub fn save() { check(); }\nfn check() {}\nmod a { pub fn twin() {} }\nmod b { pub fn twin() {} }\n",
        1,
    );
    repo
}

#[test]
fn the_handshake_agrees_on_a_version_the_client_speaks() {
    let dir = repo();
    let replies = serve(
        &dir.0,
        &[
            request(
                1,
                "initialize",
                json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } }),
            ),
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            request(2, "initialize", json!({ "protocolVersion": "2099-01-01" })),
            request(3, "ping", json!({})),
        ],
    );
    assert_eq!(
        replies.len(),
        3,
        "a notification gets no reply: {replies:?}"
    );
    assert_eq!(replies[0]["id"], 1);
    assert_eq!(replies[0]["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(replies[0]["result"]["serverInfo"]["name"], "loomgraph");
    assert!(replies[0]["result"]["capabilities"]["tools"].is_object());
    assert!(
        replies[0]["result"]["instructions"]
            .as_str()
            .unwrap()
            .contains("before searching")
    );
    assert_eq!(replies[1]["result"]["protocolVersion"], "2025-11-25");
    assert!(replies[2]["result"].is_object());
}

#[test]
fn a_stateless_client_discovers_the_versions_and_is_told_one_it_lacks() {
    let dir = repo();
    let meta = |v: &str| json!({ "_meta": { "io.modelcontextprotocol/protocolVersion": v } });
    let replies = serve(
        &dir.0,
        &[
            request(1, "server/discover", meta("2026-07-28")),
            request(2, "tools/list", meta("2099-01-01")),
        ],
    );
    let found = &replies[0]["result"];
    assert_eq!(found["resultType"], "complete");
    assert!(
        found["supportedVersions"]
            .as_array()
            .unwrap()
            .contains(&json!("2026-07-28"))
    );
    assert_eq!(
        found["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
        "loomgraph"
    );
    assert_eq!(replies[1]["error"]["code"], -32022);
    assert_eq!(replies[1]["error"]["data"]["requested"], "2099-01-01");
}

#[test]
fn the_tools_are_listed_with_their_arguments() {
    let dir = repo();
    let replies = serve(&dir.0, &[request(1, "tools/list", json!({}))]);
    let tools = replies[0]["result"]["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["query", "explain", "path"]);
    for tool in tools {
        assert_eq!(tool["inputSchema"]["type"], "object");
        assert_eq!(tool["annotations"]["readOnlyHint"], true);
        assert!(
            tool["inputSchema"]["properties"]["project"].is_object(),
            "{tool}"
        );
    }
}

#[test]
fn the_tools_answer_as_the_commands_do_and_build_the_graph_first() {
    let dir = repo();
    let replies = serve(
        &dir.0.join("src"),
        &[
            call(1, "query", json!({ "question": "what does save call" })),
            call(2, "explain", json!({ "name": "save" })),
            call(3, "path", json!({ "from": "save", "to": "check" })),
            call(4, "explain", json!({ "name": "twin" })),
            call(5, "explain", json!({ "name": "nowhere" })),
        ],
    );
    let text = |i: usize| replies[i]["result"]["content"][0]["text"].as_str().unwrap();
    let error = |i: usize| replies[i]["result"]["isError"].as_bool().unwrap();
    assert!(dir.0.join("loomgraph-out/graph.json").is_file());
    for (i, reply) in replies.iter().enumerate().take(3) {
        assert!(!error(i), "{reply}");
        assert!(text(i).contains("check"), "{}", text(i));
    }
    assert!(error(3) && text(3).contains("fits 2 nodes"), "{}", text(3));
    assert!(
        error(4) && text(4).contains("no node is named `nowhere`"),
        "{}",
        text(4)
    );
}

#[test]
fn a_call_names_its_project() {
    let dir = repo();
    let elsewhere = Scratch::new();
    let replies = serve(
        &elsewhere.0,
        &[call(
            1,
            "explain",
            json!({ "name": "check", "project": dir.0.to_str().unwrap() }),
        )],
    );
    assert_eq!(replies[0]["result"]["isError"], false, "{}", replies[0]);
}

#[test]
fn a_call_the_server_cant_take_is_a_protocol_error() {
    let dir = repo();
    let replies = serve(
        &dir.0,
        &[
            call(1, "rewrite", json!({})),
            call(2, "query", json!({})),
            request(3, "resources/list", json!({})),
        ],
    );
    assert_eq!(replies[0]["error"]["code"], -32602);
    assert_eq!(replies[1]["error"]["code"], -32602);
    assert_eq!(replies[2]["error"]["code"], -32601);

    let mut output = vec![];
    loomgraph::mcp::serve(Cursor::new("{not json\n"), &mut output, &dir.0).unwrap();
    let reply: Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(reply["error"]["code"], -32700);
    assert_eq!(reply["id"], Value::Null);
}

#[test]
fn the_command_serves_on_stdin_and_stdout() {
    let dir = repo();
    let mut child = Command::new(env!("CARGO_BIN_EXE_loomgraph"))
        .arg("mcp")
        .current_dir(&dir.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    for message in [
        request(1, "initialize", json!({ "protocolVersion": "2025-11-25" })),
        call(2, "explain", json!({ "name": "save" })),
    ] {
        writeln!(input, "{message}").unwrap();
    }
    drop(input);
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let replies: Vec<Value> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(replies.len(), 2);
    assert_eq!(replies[1]["result"]["isError"], false, "{}", replies[1]);
}
