use std::path::PathBuf;

pub fn fnv1a(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in text.bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

pub fn deterministic_track_id(folder_id: &str, file_name: &str) -> String {
    format!("{folder_id}-{:016x}", fnv1a(file_name))
}

pub fn deterministic_folder_id(dir: &PathBuf) -> String {
    let path = dir.to_string_lossy().into_owned();
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in path.bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("sub-{hash:016x}")
}
