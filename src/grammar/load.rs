//! The one place codeglance runs code it did not compile: a grammar's
//! shared library, opened only after `trust::vet` passed it. This module is
//! one of the crate's two unsafe modules (the other is
//! `embed::coreml::ffi`).
#![allow(unsafe_code)]

use super::trust::abi_supported;
use libloading::Library;
use std::path::Path;
use tree_sitter::Language;
use tree_sitter_language::LanguageFn;

/// The signature of `tree_sitter_<name>`: `const TSLanguage *(void)`.
type GrammarFn = unsafe extern "C" fn() -> *const ();

/// The grammar `symbol` of the library at `path`. A grammar it gives is
/// kept loaded for the rest of the process, since the `Language` points
/// into it; one of an ABI tree-sitter cannot read is unloaded and refused.
pub fn open(path: &Path, symbol: &str) -> Result<Language, String> {
    // SAFETY: opening a library runs its initialisers. The caller has just
    // checked that its bytes are the ones the manifest pins for this
    // platform, built by scripts/build-grammars.sh from a tree-sitter
    // grammar's generated `parser.c` and `scanner.c`, which have none, and
    // that only this user or root can have replaced it since.
    let library = unsafe { Library::new(path) }.map_err(|e| format!("cannot load it: {e}"))?;
    // SAFETY: a tree-sitter grammar exports `symbol` with exactly
    // `GrammarFn`'s signature. The pointer is copied out of the borrow and
    // used only while the library stays loaded (below, for the process).
    let function: GrammarFn = *unsafe { library.get::<GrammarFn>(symbol) }
        .map_err(|e| format!("it has no `{symbol}`: {e}"))?;
    // SAFETY: `function` is a language function the tree-sitter CLI
    // generated (the pinned library's own), which `from_raw` requires.
    let language = Language::new(unsafe { LanguageFn::from_raw(function) });
    let abi = language.abi_version();
    if !abi_supported(abi) {
        drop(language);
        drop(library);
        return Err(format!(
            "its grammar is ABI {abi}, which this tree-sitter does not read"
        ));
    }
    // Never unloaded: every copy of `language` points into it.
    std::mem::forget(library);
    Ok(language)
}
