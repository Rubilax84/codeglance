//! Whether semantic search has its model: looked for by
//! `ModelLocation::resolve`, the code `search`, `index` and `serve` find it
//! with (`--model`, `--tokenizer`, `$CODEGLANCE_MODEL`, then the defaults).
//! Only whether the files are there: nothing is loaded.

use super::shown_path::shown_path;
use super::{Check, Probe};
use crate::embed::{MODEL_ENV, ModelLocation};
use std::ffi::OsString;
use std::path::PathBuf;

const NAME: &str = "semantic search";
const INSTALL: &str = "codeglance model";
const NOT_OFFERED: &str = "search_code is not offered; every other tool works";

pub struct ModelProbe {
    pub model: Option<PathBuf>,
    pub tokenizer: Option<PathBuf>,
    /// `$CODEGLANCE_MODEL`.
    pub env: Option<OsString>,
    pub home: Option<PathBuf>,
    /// Whether this platform runs the model (`embed::RUNS_HERE`).
    pub runs_here: bool,
}

impl ModelProbe {
    /// Whether a model or tokenizer was named rather than looked for in
    /// its default place.
    fn named(&self) -> bool {
        self.model.is_some()
            || self.tokenizer.is_some()
            || self.env.as_ref().is_some_and(|env| !env.is_empty())
    }
}

impl Probe for ModelProbe {
    fn check(&self) -> Check {
        if !self.runs_here {
            return Check::warn(
                NAME,
                format!("unavailable: the model runs on Core ML, macOS only; {NOT_OFFERED}"),
                "nothing to do on this platform",
            );
        }
        let env = self.env.clone().filter(|env| !env.is_empty());
        let found = ModelLocation::resolve(
            self.model.clone(),
            self.tokenizer.clone(),
            env,
            self.home.clone(),
        );
        let home = self.home.as_deref();
        match (found, self.named()) {
            (Some(location), _) => Check::ok(
                NAME,
                format!(
                    "model {}, tokenizer {}",
                    shown_path(&location.model, home),
                    shown_path(&location.tokenizer, home)
                ),
            ),
            (None, true) => Check::fail(
                NAME,
                format!(
                    "what --model, --tokenizer or {MODEL_ENV} names is not there (an .mlpackage \
                     and its tokenizer.json); {NOT_OFFERED}"
                ),
                format!(
                    "point it at an .mlpackage with tokenizer.json beside it, or unset it and run `{INSTALL}`"
                ),
            ),
            (None, false) => Check::warn(
                NAME,
                format!("no model in ~/.cache/codeglance/coreml; {NOT_OFFERED}"),
                format!("run `{INSTALL}` once (252 MB)"),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doctor::State;
    use crate::embed::default_dir;
    use std::fs;
    use std::path::Path;

    const PACKAGE: &str = "CodeRankEmbed-3c4b608.mlpackage";

    fn probe(home: &Path) -> ModelProbe {
        ModelProbe {
            model: None,
            tokenizer: None,
            env: None,
            home: Some(home.to_path_buf()),
            runs_here: true,
        }
    }

    /// The model and tokenizer where `codeglance model` unpacks them.
    fn installed(home: &Path) {
        let dir = default_dir(home);
        fs::create_dir_all(dir.join(PACKAGE)).unwrap();
        fs::write(dir.join("tokenizer.json"), "{}").unwrap();
    }

    #[test]
    fn the_model_in_its_default_place_is_found_without_loading_it() {
        let home = tempfile::tempdir().unwrap();
        installed(home.path());
        let check = probe(home.path()).check();
        assert_eq!(check.state, State::Ok, "{check:?}");
        assert!(
            check
                .detail
                .starts_with("model ~/.cache/codeglance/coreml/"),
            "{}",
            check.detail
        );
    }

    #[test]
    fn no_model_by_default_is_a_warning_pointing_to_the_download() {
        let home = tempfile::tempdir().unwrap();
        let check = probe(home.path()).check();
        assert_eq!(check.state, State::Warn);
        assert!(check.hint.unwrap().contains(INSTALL));
    }

    #[test]
    fn a_named_model_that_is_not_there_is_a_failure() {
        let home = tempfile::tempdir().unwrap();
        installed(home.path());
        let gone = home.path().join("gone.mlpackage");
        let by_flag = ModelProbe {
            model: Some(gone.clone()),
            ..probe(home.path())
        };
        assert_eq!(
            by_flag.check().state,
            State::Fail,
            "never the default instead"
        );
        let by_env = ModelProbe {
            env: Some(gone.into()),
            ..probe(home.path())
        };
        assert_eq!(by_env.check().state, State::Fail);
        let empty_env = ModelProbe {
            env: Some(OsString::new()),
            ..probe(home.path())
        };
        assert_eq!(
            empty_env.check().state,
            State::Ok,
            "an empty variable names nothing"
        );
        let bare = tempfile::tempdir().unwrap();
        let nothing = ModelProbe {
            env: Some(OsString::new()),
            ..probe(bare.path())
        };
        assert_eq!(nothing.check().state, State::Warn, "nor is it a model gone");
    }

    #[test]
    fn a_named_tokenizer_that_is_not_there_is_a_failure() {
        let home = tempfile::tempdir().unwrap();
        installed(home.path());
        let named = ModelProbe {
            tokenizer: Some(home.path().join("gone.json")),
            ..probe(home.path())
        };
        assert_eq!(
            named.check().state,
            State::Fail,
            "never the default instead"
        );
    }

    #[test]
    fn where_the_model_cannot_run_it_is_said_without_looking() {
        let home = tempfile::tempdir().unwrap();
        installed(home.path());
        let check = ModelProbe {
            runs_here: false,
            ..probe(home.path())
        }
        .check();
        assert_eq!(check.state, State::Warn);
        assert!(check.detail.contains("macOS only"), "{}", check.detail);
    }
}
