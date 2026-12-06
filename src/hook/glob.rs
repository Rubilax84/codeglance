//! Globs as a shell or a grep filter reads them, enough for the hooks:
//! `*` for any run of characters, `?` for one, and one pair of braces
//! spread into its choices. Sets (`[...]`) and `**` are not read here.

pub const ANY_RUN: char = '*';
pub const ANY_ONE: char = '?';

/// `glob` with its one pair of braces spread into a glob per choice;
/// `None` for braces that do not close or that nest.
pub fn spread(glob: &str) -> Option<Vec<String>> {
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
pub fn matches(glob: &str, name: &str) -> bool {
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
