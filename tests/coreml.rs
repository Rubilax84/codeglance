//! The real model on this machine; skipped (with a note) when it is absent.
#![cfg(target_os = "macos")]

mod support;

use codeglance::embed::{self, Embedder, ModelLocation};

const ORDER_TOTAL: &str = "function orderTotal(items, shipping) {\n  return items.reduce((sum, item) => sum + item.price * item.qty, 0) + shipping;\n}";
const PARSE_COLOR: &str = "function parseColor(hex) {\n  return { r: parseInt(hex.slice(1, 3), 16), g: parseInt(hex.slice(3, 5), 16) };\n}";

fn real() -> Option<Box<dyn Embedder>> {
    let found = ModelLocation::find(None, None).and_then(|location| embed::open(location).unwrap());
    if found.is_none() {
        eprintln!("skipped: no Core ML model here ({})", embed::SETUP);
    }
    found
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

#[test]
fn the_real_model_ranks_the_matching_snippet_first() {
    let Some(embedder) = real() else { return };
    let codes = embedder.embed_code(&[PARSE_COLOR, ORDER_TOTAL]).unwrap();
    let query = embedder
        .embed_query("compute the total price of an order with shipping")
        .unwrap();
    assert_eq!(query.len(), embedder.dims());
    assert!((dot(&query, &query) - 1.0).abs() < 0.01, "unit length");
    let (color, order) = (dot(&query, &codes[0]), dot(&query, &codes[1]));
    assert!(order > color + 0.05, "order {order} vs color {color}");
    let as_code = embedder
        .embed_code(&["compute the total price of an order with shipping"])
        .unwrap();
    assert!(
        dot(&query, &as_code[0]) < 0.99,
        "a question is embedded with the model's query prefix"
    );
}

#[test]
fn every_input_length_runs_and_gives_a_unit_vector() {
    let Some(embedder) = real() else { return };
    let line = "const value = compute(alpha, beta, gamma, delta);\n";
    let texts = [
        line.repeat(2),
        line.repeat(15),
        line.repeat(30),
        line.repeat(200),
    ];
    let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
    for vector in embedder.embed_code(&texts).unwrap() {
        assert_eq!(vector.len(), embedder.dims());
        assert!((dot(&vector, &vector) - 1.0).abs() < 0.01);
    }
}

#[test]
fn a_package_core_ml_cannot_compile_is_an_error_not_a_crash() {
    let Some(real) = ModelLocation::find(None, None) else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let package = dir.path().join("empty.mlpackage");
    std::fs::create_dir(&package).unwrap();
    let location = ModelLocation {
        model: package,
        tokenizer: real.tokenizer,
    };
    let error = embed::open(location)
        .unwrap()
        .unwrap()
        .embed_query("x")
        .unwrap_err();
    assert!(format!("{error:#}").contains("Core ML"), "{error:#}");
}

#[test]
fn the_cli_indexes_then_searches_a_repository_with_the_real_model() {
    use std::process::Command;
    if real().is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let _gone = support::CacheGone::of(dir.path());
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .arg("-C")
            .arg(dir.path())
            .args(["-c", "user.name=test", "-c", "user.email=test@example.com"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .unwrap();
        assert!(out.status.success());
    };
    git(&["init", "-q"]);
    std::fs::write(
        dir.path().join("order.ts"),
        format!("export {ORDER_TOTAL}\n"),
    )
    .unwrap();
    std::fs::write(
        dir.path().join("color.ts"),
        format!("export {PARSE_COLOR}\n"),
    )
    .unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-q", "--no-verify", "-m", "fixture"]);
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_codeglance"))
            .args(args)
            .current_dir(dir.path())
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    assert!(run(&["index"]).starts_with("2 files, 2 chunks (2 files embedded now) in "));
    let context = run(&[
        "search",
        "--context",
        "total price of an order with shipping",
    ]);
    assert!(
        context.contains("Implementation") && context.contains("return items.reduce"),
        "{context}"
    );
    let answer = run(&["search", "total price of an order with shipping"]);
    assert!(
        answer.starts_with("order.ts:1-3  function  orderTotal  "),
        "{answer}"
    );
}

#[test]
fn mcp_and_cli_assemble_the_same_graph_for_a_search() {
    use serde_json::json;
    use support::{TempRepo, mcp_client::Client};
    let Some(model) = ModelLocation::find(None, None) else {
        return;
    };
    let repo = TempRepo::new();
    repo.write("order.ts", &format!("export {ORDER_TOTAL}\n"))
        .write(
            "order.test.ts",
            "import { orderTotal } from './order';\norderTotal([], 1);\n",
        )
        .commit();
    let query = "total price of an order with shipping";
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .args(["search", "--context", query, "--target", "order.ts"])
        .current_dir(repo.root())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let mut client = Client::with_model(&repo, &model.model);
    client.initialize();
    let (failed, text) = client.call(
        3,
        "search_code",
        json!({"query":query,"context":true,"target":"order.ts"}),
    );
    assert!(!failed && text.contains("Test  order.test.ts:2"), "{text}");
    assert_eq!(
        text.trim_end(),
        String::from_utf8(out.stdout).unwrap().trim_end()
    );
    let task = std::process::Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .args([
            "search", "--task", query, "--depth", "2", "--target", "order.ts",
        ])
        .current_dir(repo.root())
        .output()
        .unwrap();
    assert!(
        task.status.success(),
        "{}",
        String::from_utf8_lossy(&task.stderr)
    );
    let (failed, detail) = client.call(
        4,
        "search_code",
        json!({"query":query,"task":true,"depth":2,"target":"order.ts","seen":[]}),
    );
    assert!(
        !failed && detail.contains("Test excerpt  order.test.ts"),
        "{detail}"
    );
    assert_eq!(
        detail.trim_end(),
        String::from_utf8(task.stdout).unwrap().trim_end()
    );
    client.finish();
}

#[test]
fn a_running_mcp_search_refreshes_saved_files_without_another_query() {
    use serde_json::json;
    use std::time::{Duration, Instant};
    use support::{TempRepo, mcp_client::Client};
    let Some(model) = ModelLocation::find(None, None) else {
        return;
    };
    if std::env::var("CODEGLANCE_BACKGROUND_INDEX").as_deref() == Ok("0") {
        return;
    }
    let repo = TempRepo::new();
    repo.write("orders.ts", &format!("export {ORDER_TOTAL}\n"))
        .commit();
    let home = tempfile::tempdir().unwrap();
    let mut client = Client::spawn(
        repo.root(),
        &model.model,
        Some(home.path()),
        tempfile::tempdir().unwrap(),
    );
    client.initialize();
    let (failed, text) = client.call(
        2,
        "search_code",
        json!({"query":"total price of an order","context":true}),
    );
    assert!(!failed && text.contains("return items.reduce"), "{text}");
    let (_, repeat) = client.call(3, "read_symbol", json!({"name":"orderTotal"}));
    assert!(repeat.contains("Unchanged"), "{repeat}");
    let update = format!("export {ORDER_TOTAL}\nexport {PARSE_COLOR}\n");
    repo.write("orders.ts", &update);
    let sha = codeglance::hash::blob_sha1(update.as_bytes());
    let cache = codeglance::cache_dir::CacheDir::under(
        &home.path().join(".cache/codeglance/repos"),
        repo.root(),
    );
    let shard = cache
        .folder(codeglance::vectors::VECTORS_FOLDER)
        .unwrap()
        .join(&sha[..2]);
    let start = Instant::now();
    while !std::fs::read_dir(&shard)
        .into_iter()
        .flatten()
        .flatten()
        .any(|f| f.file_name().to_string_lossy().starts_with(&sha))
    {
        assert!(
            start.elapsed() < Duration::from_secs(18),
            "no background vector for {sha}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    client.finish();
}

/// Core ML keeps what it prepares by the program's name: a copy under a
/// name of its own is a codeglance just installed.
#[test]
fn searches_started_at_once_by_a_new_codeglance_all_answer() {
    use std::process::{Command, Stdio};
    use support::{CacheGone, TempRepo};
    if real().is_none() {
        return;
    }
    let repo = TempRepo::new();
    repo.write("order.ts", &format!("export {ORDER_TOTAL}\n"))
        .commit();
    let _gone = CacheGone::of(repo.root());
    let dir = tempfile::tempdir().unwrap();
    let name = format!("codeglance-test-{}", std::process::id());
    let program = dir.path().join(&name);
    std::fs::copy(env!("CARGO_BIN_EXE_codeglance"), &program).unwrap();
    let started: Vec<_> = (0..4)
        .map(|n| {
            Command::new(&program)
                .args(["search", &format!("total price of order {n}")])
                .current_dir(repo.root())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap()
        })
        .collect();
    let answers: Vec<_> = started
        .into_iter()
        .map(|child| child.wait_with_output().unwrap())
        .collect();
    let home = std::env::var("HOME").unwrap();
    let _ = std::fs::remove_dir_all(format!("{home}/Library/Caches/{name}"));
    for out in answers {
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{error}");
    }
}
