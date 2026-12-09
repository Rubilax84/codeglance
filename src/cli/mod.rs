//! The command line, by job: what it says (`args`), the hook, the stats,
//! the model's download, `recall` forwarded to envai, and the commands that look at a repository
//! (`dispatch`).

pub mod args;
pub mod dispatch;
pub mod here;
pub mod hook;
pub mod model;
pub mod recall;
pub mod stats;
