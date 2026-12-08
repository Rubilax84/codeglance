//! Which forge an `origin` URL is on.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Host {
    GitHub,
    GitLab,
}

/// github.com, or gitlab.com and any host with `gitlab` in its name (a
/// self-hosted one); `None` for the rest.
pub fn host_of(url: &str) -> Option<Host> {
    let host = host_name(url.trim())?.to_ascii_lowercase();
    if host == "github.com" {
        Some(Host::GitHub)
    } else if host == "gitlab.com" || host.contains("gitlab") {
        Some(Host::GitLab)
    } else {
        None
    }
}

/// `https://[user@]host[:port]/path`, `ssh://[user@]host[:port]/path` or
/// the scp form `[user@]host:path`.
fn host_name(url: &str) -> Option<&str> {
    let authority = match url.split_once("://") {
        Some((_, rest)) => rest.split('/').next()?,
        None => url.split(':').next()?,
    };
    let host = authority.rsplit('@').next()?;
    let host = if url.contains("://") {
        host.split(':').next()?
    } else {
        host
    };
    (!host.is_empty()).then_some(host)
}
