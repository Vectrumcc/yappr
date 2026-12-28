//! Makes the binary find `libtranscribe`: in `lib/` beside it once installed,
//! or where cargo built it during development. The CPU and GPU modules sit in
//! the same folder. `scripts/package.sh` reads the path from `native-libs`.
use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-env-changed=DEP_TRANSCRIBE_CPP_RUNTIME_DIR");
    println!("cargo:rerun-if-env-changed=YAPPR_RELEASE");
    println!("cargo:rustc-link-arg-bins=-Wl,-rpath,$ORIGIN/lib:$ORIGIN/../lib/yappr");
    let Ok(dir) = env::var("DEP_TRANSCRIBE_CPP_RUNTIME_DIR") else {
        return;
    };
    let modules = env::var("DEP_TRANSCRIBE_CPP_MODULE_DIR").unwrap_or_else(|_| dir.clone());
    // Packaged builds must not carry the build machine's paths.
    if env::var_os("YAPPR_RELEASE").is_none() {
        println!("cargo:rustc-link-arg=-Wl,-rpath,{dir}");
    }
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    fs::write(out.join("native-libs"), format!("{dir}\n{modules}\n")).unwrap();
}
