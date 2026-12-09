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
/// Keeps curl from reading the user's `.curlrc`, which could add options
/// to every download: only as curl's first argument.
const NO_CURLRC: &str = "-q";

/// How much a download may be and how long it may take; past either curl
/// stops and the download fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bounds {
    pub bytes: u64,
    pub seconds: u64,
}

/// `url` into `to` over HTTPS only, its first request as much as where it
/// is redirected, within `bounds`; an HTTP error status fails it. A
/// `file://` address (a test serves one) is read as the local file it
/// names.
pub fn download(url: &str, to: &Path, what: &str, bounds: Bounds) -> Result<()> {
    run(&mut command(url, to, bounds), what)
}

fn command(url: &str, to: &Path, bounds: Bounds) -> Command {
    let mut curl = Command::new("curl");
    curl.arg(NO_CURLRC)
        .args(["--fail", "--location", "--proto", first_protocol(url)])
        .args(["--proto-redir", HTTPS_ONLY])
        .arg("--max-filesize")
        .arg(bounds.bytes.to_string())
        .arg("--max-time")
        .arg(bounds.seconds.to_string())
        .args(["--progress-bar", "--output"])
        .arg(to)
        .arg(url);
    curl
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
    use std::time::{Duration, Instant};

    const BOUNDS: Bounds = Bounds {
        bytes: 1000,
        seconds: 1,
    };

    #[test]
    fn curl_reads_no_curlrc_and_is_bounded_in_size_and_time() {
        let curl = command("https://example.com/a", Path::new("to"), BOUNDS);
        let args: Vec<&str> = curl.get_args().map(|a| a.to_str().unwrap()).collect();
        assert_eq!(args[0], NO_CURLRC, "first, or curl reads .curlrc");
        let after = |flag: &str| args[args.iter().position(|a| *a == flag).unwrap() + 1];
        assert_eq!(
            (after("--max-filesize"), after("--max-time")),
            ("1000", "1")
        );
    }

    #[test]
    fn a_download_past_its_size_fails_and_one_within_it_arrives() {
        let dir = tempfile::tempdir().unwrap();
        for (size, arrives) in [(1000, true), (1001, false)] {
            let from = dir.path().join(format!("{size}.bin"));
            std::fs::write(&from, vec![0u8; size]).unwrap();
            let to = dir.path().join("to");
            let url = format!("file://{}", from.display());
            let fetched = download(&url, &to, "fetch", BOUNDS);
            assert_eq!(fetched.is_ok(), arrives, "{size}: {fetched:?}");
        }
    }

    #[test]
    fn a_download_that_never_answers_stops_at_its_time() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let held = std::thread::spawn(move || listener.accept().map(|(stream, _)| stream));
        let dir = tempfile::tempdir().unwrap();
        let started = Instant::now();
        let fetched = download(
            &format!("https://127.0.0.1:{port}/x"),
            &dir.path().join("x"),
            "fetch",
            BOUNDS,
        );
        assert!(fetched.is_err());
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "{:?}",
            started.elapsed()
        );
        drop(held.join());
    }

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
        let fetched = download(
            &format!("http://127.0.0.1:{port}/x"),
            &to,
            "fetch x",
            BOUNDS,
        );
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
