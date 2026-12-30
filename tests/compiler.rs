use sha2::{Digest, Sha256};
use std::{fs, path::Path, process::Command};

fn run(input: &Path, output: &Path, ok: bool) {
    let result = Command::new(env!("CARGO_BIN_EXE_xapp-ibtool"))
        .arg("--compile")
        .arg(output)
        .arg(input)
        .args(["--minimum-deployment-target", "27.0", "--module", "Demo"])
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&result.stderr);
    assert_eq!(result.status.success(), ok, "{input:?}: {err}");
    if !ok {
        assert!(!err.is_empty() && !err.contains("panicked"), "{err}");
    }
}

fn nib(path: &Path, hash: &str) {
    let bytes = fs::read(path).unwrap();
    assert!(bytes.starts_with(b"NIBArchive"));
    assert_eq!(hex::encode(Sha256::digest(bytes)), hash, "{path:?}");
}

// Compare the compiled NIB files with the reference hashes.
#[test]
fn xib_controls_outlets_and_no_overwrite() {
    let tmp = tempfile::tempdir().unwrap();
    for (name, hash) in [
        (
            "Panel",
            "58111baa416defde4ed8633f67b1e4d17ff9093c8e3fa7501f44e8dfb30db343",
        ),
        (
            "Controls",
            "63e51eecd2d8afcec61b8aef361df286329762c982ca3124a2936e4991390f6f",
        ),
    ] {
        let input = Path::new("tests/fixtures").join(format!("{name}.xib"));
        let dest = tmp.path().join(format!("{name}.nib"));
        run(&input, &dest, true);
        run(Path::new("tests/fixtures/Panel.xib"), &dest, false);
        nib(&dest, hash);
    }
}

#[test]
fn storyboard_entry_points_and_nibs() {
    let tmp = tempfile::tempdir().unwrap();
    for (name, vc, view, vc_hash, view_hash) in [
        (
            "Launch",
            "01J-lp-oVM",
            "Ze5-6b-2t3",
            "0b61df96f52d5b8f462311f7a0ba95c2227366c1636703dc0ae7e24b98545943",
            "d0f57a78967961160f02ebda41bbcae017247948ad4e1e086997b090b8e313c0",
        ),
        (
            "Images",
            "01J-lp-oVM",
            "Ze5-6b-2t3",
            "54f3637f671feba5f19e82ec4f4a7fb448bb3cfc0fb180f089aa571fc8f053e2",
            "4f4dd539922f400ea15abdcc4d7f1c83f5704ed8e99fd10e7b0363d317a8eff9",
        ),
        (
            "Main",
            "vc",
            "root",
            "383c27c6409de02685454a289c7f7d61605f019b6ede5a9b8f6b167a6e63b48e",
            "058fe138c3b415c0a5f2608c42a8d56c579bf10f7b7351bd947b1c7eca4714d9",
        ),
    ] {
        let input = Path::new("tests/fixtures").join(format!("{name}.storyboard"));
        let out = tmp.path().join(format!("{name}.storyboardc"));
        run(&input, &out, true);
        run(&input, &out, false);
        assert_eq!(fs::read_dir(&out).unwrap().count(), 3);
        let plist = plist::Value::from_file(out.join("Info.plist")).unwrap();
        let plist = plist.as_dictionary().unwrap();
        let entry = format!("UIViewController-{vc}");
        assert_eq!(plist["UIStoryboardVersion"].as_signed_integer(), Some(1));
        assert_eq!(
            plist["UIStoryboardDesignatedEntryPointIdentifier"].as_string(),
            Some(entry.as_str())
        );
        assert_eq!(
            plist["UIViewControllerIdentifiersToNibNames"]
                .as_dictionary()
                .unwrap()[entry.as_str()]
            .as_string(),
            Some(entry.as_str())
        );
        nib(&out.join(format!("{entry}.nib")), vc_hash);
        nib(&out.join(format!("{vc}-view-{view}.nib")), view_hash);
    }
}

#[test]
fn full_screen_image_uses_document_frame() {
    let tmp = tempfile::tempdir().unwrap();
    let f = tmp.path().join("Launch.storyboard");
    let out = tmp.path().join("Launch.storyboardc");
    let xml = include_str!("fixtures/Images.storyboard")
        .replace(
            r#"<imageView id="logo" image="Logo" contentMode="center"/>"#,
            "",
        )
        .replace(
            "<subviews>",
            r#"<rect key="frame" x="0" y="0" width="414" height="736"/><subviews>"#,
        );
    fs::write(
        &f,
        xml.lines()
            .filter(|l| !l.contains("firstItem=\"logo\""))
            .collect::<Vec<_>>()
            .join("\n"),
    )
    .unwrap();
    run(&f, &out, true);
    let bytes = fs::read(out.join("01J-lp-oVM-view-Ze5-6b-2t3.nib")).unwrap();
    assert!(
        bytes
            .windows(16)
            .any(|s| s[..8] == 414f64.to_le_bytes() && s[8..] == 736f64.to_le_bytes())
    );
    assert!(bytes.windows(10).any(|s| s == b"Background"));
}

#[test]
fn export_strings_keeps_distinct_keys_and_escapes_text() {
    let temp = tempfile::tempdir().unwrap();
    let src = temp.path().join("Copy.xib");
    let dest = temp.path().join("Copy.strings");
    let xml = include_str!("fixtures/Panel.xib").replace("</view>",r#"
        <subviews>
        <label id="title" text="Città &quot;A&quot;&#10;B\C"><rect key="frame" x="0" y="0" width="100" height="20"/></label>
        <textView id="a" text="OK"><rect key="frame" x="0" y="20" width="100" height="40"/></textView>
        <textView id="b" text="OK"><rect key="frame" x="0" y="60" width="100" height="40"/></textView>
        <textView id="c" text="Repeated text"><rect key="frame" x="100" y="20" width="120" height="40"/></textView>
        <textView id="d" text="Repeated text"><rect key="frame" x="100" y="60" width="120" height="40"/></textView>
        </subviews></view>"#);
    fs::write(&src, xml).unwrap();
    let export = || {
        Command::new(env!("CARGO_BIN_EXE_xapp-ibtool"))
            .arg(&src)
            .arg("--generate-strings-file")
            .arg(&dest)
            .output()
            .unwrap()
    };
    let output = export();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!export().status.success());
    assert_eq!(
        fs::read_to_string(dest).unwrap(),
        r#""a.text" = "OK";
"c.text" = "Repeated text";
"d.text" = "Repeated text";
"title.text" = "Città \"A\"\nB\\C";
"#
    );
}

#[test]
fn rejects_unsupported_or_malformed_input_before_writing() {
    let tmp = tempfile::tempdir().unwrap();
    let launch = include_str!("fixtures/Launch.storyboard");
    let control = include_str!("fixtures/Controls.xib");
    for (ext, xml) in [
        (
            "storyboard",
            launch.replace("launchScreen=\"YES\"", "launchScreen=\"NO\""),
        ),
        (
            "storyboard",
            launch.replace(
                "<viewController ",
                "<viewController customClass=\"Custom\" ",
            ),
        ),
        (
            "storyboard",
            launch.replace("</view>", "<connections/></view>"),
        ),
        (
            "storyboard",
            include_str!("fixtures/Main.storyboard").replace("root", "../escape"),
        ),
        ("storyboard", launch.replace("id=\"root1\"", "id=\"root1\" customClass=\"Custom\"")),
        ("storyboard", launch.replace("</view>", "<userDefinedRuntimeAttributes/></view>")),
        ("xib", control.replace("id=\"title\"", "id=\"ok\"")),
        ("xib", control.replace("multiplier=\"4:3\"/>", "priority=\"750\"><variation key=\"widthClass=compact\" priority=\"1000\"/></constraint>")),
        (
            "xib",
            control.replace("destination=\"title\"", "destination=\"missing\""),
        ),
        ("xib", control.replace("4:3", "4:0")),
        ("xib", control.replace("280", "NaN")),
        ("xib", format!("<!DOCTYPE document>{control}")),
        ("xib", "<document>".into()),
    ] {
        let f = tmp.path().join(format!("Test.{ext}"));
        let out = tmp.path().join("output");
        fs::write(&f, &xml).unwrap();
        run(&f, &out, false);
        assert!(!out.exists());
    }
}
