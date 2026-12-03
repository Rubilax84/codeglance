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
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
}

impl Client {
    /// Without a model: the model this machine may have is not looked for.
    fn start(repo: &TempRepo) -> Client {
        Client::with_model(repo, &repo.root().join("no-model.mlpackage"))
    }

    fn with_model(repo: &TempRepo, model: &Path) -> Client {
        let mut child = Command::new(env!("CARGO_BIN_EXE_codeglance"))
            .arg("serve")
            .env(MODEL_ENV, model)
            .current_dir(repo.root())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Client {
            child,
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
        let reply = self.request(
            1,
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "0"}
            }),
        );
        self.send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        reply["result"]["instructions"].as_str().unwrap().to_owned()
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
        let reply = self.request(
            id,
            "tools/call",
            json!({"name": tool, "arguments": arguments}),
        );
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
            "find_symbol",
            "list_projects",
            "map_file",
            "map_project",
            "read_symbol"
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
    assert!(!client.initialize().contains("search_code"));
    assert!(!client.tool_names(2).contains(&"search_code".to_owned()));
    let reply = client.request(
        3,
        "tools/call",
        json!({"name": "search_code", "arguments": {"query": "a"}}),
    );
    assert!(reply["error"].is_object(), "not served either: {reply}");
    client.finish();
}

/// A deferred tool waits behind tool search, a step agents skip.
#[test]
fn every_tool_is_listed_as_always_loaded() {
    let repo = TempRepo::new();
    repo.write("a.ts", "export function a() {}\n").commit();
    let mut client = Client::start(&repo);
    client.initialize();
    assert_eq!(client.always_loaded(2), client.tool_names(3));
    assert_eq!(client.always_loaded(4).len(), 5);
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
    assert!(client.initialize().contains("search_code"));
    assert_eq!(
        client.tool_names(2),
        [
            "find_symbol",
            "list_projects",
            "map_file",
            "map_project",
            "read_symbol",
            "search_code"
        ]
    );
    assert_eq!(
        client.always_loaded(6),
        client.tool_names(7),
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
