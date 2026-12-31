use std::{fs, path::Path, process::Command};

fn tool() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_xibtool"));
    command.args([
        "--errors",
        "--warnings",
        "--notices",
        "--output-format",
        "human-readable-text",
        "--platform",
        "iphoneos",
        "--module",
        "Demo",
    ]);
    command
}

fn compile(input: &Path, dir: &Path) {
    let result = tool()
        .arg("--compilation-directory")
        .arg(dir)
        .arg(input)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn localized_link_resolves_controller_before_publishing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("Build/Base.lproj");
    let out = tmp.path().join("App");
    let src = tmp.path().join("Start.storyboard");
    let xml = include_str!("fixtures/Navigation.storyboard");
    let scene = xml.find("<scene sceneID=\"three\"").unwrap();
    fs::write(&src, format!(r#"{}<scene sceneID="three"><objects>
        <viewControllerPlaceholder storyboardName="Navigation" referencedIdentifier="Detail" id="detail" sceneMemberID="viewController"/>
        </objects></scene></scenes></document>"#, &xml[..scene])).unwrap();
    compile(&src, &dir);
    compile(Path::new("tests/fixtures/Navigation.storyboard"), &dir);
    let first = dir.join("Start.storyboardc");
    let second = dir.join("Navigation.storyboardc");
    let link = |inputs: &[&Path]| {
        tool()
            .arg("--link")
            .arg(&out)
            .args(inputs)
            .output()
            .unwrap()
    };
    let missing = link(&[&first]);
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("Navigation"));
    assert!(!out.exists());
    let both = [&first as &Path, &second];
    let result = link(&both);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    for pkg in both {
        for entry in fs::read_dir(pkg).unwrap() {
            let entry = entry.unwrap();
            let dest = out
                .join("Base.lproj")
                .join(pkg.file_name().unwrap())
                .join(entry.file_name());
            assert_eq!(fs::read(dest).unwrap(), fs::read(entry.path()).unwrap());
        }
    }
    assert!(!link(&both).status.success());
}

#[test]
fn directory_compile_and_invalid_link() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    compile(Path::new("tests/fixtures/Panel.xib"), dir);
    assert!(
        fs::read(dir.join("Panel.nib"))
            .unwrap()
            .starts_with(b"NIBArchive")
    );
    compile(Path::new("tests/fixtures/Navigation.storyboard"), dir);
    let input = dir.join("Navigation.storyboardc");
    let output = dir.join("App");
    let link = || {
        tool()
            .arg("--link")
            .arg(&output)
            .arg(&input)
            .output()
            .unwrap()
    };
    fs::remove_file(input.join("Start.nib")).unwrap();
    assert!(!link().status.success());
    assert!(!output.exists());
    fs::write(input.join("Start.nib"), b"broken").unwrap();
    assert!(!link().status.success());
    assert!(!output.exists());
}

#[test]
fn rejects_broken_tables_before_publishing() {
    let dir = tempfile::tempdir().unwrap();
    compile(
        Path::new("tests/fixtures/Navigation.storyboard"),
        dir.path(),
    );
    let pkg = dir.path().join("Navigation.storyboardc");
    let nib = pkg.join("Start.nib");
    let original = fs::read(&nib).unwrap();
    let offset = |i| u32::from_le_bytes(original[i..i + 4].try_into().unwrap()) as usize;
    for (i, bad) in [
        (50, 255),
        (offset(30), 255),
        (offset(38), 255),
        (offset(46), 128),
    ] {
        let mut bytes = original.clone();
        bytes[i] = bad;
        fs::write(&nib, bytes).unwrap();
        let out = dir.path().join("App");
        let result = tool().arg("--link").arg(&out).arg(&pkg).output().unwrap();
        assert!(!result.status.success(), "offset {i}");
        assert!(String::from_utf8_lossy(&result.stderr).contains("Start.nib"));
        assert!(!out.exists());
    }
}
