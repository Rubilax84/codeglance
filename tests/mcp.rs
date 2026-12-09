mod support;

use codeglance::embed::MODEL_ENV;
use codeglance::server::ALWAYS_LOAD_META;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};
use support::TempRepo;

const EXIT_WAIT: Duration = Duration::from_secs(10);

struct Client {
    child: Child,
    /// The server's home, where the board is kept: never the real one.
    _home: tempfile::TempDir,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
}

impl Client {
    /// Without a model: the model this machine may have is not looked for.
    fn start(repo: &TempRepo) -> Client {
        Client::with_model(repo, &repo.root().join("no-model.mlpackage"))
    }

    fn with_model(repo: &TempRepo, model: &Path) -> Client {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().to_path_buf();
        Client::spawn(repo.root(), model, Some(&path), home)
    }

    /// Sharing `home`, so two clients sit at one board.
    fn at_home(repo: &TempRepo, home: &Path) -> Client {
        let model = repo.root().join("no-model.mlpackage");
        Client::spawn(
            repo.root(),
            &model,
            Some(home),
            tempfile::tempdir().unwrap(),
        )
    }

    fn homeless(repo: &TempRepo) -> Client {
        let model = repo.root().join("no-model.mlpackage");
        Client::spawn(repo.root(), &model, None, tempfile::tempdir().unwrap())
    }

    /// Started in `dir`, which is no repository, with a home of its own.
    fn outside(dir: &Path) -> Client {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().to_path_buf();
        Client::spawn(dir, &dir.join("no-model.mlpackage"), Some(&path), home)
    }

    fn spawn(dir: &Path, model: &Path, home: Option<&Path>, own: tempfile::TempDir) -> Client {
        let mut command = Command::new(env!("CARGO_BIN_EXE_codeglance"));
        match home {
            Some(home) => command.env("HOME", home),
            None => command.env_remove("HOME"),
        };
        let mut child = command
            .arg("serve")
            .env(MODEL_ENV, model)
            .current_dir(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Client {
            child,
            _home: own,
            stdin,
            stdout,
        }
    }

    fn send(&mut self, message: Value) {
        let stdin = self.stdin.as_mut().unwrap();
        writeln!(stdin, "{message}").unwrap();
        stdin.flush().unwrap();
    }

    fn request(&mut self, id: u64, method: &str, params: Value) -> Value {
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let mut line = String::new();
            assert!(
                self.stdout.read_line(&mut line).unwrap() > 0,
                "the server closed stdout"
            );
            let message: Value = serde_json::from_str(&line).unwrap();
            if message["id"] == id {
                return message;
            }
        }
    }

    /// The server's instructions.
    fn initialize(&mut self) -> String {
        self.initialize_as("test")
    }

    /// Introduced as the agent `name`.
    fn initialize_as(&mut self, name: &str) -> String {
        let reply = self.request(
            1,
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": name, "version": "0"}
            }),
        );
        self.send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        reply["result"]["instructions"].as_str().unwrap().to_owned()
    }

    /// As Claude Code 2.1.337 starts, on protocol 2026-07-28: no
    /// `initialize`, the client named in each request's `_meta` instead.
    fn discover_as(&mut self, name: &str) {
        let meta = json!({"_meta": {
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientInfo": {"name": name, "version": "0"},
            "io.modelcontextprotocol/clientCapabilities": {}
        }});
        let discovered = self.request(1, "server/discover", meta.clone());
        assert!(discovered["error"].is_null(), "{discovered}");
        let listed = self.request(2, "tools/list", meta);
        assert!(listed["result"]["tools"].is_array(), "{listed}");
    }

    fn tool_names(&mut self, id: u64) -> Vec<String> {
        let list = self.request(id, "tools/list", json!({}));
        let mut names: Vec<String> = list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap().to_owned())
            .collect();
        names.sort();
        names
    }

    /// The listed tools Claude Code puts in the prompt instead of deferring them.
    fn always_loaded(&mut self, id: u64) -> Vec<String> {
        let list = self.request(id, "tools/list", json!({}));
        let mut names: Vec<String> = list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|tool| tool["_meta"][ALWAYS_LOAD_META] == true)
            .map(|tool| tool["name"].as_str().unwrap().to_owned())
            .collect();
        names.sort();
        names
    }

    fn call(&mut self, id: u64, tool: &str, arguments: Value) -> (bool, String) {
        self.call_as(id, tool, arguments, None)
    }

    /// As Claude Code calls: the tool call's id in `_meta`.
    fn call_as(
        &mut self,
        id: u64,
        tool: &str,
        arguments: Value,
        tool_use_id: Option<&str>,
    ) -> (bool, String) {
        let mut params = json!({"name": tool, "arguments": arguments});
        if let Some(call) = tool_use_id {
            params["_meta"] = json!({"claudecode/toolUseId": call});
        }
        let reply = self.request(id, "tools/call", params);
        let result = &reply["result"];
        let text = result["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        (result["isError"] == true, text)
    }

    /// Closing stdin must end the server, or every client leaks a process.
    fn finish(mut self) {
        drop(self.stdin.take());
        let started = Instant::now();
        while started.elapsed() < EXIT_WAIT {
            if self.child.try_wait().unwrap().is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        panic!("the server did not exit after stdin closed");
    }
}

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
            "find_symbol",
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
            "export @Injectable class OrdersService L1-4  (declared at L2)\n  method load L3-3\n4 lines".into()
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

/// A deferred tool waits behind tool search, a step agents skip; only
/// review_diff, called once a review and not before every Read, waits.
#[test]
fn every_tool_but_review_diff_is_listed_as_always_loaded() {
    let repo = TempRepo::new();
    repo.write("a.ts", "export function a() {}\n").commit();
    let mut client = Client::start(&repo);
    client.initialize();
    let mut deferred = client.tool_names(3);
    deferred.retain(|tool| !client.always_loaded(2).contains(tool));
    assert_eq!(deferred, ["review_diff"]);
    assert_eq!(client.always_loaded(4).len(), 9);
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
        ("find_symbol", reads.clone()),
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
            "this reads the changes of one repository: run it inside the repository".into()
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
    assert!(!instructions.contains("Grep"), "{instructions}");
    assert_eq!(
        client.tool_names(2),
        [
            "board",
            "claim",
            "find_symbol",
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
    client.initialize();
    let tools = client.tool_names(2);
    assert_eq!(
        tools,
        [
            "find_symbol",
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
                 start the agent inside a git repository, or in a folder of them",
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
/// before. The board's tools and review_diff do not take it.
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
        let expected = !["board", "claim", "note", "release", "review_diff"].contains(&name);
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
