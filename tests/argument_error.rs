//! A call whose arguments do not fit, over a real MCP connection (in
//! memory): the reply names what the tool takes.

use codeglance::roots::Roots;
use codeglance::server::Server;
use codeglance::tools::Tools;
use rmcp::ServiceExt;
use serde_json::{Value, json};
use std::path::PathBuf;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, duplex};

/// One request line sent, the next response line read.
async fn ask<R, W>(
    lines: &mut tokio::io::Lines<BufReader<R>>,
    write: &mut W,
    request: Value,
) -> Value
where
    R: tokio::io::AsyncRead + Unpin,
    W: tokio::io::AsyncWrite + Unpin,
{
    write
        .write_all(format!("{request}\n").as_bytes())
        .await
        .unwrap();
    let line = lines.next_line().await.unwrap().expect("a response");
    serde_json::from_str(&line).unwrap()
}

#[tokio::test]
async fn review_diff_without_its_ref_is_told_it_is_required() {
    let (client, server_side) = duplex(64 * 1024);
    let (server_read, server_write) = tokio::io::split(server_side);
    let roots = Roots::new(None, Tools::nowhere(PathBuf::from("/")), None, None);
    let server = Server::new(roots, None, None);
    let running = tokio::spawn(async move { server.serve((server_read, server_write)).await });
    let (read, mut write) = tokio::io::split(client);
    let mut lines = BufReader::new(read).lines();
    let init = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": {"name": "t", "version": "0"}}});
    ask(&mut lines, &mut write, init).await;
    write
        .write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n")
        .await
        .unwrap();
    let call = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {
        "name": "review_diff", "arguments": {"base": "dev"}}});
    let reply = ask(&mut lines, &mut write, call).await;
    let text = reply["result"]["content"][0]["text"].as_str().unwrap();
    assert_eq!(reply["result"]["isError"], true, "{reply}");
    assert!(
        text.starts_with("failed to deserialize parameters:"),
        "{text}"
    );
    assert!(
        text.contains("review_diff takes: ref (required, string)"),
        "{text}"
    );
    running.abort();
}
