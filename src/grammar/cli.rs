//! `codeglance grammar list|add|remove`: the only commands that put a
//! grammar library on disk or take one away. Hooks and the server never
//! download anything.

use super::manifest::{Entry, Manifest, PLATFORM};
use super::store::{Dirs, Place};
use super::trust;
use anyhow::{Context, Result, anyhow};
use std::path::PathBuf;

#[derive(Debug, clap::Subcommand)]
pub enum Action {
    /// Each language codeglance can load a grammar for: installed or not,
    /// where, and whether one is built for this platform.
    List,
    /// Install a language's grammar, downloaded or from a file, checked
    /// against its pinned SHA-256 before it is placed.
    Add {
        language: String,
        /// A library built by scripts/build-grammars.sh, instead of the download.
        #[arg(long, value_name = "FILE")]
        from: Option<PathBuf>,
    },
    /// Remove a language's grammar from your grammar folder.
    Remove { language: String },
}

pub fn run(action: &Action) -> Result<()> {
    let text = answer(action, &Manifest::builtin(), &Dirs::from_env(), PLATFORM)?;
    println!("{text}");
    Ok(())
}

/// What `action` prints, done on `dirs`.
pub fn answer(
    action: &Action,
    manifest: &Manifest,
    dirs: &Dirs,
    platform: Option<&str>,
) -> Result<String> {
    match action {
        Action::List => Ok(list(manifest, dirs, platform)),
        Action::Add { language, from } => {
            let entry = known(manifest, language)?;
            let (url, sum) = entry
                .build(platform)
                .with_context(|| format!("{} is not available for this platform", entry.name))?;
            let placed = match from {
                Some(file) => dirs.install_from(entry, sum, file)?,
                None => dirs.download(entry, url, sum)?,
            };
            Ok(format!("{} installed: {}", entry.name, placed.display()))
        }
        Action::Remove { language } => {
            let entry = known(manifest, language)?;
            let removed = dirs.remove(entry)?;
            Ok(format!("{} removed: {}", entry.name, removed.display()))
        }
    }
}

fn known<'m>(manifest: &'m Manifest, language: &str) -> Result<&'m Entry> {
    manifest.entry(language).ok_or_else(|| {
        let names: Vec<&str> = manifest
            .grammars
            .iter()
            .map(|e| e.language.as_str())
            .collect();
        anyhow!(
            "no grammar for `{language}`: codeglance has {}",
            names.join(", ")
        )
    })
}

fn list(manifest: &Manifest, dirs: &Dirs, platform: Option<&str>) -> String {
    let mut lines = vec![folders(dirs)];
    for entry in &manifest.grammars {
        let extensions: Vec<String> = entry.extensions.iter().map(|e| format!(".{e}")).collect();
        let label = format!(
            "{} ({}: {})",
            entry.language,
            entry.name,
            extensions.join(" ")
        );
        lines.push(format!("{label}: {}", state(entry, dirs, platform)));
    }
    lines.join("\n")
}

fn folders(dirs: &Dirs) -> String {
    let user = dirs
        .user
        .as_ref()
        .map_or("none (set HOME or CODEGLANCE_GRAMMARS)".to_owned(), |d| {
            d.display().to_string()
        });
    match dirs.shared.as_ref().filter(|dir| dir.is_dir()) {
        Some(shared) => format!(
            "grammars in {user}, and the install's in {}",
            shared.display()
        ),
        None => format!("grammars in {user}"),
    }
}

/// Installed, refused or missing; an installed library is hashed again.
fn state(entry: &Entry, dirs: &Dirs, platform: Option<&str>) -> String {
    let Some((_, sum)) = entry.build(platform) else {
        return format!(
            "not available for this platform ({})",
            platform.unwrap_or("unknown")
        );
    };
    let Some(place) = dirs.locate(entry) else {
        return format!("not installed: codeglance grammar add {}", entry.language);
    };
    let whose = match place {
        Place::User(_) => "",
        Place::Shared(_) => " (the install's)",
    };
    match trust::vet(place.path(), sum) {
        Ok(()) => format!("installed at {}{whose}", place.path().display()),
        Err(why) => format!("refused at {}{whose}: {why}", place.path().display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::sha256;
    use std::fs;
    use std::path::Path;

    const LIBRARY: &[u8] = b"a library";
    const PLATFORM: Option<&str> = Some("aarch64-apple-darwin");

    fn manifest(sum: &str) -> Manifest {
        Manifest::parse(&format!(
            r#"{{"grammars": [{{"language": "csharp", "name": "C#", "source": "tree-sitter-c-sharp",
            "version": "0.24.0", "symbol": "tree_sitter_c_sharp", "abi": 15, "extensions": ["cs"],
            "platforms": {{"aarch64-apple-darwin": {{"url": "https://h/x", "sha256": "{sum}"}},
            "x86_64-apple-darwin": {{"url": "https://h/y"}}}}}}]}}"#
        ))
        .unwrap()
    }

    fn dirs(root: &Path) -> Dirs {
        Dirs {
            user: Some(root.join("user")),
            shared: Some(root.join("shared")),
        }
    }

    fn add(from: &Path) -> Action {
        Action::Add {
            language: "csharp".into(),
            from: Some(from.to_path_buf()),
        }
    }

    fn names(dir: &Path) -> Vec<String> {
        let Ok(entries) = fs::read_dir(dir) else {
            return Vec::new();
        };
        entries
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn add_from_places_a_good_file_and_list_shows_it() {
        let root = tempfile::tempdir().unwrap();
        let (manifest, dirs) = (manifest(&sha256(LIBRARY)), dirs(root.path()));
        let file = root.path().join("built.dylib");
        fs::write(&file, LIBRARY).unwrap();
        let before = answer(&Action::List, &manifest, &dirs, PLATFORM).unwrap();
        assert!(
            before.contains("csharp (C#: .cs): not installed: codeglance grammar add csharp"),
            "{before}"
        );
        let said = answer(&add(&file), &manifest, &dirs, PLATFORM).unwrap();
        let placed = root
            .path()
            .join("user")
            .join(manifest.grammars[0].file_name());
        assert_eq!(said, format!("C# installed: {}", placed.display()));
        assert_eq!(fs::read(&placed).unwrap(), LIBRARY);
        let after = answer(&Action::List, &manifest, &dirs, PLATFORM).unwrap();
        assert!(
            after.contains(&format!("installed at {}", placed.display())),
            "{after}"
        );
    }

    #[test]
    fn add_from_refuses_a_bad_file_and_leaves_nothing() {
        let root = tempfile::tempdir().unwrap();
        let (manifest, dirs) = (manifest(&sha256(LIBRARY)), dirs(root.path()));
        let file = root.path().join("other.dylib");
        fs::write(&file, b"another library").unwrap();
        let refused = answer(&add(&file), &manifest, &dirs, PLATFORM).unwrap_err();
        assert!(
            format!("{refused:#}").contains("nothing was installed"),
            "{refused:#}"
        );
        assert!(names(&root.path().join("user")).is_empty());
    }

    #[test]
    fn add_for_a_platform_without_a_build_or_an_unknown_language_is_refused() {
        let root = tempfile::tempdir().unwrap();
        let (manifest, dirs) = (manifest(&sha256(LIBRARY)), dirs(root.path()));
        let file = root.path().join("built.dylib");
        fs::write(&file, LIBRARY).unwrap();
        let intel = answer(&add(&file), &manifest, &dirs, Some("x86_64-apple-darwin"));
        assert!(
            intel
                .unwrap_err()
                .to_string()
                .contains("not available for this platform")
        );
        let kotlin = Action::Add {
            language: "kotlin".into(),
            from: Some(file),
        };
        let unknown = answer(&kotlin, &manifest, &dirs, PLATFORM).unwrap_err();
        assert!(
            unknown.to_string().contains("codeglance has csharp"),
            "{unknown}"
        );
        let list = answer(&Action::List, &manifest, &dirs, Some("x86_64-apple-darwin")).unwrap();
        assert!(
            list.contains("not available for this platform (x86_64-apple-darwin)"),
            "{list}"
        );
    }

    #[test]
    fn remove_takes_the_users_copy_and_never_the_installs() {
        let root = tempfile::tempdir().unwrap();
        let (manifest, dirs) = (manifest(&sha256(LIBRARY)), dirs(root.path()));
        let remove = Action::Remove {
            language: "csharp".into(),
        };
        let missing = answer(&remove, &manifest, &dirs, PLATFORM).unwrap_err();
        assert_eq!(missing.to_string(), "C# is not installed");
        let shared = root.path().join("shared");
        fs::create_dir_all(&shared).unwrap();
        fs::write(shared.join(manifest.grammars[0].file_name()), LIBRARY).unwrap();
        let theirs = answer(&remove, &manifest, &dirs, PLATFORM).unwrap_err();
        assert!(
            theirs
                .to_string()
                .contains("came with codeglance's install"),
            "{theirs}"
        );
        let file = root.path().join("built.dylib");
        fs::write(&file, LIBRARY).unwrap();
        answer(&add(&file), &manifest, &dirs, PLATFORM).unwrap();
        let removed = answer(&remove, &manifest, &dirs, PLATFORM).unwrap();
        assert!(removed.starts_with("C# removed: "), "{removed}");
        assert!(names(&root.path().join("user")).is_empty());
        let list = answer(&Action::List, &manifest, &dirs, PLATFORM).unwrap();
        assert!(list.contains("(the install's)"), "{list}");
    }

    #[test]
    fn list_shows_a_refused_library_with_why() {
        let root = tempfile::tempdir().unwrap();
        let (manifest, dirs) = (manifest(&sha256(LIBRARY)), dirs(root.path()));
        let user = root.path().join("user");
        fs::create_dir_all(&user).unwrap();
        fs::write(user.join(manifest.grammars[0].file_name()), b"corrupt").unwrap();
        let list = answer(&Action::List, &manifest, &dirs, PLATFORM).unwrap();
        assert!(
            list.contains("refused at") && list.contains("SHA-256"),
            "{list}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn add_refuses_a_folder_others_may_write_and_writes_nothing() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        let (manifest, dirs) = (manifest(&sha256(LIBRARY)), dirs(root.path()));
        let user = root.path().join("user");
        fs::create_dir_all(&user).unwrap();
        fs::set_permissions(&user, fs::Permissions::from_mode(0o777)).unwrap();
        let file = root.path().join("built.dylib");
        fs::write(&file, LIBRARY).unwrap();
        let refused = answer(&add(&file), &manifest, &dirs, PLATFORM).unwrap_err();
        assert!(
            refused.to_string().contains("would be refused"),
            "{refused}"
        );
        assert!(names(&user).is_empty());
    }
}
