// SPDX-License-Identifier: GPL-3.0-only
const MAIN_WINDOW: &str = "src/KinoChest/MainWindow/MainWindow.slint";
const UNINSTALLER: &str = "uninstaller/window.slint";

fn main() {
    embed_help().expect("Could not bundle KinoChest Help");
    stage_title_data().expect("Could not stage the title reference data");
    slint_build::compile(MAIN_WINDOW)
        .unwrap_or_else(|error| panic!("Failed to compile the Slint UI ({MAIN_WINDOW}): {error}"));
    compile_uninstaller();
}

// Slint keeps one window for `include_modules`. The uninstaller includes its own by name.
fn compile_uninstaller() {
    use std::{env, path::PathBuf};
    let folder = |name| PathBuf::from(env::var_os(name).expect("Cargo build directory"));
    let files = slint_build::compile_with_output_path(
        folder("CARGO_MANIFEST_DIR").join(UNINSTALLER),
        folder("OUT_DIR").join("uninstaller.rs"),
        slint_build::CompilerConfiguration::new(),
    )
    .unwrap_or_else(|error| panic!("Failed to compile the Slint UI ({UNINSTALLER}): {error}"));
    for file in files {
        println!("cargo:rerun-if-changed={}", file.display());
    }
}

// The package installs this in the share folder beside that of the program. Stage it for `cargo run`,
// where the program is in target/debug and its share folder is target/share.
fn stage_title_data() -> std::io::Result<()> {
    use std::{fs, io, path::PathBuf};
    const TABLE: &str = "resources/region-codes.axn2";
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo build directory"));
    let target = out
        .ancestors()
        .find(|p| p.file_name().is_some_and(|s| s == "build"))
        .and_then(|p| p.parent()?.parent())
        .ok_or_else(|| {
            io::Error::other("Cannot locate the Cargo output directory for title data")
        })?;
    let folder = target.join("share/kinochest");
    fs::create_dir_all(&folder)?;
    let staged = folder.join("region-codes.axn2");
    println!("cargo:rerun-if-changed={TABLE}");
    // A deleted or replaced staged copy should be repaired on the next build.
    println!("cargo:rerun-if-changed={}", staged.display());
    let bytes = fs::read(TABLE)?;
    if fs::read(&staged).ok().as_ref() != Some(&bytes) {
        fs::write(staged, &bytes)?;
    }
    Ok(())
}

// Embed the guide, so that KinoChest can open its own pages wherever it is.
fn embed_help() -> std::io::Result<()> {
    use std::{fs, io, path::PathBuf};
    println!("cargo:rerun-if-changed=KCL_Help.html");
    println!("cargo:rerun-if-changed=Help");
    let mut files = Vec::new();
    for entry in fs::read_dir("Help")? {
        let entry = entry?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| io::Error::other("Invalid Help filename"))?;
        let valid = name.split_once('.').is_some_and(|(stem, ext)| {
            !stem.is_empty()
                && stem
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
                && matches!(ext, "html" | "css" | "js" | "png")
        });
        if !valid || !entry.file_type()?.is_file() {
            return Err(io::Error::other(format!(
                "Unexpected entry in Help: {name}"
            )));
        }
        files.push(name);
    }
    if !files.iter().any(|name| name.ends_with(".html")) {
        return Err(io::Error::other("No Help topics found"));
    }
    files.sort_unstable();
    let mut manifest = String::from("&[\n");
    for name in files {
        manifest.push_str(&format!(
            "(\"Help/{name}\", include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/Help/{name}\")) as &[u8]),\n"
        ));
    }
    manifest.push(']');
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo build directory"));
    fs::write(out.join("help_files.rs"), manifest)
}
