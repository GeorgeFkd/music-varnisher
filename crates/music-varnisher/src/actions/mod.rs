use std::{
    fs::{self, DirEntry},
    path::Path,
    todo,
};

use crate::backend::format_is_supported;

pub mod album_tagger;
pub mod cover_art;
pub mod library_repair;
pub mod name_shortener;
pub mod track_sorter;
pub use track_sorter::{TrackSorter, numbered_name};

pub struct RunContext {
    root_dir: String,
}

type SuccessType = String;
type ErrorType = Box<dyn std::error::Error>;
type ResultType = Result<SuccessType, ErrorType>;

pub trait FileAction {
    fn run(ctx: &RunContext, file: &Path) -> ResultType {
        Ok("done!".to_owned())
    }

    fn dry_run(ctx: &RunContext, file: &Path) -> ResultType {
        todo!("not yet implemented")
    }
}

pub trait DirAction {
    fn run(ctx: &RunContext, file: &Path) -> ResultType {
        Ok("done!".to_owned())
    }

    fn dry_run(ctx: &RunContext, file: &Path) -> ResultType {
        todo!("not yet implemented")
    }
}
