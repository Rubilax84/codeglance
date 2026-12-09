//! A client of `codeglance serve` over stdio, the way an agent's harness
//! talks to it, with a home of its own so no real board is touched.

use super::TempRepo;
use codeglance::embed::MODEL_ENV;
use codeglance::server::ALWAYS_LOAD_META;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

const EXIT_WAIT: Duration = Duration::from_secs(10);

pub struct Client {
    pub child: Child,
    /// The server's home, where the board is kept: never the real one.
    _home: tempfile::TempDir,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
}

impl Client {
    /// Without a model: the model this machine may have is not looked for.
    pub fn start(repo: &TempRepo) -> Client {
        Client::with_model(repo, &repo.root().join("no-model.mlpackage"))
    }

    pub fn with_model(repo: &TempRepo, model: &Path) -> Client {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().to_path_buf();
        Client::spawn(repo.root(), model, Some(&path), home)
    }

    /// Sharing `home`, so two clients sit at one board.
    pub fn at_home(repo: &TempRepo, home: &Path) -> Client {
        let model = repo.root().join("no-model.mlpackage");
        Client::spawn(
            repo.root(),
            &model,
            Some(home),
            tempfile::tempdir().unwrap(),
        )
    }

    pub fn homeless(repo: &TempRepo) -> Client {
        let model = repo.root().join("no-model.mlpackage");
        Client::spawn(repo.root(), &model, None, tempfile::tempdir().unwrap())
    }

    /// Started in `dir`, which is no repository, with a home of its own.
    pub fn outside(dir: &Path) -> Client {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().to_path_buf();
        Client::spawn(dir, &dir.join("no-model.mlpackage"), Some(&path), home)
    }

    pub fn spawn(dir: &Path, model: &Path, home: Option<&Path>, own: tempfile::TempDir) -> Client {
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

    pub fn send(&mut self, message: Value) {
        let stdin = self.stdin.as_mut().unwrap();
        writeln!(stdin, "{message}").unwrap();
        stdin.flush().unwrap();
    }

    pub fn request(&mut self, id: u64, method: &str, params: Value) -> Value {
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
    pub fn initialize(&mut self) -> String {
        self.initialize_as("test")
    }

    /// Introduced as the agent `name`.
    pub fn initialize_as(&mut self, name: &str) -> String {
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
    pub fn discover_as(&mut self, name: &str) {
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

    pub fn tool_names(&mut self, id: u64) -> Vec<String> {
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
    pub fn always_loaded(&mut self, id: u64) -> Vec<String> {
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

    pub fn call(&mut self, id: u64, tool: &str, arguments: Value) -> (bool, String) {
        self.call_as(id, tool, arguments, None)
    }

    /// As Claude Code calls: the tool call's id in `_meta`.
    pub fn call_as(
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
    pub fn finish(mut self) {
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
