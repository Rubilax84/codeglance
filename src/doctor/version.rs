//! This binary's version, from its own build: no network call.

use super::{Check, Probe};

const NAME: &str = "version";

pub struct VersionProbe;

impl Probe for VersionProbe {
    fn check(&self) -> Check {
        Check::ok(NAME, format!("codeglance {}", env!("CARGO_PKG_VERSION")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_is_this_build_s() {
        let check = VersionProbe.check();
        assert_eq!(
            check.detail,
            concat!("codeglance ", env!("CARGO_PKG_VERSION"))
        );
        assert_eq!(check.hint, None);
    }
}
