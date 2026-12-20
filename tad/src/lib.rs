//! tad: a transparent database of text files in git. Each table is a file of JSON lines; each
//! repository declares its tables as data - fields, types, required, allowed values, patterns - and
//! tad checks every row against the declaration. Declarations follow Frictionless Data's Table
//! Schema; the format is JSON Lines. A schema written in SQL can be translated into a declaration;
//! anything the translation does not recognise is refused, never dropped.
//!
//! The library, by purpose: `declaration` says what a base is; `check` and `rules` hold its rows to
//! it; `edit` changes rows only where every rule still holds; `rows` is the one reader and the one writer
//! of a table's file, `whole` the one way a file is written (whole, then renamed into place);
//! `from_sql` translates a schema in SQL; `calendar` gives the day; `tools` is
//! where tad keeps and installs the tools it runs, below the modules that name them; `base` says where a
//! base keeps its files, once; `contract` declares tad's command line, which the library reads where it must
//! (the words a statement's parameter may not take). Everything is re-exported here.
pub mod base;
pub mod contract;
pub mod export;
pub mod fmt;
pub mod init;
pub mod sql;
pub mod statements;
pub mod view;

mod calendar;
mod check;
mod declaration;
mod edit;
mod from_sql;
mod rows;
mod rules;
mod tools;
mod whole;

pub use calendar::today;
pub use check::{check, check_row};
pub use declaration::{
    name_field, AppearsIn, Declaration, Field, NoMirror, Reference, Rules, Site, Table, UniqueIds,
    DECLARATION_SCHEMA_FILE,
};
pub use edit::{canon, set};
pub use from_sql::from_sql;
pub use rows::canonical_line;
pub use rules::check_rules;
