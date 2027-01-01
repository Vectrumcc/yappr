use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::Command,
};

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "android") {
        bring_engine().expect("the speech engine gets into the app");
    }
    tauri_build::build()
}

/// Puts the libraries of the speech engine where Gradle looks for them. Phones
/// with 32 bits have none, see docs/decisions.md.
fn bring_engine() -> io::Result<()> {
    println!("cargo:rerun-if-env-changed=DEP_TRANSCRIBE_CPP_RUNTIME_DIR");
    println!("cargo:rerun-if-env-changed=DEP_TRANSCRIBE_CPP_MODULE_DIR");
    println!("cargo:rerun-if-env-changed=NDK_HOME");
    let (abi, triple) = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => ("arm64-v8a", "aarch64-linux-android"),
        Ok("x86_64") => ("x86_64", "x86_64-linux-android"),
        _ => return Ok(()),
    };
    let folder = |name: &str| {
        let folder = env::var_os(name).map(PathBuf::from);
        folder.ok_or_else(|| io::Error::other(format!("{name} is missing")))
    };
    let mut libraries = Vec::new();
    for from in [
        folder("DEP_TRANSCRIBE_CPP_RUNTIME_DIR")?,
        folder("DEP_TRANSCRIBE_CPP_MODULE_DIR")?,
    ] {
        for file in fs::read_dir(from)? {
            let file = file?.path();
            if file.extension().is_some_and(|e| e == "so") && worth_it(&file) {
                libraries.push(file);
            }
        }
    }
    let hosts = folder("NDK_HOME")?.join("toolchains/llvm/prebuilt");
    let tools = fs::read_dir(hosts)?.next().transpose()?;
    let tools = tools.ok_or_else(|| io::Error::other("the NDK has no tools"))?;
    let tools = tools.path();
    libraries.push(tools.join(format!("sysroot/usr/lib/{triple}/libc++_shared.so")));

    let into = Path::new(&env::var("CARGO_MANIFEST_DIR").expect("cargo says where this is"))
        .join("gen/android/app/src/main/jniLibs")
        .join(abi);
    fs::create_dir_all(&into)?;
    for library in libraries {
        let target = into.join(library.file_name().unwrap_or_default());
        let _ = fs::remove_file(&target);
        // They come with everything a debugger could want.
        let strip = Command::new(tools.join("bin/llvm-strip"))
            .args(["--strip-unneeded", "-o"])
            .args([&target, &library])
            .status()?;
        if !strip.success() {
            return Err(io::Error::other("llvm-strip failed"));
        }
        // Brought again if it's gone. With a new time, it would be brought
        // with every build.
        let built = fs::metadata(&library)?.modified()?;
        fs::File::options()
            .append(true)
            .open(&target)?
            .set_modified(built)?;
        println!("cargo:rerun-if-changed={}", target.display());
    }
    println!("cargo:rerun-if-changed=build.rs");
    Ok(())
}

/// Each module makes the app larger. Phones with ARMv9 can use the one for
/// ARMv8.6, which has the instructions that matter most for models in this
/// format, and hardly any phone needs the one without half floats.
fn worth_it(library: &Path) -> bool {
    let name = library.file_name().unwrap_or_default().to_string_lossy();
    !name.contains("android_armv9") && !name.contains("android_armv8.2_1")
}
