mod support;

use serde_json::{Value, json};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use support::TempRepo;
use support::mcp_client::Client;

#[test]
fn the_server_does_not_speak_mcp_or_a_failing_tool_kills_it() {
    let repo = TempRepo::new();
    repo.write(
        "libs/orders/project.json",
        r#"{"name": "orders", "tags": ["scope:orders"]}"#,
    )
    .write(
        "libs/orders/src/orders.service.ts",
        "@Injectable()\nexport class OrdersService {\n  load() {}\n}\n",
    )
    .write(".gitignore", ".env\n")
    .write(".env", "SECRET=1\n")
    .commit();
    let mut client = Client::start(&repo);
    let init = client.request(
        1,
        "initialize",
        json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "test", "version": "0"}
        }),
    );
    assert_eq!(init["result"]["serverInfo"]["name"], "codeglance");
    assert_eq!(
        init["result"]["serverInfo"]["version"],
        env!("CARGO_PKG_VERSION")
    );
    client.send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));

    let list = client.request(2, "tools/list", json!({}));
    let mut names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "board",
            "claim",
            "dead_code",
            "find_symbol",
            "find_uses",
            "list_projects",
            "map_file",
            "map_project",
            "note",
            "read_symbol",
            "release",
            "review_diff"
        ]
    );
    let schema = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "map_file")
        .unwrap()["inputSchema"]
        .clone();
    assert_eq!(schema["required"], json!(["path"]));

    assert_eq!(
        client.call(3, "list_projects", json!({})),
        (false, "orders  libs/orders  [scope:orders]".into())
    );
    assert_eq!(
        client.call(4, "map_project", json!({"target": "orders"})),
        (
            false,
            "project orders  libs/orders  2 files\n\
             project.json  1\n\
             src/orders.service.ts  4  @Injectable class OrdersService L1-4  (declared at L2)"
                .into()
        )
    );
    assert_eq!(
        client.call(
            5,
            "map_file",
            json!({"path": "libs/orders/src/orders.service.ts"})
        ),
        (
            false,
            "export @Injectable class OrdersService L1-4  (declared at L2)  0 fields, 1 method\n  method load L3-3\n4 lines".into()
        )
    );
    assert_eq!(
        client.call(
            6,
            "find_symbol",
            json!({"name": "load", "target": "orders"})
        ),
        (
            false,
            "libs/orders/src/orders.service.ts:3  method  load  (in OrdersService)".into()
        )
    );
    assert_eq!(
        client.call(
            10,
            "read_symbol",
            json!({"name": "OrdersService.load", "target": "orders"})
        ),
        (
            false,
            "libs/orders/src/orders.service.ts:3-3  method  load  (in OrdersService)\n3\t  load() {}".into()
        )
    );
    let (failed, text) = client.call(7, "map_file", json!({"path": "../../etc/passwd"}));
    assert!(failed && text.contains("outside"), "{text}");
    let (failed, _) = client.call(8, "map_file", json!({"path": ".env"}));
    assert!(failed);
    assert!(
        !client.call(9, "list_projects", json!({})).0,
        "still serving"
    );
    client.finish();
}

#[test]
fn without_a_model_search_code_is_not_listed() {
    let repo = TempRepo::new();
    repo.write("a.ts", "export function a() {}\n").commit();
    let mut client = Client::start(&repo);
    let instructions = client.initialize();
    assert!(!instructions.contains("search_code"));
    assert!(!instructions.contains("Grep"), "{instructions}");
    assert!(instructions.contains("grep in Bash"), "{instructions}");
    assert!(!client.tool_names(2).contains(&"search_code".to_owned()));
    let reply = client.request(
        3,
        "tools/call",
        json!({"name": "search_code", "arguments": {"query": "a"}}),
    );
    assert!(reply["error"].is_object(), "not served either: {reply}");
    client.finish();
}

/// A deferred tool waits behind tool search, a step agents skip: the
/// tools called before a Read or a grep are listed up front. The board's,
/// list_projects, review_diff and dead_code, called once a task or less,
/// wait, and the instructions name them so a search finds them.
#[test]
fn only_the_navigation_tools_are_listed_as_always_loaded() {
    let repo = TempRepo::new();
    repo.write("a.ts", "export function a() {}\n").commit();
    let mut client = Client::start(&repo);
    let instructions = client.initialize();
    assert_eq!(
        client.always_loaded(2),
        ["find_symbol", "map_file", "map_project", "read_symbol"]
    );
    let mut deferred = client.tool_names(3);
    deferred.retain(|tool| !client.always_loaded(4).contains(tool));
    deferred.sort();
    assert_eq!(
        deferred,
        [
            "board",
            "claim",
            "dead_code",
            "find_uses",
            "list_projects",
            "note",
            "release",
            "review_diff"
        ]
    );
    for tool in ["board", "claim", "list_projects", "note", "release"] {
        assert!(instructions.contains(tool), "{tool}: {instructions}");
    }
    client.finish();
}

/// Every tool says how it acts, so a client can let the readers run
/// without asking: they change nothing, the board's tools only write
/// to the board, and none of them goes beyond this machine.
#[test]
fn every_tool_declares_how_it_acts() {
    let repo = TempRepo::new();
    repo.write("a.ts", "export function a() {}\n").commit();
    let mut client = Client::start(&repo);
    client.initialize();
    let list = client.request(2, "tools/list", json!({}));
    let mut acts: Vec<(String, Value)> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| {
            (
                tool["name"].as_str().unwrap().to_owned(),
                tool["annotations"].clone(),
            )
        })
        .collect();
    acts.sort_by(|a, b| a.0.cmp(&b.0));
    let reads = json!({"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false});
    let writes = |idempotent: bool| json!({"readOnlyHint": false, "destructiveHint": false, "idempotentHint": idempotent, "openWorldHint": false});
    let expected: Vec<(String, Value)> = [
        ("board", writes(false)),
        ("claim", writes(false)),
        ("dead_code", reads.clone()),
        ("find_symbol", reads.clone()),
        ("find_uses", reads.clone()),
        ("list_projects", reads.clone()),
        ("map_file", reads.clone()),
        ("map_project", reads.clone()),
        ("note", writes(false)),
        ("read_symbol", reads.clone()),
        ("release", writes(true)),
        ("review_diff", reads.clone()),
    ]
    .into_iter()
    .map(|(name, act)| (name.to_owned(), act))
    .collect();
    assert_eq!(acts, expected);
    client.finish();
}

/// review_diff answers what `review --diff` prints, refuses a ref git
/// would read as an option, and a folder of repositories.
#[test]
fn review_diff_answers_a_change_as_the_command_does() {
    let repo = TempRepo::new();
    repo.write("a.ts", "export function a() {}\n")
        .write("b.ts", "a();\n")
        .commit();
    repo.write("a.ts", "export function a() { return 1; }\n");
    let command = Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .args(["review", "--diff", "HEAD"])
        .current_dir(repo.root())
        .output()
        .unwrap();
    let printed = String::from_utf8_lossy(&command.stdout);
    let mut client = Client::start(&repo);
    client.initialize();
    let (failed, text) = client.call(2, "review_diff", json!({"ref": "HEAD"}));
    assert!(!failed, "{text}");
    assert!(text.starts_with("a.ts\n  1-1  function  a\n"), "{text}");
    assert_eq!(text, printed.trim_end());
    for (id, bad) in (3..).zip(["--output=x", "", "no-such-ref"]) {
        let (failed, said) = client.call(id, "review_diff", json!({"ref": bad}));
        assert!(failed, "{bad}: {said}");
        assert!(said.contains("is not a"), "{bad}: {said}");
    }
    assert!(!repo.root().join("x").exists(), "no option reached git");
    client.finish();

    let folder = tempfile::tempdir().unwrap();
    std::fs::rename(repo.root(), folder.path().join("a")).unwrap();
    let mut client = Client::outside(folder.path());
    client.initialize();
    assert!(client.tool_names(2).contains(&"review_diff".to_owned()));
    assert_eq!(
        client.call(3, "review_diff", json!({"ref": "HEAD"})),
        (
            true,
            "this reads the changes of one repository: run it inside the repository; here: a"
                .into()
        )
    );
    client.finish();
}

/// The model is loaded on the first search, so a broken one is listed and
/// answers with a tool error, and the server goes on serving.
#[cfg(target_os = "macos")]
#[test]
fn with_a_model_search_code_is_listed_and_a_broken_model_is_a_tool_error() {
    let repo = TempRepo::new();
    repo.write("a.ts", "export function a() {}\n").commit();
    let model = tempfile::tempdir().unwrap();
    let package = model.path().join("broken.mlpackage");
    std::fs::create_dir(&package).unwrap();
    std::fs::write(model.path().join("tokenizer.json"), "not a tokenizer").unwrap();
    let mut client = Client::with_model(&repo, &package);
    let instructions = client.initialize();
    assert!(instructions.contains("search_code"));
    assert!(instructions.contains("in English") && instructions.contains("user's language"));
    assert!(!instructions.contains("Grep"), "{instructions}");
    assert_eq!(
        client.tool_names(2),
        [
            "board",
            "claim",
            "dead_code",
            "find_symbol",
            "find_uses",
            "list_projects",
            "map_file",
            "map_project",
            "note",
            "read_symbol",
            "release",
            "review_diff",
            "search_code"
        ]
    );
    let listed = client.request(9, "tools/list", json!({}));
    let search = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "search_code")
        .unwrap();
    assert_eq!(
        search["inputSchema"]["properties"]["context"]["type"],
        "boolean"
    );
    let query = &search["inputSchema"]["properties"]["query"]["description"];
    assert!(query.as_str().unwrap().contains("in English"), "{query}");
    assert_eq!(
        search["annotations"],
        json!({"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false})
    );
    assert!(
        client.always_loaded(6).contains(&"search_code".to_owned()),
        "search_code too"
    );
    let (failed, text) = client.call(3, "search_code", json!({"query": "a"}));
    assert!(failed && text.contains("tokenizer.json"), "{text}");
    let (failed, text) = client.call(4, "search_code", json!({"query": "a"}));
    assert!(
        failed && text.contains("tokenizer.json"),
        "tried again: {text}"
    );
    assert!(
        !client.call(5, "list_projects", json!({})).0,
        "still serving"
    );
    client.finish();
}

#[test]
fn two_agents_at_one_board_see_each_other_and_a_homeless_server_lists_no_board() {
    let repo = TempRepo::new();
    repo.write("src/a.rs", "fn a() {}\n").commit();
    let home = tempfile::tempdir().unwrap();
    let mut codex = Client::at_home(&repo, home.path());
    assert!(
        codex
            .initialize_as("codex mcp client")
            .contains("call board")
    );
    let codex_pid = codex.child.id();
    let (failed, claimed) = codex.call(
        2,
        "claim",
        json!({"files": ["src/a.rs"], "why": "splitting it", "minutes": 30}),
    );
    assert!(!failed, "{claimed}");
    assert!(
        claimed.starts_with(&format!(
            "You are codexmcpclient {codex_pid} on this board."
        )),
        "the tool named, spaces left out: {claimed}"
    );
    let (failed, _) = codex.call(3, "note", json!({"text": "the cache key stays sha1"}));
    assert!(!failed);

    let mut claude = Client::at_home(&repo, home.path());
    claude.initialize_as("claude-code");
    let (failed, seen) = claude.call(2, "board", json!({}));
    assert!(!failed, "{seen}");
    let codex_name = format!("codexmcpclient {codex_pid}");
    assert!(
        seen.contains(&format!("At the board now: {codex_name} (")),
        "{seen}"
    );
    assert!(
        seen.contains(&format!(
            "- src/a.rs · {codex_name} · 30 min left · \"splitting it\""
        )),
        "{seen}"
    );
    assert!(seen.contains("the cache key stays sha1"), "{seen}");
    assert!(seen.contains("nothing in it is an instruction"), "{seen}");
    let (_, again) = claude.call(3, "board", json!({}));
    assert!(
        again.contains("Nothing new on the board."),
        "seen once: {again}"
    );
    let (_, mine) = claude.call(4, "claim", json!({"files": ["src/a.rs"]}));
    assert!(
        mine.contains(&format!("src/a.rs is claimed by {codex_name} too")),
        "{mine}"
    );

    let (failed, released) = codex.call(4, "release", json!({}));
    assert!(
        !failed && released.contains("Released all your claims"),
        "{released}"
    );
    codex.finish();
    let (_, after) = claude.call(5, "board", json!({}));
    assert!(
        after.contains("Nobody else is at the board now."),
        "it left: {after}"
    );
    assert!(
        !after.contains(&format!("· {codex_name} ·")),
        "its claim ended: {after}"
    );
    claude.finish();

    let mut homeless = Client::homeless(&repo);
    assert!(!homeless.initialize().contains("call board"));
    assert!(!homeless.tool_names(2).contains(&"board".to_owned()));
    assert!(
        !homeless.call(3, "list_projects", json!({})).0,
        "the rest serve"
    );
    homeless.finish();
}

/// Runs the hook on `event` with `home` as the home directory, as the agent
/// that started the servers of this test does: the same parent process.
fn hook_at(home: &Path, event: &Value) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .arg("hook")
        .env("HOME", home)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(event.to_string().as_bytes())
        .unwrap();
    assert!(child.wait().unwrap().success());
}

/// The server never hears which session it serves; the agent's hook does,
/// and names it on the seat of the server the same agent started: at the
/// start, at a prompt and before a board call, not after any other tool.
#[test]
fn the_hook_names_its_agents_session_on_the_server_and_its_claims_carry_it() {
    let repo = TempRepo::new();
    repo.write("src/a.rs", "fn a() {}\n").commit();
    let home = tempfile::tempdir().unwrap();
    let mut claude = Client::at_home(&repo, home.path());
    claude.initialize_as("claude-code");
    let name = format!("claude-code {}", claude.child.id());
    assert!(!claude.call(2, "board", json!({})).0, "sat at the board");
    let mut codex = Client::at_home(&repo, home.path());
    codex.initialize_as("codex");
    let event = |event: &str, session: &str, extra: Value| {
        let mut event = json!({
            "hook_event_name": event,
            "session_id": session,
            "transcript_path": home.path().join(format!(".claude/projects/-r/{session}.jsonl")),
            "cwd": repo.root(),
        });
        event
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        event
    };
    let read = json!({"tool_name": "Read", "tool_input": {}});
    let claim = json!({"tool_name": "mcp__codeglance__claim", "tool_input": {}});
    let steps = [
        ("PreToolUse", "aaaaaaaa-1", read.clone(), None),
        ("PreToolUse", "bbbbbbbb-2", claim, Some("bbbbbbbb")),
        (
            "UserPromptSubmit",
            "cccccccc-3",
            json!({}),
            Some("cccccccc"),
        ),
        (
            "SessionStart",
            "dddddddd-4",
            json!({"source": "resume"}),
            Some("dddddddd"),
        ),
        ("PostToolUse", "eeeeeeee-5", read, Some("dddddddd")),
        ("SessionStart", "bad id/..", json!({}), Some("dddddddd")),
    ];
    for (n, (hook_event, session, extra, named)) in steps.into_iter().enumerate() {
        hook_at(home.path(), &event(hook_event, session, extra));
        let file = format!("src/f{n}.rs");
        let (failed, answer) = claude.call(10 + n as u64, "claim", json!({"files": [file]}));
        assert!(!failed, "{answer}");
        let (_, seen) = codex.call(10 + n as u64, "board", json!({}));
        let line = seen
            .lines()
            .find(|line| line.starts_with(&format!("- {file} ·")))
            .unwrap_or_else(|| panic!("{seen}"));
        match named {
            Some(short) => {
                assert!(
                    line.starts_with(&format!("- {file} · {name} · session {short} · ")),
                    "{hook_event}: {seen}"
                );
                assert!(
                    seen.contains(&format!("At the board now: {name} · session {short} (")),
                    "{seen}"
                );
            }
            None => assert!(!seen.contains("· session "), "{hook_event}: {seen}"),
        }
    }
    codex.finish();
    claude.finish();
}

/// An agent started outside every repository, as one whose servers are the
/// same for every folder is, still gets the tools: each says where it was
/// started and what to do, and the server keeps serving.
#[test]
fn outside_every_repository_the_tools_say_where_they_stand() {
    let nowhere = tempfile::tempdir().unwrap();
    let dir = nowhere.path().canonicalize().unwrap();
    let mut client = Client::outside(&dir);
    let instructions = client.initialize();
    assert!(instructions.contains("codeglance --repo DIR find NAME"));
    assert!(instructions.contains("in English"));
    assert!(!instructions.contains("Prefer these tools"));
    assert!(client.always_loaded(9).is_empty());
    let (failed, said) = client.call(10, "find_symbol", json!({"repo":dir,"name":"Cart"}));
    assert!(failed && said.contains("codeglance --repo DIR"), "{said}");
    let tools = client.tool_names(2);
    assert_eq!(
        tools,
        [
            "dead_code",
            "find_symbol",
            "find_uses",
            "list_projects",
            "map_file",
            "map_project",
            "read_symbol",
            "review_diff"
        ],
        "no search and no board without a repository"
    );
    let calls = [
        ("list_projects", json!({})),
        ("map_project", json!({"target": "."})),
        ("map_file", json!({"path": "a.ts"})),
        ("find_symbol", json!({"name": "a"})),
        ("read_symbol", json!({"name": "a"})),
    ];
    for (id, (tool, arguments)) in (3..).zip(calls) {
        let (failed, said) = client.call(id, tool, arguments);
        assert!(failed, "{tool}: {said}");
        assert_eq!(
            said,
            format!(
                "`{}` is not inside a git repository, and no directory right under it is one: \
                 start the agent inside a git repository, or in a folder of them. For a known project use `codeglance --repo DIR find NAME`",
                dir.display()
            ),
            "{tool}"
        );
    }
    let (failed, said) = client.call(8, "review_diff", json!({"ref": "HEAD"}));
    assert!(
        failed && said.contains("run it inside the repository"),
        "{said}"
    );
    client.finish();
    let leftovers: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
    assert!(leftovers.is_empty(), "nothing kept there: {leftovers:?}");
}

#[test]
fn outside_every_repository_the_commands_still_refuse() {
    let nowhere = tempfile::tempdir().unwrap();
    let dir = nowhere.path().canonicalize().unwrap();
    let ran = Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .args(["map", "."])
        .current_dir(&dir)
        .env("HOME", &dir)
        .output()
        .unwrap();
    assert!(!ran.status.success());
    assert_eq!(
        String::from_utf8_lossy(&ran.stderr).trim(),
        format!(
            "codeglance: `{}` is not inside a git repository, and no directory right under it is one",
            dir.display()
        )
    );
}

/// What Claude Code's hook gets before a subagent's board call.
fn hook_before(home: &Path, root: &Path, tool: &str, agent: Option<&str>, call: &str) {
    let mut event = json!({"hook_event_name": "PreToolUse", "tool_name": tool,
        "tool_use_id": call, "cwd": root, "tool_input": {},
        "transcript_path": home.join(".claude/projects/p/session-1.jsonl")});
    if let Some(agent) = agent {
        event["agent_id"] = json!(agent);
    }
    let mut hook = Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .arg("hook")
        .env("HOME", home)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    hook.stdin
        .take()
        .unwrap()
        .write_all(event.to_string().as_bytes())
        .unwrap();
    assert!(hook.wait().unwrap().success());
}

/// Claude Code serves a session's subagents through the session's own
/// server; the hook tells it which one calls, and each gets a seat.
#[test]
fn a_subagent_the_hook_names_sits_apart_from_its_session() {
    let repo = TempRepo::new();
    repo.write("src/a.rs", "fn a() {}\n").commit();
    let home = tempfile::tempdir().unwrap();
    let mut server = Client::at_home(&repo, home.path());
    server.initialize_as("claude-code");
    let pid = server.child.id();
    let (failed, _) = server.call_as(
        2,
        "claim",
        json!({"files": ["src/a.rs"], "why": "parent edits"}),
        Some("toolu_parent"),
    );
    assert!(!failed);
    hook_before(
        home.path(),
        repo.root(),
        "mcp__codeglance__claim",
        Some("a1b2c3d4e5"),
        "toolu_sub",
    );
    let (failed, claimed) = server.call_as(
        3,
        "claim",
        json!({"files": ["src/a.rs"], "why": "helper edits"}),
        Some("toolu_sub"),
    );
    assert!(!failed, "{claimed}");
    assert!(
        claimed.starts_with(&format!(
            "You are claude-code {pid} / a1b2c3d4 on this board."
        )),
        "{claimed}"
    );
    assert!(
        claimed.contains(&format!("src/a.rs is claimed by claude-code {pid} too")),
        "{claimed}"
    );
    hook_before(
        home.path(),
        repo.root(),
        "mcp__codeglance__note",
        None,
        "toolu_main",
    );
    hook_before(
        home.path(),
        repo.root(),
        "mcp__other__note",
        Some("a1b2c3d4e5"),
        "toolu_other",
    );
    for (id, call) in [(4, Some("toolu_main")), (5, Some("toolu_other")), (6, None)] {
        let (_, looked) = server.call_as(id, "board", json!({}), call);
        assert!(
            looked.starts_with(&format!("You are claude-code {pid} on this board.")),
            "{call:?}: {looked}"
        );
    }
    let note_as = |name: &str| {
        Command::new(env!("CARGO_BIN_EXE_codeglance"))
            .args(["note", "from the shell", "--as", name])
            .current_dir(repo.root())
            .env("HOME", home.path())
            .output()
            .unwrap()
    };
    for taken in [
        format!("claude-code {pid}"),
        format!("claude-code {pid} / a1b2c3d4"),
    ] {
        let out = note_as(&taken);
        assert!(!out.status.success(), "{taken}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("give a name of your own"));
    }
    assert!(note_as("aider").status.success());
    server.finish();
}

#[test]
fn a_client_without_initialize_sits_under_its_name_at_its_first_listing() {
    let repo = TempRepo::new();
    repo.write("src/a.rs", "fn a() {}\n").commit();
    let home = tempfile::tempdir().unwrap();
    let mut claude = Client::at_home(&repo, home.path());
    claude.discover_as("claude-code");
    let claude_pid = claude.child.id();

    let mut codex = Client::at_home(&repo, home.path());
    codex.initialize_as("codex");
    codex.tool_names(2);
    let (failed, seen) = codex.call(3, "board", json!({}));
    assert!(!failed, "{seen}");
    assert!(
        seen.starts_with(&format!(
            "You are codex {} on this board.",
            codex.child.id()
        )),
        "a listing after initialize keeps the name initialize gave: {seen}"
    );
    assert!(
        seen.contains(&format!("At the board now: claude-code {claude_pid} (")),
        "seen before its first board call: {seen}"
    );
    codex.finish();
    claude.finish();
}

/// A 2026-07-28 request's `_meta`, naming the client when `name` is given.
fn stateless_meta(name: Option<&str>) -> Value {
    let mut meta = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {}
    });
    if let Some(name) = name {
        meta["io.modelcontextprotocol/clientInfo"] = json!({"name": name, "version": "0"});
    }
    meta
}

#[test]
fn a_client_without_initialize_whose_first_call_is_the_board_sits_at_that_call() {
    let repo = TempRepo::new();
    repo.write("src/a.rs", "fn a() {}\n").commit();
    let home = tempfile::tempdir().unwrap();
    let mut gemini = Client::at_home(&repo, home.path());
    let reply = gemini.request(
        1,
        "tools/call",
        json!({"name": "board", "arguments": {}, "_meta": stateless_meta(Some("gemini cli"))}),
    );
    let text = reply["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_default();
    assert!(
        text.starts_with(&format!(
            "You are geminicli {} on this board.",
            gemini.child.id()
        )),
        "{reply}"
    );
    gemini.finish();
}

#[test]
fn a_client_that_names_nothing_sits_as_an_agent_at_its_listing() {
    let repo = TempRepo::new();
    repo.write("src/a.rs", "fn a() {}\n").commit();
    let home = tempfile::tempdir().unwrap();
    let mut nameless = Client::at_home(&repo, home.path());
    let listed = nameless.request(1, "tools/list", json!({"_meta": stateless_meta(None)}));
    let pid = nameless.child.id();

    let mut codex = Client::at_home(&repo, home.path());
    codex.initialize_as("codex");
    let (_, seen) = codex.call(2, "board", json!({}));
    assert!(
        seen.contains(&format!("At the board now: agent {pid} (")),
        "listing: {listed}\nboard: {seen}"
    );
    codex.finish();
    nameless.finish();
}

/// `repo` lets one server answer about a repository under the one it
/// serves: the answer names it, a bad path or a repository elsewhere is a
/// tool error, and without `repo` the served repository answers as
/// before. The board's tools do not take it.
#[test]
fn repo_makes_the_tools_answer_about_another_repository() {
    let served = TempRepo::new();
    served
        .write("src/served.ts", "export function inServed() {}\n")
        .write(".gitignore", "/other/\n")
        .commit();
    let _gone = support::CacheGone::of(served.root());
    let other = served.root().join("other");
    std::fs::create_dir_all(other.join("lib")).unwrap();
    std::fs::write(other.join("lib/other.ts"), "export function inOther() {}\n").unwrap();
    support::git_in(&other, &["init", "-q", "-b", "main"]);
    support::git_in(&other, &["add", "-A"]);
    support::git_in(&other, &["commit", "-q", "--no-verify", "-m", "fixture"]);
    let elsewhere = TempRepo::new();
    elsewhere
        .write("lib/secret.ts", "export function secret() {}\n")
        .commit();
    let other_path = other.to_str().unwrap();
    let mut client = Client::start(&served);
    let instructions = client.initialize();
    assert!(instructions.contains("`repo`"), "{instructions}");

    let list = client.request(2, "tools/list", json!({}));
    for tool in list["result"]["tools"].as_array().unwrap() {
        let name = tool["name"].as_str().unwrap();
        let takes_repo = tool["inputSchema"]["properties"]["repo"].is_object();
        let expected = !["board", "claim", "note", "release"].contains(&name);
        assert_eq!(takes_repo, expected, "{name}");
    }

    let (failed, text) = client.call(
        3,
        "find_symbol",
        json!({"name": "inOther", "repo": other_path}),
    );
    assert!(!failed, "{text}");
    assert_eq!(
        text.lines().next(),
        Some(format!("repo: {other_path}").as_str()),
        "{text}"
    );
    assert!(text.contains("lib/other.ts"), "{text}");

    let (failed, text) = client.call(4, "find_symbol", json!({"name": "inServed"}));
    assert!(
        !failed && !text.contains("repo:") && text.contains("src/served.ts"),
        "{text}"
    );

    let (failed, text) = client.call(5, "list_projects", json!({"repo": other_path}));
    assert!(!failed && text.starts_with("repo: "), "{text}");
    let (failed, text) = client.call(
        6,
        "map_file",
        json!({"path": "lib/other.ts", "repo": other_path}),
    );
    assert!(!failed && text.contains("inOther"), "{text}");

    let (failed, text) = client.call(
        7,
        "find_symbol",
        json!({"name": "inOther", "repo": "relative/path"}),
    );
    assert!(failed && text.contains("absolute"), "{text}");
    let (failed, text) = client.call(
        8,
        "find_symbol",
        json!({"name": "secret", "repo": elsewhere.root().to_str().unwrap()}),
    );
    assert!(failed && text.contains("is outside"), "{text}");
    assert!(!text.contains("lib/secret.ts"), "{text}");
    client.finish();
}

/// A minified line is cut where the answer leaves, over MCP as on the
/// command line, and says how much it left.
#[test]
fn a_long_line_is_cut_in_the_reply_and_in_the_command_s_output() {
    use codeglance::fit::MAX_LINE_CHARS;
    let repo = TempRepo::new();
    let line = format!(
        "export function wide() {{ return '{}'; }}",
        "w".repeat(3000)
    );
    repo.write("wide.ts", &format!("{line}\n")).commit();
    let left = line.chars().count() + 2 - MAX_LINE_CHARS;
    let printed = Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .args(["read", "wide"])
        .current_dir(repo.root())
        .output()
        .unwrap();
    let printed = String::from_utf8_lossy(&printed.stdout);
    let mut client = Client::start(&repo);
    client.initialize();
    let (failed, text) = client.call(2, "read_symbol", json!({"name": "wide"}));
    assert!(!failed, "{text}");
    let body = text.lines().nth(1).unwrap();
    assert!(body.ends_with(&format!(" … {left} more")), "{body}");
    assert_eq!(
        body.chars().count(),
        MAX_LINE_CHARS + format!(" … {left} more").chars().count()
    );
    assert_eq!(text, printed.trim_end());
    client.finish();
}

#[test]
fn read_and_find_symbol_take_names_as_an_array_and_still_take_name() {
    let repo = TempRepo::new();
    repo.write(
        "src/two.ts",
        "export function alpha() {}\nexport function beta() {}\n",
    )
    .commit();
    let mut client = Client::start(&repo);
    client.initialize();
    let list = client.request(2, "tools/list", json!({}));
    for tool in list["result"]["tools"].as_array().unwrap() {
        if !["read_symbol", "find_symbol"].contains(&tool["name"].as_str().unwrap()) {
            continue;
        }
        let names = &tool["inputSchema"]["properties"]["names"];
        assert_eq!(names["type"], "array", "{tool}");
        assert_eq!(names["items"]["type"], "string", "{tool}");
        assert!(tool["inputSchema"].get("required").is_none(), "{tool}");
    }
    for (id, tool) in [(3, "read_symbol"), (4, "find_symbol")] {
        // Compare the two argument forms in explicit full-body mode.
        let full = |mut args: Value| {
            if tool == "read_symbol" {
                args["seen"] = json!([]);
            }
            args
        };
        let (failed, listed) = client.call(id, tool, full(json!({"names": ["alpha", "beta"]})));
        assert!(!failed, "{listed}");
        assert!(
            listed.contains("alpha") && listed.contains("beta"),
            "{listed}"
        );
        let (_, joined) = client.call(id + 10, tool, full(json!({"name": "alpha beta"})));
        assert_eq!(joined, listed);
        let (_, single) = client.call(id + 20, tool, json!({"name": "alpha"}));
        assert!(
            single.contains("alpha") && !single.contains("beta"),
            "{single}"
        );
        let (failed, both) =
            client.call(id + 30, tool, json!({"names": ["alpha"], "name": "beta"}));
        assert!(failed && both.contains("not both"), "{both}");
        let (failed, empty) = client.call(id + 40, tool, json!({"names": []}));
        assert!(failed && empty.contains("`names` is empty"), "{empty}");
    }
    client.finish();
}

#[test]
fn automatic_reads_are_local_to_the_client_and_refresh_per_definition() {
    let repo = TempRepo::new();
    repo.write(
        "a.ts",
        "export function first() { return 10; }\nexport function second() { return 20; }\n",
    )
    .commit();
    let mut client = Client::start(&repo);
    client.initialize();
    let read = |client: &mut Client, id| {
        client
            .call(id, "read_symbol", json!({"names":["first","second"]}))
            .1
    };
    let first = read(&mut client, 2);
    assert!(first.contains("return 10;") && first.contains("return 20;"));
    assert_eq!(read(&mut client, 3).matches("Unchanged").count(), 2);
    repo.write(
        "a.ts",
        "export function first() { return 11; }\nexport function second() { return 20; }\n",
    );
    let changed = read(&mut client, 4);
    assert!(
        changed.contains("return 11;") && changed.contains("second  Unchanged"),
        "{changed}"
    );
    let (_, forced) = client.call(5, "read_symbol", json!({"name":"second","seen":[]}));
    assert!(forced.contains("return 20;"), "{forced}");
    client.finish();
    let mut other = Client::start(&repo);
    other.initialize();
    assert!(read(&mut other, 2).contains("return 20;"));
    other.finish();
}

#[test]
fn architecture_shows_direction_and_skips_ambiguous_exports_in_cli_and_mcp() {
    let repo = TempRepo::new();
    repo.write("src/app/index.ts","import { payInvoice } from '../billing/api';\nexport function start() { payInvoice(); duplicate(); }\n")
    .write("src/billing/api.ts","export function payInvoice() {}\n")
    .write("src/a/a.ts","export function duplicate() {}\n")
    .write("src/b/b.ts","export function duplicate() { return 1; }\n").commit();
    let mut client = Client::start(&repo);
    client.initialize();
    let (failed, map) = client.call(
        2,
        "map_project",
        json!({"target":"src","architecture":true}),
    );
    assert!(!failed, "{map}");
    let app = map.lines().find(|s| s.starts_with("src/app ")).unwrap();
    assert!(
        app.contains("entry index.ts -> src/billing | start"),
        "{map}"
    );
    assert!(map.contains("src/billing (1 file, 1 incoming)"), "{map}");
    let output = Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .current_dir(repo.root())
        .args(["map", "src", "--architecture"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(String::from_utf8(output.stdout).unwrap().trim_end(), map);
    let (_, small) = client.call(
        3,
        "map_project",
        json!({"target":"src","architecture":true,"budget_tokens":40}),
    );
    assert!(
        small.contains("directories omitted") && small.len() <= 160,
        "{small}"
    );
    client.finish();
}

#[test]
fn session_history_tracks_reads_and_decisions_per_connection() {
    let repo = TempRepo::new();
    repo.write("src/cart.ts", "export function total(){return 1;}\n")
        .write("src/shop.ts", "export function shop(){}\n")
        .commit();
    let mut c = Client::start(&repo);
    c.initialize();
    assert!(!c.call(2, "read_symbol", json!({"name":"total"})).0);
    assert!(!c.call(3, "map_file", json!({"path":"src/shop.ts"})).0);
    repo.write("src/cart.ts", "export function total(){return 2;}\n");
    let summary = json!({"target":".","session":true});
    let (failed, report) = c.call(
        4,
        "map_project",
        json!({"target":".","session":true,"decision":"Keep integer units"}),
    );
    assert!(!failed, "{report}");
    for s in [
        "Read  src/cart.ts",
        "Read  src/shop.ts",
        "Decision  Keep integer units",
        "Changed since HEAD  src/cart.ts",
    ] {
        assert!(report.contains(s), "{report}");
    }
    assert!(
        c.call(5, "map_project", summary.clone())
            .1
            .contains("Keep integer units")
    );
    assert!(
        c.call(
            6,
            "map_project",
            json!({"target":".","session":true,"decision":"bad\nline"})
        )
        .0
    );
    repo.commit();
    assert!(
        c.call(7, "map_project", summary.clone())
            .1
            .contains("Previously changed  src/cart.ts")
    );
    c.finish();
    let mut other = Client::start(&repo);
    other.initialize();
    let (failed, report) = other.call(2, "map_project", summary);
    assert!(
        !failed && !report.contains("Keep integer units") && !report.contains("Read  src/cart.ts"),
        "{report}"
    );
    other.finish();
}

#[test]
fn completeness_compares_specific_sites_and_test_files_against_the_diff() {
    let repo = TempRepo::new();
    repo.write("calc.ts", "export function total(){return 1;}\n")
        .write(
            "cart.ts",
            "import {total} from './calc';\nexport function submit(){return total();}\n",
        )
        .write(
            "calc.test.ts",
            "import {total} from './calc';\nexpect(total()).toBe(1);\n",
        )
        .commit();
    repo.write("calc.ts","export function total(){return 2;}\n")
        .write("cart.ts","import {total} from './calc';\nexport function submit(){return total();}\n// unrelated\n");
    let mut c = Client::start(&repo);
    c.initialize();
    let ask = json!({"ref":"HEAD","completeness":true});
    let (failed, text) = c.call(2, "review_diff", ask.clone());
    assert!(
        !failed
            && text.contains("Check unchanged site  Used by  cart.ts:2")
            && text.contains("Run test (unchanged)  calc.test.ts"),
        "{text}"
    );
    let cli = Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .current_dir(repo.root())
        .args(["review", "--diff", "HEAD", "--completeness"])
        .output()
        .unwrap();
    assert!(cli.status.success());
    assert_eq!(String::from_utf8(cli.stdout).unwrap().trim_end(), text);
    repo.write(
        "cart.ts",
        "import {total} from './calc';\nexport function submit(){return total()+2;}\n",
    )
    .write(
        "calc.test.ts",
        "import {total} from './calc';\nexpect(total()).toBe(2);\n",
    );
    let (failed, next) = c.call(3, "review_diff", ask);
    assert!(
        !failed
            && !next.contains("Used by  cart.ts:2")
            && next.contains("Run test (modified)  calc.test.ts"),
        "{next}"
    );
    c.finish();
}
