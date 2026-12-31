use plist::Value;
use std::{fs, io::Cursor, process::Command};

fn tool(target: &str) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_xibtool"));
    cmd.args(["--module", "Demo", "--minimum-deployment-target", target]);
    if target == "27.0" {
        cmd.args(["--cocoatouch-compiler-mode", "toolchain"]);
    }
    cmd
}

#[test]
fn modern_targets_compile_and_inspect_translations() {
    for (target, platform, format) in [
        ("26.0", "iphoneos", "xml1"),
        ("27.0", "iphonesimulator", "binary1"),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let input = "tests/fixtures/Controls.xib";
        let result = tool(target)
            .args([
                "--platform",
                platform,
                "--output-format",
                format,
                "--localizable-strings",
                input,
            ])
            .output()
            .unwrap();
        assert!(result.status.success(), "{:?}", result);
        assert_eq!(result.stdout.starts_with(b"bplist00"), format == "binary1");
        let plist = Value::from_reader(Cursor::new(result.stdout)).unwrap();
        assert_eq!(
            plist.as_dictionary().unwrap()["com.apple.ibtool.document.localizable-strings"]
                .as_dictionary()
                .unwrap()["title"]
                .as_dictionary()
                .unwrap()["text"]
                .as_string(),
            Some("Citt\u{e0}")
        );
        let src = tmp.path().join("Italian.strings");
        fs::write(&src, b"\"title.text\" = \"Roma\";").unwrap();
        let base = tmp.path().join("Base.lproj");
        fs::create_dir(&base).unwrap();
        let out = base.join("Localized.nib");
        let result = tool(target)
            .args([
                "--platform",
                platform,
                "--flatten",
                "YES",
                "--companion-strings-file",
            ])
            .arg(format!("it:{}", src.display()))
            .arg("--compile")
            .arg(&out)
            .arg(input)
            .output()
            .unwrap();
        assert!(result.status.success(), "{:?}", result);
        assert_eq!(
            fs::read(tmp.path().join("it.lproj/Localized.strings")).unwrap(),
            fs::read(src).unwrap()
        );
        let external = tmp.path().join("External.nib");
        assert!(
            tool(target)
                .args(["--reference-external-strings-file", "--compile"])
                .arg(&external)
                .arg(input)
                .status()
                .unwrap()
                .success()
        );
        let bytes = fs::read(out).unwrap();
        assert_eq!(bytes, fs::read(external).unwrap());
        assert!(bytes.windows(10).any(|w| w == b"title.text"));
        let story = tmp.path().join("Main.storyboardc");
        assert!(
            tool(target)
                .args(["--platform", platform, "--compile"])
                .arg(&story)
                .arg("tests/fixtures/Main.storyboard")
                .status()
                .unwrap()
                .success()
        );
        assert!(
            fs::read(story.join("UIViewController-vc.nib"))
                .unwrap()
                .starts_with(b"NIBArchive")
        );
    }
}

#[test]
fn companion_collision_rolls_back_and_reports_plist_errors() {
    let tmp = tempfile::tempdir().unwrap();
    let dest = tmp.path().join("Base.lproj");
    let french = tmp.path().join("fr.lproj");
    fs::create_dir(&french).unwrap();
    let old = french.join("Controls.strings");
    fs::write(&old, b"original").unwrap();
    let source = tmp.path().join("new.strings");
    fs::write(&source, b"new").unwrap();
    for locale in ["fr", "../outside", "IT", "Base"] {
        let result = tool("27.0")
            .args([
                "--errors",
                "--output-format",
                "xml1",
                "--companion-strings-file",
            ])
            .arg(format!("it:{}", source.display()))
            .arg("--companion-strings-file")
            .arg(format!("{locale}:{}", source.display()))
            .arg("--compilation-directory")
            .arg(&dest)
            .arg("tests/fixtures/Controls.xib")
            .output()
            .unwrap();
        assert!(!result.status.success());
        let plist = Value::from_reader(Cursor::new(result.stdout)).unwrap();
        assert_eq!(
            plist.as_dictionary().unwrap()["com.apple.ibtool.document.errors"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(fs::read(&old).unwrap(), b"original");
        assert!(!dest.join("Controls.nib").exists());
        assert!(!tmp.path().join("it.lproj/Controls.strings").exists());
    }
}

#[test]
fn verify_without_publishing() {
    let result = tool("26.0")
        .args([
            "--warnings",
            "--errors",
            "--output-format",
            "binary1",
            "tests/fixtures/Panel.xib",
        ])
        .output()
        .unwrap();
    assert!(result.status.success());
    assert!(
        Value::from_reader(Cursor::new(result.stdout))
            .unwrap()
            .as_dictionary()
            .unwrap()
            .is_empty()
    );
    let temp = tempfile::tempdir().unwrap();
    let result = tool("27.0")
        .args(["--errors", "--output-format", "binary1"])
        .arg(temp.path().join("missing.storyboard"))
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(
        Value::from_reader(Cursor::new(result.stdout))
            .unwrap()
            .as_dictionary()
            .unwrap()
            .contains_key("com.apple.ibtool.document.errors")
    );
}

#[test]
fn rejects_invalid_adaptive_values() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("Invalid.xib");
    let dest = dir.path().join("Invalid.nib");
    for (attr, value) in [
        ("textAlignment", "right"),
        ("contentMode", "scaleAspectFit"),
        ("userInteractionEnabled", "NO"),
    ] {
        let xml = include_str!("fixtures/Adaptive.xib").replace(
            &format!(r#"{attr}="{value}""#),
            &format!(r#"{attr}="invalid""#),
        );
        fs::write(&source, xml).unwrap();
        let result = tool("27.0")
            .arg("--compile")
            .arg(&dest)
            .arg(&source)
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains(attr));
        assert!(!dest.exists());
    }
}

#[test]
fn import_localizations_matches_translated_source() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("Controls.xib");
    let source = include_str!("fixtures/Controls.xib");
    let translated = source
        .replace("Citt\u{e0}", "Ville")
        .replace("title=\"OK\"", "title=\"D'accord\"");
    fs::write(&input, translated).unwrap();
    let expected = dir.path().join("Expected.nib");
    assert!(
        tool("26.0")
            .arg("--compile")
            .arg(&expected)
            .arg(&input)
            .status()
            .unwrap()
            .success()
    );
    let expected = fs::read(expected).unwrap();
    let translations = r#"/* Label */
        "title.text" = "Ville";
        "ok.normalTitle" = "D'accord"; // button"#;
    let strings = dir.path().join("Controls.strings");
    for (index, bytes) in [
        translations.as_bytes().to_vec(),
        "\u{feff}"
            .encode_utf16()
            .chain(translations.encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect(),
        "\u{feff}"
            .encode_utf16()
            .chain(translations.encode_utf16())
            .flat_map(u16::to_be_bytes)
            .collect(),
    ]
    .into_iter()
    .enumerate()
    {
        fs::write(&strings, bytes).unwrap();
        let out = dir.path().join(format!("{index}.nib"));
        let result = tool("26.0")
            .arg("--import-strings-file")
            .arg(&strings)
            .arg("--compile")
            .arg(&out)
            .arg("tests/fixtures/Controls.xib")
            .output()
            .unwrap();
        assert!(result.status.success(), "{:?}", result);
        assert_eq!(fs::read(out).unwrap(), expected);
    }
    fs::write(&strings, b"\"title.text\" = \"broken").unwrap();
    let dest = dir.path().join("Invalid.nib");
    let bad = tool("27.0")
        .arg("--import-strings-file")
        .arg(&strings)
        .arg("--compile")
        .arg(&dest)
        .arg("tests/fixtures/Controls.xib")
        .output()
        .unwrap();
    assert!(!bad.status.success() && !dest.exists());
}

/// Reference bytes from Xcode 26.6 (17F113) and 27.1 (27A9275).
#[test]
fn versioned_documents_match_apple_archives() {
    use sha2::{Digest, Sha256};
    let temp = tempfile::tempdir().unwrap();
    let src = temp.path().join("Adaptive.xib");
    let xml=include_str!("fixtures/Adaptive.xib")
        .replacen("<document ",r#"<document toolsVersion="22505" propertyAccessControl="none" colorMatched="YES" "#,1)
        .replace("</objects>",r#"<placeholder placeholderIdentifier="IBFirstResponder" id="-2" customClass="UIResponder"/></objects>"#);
    fs::write(&src, xml).unwrap();
    let simulator = "3b8f73645042d28788510590c3937892fe583f712a44bd0e7bc56dfee6564d74";
    let toolchain = "490073679b1659c7bf4662ce92fba971eb3cd60d34095233fb7febe8eb72c1bb";
    for (target, mode, expected) in [
        ("26.0", None, simulator),
        ("27.0", None, toolchain),
        ("26.0", Some("toolchain"), toolchain),
        ("27.0", Some("simulator"), simulator),
    ] {
        let out = temp
            .path()
            .join(format!("{target}-{}.nib", mode.unwrap_or("default")));
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_xibtool"));
        cmd.args([
            "--module",
            "Demo",
            "--minimum-deployment-target",
            target,
            "--target-device",
            "iphone",
        ]);
        if let Some(mode) = mode {
            cmd.args(["--cocoatouch-compiler-mode", mode]);
        }
        let result = cmd.arg("--compile").arg(&out).arg(&src).output().unwrap();
        assert!(result.status.success(), "{result:?}");
        assert_eq!(
            hex::encode(Sha256::digest(fs::read(out).unwrap())),
            expected
        );
    }
}

#[test]
fn versioned_launch_preserves_ids_and_layout() {
    use sha2::{Digest, Sha256};
    let temp = tempfile::tempdir().unwrap();
    let src = temp.path().join("Launch.storyboard");
    let xml=include_str!("fixtures/Launch.storyboard")
        .replacen("<document ",r#"<document toolsVersion="22505" colorMatched="YES" propertyAccessControl="none" "#,1)
        .replace("<scenes>",r#"<dependencies><deployment identifier="iOS"/><plugIn identifier="com.apple.InterfaceBuilder.IBCocoaTouchPlugin" version="22504"/></dependencies><scenes>"#)
        .replace("</objects>",r#"<placeholder placeholderIdentifier="IBFirstResponder" id="responder-0" sceneMemberID="firstResponder"/></objects>"#);
    fs::write(&src, xml).unwrap();
    for (target, hash) in [
        (
            "26.0",
            "8a23e282e0d75a54e5dea34d653cf879f98238c2637cc9ad16e97ffc378446b7",
        ),
        (
            "27.0",
            "ad0f269394e4a0b4b55304961aabbed39f1c7a858f06335847c4cd01f538426c",
        ),
    ] {
        let out = temp.path().join(format!("{target}.storyboardc"));
        assert!(
            tool(target)
                .arg("--compile")
                .arg(&out)
                .arg(&src)
                .status()
                .unwrap()
                .success()
        );
        let digest = |file: &str| hex::encode(Sha256::digest(fs::read(out.join(file)).unwrap()));
        assert_eq!(
            digest("Info.plist"),
            "f4e97bcd2f601de215c2238679b5c9004c37e7b8a930f2c994f331a25450854a"
        );
        assert_eq!(digest("vc1-view-root1.nib"), hash);
    }
}

#[test]
fn keyboard_constraint_uses_the_selected_encoder() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("Keyboard.xib");
    let xml=include_str!("fixtures/Adaptive.xib")
        .replacen("<document ",r#"<document toolsVersion="22505" colorMatched="YES" "#,1)
        .replace("<constraints>",r#"<viewLayoutGuide key="keyboard" id="kbd"/>
        <constraints><constraint firstItem="title" firstAttribute="bottom" secondItem="kbd" secondAttribute="top" id="bottom"/>"#);
    fs::write(&src, xml).unwrap();
    for target in ["26.0", "27.0"] {
        let out = dir.path().join(format!("{target}.nib"));
        let result = Command::new(env!("CARGO_BIN_EXE_xibtool"))
            .args(["--minimum-deployment-target", target, "--compile"])
            .arg(&out)
            .arg(&src)
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        let bytes = fs::read(out).unwrap();
        let has = |key: &str| bytes.windows(key.len()).any(|s| s == key.as_bytes());
        assert!(has("UIKeyboardLayoutGuideFollowsUndocked"));
        assert_eq!(
            has("UIKeyboardLayoutGuideUsesBottomSafeArea"),
            target == "26.0"
        );
        assert_eq!(
            has("UIKeyboardLayoutGuideKeyboardDismissPadding"),
            target == "26.0"
        );
    }
}

#[test]
fn large_storyboard_index_preserves_unicode_identifiers() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("Large.storyboard");
    let out = dir.path().join("Large.storyboardc");
    let mut xml = String::from(
        r#"<document type="com.apple.InterfaceBuilder3.CocoaTouch.Storyboard.XIB" version="3.0" toolsVersion="22505" targetRuntime="iOS.CocoaTouch" initialViewController="vc0"><scenes>"#,
    );
    for i in 0..140 {
        xml.push_str(&format!(r#"<scene sceneID="scene{i}"><objects>
            <viewController id="vc{i}" storyboardIdentifier="Citt&#224;{i}" sceneMemberID="viewController">
                <view key="view" id="root{i}"><rect key="frame" x="0" y="0" width="320" height="640"/></view>
            </viewController></objects></scene>"#));
    }
    xml.push_str("</scenes></document>");
    fs::write(&src, xml).unwrap();
    let result = tool("27.0")
        .arg("--compile")
        .arg(&out)
        .arg(&src)
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    let info = plist::Value::from_file(out.join("Info.plist")).unwrap();
    let names = info.as_dictionary().unwrap()["UIViewControllerIdentifiersToNibNames"]
        .as_dictionary()
        .unwrap();
    assert_eq!(names.len(), 140);
    for i in 0..140 {
        let name = format!("Citt\u{e0}{i}");
        assert_eq!(names[&name].as_string(), Some(name.as_str()));
        assert!(out.join(format!("{name}.nib")).is_file());
    }
}

#[test]
fn storyboard_identifier_order_on_dictionary_growth() {
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("Scenes.storyboard");
    let mut xml = String::from(
        r#"<document type="com.apple.InterfaceBuilder3.CocoaTouch.Storyboard.XIB" version="3.0" toolsVersion="22505" targetRuntime="iOS.CocoaTouch" initialViewController="vc1"><scenes>"#,
    );
    for (i, name) in [
        "Switches", "Sliders", "Steppers", "Pages", "Progress", "Busy", "Own",
    ]
    .iter()
    .enumerate()
    {
        xml.push_str(&format!(
            r#"<scene sceneID="scene{i}"><objects>
        <viewController id="vc{i}" sceneMemberID="viewController" storyboardIdentifier="{name}">
        <view key="view" id="v{i}"><rect key="frame" x="0" y="0" width="320" height="640"/></view>
        </viewController></objects></scene>"#
        ));
    }
    xml.push_str("</scenes></document>");
    fs::write(&input, xml).unwrap();
    for target in ["26.0", "27.0"] {
        let out = tmp.path().join(format!("{target}.storyboardc"));
        let result = tool(target)
            .arg("--compile")
            .arg(&out)
            .arg(&input)
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        let index = Value::from_file(out.join("Info.plist")).unwrap();
        let names = index.as_dictionary().unwrap()["UIViewControllerIdentifiersToNibNames"]
            .as_dictionary()
            .unwrap();
        assert_eq!(
            names.keys().map(String::as_str).collect::<Vec<_>>(),
            [
                "Switches", "Own", "Sliders", "Progress", "Busy", "Pages", "Steppers"
            ]
        );
    }
}
