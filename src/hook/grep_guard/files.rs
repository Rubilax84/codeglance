//! Which files a grep searches when a filter names them by their name:
//! grep's `--include`, ripgrep's `--glob` and `--type`. Each keeps a file
//! whose base name matches one of its globs, so the answer drops the
//! definitions the grep would not have shown. A filter it cannot read
//! that way - a glob with a folder in it, a bracket or an escape, a
//! negated glob, a type it does not know - leaves the grep to run.

/// The globs of ripgrep's types, as `rg --type-list` gives them, for the
/// languages codeglance outlines and the ones a grep beside them is most
/// often narrowed to.
const TYPES: &[(&str, &[&str])] = &[
    ("ts", &["*.cts", "*.mts", "*.ts", "*.tsx"]),
    ("typescript", &["*.cts", "*.mts", "*.ts", "*.tsx"]),
    ("js", &["*.cjs", "*.js", "*.jsx", "*.mjs", "*.vue"]),
    ("rust", &["*.rs"]),
    ("py", &["*.py", "*.pyi"]),
    ("go", &["*.go"]),
    ("swift", &["*.swift"]),
    ("java", &["*.java", "*.jsp", "*.jspx", "*.properties"]),
    (
        "md",
        &[
            "*.markdown",
            "*.md",
            "*.mdown",
            "*.mdwn",
            "*.mdx",
            "*.mkd",
            "*.mkdn",
        ],
    ),
];
/// What a glob may not hold to be read here: a folder, a set of
/// characters, an escape, a negation.
const UNREAD: &[char] = &['/', '[', ']', '\\', '!'];
const ANY_RUN: char = '*';
const ANY_ONE: char = '?';

/// The files a grep keeps; with no glob, every one.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Files {
    /// Each glob with its braces spread out (`*.{ts,tsx}` as two).
    globs: Vec<String>,
}

impl Files {
    /// Keep the files `glob` matches too; `None` for a glob it cannot read.
    pub fn include(&mut self, glob: &str) -> Option<()> {
        if glob.is_empty() || glob.contains(UNREAD) {
            return None;
        }
        self.globs.extend(spread(glob)?);
        Some(())
    }

    /// Keep the files of ripgrep's type `name` too; `None` for a type it
    /// does not know.
    pub fn include_type(&mut self, name: &str) -> Option<()> {
        let (_, globs) = TYPES.iter().find(|(known, _)| *known == name)?;
        self.globs
            .extend(globs.iter().map(|glob| (*glob).to_owned()));
        Some(())
    }

    /// Whether the grep searches `path`.
    pub fn keeps(&self, path: &str) -> bool {
        let name = path.rsplit('/').next().unwrap_or(path);
        self.globs.is_empty() || self.globs.iter().any(|glob| matches(glob, name))
    }
}

/// `glob` with its one pair of braces spread into a glob per choice;
/// `None` for braces that do not close or that nest.
fn spread(glob: &str) -> Option<Vec<String>> {
    let Some(open) = glob.find('{') else {
        return (!glob.contains('}')).then(|| vec![glob.to_owned()]);
    };
    let close = open + glob[open..].find('}')?;
    let (before, choices, after) = (&glob[..open], &glob[open + 1..close], &glob[close + 1..]);
    if choices.contains('{') || after.contains(['{', '}']) {
        return None;
    }
    Some(
        choices
            .split(',')
            .map(|choice| format!("{before}{choice}{after}"))
            .collect(),
    )
}

/// Whether `name` matches `glob`, where `*` stands for any run of
/// characters and `?` for one.
fn matches(glob: &str, name: &str) -> bool {
    let glob: Vec<char> = glob.chars().collect();
    let name: Vec<char> = name.chars().collect();
    let (mut at, mut from) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while from < name.len() {
        match glob.get(at) {
            Some(&ANY_RUN) => {
                star = Some((at, from));
                at += 1;
            }
            Some(&c) if c == ANY_ONE || c == name[from] => {
                at += 1;
                from += 1;
            }
            _ => match star {
                Some((star_at, star_from)) => {
                    at = star_at + 1;
                    from = star_from + 1;
                    star = Some((star_at, star_from + 1));
                }
                None => return false,
            },
        }
    }
    glob[at..].iter().all(|&c| c == ANY_RUN)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(globs: &[&str]) -> Files {
        let mut files = Files::default();
        for glob in globs {
            files.include(glob).unwrap();
        }
        files
    }

    #[test]
    fn a_glob_keeps_the_files_whose_base_name_it_matches() {
        let ts = files(&["*.ts"]);
        assert!(ts.keeps("libs/cart/cart.ts"));
        assert!(ts.keeps("cart.ts"));
        assert!(!ts.keeps("libs/cart/cart.tsx"));
        assert!(
            !ts.keeps("libs/cart.ts/readme.md"),
            "the folder is not the name"
        );
        let spec = files(&["*.spec.?s"]);
        assert!(spec.keeps("a/cart.spec.ts"));
        assert!(spec.keeps("a/cart.spec.js"));
        assert!(!spec.keeps("a/cart.ts"));
        assert!(!spec.keeps("a/cart.spec.tsx"));
        let prefix = files(&["cart*"]);
        assert!(prefix.keeps("libs/cart.ts"), "the base name, not the path");
        assert!(prefix.keeps("cart"), "a star stands for nothing too");
        assert!(!prefix.keeps("libs/basket.ts"));
        let exact = files(&["Cargo.toml"]);
        assert!(exact.keeps("Cargo.toml") && !exact.keeps("Cargo.lock"));
        let star_inside = files(&["a*b*c"]);
        assert!(star_inside.keeps("abc") && star_inside.keeps("aXbYbZc"));
        assert!(!star_inside.keeps("acb"));
    }

    #[test]
    fn several_globs_and_braces_keep_what_any_of_them_matches() {
        let both = files(&["*.ts", "*.rs"]);
        assert!(both.keeps("a.ts") && both.keeps("a.rs") && !both.keeps("a.py"));
        let braces = files(&["*.{ts,tsx}"]);
        assert!(braces.keeps("a.ts") && braces.keeps("a.tsx") && !braces.keeps("a.js"));
        let around = files(&["page.{component,service}.ts"]);
        assert!(around.keeps("x/page.service.ts") && !around.keeps("x/page.state.ts"));
    }

    #[test]
    fn no_glob_keeps_every_file() {
        assert!(Files::default().keeps("anything/at/all.py"));
    }

    #[test]
    fn a_glob_it_cannot_read_is_refused() {
        for glob in [
            "",
            "src/*.ts",
            "!*.spec.ts",
            "*.[jt]s",
            "\\*.ts",
            "*.{ts",
            "*.ts}",
            "*.{t{s,x}}",
            "{a,b}.{c,d}",
        ] {
            assert_eq!(Files::default().include(glob), None, "{glob}");
        }
    }

    #[test]
    fn a_type_keeps_its_files_and_an_unknown_one_is_refused() {
        let mut ts = Files::default();
        ts.include_type("ts").unwrap();
        assert!(ts.keeps("a.ts") && ts.keeps("a.tsx") && ts.keeps("a.mts"));
        assert!(!ts.keeps("a.js"));
        let mut rust = Files::default();
        rust.include_type("rust").unwrap();
        assert!(rust.keeps("src/lib.rs") && !rust.keeps("src/lib.ts"));
        assert_eq!(Files::default().include_type("cobol"), None);
    }
}
