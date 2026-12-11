use music_varnisher::actions;
use music_varnisher::backend::ffmpeg_wrapper;
use music_varnisher::backend::id3_wrapper;

fn main() {
    println!("Hello, world!");
    let _ = ffmpeg_wrapper::convert();
}
