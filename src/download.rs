//! A file fetched over HTTPS by the system's own `curl`, so the crate takes
//! no HTTP dependency: the model and the grammars come down the same way.
//! Whoever calls it checks what arrived against a pinned checksum.

use anyhow::{Context, Result, bail};
use std::path::Path;
use std::process::Command;

/// The only protocol a download goes over, and where its redirects lead.
const HTTPS_ONLY: &str = "=https";
/// A local file, which crosses no network: how a test serves a download.
const LOCAL_FILE: &str = "file://";
const LOCAL_FILE_ONLY: &str = "=file";

/// `url` into `to` over HTTPS only, its first request as much as where it
/// is redirected; an HTTP error status fails it. A `file://` address (a
/// test serves one) is read as the local file it names.
pub fn download(url: &str, to: &Path, what: &str) -> Result<()> {
    run(
        Command::new("curl")
            .args(["--fail", "--location", "--proto", first_protocol(url)])
            .args(["--proto-redir", HTTPS_ONLY])
            .args(["--progress-bar", "--output"])
            .arg(to)
            .arg(url),
        what,
    )
}

fn first_protocol(url: &str) -> &'static str {
    match url.starts_with(LOCAL_FILE) {
        true => LOCAL_FILE_ONLY,
        false => HTTPS_ONLY,
    }
}

/// `command` run to its end; a start or an exit that failed names `what`.
pub fn run(command: &mut Command, what: &str) -> Result<()> {
    let status = command
        .status()
        .with_context(|| format!("cannot {what}: {:?} did not start", command.get_program()))?;
    if !status.success() {
        bail!(
            "cannot {what}: {:?} exited with {status}",
            command.get_program()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn a_plain_http_address_is_refused_before_anything_is_fetched() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let served = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut request = [0; 1024];
                let _ = stream.read(&mut request);
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("x");
        let fetched = download(&format!("http://127.0.0.1:{port}/x"), &to, "fetch x");
        assert!(fetched.is_err() && !to.exists(), "{fetched:?}");
        // Free the server if curl never came.
        let _ = std::net::TcpStream::connect(("127.0.0.1", port));
        served.join().unwrap();
    }

    #[test]
    fn a_local_file_is_read_and_any_other_address_goes_over_https_only() {
        assert_eq!(first_protocol("file:///tmp/a.zip"), LOCAL_FILE_ONLY);
        assert_eq!(first_protocol("https://example.com/a"), HTTPS_ONLY);
        assert_eq!(first_protocol("http://example.com/a"), HTTPS_ONLY);
        assert_eq!(first_protocol("ftp://example.com/a"), HTTPS_ONLY);
    }
}
