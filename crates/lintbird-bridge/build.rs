use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let blood_core_dir = manifest_dir
        .join("../..")
        .join("blood-core")
        .canonicalize()
        .expect("blood-core directory must exist");

    for file in ["package.blood", "package.lock", "core.blood", "ffi.blood"] {
        let p = blood_core_dir.join(file);
        if p.exists() {
            println!("cargo:rerun-if-changed={}", p.display());
        }
    }
    println!("cargo:rerun-if-env-changed=LINTBIRD_BLOOD_LIB_DIR");
    println!("cargo:rerun-if-env-changed=BLOOD_BIN");

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));

    if let Ok(prebuilt) = env::var("LINTBIRD_BLOOD_LIB_DIR") {
        let lib_dir = Path::new(&prebuilt);
        assert!(
            lib_dir.join("liblintbird_core.a").exists(),
            "LINTBIRD_BLOOD_LIB_DIR missing liblintbird_core.a"
        );
        println!("cargo:rustc-link-search=native={}", lib_dir.display());
    } else {
        let blood_bin = env::var("BLOOD_BIN").unwrap_or_else(|_| "blood".to_string());
        let lib_out = out_dir.join("liblintbird_core.a");
        let hdr_out = out_dir.join("lintbird_core.h");
        let mut cmd = Command::new(&blood_bin);
        cmd.current_dir(&blood_core_dir)
            .args([
                "build",
                "lintbird_core",
                "--emit",
                "staticlib",
                "--rt-prefix",
                "lbcore",
                "--emit-header",
            ])
            .arg(&hdr_out)
            .arg("-o")
            .arg(&lib_out);
        if let Ok(target) = env::var("LINTBIRD_BLOOD_TARGET") {
            cmd.args(["--target", &target]);
        }
        let status = cmd.status().expect("failed to execute `blood build`");
        assert!(
            status.success(),
            "`blood build` for lintbird_core staticlib failed"
        );
        println!("cargo:rustc-link-search=native={}", out_dir.display());
    }

    println!("cargo:rustc-link-lib=static=lintbird_core");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "linux" {
        println!("cargo:rustc-link-lib=pthread");
        println!("cargo:rustc-link-lib=dl");
        println!("cargo:rustc-link-lib=m");
    }
}
