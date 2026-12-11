use std::{
    fs::{self, DirEntry},
    path::Path,
    todo,
};

use crate::backend::format_is_supported;

pub mod album_tagger;
pub mod name_shortener;
pub mod track_sorter;

pub struct RunContext {
    root_dir: String,
}

type SuccessType = String;
type ErrorType = Box<dyn std::error::Error>;
type ResultType = Result<SuccessType, ErrorType>;

pub fn is_audio_and_supported(file: &Path) -> bool {
    file.is_file()
        && file
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(format_is_supported)
}

pub fn get_only_audio_files(dir: &Path) -> Vec<DirEntry> {
    fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| is_audio_and_supported(&e.path()))
        .collect()
}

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
