fn main() {
    // A store that updates the app itself builds it with this. Gradle reads it
    // too, see `gen/android/app/build.gradle.kts`.
    println!("cargo::rerun-if-env-changed=YAPPR_WITHOUT_UPDATES");
    println!("cargo::rustc-check-cfg=cfg(updates)");
    if std::env::var_os("YAPPR_WITHOUT_UPDATES").is_none() {
        println!("cargo::rustc-cfg=updates");
    }
    tauri_build::build()
}
