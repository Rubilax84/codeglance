//! A hook's setting in the environment, on unless set to an off word:
//! `CODEGLANCE_CLAIM_ON_EDIT`, `CODEGLANCE_ORIENTATION`.

use std::ffi::OsStr;

/// The values of a setting that mean off, in any letter case.
const OFF: &[&str] = &["0", "off", "false", "no"];

/// Whether the setting, as it is set, leaves its part of the hook on.
pub fn switched_on(setting: Option<&OsStr>) -> bool {
    setting
        .and_then(OsStr::to_str)
        .is_none_or(|value| !OFF.iter().any(|off| value.trim().eq_ignore_ascii_case(off)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_is_off_only_with_an_off_word() {
        for off in ["off", "0", "FALSE", " no "] {
            assert!(!switched_on(Some(OsStr::new(off))), "{off}");
        }
        for on in ["on", "1", "yes", ""] {
            assert!(switched_on(Some(OsStr::new(on))), "{on}");
        }
        assert!(switched_on(None));
    }
}
