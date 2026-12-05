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
    assert_eq!(
        names,
        [
            "query",
            "explain",
            "path",
            "sections_to_link",
            "link_sections"
        ]
    );
    for tool in tools {
        assert_eq!(tool["inputSchema"]["type"], "object");
        assert_eq!(
            tool["annotations"]["readOnlyHint"],
            tool["name"] != "link_sections",
            "only keeping links writes: {tool}"
        );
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
fn a_cut_answer_names_no_flag_of_the_command_line() {
    let dir = repo();
    let replies = serve(
        &dir.0,
        &[call(
            1,
            "query",
            json!({ "question": "what does save call", "budget": 1 }),
        )],
    );
    let text = replies[0]["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("cut by the budget"), "{text}");
    assert!(!text.contains("--budget"), "{text}");
}

#[test]
fn a_call_names_a_project_inside_the_start_folder() {
    let start = Scratch::new();
    start.save(
        "app/src/store.rs",
        "pub fn save() { check(); }\nfn check() {}\n",
        1,
    );
    let replies = serve(
        &start.0,
        &[call(
            1,
            "explain",
            json!({ "name": "check", "project": "app" }),
        )],
    );
    assert_eq!(replies[0]["result"]["isError"], false, "{}", replies[0]);
}

// A call builds the graph and writes loomgraph-out/ in the folder it names,
// so it stays inside the folder the server started in.
#[test]
fn a_call_cant_name_a_folder_outside_the_start_folder() {
    let dir = repo();
    let start = Scratch::new();
    let outside = dir.0.to_str().unwrap().to_owned();
    let up = format!("../{}", dir.0.file_name().unwrap().to_str().unwrap());
    let replies = serve(
        &start.0,
        &[
            call(1, "explain", json!({ "name": "check", "project": outside })),
            call(2, "explain", json!({ "name": "check", "project": up })),
            call(
                3,
                "query",
                json!({ "question": "check", "project": "missing" }),
            ),
        ],
    );
    for reply in &replies {
        assert_eq!(reply["error"]["code"], -32602, "{reply}");
    }
    assert!(!dir.0.join("loomgraph-out").exists());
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
fn a_line_that_is_not_utf8_is_a_parse_error_and_the_server_goes_on() {
    let dir = repo();
    let mut input =
        b"{\"jsonrpc\": \"2.0\", \"id\": 1, \"method\": \"ping\", \"x\": \"\xff\"}\n".to_vec();
    input.extend(request(2, "ping", json!({})).to_string().bytes());
    input.push(b'\n');
    let mut output = vec![];
    loomgraph::mcp::serve(Cursor::new(input), &mut output, &dir.0).unwrap();
    let replies: Vec<Value> = String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(replies.len(), 2, "{replies:?}");
    assert_eq!(replies[0]["error"]["code"], -32700);
    assert_eq!(replies[0]["id"], Value::Null);
    assert_eq!(replies[1]["id"], 2);
    assert!(replies[1]["result"].is_object(), "{}", replies[1]);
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

/// An agent with no Claude Code links the documents itself: it reads the
/// waiting sections, answers by their ids, and the answer is checked as
/// `link-docs` checks the model's.
#[test]
fn an_agent_links_the_sections_it_is_given() {
    let dir = repo();
    dir.save(
        "docs/plan.md",
        "# Plan\n\n## Saving\n\nThe store saves.\n",
        1,
    );
    let replies = serve(&dir.0, &[call(1, "sections_to_link", json!({}))]);
    let question = replies[0]["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        question.contains("<files>\ndocs/plan.md\nsrc/store.rs\n</files>"),
        "{question}"
    );
    assert!(question.contains("2 sections wait in all"), "{question}");
    let ids: Vec<&str> = question
        .split("<section id=\"")
        .skip(1)
        .map(|s| &s[..s.find('"').unwrap()])
        .collect();
    assert_eq!(ids.len(), 2);

    let replies = serve(
        &dir.0,
        &[
            call(
                2,
                "link_sections",
                json!({ "sections": [
                    { "id": ids[1], "files": ["src/store.rs"], "names": ["save"] },
                    { "id": ids[0], "files": ["src/gone.rs"], "names": [] },
                    { "id": "not a section", "files": [], "names": [] },
                ] }),
            ),
            call(3, "explain", json!({ "name": "docs/plan.md#saving" })),
            call(4, "sections_to_link", json!({})),
        ],
    );
    let text = |n: usize| replies[n]["result"]["content"][0]["text"].as_str().unwrap();
    assert_eq!(
        text(0),
        "Kept: 1 sections linked, 0 about nothing. Dropped, to answer again: 1. 1 sections still wait."
    );
    assert_eq!(replies[0]["result"]["isError"], false);
    assert!(text(1).contains("About, by a model (2)"), "{}", text(1));
    assert!(text(2).contains("1 sections wait in all"), "{}", text(2));
    assert!(text(2).contains(ids[0]), "the dropped one is asked again");
}

/// An answer that keeps nothing while sections wait is an error the agent
/// reads, with how many wait and, when no id fits, that the ids are wrong.
#[test]
fn an_answer_that_keeps_nothing_says_what_still_waits() {
    let dir = repo();
    dir.save(
        "docs/plan.md",
        "# Plan\n\n## Saving\n\nThe store saves.\n",
        1,
    );
    let replies = serve(
        &dir.0,
        &[
            call(
                1,
                "link_sections",
                json!({ "sections": [{ "id": "not a section", "files": [], "names": [] }] }),
            ),
            call(2, "link_sections", json!({})),
        ],
    );
    let text = |n: usize| replies[n]["result"]["content"][0]["text"].as_str().unwrap();
    for (n, reply) in replies.iter().enumerate() {
        assert_eq!(reply["result"]["isError"], true, "{reply}");
        assert!(text(n).contains("2 sections still wait"), "{}", text(n));
    }
    assert!(
        text(0).contains("None of the ids in the answer belongs to a waiting section"),
        "{}",
        text(0)
    );
    assert!(!text(1).contains("no id"), "{}", text(1));
}

/// The server's stderr is not the agent's: the answer of the call that
/// built the graph says how many files the build left unread, once.
#[test]
fn the_call_that_built_the_graph_says_how_many_files_were_not_read() {
    let dir = repo();
    dir.save("src/big.rs", &"// filler\n".repeat(120_000), 1);
    let replies = serve(
        &dir.0,
        &[
            call(1, "explain", json!({ "name": "nowhere" })),
            call(2, "explain", json!({ "name": "nowhere" })),
        ],
    );
    let text = |n: usize| replies[n]["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        text(0).contains("left 1 file unread")
            && text(0).contains("loomgraph-out/unread lists them"),
        "{}",
        text(0)
    );
    assert!(!text(1).contains("unread"), "{}", text(1));

    let clean = repo();
    let replies = serve(&clean.0, &[call(1, "explain", json!({ "name": "save" }))]);
    let told = replies[0]["result"]["content"][0]["text"].as_str().unwrap();
    assert!(!told.contains("unread"), "{told}");
}

/// Answers that can't be read are said at once, before the agent reads
/// and answers sections whose answers could never be kept.
#[test]
fn sections_to_link_fails_when_the_answers_cant_be_read() {
    let dir = repo();
    dir.save(
        "docs/plan.md",
        "# Plan\n\n## Saving\n\nThe store saves.\n",
        1,
    );
    dir.save(
        "loomgraph-out/about.json",
        "{\"prompt\": 1, \"answers\": {",
        1,
    );
    let replies = serve(&dir.0, &[call(1, "sections_to_link", json!({}))]);
    let text = replies[0]["result"]["content"][0]["text"].as_str().unwrap();
    assert_eq!(replies[0]["result"]["isError"], true, "{text}");
    assert!(
        text.contains("about.json") && !text.contains("<section"),
        "{text}"
    );
}
