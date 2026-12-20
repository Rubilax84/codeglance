//! The command line, by job: what it says (`args`), the hook, the stats,
//! the `doctor`, `eval`, `agy-allow`, the model's download, `recall` forwarded to envai, and the
//! commands that look at a repository (`dispatch`).

pub mod agy_allow;
pub use codeglance::args;
pub mod context;
pub mod dispatch;
pub mod doctor;
pub mod eval;
pub mod here;
pub mod hook;
pub mod model;
pub mod recall;
pub mod skill;
pub mod stats;
