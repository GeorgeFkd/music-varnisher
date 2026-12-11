use std::path::Path;
use std::process::Command;

#[derive(Debug)]
pub enum FfmpegError {
    Io(std::io::Error),
    Failed(String),
}

impl From<std::io::Error> for FfmpegError {
    fn from(e: std::io::Error) -> Self {
        FfmpegError::Io(e)
    }
}

pub fn convert() -> Result<(), FfmpegError> {
    println!("Hello from ffmpeg wrapper");
    Ok(())
}
