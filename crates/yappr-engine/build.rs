//! Lets this crate's own tests find `libtranscribe` where cargo built it.
//! The app itself gets its rpath from `crates/yappr/build.rs`.
fn main() {
    println!("cargo:rerun-if-env-changed=DEP_TRANSCRIBE_CPP_LIB_DIR");
    if let Ok(dir) = std::env::var("DEP_TRANSCRIBE_CPP_LIB_DIR") {
        println!("cargo:rustc-link-arg=-Wl,-rpath,{dir}");
    }
}
