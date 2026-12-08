//! Whether a read was made already: the newest kept read of the same
//! file, unchanged since, that took every line asked for.

use super::record::Record;

pub fn covering<'a>(kept: &'a [Record], asked: &Record) -> Option<&'a Record> {
    kept.iter().rev().find(|record| record.covers(asked))
}
