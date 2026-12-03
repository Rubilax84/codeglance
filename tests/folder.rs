mod support;

use codeglance::repo::{Folder, Root};
use codeglance::tools::Tools;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use support::{counting_outlines, git_in};
use tempfile::TempDir;

/// A folder that is no repository, holding the ones the test makes.
struct TempFolder {
    _dir: TempDir,
    root: PathBuf,
}

impl TempFolder {
    fn new() -> TempFolder {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        TempFolder { _dir: dir, root }
    }

    fn path(&self, path: &str) -> PathBuf {
        self.root.join(path)
    }

    fn write(&self, path: &str, text: &str) -> &Self {
        let full = self.path(path);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, text).unwrap();
        self
    }

    /// A repository at `dir` with `files` committed.
    fn repository(&self, dir: &str, files: &[(&str, &str)]) -> &Self {
        let at = self.path(dir);
        fs::create_dir_all(&at).unwrap();
        git_in(&at, &["init", "-q", "-b", "main"]);
        for (path, text) in files {
            self.write(&format!("{dir}/{path}"), text);
        }
        git_in(&at, &["add", "-A"]);
        git_in(&at, &["commit", "-q", "--no-verify", "-m", "fixture"]);
        self
    }

    fn root(&self) -> Root {
        Root::find(&self.root).unwrap()
    }

    fn tools(&self) -> Tools {
        let parses = Arc::new(AtomicUsize::new(0));
        Tools::new(self.root().source(), counting_outlines(&parses))
    }
}

fn product() -> TempFolder {
    let folder = TempFolder::new();
    folder
        .repository(
            "api",
            &[("src/orders.ts", "export function saveOrder() {}\n")],
        )
        .repository("web", &[("cart.ts", "export function addToCart() {}\n")]);
    folder
}

#[test]
fn a_folder_of_repositories_is_one_whose_paths_start_with_each_repository() {
    let folder = product();
    let root = folder.root();
    assert!(matches!(root, Root::Folder(_)));
    assert_eq!(root.dir(), folder.root);
    assert_eq!(root.repository(), None);

    let tools = folder.tools();
    assert!(
        tools
            .map_file("api/src/orders.ts")
            .unwrap()
            .contains("saveOrder")
    );
    let found = tools.find_symbol("addToCart", None).unwrap();
    assert!(found.contains("web/cart.ts:1"), "{found}");
    let map = tools.map_project("api").unwrap();
    assert!(
        map.contains("dir api") && map.contains("src/orders.ts"),
        "{map}"
    );
    assert!(!map.contains("cart.ts"), "{map}");
    let absolute = folder.path("web/cart.ts");
    assert!(
        tools
            .map_file(absolute.to_str().unwrap())
            .unwrap()
            .contains("addToCart")
    );
}

#[test]
fn inside_a_repository_the_folder_above_it_is_not_looked_at() {
    let folder = product();
    let root = Root::find(&folder.path("api/src")).unwrap();
    assert_eq!(root.repository(), Some(folder.path("api").as_path()));
    assert_eq!(root.dir(), folder.path("api"));
}

#[test]
fn a_folder_with_no_repository_right_under_it_is_refused() {
    let folder = TempFolder::new();
    folder.repository("deep/down", &[("a.ts", "export const a = 1;\n")]);
    folder.write("plain/notes.md", "no git here\n");
    let error = Root::find(&folder.root)
        .err()
        .expect("not a folder of them");
    assert!(
        format!("{error:#}").contains("no directory right under it is one"),
        "{error:#}"
    );
    assert!(Folder::at(&folder.root).is_none());
}

#[test]
fn hidden_directories_symlinks_and_files_are_not_repositories_of_the_folder() {
    let outside = TempFolder::new();
    outside.repository("secret", &[("keys.ts", "export const leaked = 1;\n")]);
    let folder = TempFolder::new();
    folder.repository(".hidden", &[("tucked.ts", "export const tucked = 1;\n")]);
    std::os::unix::fs::symlink(outside.path("secret"), folder.path("link")).unwrap();
    folder.write("notes.git", "a file, not a repository\n");
    assert!(
        Folder::at(&folder.root).is_none(),
        "neither a hidden repository nor a symlink makes a folder of them"
    );

    folder.repository("api", &[("a.ts", "export const shown = 1;\n")]);
    let tools = folder.tools();
    assert!(
        tools
            .find_symbol("shown", None)
            .unwrap()
            .contains("api/a.ts")
    );
    for name in ["tucked", "leaked"] {
        let found = tools.find_symbol(name, None).unwrap();
        assert!(!found.contains(".ts:"), "{name}: {found}");
    }
    for path in [".hidden/tucked.ts", "link/keys.ts"] {
        assert!(tools.map_file(path).is_err(), "{path}");
    }
}

#[test]
fn a_repository_cloned_since_the_start_is_seen_and_a_broken_one_is_left_out() {
    let folder = product();
    let tools = folder.tools();
    folder.repository("docs", &[("guide.ts", "export function guide() {}\n")]);
    assert!(
        tools
            .find_symbol("guide", None)
            .unwrap()
            .contains("docs/guide.ts:1")
    );

    folder.write("broken/.git", "gitdir: /nowhere\n");
    folder.write("broken/lost.ts", "export function lost() {}\n");
    let found = tools.find_symbol("saveOrder", None).unwrap();
    assert!(found.contains("api/src/orders.ts:1"), "{found}");
    assert!(tools.map_file("broken/lost.ts").is_err());
}

#[test]
fn what_a_repository_of_the_folder_ignores_stays_unread() {
    let folder = TempFolder::new();
    folder.repository(
        "api",
        &[
            (".gitignore", ".env\n"),
            ("main.ts", "export const a = 1;\n"),
        ],
    );
    folder.write("api/.env", "TOKEN=secret\n");
    folder.write("loose.ts", "export const loose = 1;\n");
    let tools = folder.tools();
    for path in ["api/.env", "loose.ts", "../outside.ts", "/etc/hosts"] {
        assert!(tools.map_file(path).is_err(), "{path}");
    }
    assert!(tools.map_file("api/main.ts").is_ok());
}

#[test]
fn a_project_of_a_repository_in_the_folder_has_its_root_under_the_repository() {
    let folder = TempFolder::new();
    folder.repository(
        "api",
        &[
            (
                "apps/server/project.json",
                r#"{ "name": "server", "tags": [] }"#,
            ),
            ("apps/server/main.ts", "export function boot() {}\n"),
        ],
    );
    let tools = folder.tools();
    let projects = tools.list_projects().unwrap();
    assert!(projects.contains("api/apps/server"), "{projects}");
    let map = tools.map_project("server").unwrap();
    assert!(
        map.contains("api/apps/server") && map.contains("main.ts"),
        "{map}"
    );
}

fn run(dir: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_codeglance"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap()
}

#[test]
fn the_command_answers_in_a_folder_of_repositories_but_similar_asks_for_one() {
    let folder = product();
    let map = run(&folder.root, &["map", "web"]);
    assert!(map.status.success());
    let stdout = String::from_utf8_lossy(&map.stdout);
    assert!(
        stdout.contains("dir web") && stdout.contains("cart.ts"),
        "{stdout}"
    );

    let similar = run(&folder.root, &["similar", "web/cart.ts"]);
    assert!(!similar.status.success());
    let stderr = String::from_utf8_lossy(&similar.stderr);
    assert!(stderr.contains("run it inside the repository"), "{stderr}");

    let empty = TempFolder::new();
    let nowhere = run(&empty.root, &["map", "."]);
    assert!(!nowhere.status.success());
    let stderr = String::from_utf8_lossy(&nowhere.stderr);
    assert!(
        stderr.contains("no directory right under it is one"),
        "{stderr}"
    );
}
