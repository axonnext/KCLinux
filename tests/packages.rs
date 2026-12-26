//! The files that go into the packages agree with the programs: the same names, places and version.
use std::fs;

const APP: &str = "io.github.axonnext.KinoChest";
const LIBEXEC: &str = "/usr/libexec/kinochest";

fn read(path: &str) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// The value of `key` in a menu entry.
fn entry(name: &str, key: &str) -> Option<String> {
    let text = read(&format!("packaging/{name}.desktop"));
    assert!(text.starts_with("[Desktop Entry]\n"), "{name}");
    text.lines()
        .find_map(|line| line.strip_prefix(&format!("{key}=")))
        .map(str::to_owned)
}

#[test]
fn the_desktop_knows_both_windows_by_their_menu_entries() {
    for (name, source) in [
        (APP.to_owned(), "src/KinoChest/MainWindow/mod.rs"),
        (format!("{APP}.Uninstall"), "uninstaller/main.rs"),
    ] {
        assert_eq!(entry(&name, "StartupWMClass").as_deref(), Some(&*name));
        let id = format!("const APP_ID: &str = \"{name}\";");
        assert!(read(source).contains(&id), "{source}");
    }
}

#[test]
fn the_menu_has_kinochest_its_help_and_its_uninstaller() {
    let build = read("packaging/build.sh");
    let uninstaller = read("uninstaller/removal.rs");
    let uninstall = format!("{LIBEXEC}/uninstall");
    for (name, title, program) in [
        (APP.to_owned(), "KinoChest", "kinochest"),
        (format!("{APP}.Help"), "KinoChest Help", "kinochest --guide"),
        (
            format!("{APP}.Uninstall"),
            "Uninstall KinoChest",
            uninstall.as_str(),
        ),
    ] {
        assert_eq!(entry(&name, "Name").as_deref(), Some(title));
        assert_eq!(entry(&name, "Exec").as_deref(), Some(program));
        assert_eq!(entry(&name, "Icon").as_deref(), Some(APP));
        // A copy that a desktop kept is not shown once the program is gone.
        assert!(entry(&name, "TryExec").is_some(), "{name}");
        // The uninstaller deletes those copies.
        assert!(uninstaller.contains(&format!("\"{name}.desktop\"")));
    }
    assert!(read("src/KinoChest/main.rs").contains("const GUIDE: &str = \"--guide\";"));
    let count = fs::read_dir("packaging")
        .unwrap()
        .filter(|file| {
            let name = file.as_ref().unwrap().file_name();
            name.to_str().unwrap().ends_with(".desktop")
        })
        .count();
    assert_eq!(count, 3);
    assert!(build.contains(r#"for entry in "$app" "$app.Help" "$app.Uninstall"; do"#));
    for installed in [
        "bin/kinochest\n",
        "libexec/kinochest/uninstall\n",
        "libexec/kinochest/remove-package\n",
    ] {
        assert!(build.contains(installed), "{installed}");
    }
}

#[test]
fn an_administrator_only_ever_allows_the_removal_of_the_package() {
    let script = read("packaging/remove-package");
    let path = format!("{LIBEXEC}/remove-package");
    assert!(script.contains(&format!("\nscript={path}\n")));
    assert!(script.contains("\n    exec dpkg --purge kinochest\n"));
    assert!(script.contains("\n    exec rpm -e kinochest\n"));
    // It takes no argument.
    for argument in ["$1", "$@", "$*", "${1"] {
        assert!(!script.contains(argument), "{argument}");
    }
    let policy = read(&format!("packaging/{APP}.policy"));
    assert!(policy.contains(&format!("policykit.exec.path\">{path}</annotate>")));
    assert_eq!(policy.matches(">auth_admin</allow_").count(), 3);
    assert!(read("uninstaller/package.rs").contains("const SCRIPT: &str = \"remove-package\";"));
}

#[test]
fn the_instructions_name_the_packages_of_this_version() {
    let name = format!("KinoChest-{}-Linux-x64", env!("CARGO_PKG_VERSION"));
    for file in [
        "README.md",
        "packaging/README.md",
        "Help/getting-started.html",
    ] {
        let text = read(file);
        for kind in ["deb", "rpm"] {
            assert!(text.contains(&format!("{name}.{kind}")), "{file}: {kind}");
        }
        assert_eq!(
            text.matches("-Linux-x64").count(),
            text.matches(&name).count(),
            "{file} names another version"
        );
    }
}
