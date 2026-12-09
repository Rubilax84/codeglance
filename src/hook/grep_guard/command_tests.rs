use super::*;

const HOME: &str = "/home/me";

/// The first search of `command`, its pattern and its paths.
fn read(command: &str) -> Option<(String, String)> {
    searches(command, Some(Path::new(HOME)))
        .into_iter()
        .next()
        .map(|s| {
            let paths: Vec<String> = s
                .paths
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect();
            (s.patterns.join("|"), paths.join(" "))
        })
}

fn found(pattern: &str, path: &str) -> Option<(String, String)> {
    Some((pattern.to_owned(), path.to_owned()))
}

#[test]
fn each_grep_gives_its_pattern_and_its_path() {
    let cases = [
        (r#"grep -rn "class Cart" src"#, found("class Cart", "src")),
        ("rg 'fn total'", found("fn total", "")),
        (
            "grep -rn -e 'fn a' -e 'fn b' src",
            found("fn a|fn b", "src"),
        ),
        (
            "rg --regexp 'fn a' -e 'fn b' src",
            found("fn a|fn b", "src"),
        ),
        ("egrep -r 'class Cart' .", found("class Cart", ".")),
        ("ag 'class Cart' lib", found("class Cart", "lib")),
        (
            "git grep -n 'class Cart' -- apps",
            found("class Cart", "apps"),
        ),
        (
            "/usr/bin/grep -e 'class Cart' -r src",
            found("class Cart", "src"),
        ),
        ("grep --regexp='class Cart' src", found("class Cart", "src")),
        ("grep --regexp 'class Cart' src", found("class Cart", "src")),
        ("rg -eclass src", found("class", "src")),
        (
            "LC_ALL=C time grep -rn 'class Cart'",
            found("class Cart", ""),
        ),
    ];
    for (command, want) in cases {
        assert_eq!(read(command), want, "{command}");
    }
}

#[test]
fn an_option_s_value_is_not_the_pattern_whichever_way_it_is_given() {
    let cases = [
        ("grep -A 3 -rn 'class Cart' src", found("class Cart", "src")),
        ("grep -rnA3 'class Cart' src", found("class Cart", "src")),
        ("grep -rnA 3 'class Cart' src", found("class Cart", "src")),
        (
            "grep -rn --color 'class Cart' src",
            found("class Cart", "src"),
        ),
        ("grep -r 'class Cart' src", found("class Cart", "src")),
        ("rg -r x 'class Cart' src", found("class Cart", "src")),
        ("rg -M 80 'class Cart' src", found("class Cart", "src")),
        ("rg -j 2 'class Cart' src", found("class Cart", "src")),
        (
            "rg --max-count 1 'class Cart' src",
            found("class Cart", "src"),
        ),
        ("grep -E 'class Cart' src", found("class Cart", "src")),
        ("grep -- -class src", found("-class", "src")),
        (
            "grep -rn 'class Cart' apps libs",
            found("class Cart", "apps libs"),
        ),
        ("grep -m 1 -r 'class Cart' lib", found("class Cart", "lib")),
        ("git grep -A 2 'class Cart'", found("class Cart", "")),
    ];
    for (command, want) in cases {
        assert_eq!(read(command), want, "{command}");
    }
}

#[test]
fn plain_cds_lead_to_the_path_and_pipes_may_follow() {
    assert_eq!(
        read("cd apps && rg 'class Cart'"),
        found("class Cart", "apps")
    );
    assert_eq!(
        read("cd apps && cd shop && grep -rn 'class Cart' src | head -5 | sort"),
        found("class Cart", "apps/shop/src")
    );
    assert_eq!(
        read("grep -rn 'class Cart' src 2>/dev/null | head"),
        found("class Cart", "src")
    );
    assert_eq!(
        read("grep -rn 'class Cart' src | tail -2 | cat"),
        found("class Cart", "src")
    );
    assert_eq!(
        read("rg -L 'class Cart' src | /usr/bin/sort"),
        found("class Cart", "src"),
        "ripgrep's -L follows links"
    );
    assert_eq!(
        read("grep -rn 'class Cart' src 2>&1 | head"),
        found("class Cart", "src")
    );
    assert_eq!(
        read("grep -rn 'class Cart' src\n"),
        found("class Cart", "src")
    );
}

/// The files the first search of `command` keeps, of `paths`.
fn kept<'a>(command: &str, paths: &[&'a str]) -> Vec<&'a str> {
    let search = searches(command, None).into_iter().next().expect(command);
    paths
        .iter()
        .copied()
        .filter(|path| search.files.keeps(path))
        .collect()
}

#[test]
fn a_filter_naming_the_files_comes_with_the_search() {
    let paths = ["a/cart.ts", "a/cart.tsx", "a/cart.spec.ts", "a/cart.py"];
    let cases: [(&str, &[&str]); 9] = [
        ("grep -rn 'class Cart' .", &paths),
        (
            "grep -rn --include='*.ts' 'class Cart' .",
            &["a/cart.ts", "a/cart.spec.ts"],
        ),
        (
            "grep -rn --include '*.spec.ts' 'class Cart' .",
            &["a/cart.spec.ts"],
        ),
        (
            "grep -r --include='*.ts' --include='*.py' 'class Cart' a",
            &["a/cart.ts", "a/cart.spec.ts", "a/cart.py"],
        ),
        ("rg -g '*.tsx' 'class Cart'", &["a/cart.tsx"]),
        (
            "rg --glob='*.{ts,tsx}' 'class Cart'",
            &["a/cart.ts", "a/cart.tsx", "a/cart.spec.ts"],
        ),
        ("rg -tpy 'class Cart'", &["a/cart.py"]),
        (
            "rg -n --type ts 'class Cart'",
            &["a/cart.ts", "a/cart.tsx", "a/cart.spec.ts"],
        ),
        ("rg --type=py -n 'class Cart' src", &["a/cart.py"]),
    ];
    for (command, want) in cases {
        assert_eq!(kept(command, &paths), want, "{command}");
    }
    assert_eq!(
        read("rg -t ts -g '*.ts' 'class Cart' src"),
        found("class Cart", "src"),
        "a filter's value is not the pattern nor a path"
    );
    assert_eq!(
        read("grep -rn --include '*.ts' 'class Cart' src"),
        found("class Cart", "src")
    );
}

#[test]
fn what_it_cannot_read_is_left_alone() {
    for command in [
        "ls",
        "",
        "grep",
        "grep -rn",
        "grep -A",
        "grep --context",
        "cat x | grep 'class Cart'",
        "grep 'class Cart' src > out",
        "grep \"$NAME\" src",
        "grep -f patterns src",
        "grep --file=patterns src",
        "grep -rv 'class Cart' src",
        "grep --invert-match 'class Cart' src",
        "cd - && grep 'class Cart'",
        "cd a b && grep 'class Cart'",
        "cd $HOME && grep 'class Cart'",
        "ls | cd a && grep 'class Cart'",
        "cd a | cd b && grep 'class Cart'",
        "cd a | grep 'class Cart'",
        "git log -S 'class Cart'",
        "rg -T ts 'class Cart'",
        "rg --type-not ts 'class Cart'",
        "rg --iglob '*.ts' 'class Cart'",
        "rg -g '!*.spec.ts' 'class Cart'",
        "rg -g 'src/*.ts' 'class Cart'",
        "rg --type cobol 'class Cart'",
        "rg --include '*.ts' 'class Cart'",
        "grep -r --glob '*.ts' 'class Cart' .",
        "grep -r --type ts 'class Cart' .",
        "grep -r --include='*.[jt]s' 'class Cart' .",
        "grep -r --exclude='*.spec.ts' 'class Cart' .",
        "grep -r --exclude-dir dist 'class Cart' .",
        "rg --max-depth 1 'class Cart'",
        "ag -G 'ts$' 'class Cart' lib",
        "ag -g cart",
        "ag --file-search-regex ts 'class Cart'",
        "grep -rL 'class Cart' src",
        "grep -rc 'class Cart' src",
        "grep -rq 'class Cart' src",
        "grep --files-without-match 'class Cart' src",
        "grep --count 'class Cart' src",
        "rg --count-matches 'class Cart'",
        "rg -c 'class Cart'",
        "rg -q 'class Cart'",
        "rg --quiet 'class Cart'",
        "ag --silent 'class Cart'",
        "rg --files 'class Cart'",
        "ag -L 'class Cart'",
        "ag -c 'class Cart'",
        "grep -rl 'class Cart' src | xargs wc -l",
        "grep -rn 'class Cart' src | grep spec",
        "grep -rn 'class Cart' src | wc -l",
        "grep -rn 'class Cart' src | head -3 | wc -l",
        "echo grep 'class Cart'",
    ] {
        assert_eq!(read(command), None, "{command}");
    }
}

#[test]
fn a_grep_among_other_commands_is_read_with_the_cds_before_it() {
    let cases = [
        (
            "cd ~/work/shop && grep -n -A22 'export function total' src/a.ts; cat b.ts",
            found("export function total", "/home/me/work/shop/src/a.ts"),
        ),
        ("cd ~ && rg 'class Cart'", found("class Cart", "/home/me")),
        ("cd ~/ && rg 'class Cart'", found("class Cart", "/home/me")),
        (
            "cd /srv/shop && rg 'class Cart' src",
            found("class Cart", "/srv/shop/src"),
        ),
        (
            "sed -n 1,9p a.ts; cd apps && grep -rn 'class Cart' . | head -3; git diff",
            found("class Cart", "apps/."),
        ),
        (
            "grep -rn 'Cart' src | wc -l; grep -rn 'class Cart' lib",
            found("class Cart", "lib"),
        ),
        ("grep 'class Cart' src && ls", found("class Cart", "src")),
        ("ls || grep 'class Cart' src", found("class Cart", "src")),
        (
            "echo x | wc -l; grep 'class Cart' src",
            found("class Cart", "src"),
        ),
    ];
    for (command, want) in cases {
        assert_eq!(read(command), want, "{command}");
    }
    let all: Vec<String> = searches(
        "grep -rn 'Cart' src | wc -l; grep -rn 'class Cart' lib | head",
        None,
    )
    .into_iter()
    .map(|search| search.patterns.join("|"))
    .collect();
    assert_eq!(all, ["class Cart"], "a grep piped on to wc is not read");
}

#[test]
fn each_program_reads_its_pattern_in_the_dialect_its_options_say() {
    let dialect = |command: &str| searches(command, None).first().map(|s| s.dialect);
    let cases = [
        ("grep -rn 'fn a' src", Dialect::Basic),
        ("grep -rnE 'fn a' src", Dialect::Extended),
        ("grep --extended-regexp 'fn a' src", Dialect::Extended),
        ("grep -P 'fn a' src", Dialect::Extended),
        ("grep -rF 'fn a' src", Dialect::Fixed),
        ("grep --fixed-strings 'fn a' src", Dialect::Fixed),
        ("grep -E -G 'fn a' src", Dialect::Basic),
        ("grep -F --basic-regexp 'fn a' src", Dialect::Basic),
        ("egrep 'fn a' src", Dialect::Extended),
        ("fgrep 'fn a' src", Dialect::Fixed),
        ("git grep -E 'fn a'", Dialect::Extended),
        ("git grep 'fn a'", Dialect::Basic),
        ("rg 'fn a' src", Dialect::Extended),
        ("rg -E utf8 'fn a' src", Dialect::Extended),
        ("rg -F 'fn a' src", Dialect::Fixed),
        ("rg --fixed-strings 'fn a' src", Dialect::Fixed),
        ("rg -P 'fn a' src", Dialect::Extended),
        ("ag -s 'fn a' src", Dialect::Extended),
        ("ag -sQ 'fn a' src", Dialect::Fixed),
        ("ag -s --literal 'fn a' src", Dialect::Fixed),
    ];
    for (command, want) in cases {
        assert_eq!(dialect(command), Some(want), "{command}");
    }
    let patterns = |command: &str| searches(command, None).remove(0).patterns;
    assert_eq!(patterns("grep -e 'fn a' -e 'fn b' src"), ["fn a", "fn b"]);
    assert_eq!(
        patterns("rg --regexp='fn a' -e'fn b' src"),
        ["fn a", "fn b"]
    );
}

#[test]
fn lines_around_each_match_ask_for_the_body_and_none_does_not() {
    let context = |command: &str| {
        searches(command, Some(Path::new(HOME)))
            .first()
            .map(|search| search.context)
    };
    for asks in [
        "grep -n -A 20 'fn total' src",
        "grep -nA20 'fn total' src",
        "grep -B3 'fn total' src",
        "rg -C 5 'fn total' src | head -40",
        "rg --context=5 'fn total'",
        "grep --after-context 9 'fn total' src",
        "ag -s --before-context=2 'fn total'",
        "grep -A 0 -B 2 'fn total' src",
    ] {
        assert_eq!(context(asks), Some(true), "{asks}");
    }
    for not in [
        "grep -rn 'fn total' src",
        "grep -n 'fn total' src | head -5",
        "grep -A 0 'fn total' src",
        "rg --context=0 'fn total'",
        "grep -m 3 'fn total' src",
    ] {
        assert_eq!(context(not), Some(false), "{not}");
    }
}

#[test]
fn a_search_is_alone_only_beside_its_cds_and_its_pipes() {
    let alone = |command: &str| {
        searches(command, Some(Path::new(HOME)))
            .first()
            .map(|search| search.alone)
    };
    assert_eq!(alone("grep -rn 'class Cart' src"), Some(true));
    assert_eq!(
        alone("cd a && cd ~/b && grep -rn 'class Cart' src | head -3 | sort"),
        Some(true)
    );
    assert_eq!(alone("grep -rn 'class Cart' src\n"), Some(true));
    assert_eq!(alone("grep -rn 'class Cart' src; ls"), Some(false));
    assert_eq!(alone("ls && grep -rn 'class Cart' src"), Some(false));
    assert_eq!(alone("cat a | wc; grep -rn 'class Cart' src"), Some(false));
}

#[test]
fn nothing_after_a_cd_it_cannot_follow_is_read() {
    for command in [
        "cd ~other && grep 'class Cart'",
        "cd ~/$DIR && grep 'class Cart'",
        "cd ~/a b && grep 'class Cart'",
        "cd ~ x && grep 'class Cart'",
        "cd && grep 'class Cart'",
        "grep -rn 'Cart' src; cd - && grep 'class Cart' src",
    ] {
        let patterns: Vec<String> = searches(command, Some(Path::new(HOME)))
            .into_iter()
            .map(|search| search.patterns.join("|"))
            .filter(|pattern| pattern.contains("class"))
            .collect();
        assert!(patterns.is_empty(), "{command}: {patterns:?}");
    }
    assert_eq!(
        read("(cd apps && grep -rn 'class Cart' .)"),
        None,
        "a cd in a subshell"
    );
}

#[test]
fn a_grep_whose_lines_a_substitution_takes_is_not_read() {
    for command in [
        "f=$(grep -rl 'class Cart' src); echo $f",
        "diff <(grep -rn 'class Cart' a) <(grep -rn 'class Cart' b)",
        "tee >(grep 'class Cart') < notes",
        "echo $(ls; grep -rn 'class Cart' src)",
    ] {
        assert_eq!(read(command), None, "{command}");
    }
    assert_eq!(
        read("x=$(cd apps && pwd); grep -rn 'class Cart' src"),
        found("class Cart", "src"),
        "a cd inside a substitution moves nothing after it"
    );
    assert_eq!(
        read("(grep -rn 'class Cart' src)"),
        found("class Cart", "src"),
        "a subshell's lines are shown"
    );
    assert_eq!(
        searches("cd ~ && grep 'class Cart'", None),
        [],
        "no home to go to"
    );
}

#[test]
fn a_match_that_ignores_case_is_not_read_and_one_that_does_not_is() {
    for command in [
        "grep -rni 'class Cart' src",
        "grep -ry 'class Cart' src",
        "grep --ignore-case 'class Cart' src",
        "git grep -i 'class Cart'",
        "rg -i 'class Cart'",
        "rg -s -i 'class Cart'",
        "rg -S 'fn total'",
        "rg --smart-case 'fn total\\S'",
        "rg -S -e 'class Cart' -e 'fn total'",
        "ag 'fn total'",
        "ag -s -S 'fn total'",
        "ag -i 'class Cart'",
        "grep -e 'class Cart' -i src",
    ] {
        assert_eq!(read(command), None, "{command}");
    }
    for command in [
        "grep -rn 'class Cart' src",
        "grep -i --no-ignore-case 'class Cart' src",
        "grep -rns 'fn total' src",
        "rg 'fn total' src",
        "rg -i -s 'fn total' src",
        "rg -S 'class Cart' src",
        "ag 'class Cart' src",
        "ag -s 'fn total' src",
        "ag -i --case-sensitive 'fn total' src",
    ] {
        assert!(read(command).is_some(), "{command}");
    }
}

#[test]
fn a_match_of_whole_words_is_told() {
    let words = |command: &str| {
        searches(command, Some(Path::new(HOME)))
            .first()
            .map(|search| search.whole_words)
    };
    assert_eq!(words("grep -rnw 'class Cart' src"), Some(true));
    assert_eq!(words("rg --word-regexp 'class Cart'"), Some(true));
    assert_eq!(words("ag -w 'class Cart'"), Some(true));
    assert_eq!(words("grep -rn 'class Cart' src"), Some(false));
}

#[test]
fn a_search_of_the_files_git_ignores_is_told() {
    let ignored = |command: &str| {
        searches(command, Some(Path::new(HOME)))
            .first()
            .map(|search| search.ignored)
    };
    for command in [
        "grep -rn 'class Cart' src",
        "grep -Rn 'class Cart' src",
        "egrep -rn 'class Cart' src",
        "fgrep -rn 'class Cart' src",
        "rg --no-ignore 'class Cart' src",
        "rg --no-ignore-vcs 'class Cart' src",
        "rg -u 'class Cart' src",
        "rg -uu 'class Cart' src",
        "rg -nL 'class Cart' src",
        "rg --follow 'class Cart' src",
        "rg --unrestricted 'class Cart' src",
        "ag -u 'class Cart' src",
        "ag -U 'class Cart' src",
        "ag --skip-vcs-ignores 'class Cart' src",
        "git grep --no-index 'class Cart' src",
        "git grep --untracked --no-exclude-standard 'class Cart' src",
    ] {
        assert_eq!(ignored(command), Some(true), "{command}");
    }
    for command in [
        "rg 'class Cart' src",
        "rg -n --hidden 'class Cart' src",
        "ag 'class Cart' src",
        "git grep -n 'class Cart' src",
        "git grep --untracked 'class Cart' src",
    ] {
        assert_eq!(ignored(command), Some(false), "{command}");
    }
}
