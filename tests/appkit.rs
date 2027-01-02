use plist::{Dictionary, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

fn invoke(source: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xibtool"))
        .arg(source)
        .args(args)
        .output()
        .unwrap()
}

fn object<'a>(table: &'a [Value], value: &Value) -> &'a Value {
    &table[value.as_uid().unwrap().get() as usize]
}

fn class<'a>(table: &'a [Value], fields: &Dictionary) -> &'a str {
    object(table, &fields["$class"]).as_dictionary().unwrap()["$classname"]
        .as_string()
        .unwrap()
}

fn array<'a>(table: &'a [Value], value: &Value) -> &'a [Value] {
    object(table, value).as_dictionary().unwrap()["NS.objects"]
        .as_array()
        .unwrap()
}

#[test]
fn appkit_menu_archive_preserves_owner_actions_and_hierarchy() {
    let tmp = tempfile::tempdir().unwrap();
    let output = tmp.path().join("MainMenu.nib");
    let file = tmp.path().join("MainMenu.xib");
    let input = file.as_path();
    let xml=include_str!("fixtures/AppKitMainMenu.xib").replace(r#"<menuItem title="Hide Others" keyEquivalent="h" id="hide">"#,
        "<menuItem id=\"hide\"><string key=\"title\">\tHide Others</string><string key=\"keyEquivalent\">h</string>");
    let xml=xml.replace(r#"<menuItem title="Demo" id="app">"#,r#"
        <menuItem id="recentItem" title="Recent"><menu key="submenu" title="Recent" systemMenu="recentDocuments" id="recent"/></menuItem>
        <menuItem id="fontItem" title="Font"><menu key="submenu" title="Font" systemMenu="font" id="font"/></menuItem><menuItem title="Demo" id="app">"#);
    fs::write(input, xml).unwrap();
    let result = invoke(
        input,
        &[
            "--platform",
            "macosx",
            "--target-device",
            "mac",
            "--compile",
            output.to_str().unwrap(),
        ],
    );
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let decoded = Value::from_file(&output).unwrap();
    let archive = decoded.as_dictionary().unwrap();
    assert_eq!(archive["$archiver"].as_string(), Some("NSKeyedArchiver"));
    let table = archive["$objects"].as_array().unwrap();
    let root = object(
        table,
        &archive["$top"].as_dictionary().unwrap()["IB.objectdata"],
    )
    .as_dictionary()
    .unwrap();
    assert_eq!(class(table, root), "NSIBObjectData");
    let owner = object(table, &root["NSRoot"]).as_dictionary().unwrap();
    assert_eq!(class(table, owner), "NSCustomObject");
    assert_eq!(
        object(table, &owner["NSClassName"]).as_string(),
        Some("NSApplication")
    );
    let connections = array(table, &root["NSConnections"]);
    assert_eq!(connections.len(), 3);
    let outlet = object(table, &connections[0]).as_dictionary().unwrap();
    assert_eq!(class(table, outlet), "NSNibOutletConnector");
    assert_eq!(outlet["NSSource"], root["NSRoot"]);
    let delegate = object(table, &outlet["NSDestination"])
        .as_dictionary()
        .unwrap();
    assert_eq!(
        object(table, &delegate["NSClassName"]).as_string(),
        Some("DemoDelegate")
    );
    for (i, label) in [(1, "hideOtherApplications:"), (2, "terminate:")] {
        let conn = object(table, &connections[i]).as_dictionary().unwrap();
        assert_eq!(class(table, conn), "NSNibControlConnector");
        assert_eq!(object(table, &conn["NSLabel"]).as_string(), Some(label));
        if i == 1 {
            assert!(!conn.contains_key("NSDestination"));
        } else {
            assert_eq!(conn["NSDestination"], root["NSRoot"]);
        }
        let item = object(table, &conn["NSSource"]).as_dictionary().unwrap();
        assert_eq!(class(table, item), "NSMenuItem");
        if i == 1 {
            assert_eq!(
                object(table, &item["NSTitle"]).as_string(),
                Some("\tHide Others")
            );
            assert_eq!(object(table, &item["NSKeyEquiv"]).as_string(), Some("h"));
        }
        assert_eq!(
            item["NSKeyEquivModMask"].as_unsigned_integer(),
            Some(if i == 1 { 1572864 } else { 1048576 })
        );
        let menu = object(table, &item["NSMenu"]).as_dictionary().unwrap();
        assert_eq!(
            object(table, &menu["NSName"]).as_string(),
            Some("_NSAppleMenu")
        );
        let items = array(table, &menu["NSMenuItems"]);
        assert_eq!(items.len(), 3);
        assert_eq!(items[if i == 1 { 0 } else { 2 }], conn["NSSource"]);
        assert_eq!(
            object(table, &items[1]).as_dictionary().unwrap()["NSIsSeparator"].as_boolean(),
            Some(true)
        );
    }
    let keys = array(table, &root["NSObjectsKeys"]);
    let parents = array(table, &root["NSObjectsValues"]);
    assert_eq!(keys.len(), parents.len());
    let main = keys
        .iter()
        .zip(parents)
        .find(|(k, _)| {
            let value = object(table, k).as_dictionary().unwrap();
            value
                .get("NSName")
                .is_some_and(|name| object(table, name).as_string() == Some("_NSMainMenu"))
        })
        .unwrap();
    assert_eq!(main.1, &root["NSRoot"]);
    for name in ["_NSRecentDocumentsMenu", "_NSFontMenu"] {
        assert!(table.iter().any(|v| {
            v.as_dictionary()
                .and_then(|d| d.get("NSName"))
                .is_some_and(|id| object(table, id).as_string() == Some(name))
        }));
    }
    assert!(
        !invoke(input, &["--compile", output.to_str().unwrap()])
            .status
            .success()
    );
}

#[test]
fn appkit_localization_and_diagnostics() {
    let tmp = tempfile::tempdir().unwrap();
    let input = Path::new("tests/fixtures/AppKitMainMenu.xib");
    let strings = tmp.path().join("MainMenu.strings");
    let result = invoke(
        input,
        &["--generate-strings-file", strings.to_str().unwrap()],
    );
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let text = fs::read_to_string(&strings).unwrap();
    assert!(text.contains("\"hide.title\" = \"Hide Others\";"));
    fs::write(&strings, "\"quit.title\" = \"Exit Demo\";").unwrap();
    let output = tmp.path().join("Localized.nib");
    assert!(
        invoke(
            input,
            &[
                "--import-strings-file",
                strings.to_str().unwrap(),
                "--compile",
                output.to_str().unwrap()
            ]
        )
        .status
        .success()
    );
    let decoded = Value::from_file(&output).unwrap();
    let archive = decoded.as_dictionary().unwrap();
    let table = archive["$objects"].as_array().unwrap();
    assert!(table.contains(&Value::String("Exit Demo".into())));
    assert!(
        invoke(input, &["--platform", "iphoneos", "--errors"])
            .status
            .code()
            .is_some_and(|status| status != 0)
    );
    let source = fs::read_to_string(input).unwrap();
    for (xml, message) in [
        (
            source.replace("target=\"-2\"", "target=\"missing\""),
            "Unknown AppKit connection target missing",
        ),
        (
            source.replace(
                "<objects>",
                "<objects><windowController id=\"controller\"/>",
            ),
            "Missing AppKit window controller window",
        ),
        (
            source.replace(
                "<menuItem title=\"Demo\"",
                "<menuItem unknown=\"YES\" title=\"Demo\"",
            ),
            "Unsupported AppKit attribute unknown",
        ),
    ] {
        let bad = tmp.path().join("Invalid.xib");
        let dest = tmp.path().join("Invalid.nib");
        fs::write(&bad, xml).unwrap();
        let result = invoke(&bad, &["--compile", dest.to_str().unwrap()]);
        assert!(!result.status.success());
        assert!(
            String::from_utf8_lossy(&result.stderr).contains(message),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(!dest.exists());
    }
}

#[test]
fn appkit_window_controls_and_constraints_preserve_archive_identity() {
    let tmp = tempfile::tempdir().unwrap();
    let output = tmp.path().join("Window.nib");
    let input = Path::new("tests/fixtures/AppKitWindow.xib");
    let result = invoke(
        input,
        &[
            "--platform",
            "macosx",
            "--compile",
            output.to_str().unwrap(),
        ],
    );
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let decoded = Value::from_file(&output).unwrap();
    let archive = decoded.as_dictionary().unwrap();
    let table = archive["$objects"].as_array().unwrap();
    let object_data = object(
        table,
        &archive["$top"].as_dictionary().unwrap()["IB.objectdata"],
    )
    .as_dictionary()
    .unwrap();
    let connections = array(table, &object_data["NSConnections"]);
    assert_eq!(connections.len(), 6);
    let outlet = connections
        .iter()
        .map(|connection| object(table, connection).as_dictionary().unwrap())
        .find(|fields| object(table, &fields["NSLabel"]).as_string() == Some("window"))
        .unwrap();
    assert_eq!(outlet["NSSource"], object_data["NSRoot"]);
    let window_ref = &outlet["NSDestination"];
    let window = object(table, window_ref).as_dictionary().unwrap();
    assert_eq!(class(table, window), "NSWindowTemplate");
    assert_eq!(window["NSWindowStyleMask"].as_unsigned_integer(), Some(15));
    assert_eq!(window["NSWTFlags"].as_signed_integer(), Some(1618477056));
    assert_eq!(
        object(table, &window["NSWindowRect"]).as_string(),
        Some("{{170, 215}, {320, 160}}")
    );
    assert_eq!(
        object(table, &window["NSWindowClass"]).as_string(),
        Some("NSWindow")
    );
    assert_eq!(
        object(table, &window["NSFrameAutosaveName"]).as_string(),
        Some("FixtureWindow")
    );
    assert!(array(table, &object_data["NSVisibleWindows"]).is_empty());

    let view_ref = &window["NSWindowView"];
    let view = object(table, view_ref).as_dictionary().unwrap();
    assert_eq!(class(table, view), "NSView");
    assert_eq!(
        object(table, &view["NSFrameSize"]).as_string(),
        Some("{320, 160}")
    );
    assert_eq!(view["NSvFlags"].as_signed_integer(), Some(256));
    let subviews = array(table, &view["NSSubviews"]);
    assert_eq!(subviews.len(), 3);
    let button = object(table, &subviews[0]).as_dictionary().unwrap();
    let label = object(table, &subviews[1]).as_dictionary().unwrap();
    let entry = object(table, &subviews[2]).as_dictionary().unwrap();
    for control in [button, label, entry] {
        assert_eq!(&control["NSSuperview"], view_ref);
        assert_eq!(&control["NSNextResponder"], view_ref);
        assert_eq!(
            control["NSDoNotTranslateAutoresizingMask"].as_boolean(),
            Some(true)
        );
    }
    assert_eq!(class(table, button), "NSButton");
    assert_eq!(button["NSvFlags"].as_signed_integer(), Some(289));
    assert_eq!(
        object(table, &button["NSHuggingPriority"]).as_string(),
        Some("{250, 750}")
    );
    let button_cell = object(table, &button["NSCell"]).as_dictionary().unwrap();
    assert_eq!(class(table, button_cell), "NSButtonCell");
    assert_eq!(&button_cell["NSControlView"], &subviews[0]);
    assert_eq!(
        object(table, &button_cell["NSContents"]).as_string(),
        Some("Confirm")
    );
    assert_eq!(
        object(table, &button_cell["NSKeyEquivalent"]).as_string(),
        Some("\r")
    );
    assert_eq!(
        button_cell["NSButtonFlags"].as_signed_integer(),
        Some(-2038284256)
    );
    assert_eq!(
        button_cell["NSCellFlags2"].as_unsigned_integer(),
        Some(134217728)
    );
    let font = object(table, &button_cell["NSSupport"])
        .as_dictionary()
        .unwrap();
    assert_eq!(
        object(table, &font["NSName"]).as_string(),
        Some(".AppleSystemUIFont")
    );
    assert_eq!(font["NSSize"].as_real(), Some(13.0));

    assert_eq!(class(table, label), "NSTextField");
    let label_cell = object(table, &label["NSCell"]).as_dictionary().unwrap();
    assert_eq!(class(table, label_cell), "NSTextFieldCell");
    assert_eq!(&label_cell["NSControlView"], &subviews[1]);
    assert_eq!(
        label_cell["NSCellFlags2"].as_unsigned_integer(),
        Some(272629760)
    );
    assert_eq!(
        object(table, &label["NSAntiCompressionPriority"]).as_string(),
        Some("{250, 750}")
    );
    let color = object(table, &label_cell["NSTextColor"])
        .as_dictionary()
        .unwrap();
    assert_eq!(class(table, color), "NSColor");
    assert_eq!(
        object(table, &color["NSColorName"]).as_string(),
        Some("controlTextColor")
    );
    assert_eq!(
        object(table, &color["NSCatalogName"]).as_string(),
        Some("System")
    );

    let entry_cell = object(table, &entry["NSCell"]).as_dictionary().unwrap();
    assert_eq!(entry_cell["NSDrawsBackground"].as_boolean(), Some(true));
    let flags = entry_cell["NSCellFlags"].as_signed_integer().unwrap();
    for bit in [28, 22, 21, 20] {
        assert_ne!(flags & (1 << bit), 0);
    }
    assert_eq!(
        object(table, &entry_cell["NSContents"]).as_string(),
        Some("Initial text")
    );

    let action = connections
        .iter()
        .map(|connection| object(table, connection).as_dictionary().unwrap())
        .find(|fields| object(table, &fields["NSLabel"]).as_string() == Some("confirm:"))
        .unwrap();
    assert_eq!(class(table, action), "NSNibControlConnector");
    assert_eq!(action["NSSource"], subviews[0]);
    assert_eq!(action["NSDestination"], object_data["NSRoot"]);
    let binding = connections
        .iter()
        .map(|connection| object(table, connection).as_dictionary().unwrap())
        .find(|fields| object(table, &fields["NSLabel"]).as_string() == Some("value: value"))
        .unwrap();
    assert_eq!(class(table, binding), "NSNibBindingConnector");
    assert_eq!(binding["NSSource"], subviews[2]);
    assert_eq!(binding["NSDestination"], object_data["NSRoot"]);
    assert_eq!(
        binding["NSNibBindingConnectorVersion"].as_unsigned_integer(),
        Some(2)
    );
    let options = object(table, &binding["NSOptions"])
        .as_dictionary()
        .unwrap();
    assert_eq!(class(table, options), "NSDictionary");
    assert_eq!(
        object(table, &options["NS.keys"].as_array().unwrap()[0]).as_string(),
        Some("NSContinuouslyUpdatesValue")
    );
    assert_eq!(
        object(table, &options["NS.objects"].as_array().unwrap()[0]).as_boolean(),
        Some(true)
    );

    let width_ref = &array(table, &button["NSViewConstraints"])[0];
    let width = object(table, width_ref).as_dictionary().unwrap();
    assert_eq!(class(table, width), "NSLayoutConstraint");
    assert_eq!(width["NSFirstItem"], subviews[0]);
    assert_eq!(width["NSFirstAttributeV2"].as_unsigned_integer(), Some(7));
    assert_eq!(width["NSConstant"].as_real(), Some(86.));
    assert_eq!(width["NSConstantV2"].as_real(), Some(86.));
    assert_eq!(width["NSShouldBeArchived"].as_boolean(), Some(true));
    let constraints = array(table, &view["NSViewConstraints"]);
    assert_eq!(constraints.len(), 4);
    let trailing = object(table, &constraints[1]).as_dictionary().unwrap();
    assert_eq!(trailing["NSRelation"].as_signed_integer(), Some(1));
    assert_eq!(trailing["NSPriority"].as_unsigned_integer(), Some(750));
    assert_eq!(trailing["NSSecondItem"], subviews[0]);
    assert_eq!(&trailing["NSFirstItem"], view_ref);
    let symbolic = object(table, &constraints[3]).as_dictionary().unwrap();
    assert_eq!(
        object(table, &symbolic["NSSymbolicConstant"]).as_string(),
        Some("NSSpace")
    );
    let keys = array(table, &object_data["NSObjectsKeys"]);
    let parents = array(table, &object_data["NSObjectsValues"]);
    for (child, parent) in [
        (view_ref, window_ref),
        (&subviews[0], view_ref),
        (&button["NSCell"], &subviews[0]),
        (width_ref, &subviews[0]),
    ] {
        let index = keys.iter().position(|key| key == child).unwrap();
        assert_eq!(&parents[index], parent);
    }
}

#[test]
fn appkit_invalid_layout_features_fail_before_publication() {
    let tmp = tempfile::tempdir().unwrap();
    let source = include_str!("fixtures/AppKitWindow.xib");
    let input = tmp.path().join("Invalid.xib");
    let output = tmp.path().join("Invalid.nib");
    for (xml, message) in [
        (
            source.replace("secondItem=\"button\"", "secondItem=\"window\""),
            "AppKit constraints require view objects",
        ),
        (
            source.replace("type=\"push\"", "type=\"bevel\""),
            "Only centered push-button cells with a border are supported",
        ),
        (
            source.replace(
                "<window id=\"window\"",
                "<window unsupported=\"YES\" id=\"window\"",
            ),
            "Unsupported AppKit attribute unsupported",
        ),
    ] {
        fs::write(&input, xml).unwrap();
        let result = invoke(&input, &["--compile", output.to_str().unwrap()]);
        assert!(!result.status.success());
        assert!(
            String::from_utf8_lossy(&result.stderr).contains(message),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(!output.exists());
    }
}

#[test]
fn appkit_binding_chains_keep_previous_connector_and_typed_options() {
    let source=include_str!("fixtures/AppKitWindow.xib").replace(
        "</binding>",
        r#"</binding><binding destination="-2" name="enabled" keyPath="enabled" previousBinding="entry-binding" id="enabled-binding">
              <dictionary key="options">
                  <integer key="NSNullPlaceholder" value="0"/>
                  <string key="NSSelectorName">confirm:</string>
              </dictionary>
          </binding>"#,
    );
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("Binding.xib");
    let output = tmp.path().join("Binding.nib");
    fs::write(&input, &source).unwrap();
    let result = invoke(&input, &["--compile", output.to_str().unwrap()]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let decoded = Value::from_file(&output).unwrap();
    let archive = decoded.as_dictionary().unwrap();
    let table = archive["$objects"].as_array().unwrap();
    let root = object(
        table,
        &archive["$top"].as_dictionary().unwrap()["IB.objectdata"],
    )
    .as_dictionary()
    .unwrap();
    let bindings = array(table, &root["NSConnections"])
        .iter()
        .filter(|v| {
            class(table, object(table, v).as_dictionary().unwrap()) == "NSNibBindingConnector"
        })
        .collect::<Vec<_>>();
    assert_eq!(bindings.len(), 2);
    let latter = object(table, bindings[1]).as_dictionary().unwrap();
    assert_eq!(&latter["NSPreviousConnector"], bindings[0]);
    let dictionary = object(table, &latter["NSOptions"]).as_dictionary().unwrap();
    let keys = dictionary["NS.keys"].as_array().unwrap();
    let values = dictionary["NS.objects"].as_array().unwrap();
    assert_eq!(
        object(table, &keys[0]).as_string(),
        Some("NSNullPlaceholder")
    );
    assert_eq!(object(table, &values[0]).as_signed_integer(), Some(0));
    assert_eq!(object(table, &keys[1]).as_string(), Some("NSSelectorName"));
    assert_eq!(object(table, &values[1]).as_string(), Some("confirm:"));
    let invalid = tmp.path().join("InvalidBinding.nib");
    fs::write(
        &input,
        source.replace(
            "previousBinding=\"entry-binding\"",
            "previousBinding=\"missing\"",
        ),
    )
    .unwrap();
    let result = invoke(&input, &["--compile", invalid.to_str().unwrap()]);
    assert!(!result.status.success());
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("Missing previous AppKit binding missing")
    );
    assert!(!invalid.exists());
}
#[test]
fn appkit_string_binding_placeholder_localizes_without_converting_typed_values() {
    let tmp = tempfile::tempdir().unwrap();
    let input = Path::new("tests/fixtures/AppKitExtendedObjectBinding.xib");
    let strings = tmp.path().join("Binding.strings");
    assert!(
        invoke(
            input,
            &["--generate-strings-file", strings.to_str().unwrap()]
        )
        .status
        .success()
    );
    assert!(
        fs::read_to_string(&strings)
            .unwrap()
            .contains("\"binding.ibShadowedIsNilPlaceholder\" = \"Empty\";")
    );
    fs::write(
        &strings,
        "\"binding.ibShadowedIsNilPlaceholder\" = \"Translated empty\";",
    )
    .unwrap();
    let output = tmp.path().join("LocalizedBinding.nib");
    assert!(
        invoke(
            input,
            &[
                "--import-strings-file",
                strings.to_str().unwrap(),
                "--compile",
                output.to_str().unwrap()
            ]
        )
        .status
        .success()
    );
    let archive = Value::from_file(&output).unwrap();
    let table = archive.as_dictionary().unwrap()["$objects"]
        .as_array()
        .unwrap();
    assert!(table.contains(&Value::String("Translated empty".into())));
    for name in ["BindingReal", "BindingDictionary"] {
        let input = PathBuf::from(format!("tests/fixtures/AppKitExtended{name}.xib"));
        let strings = tmp.path().join(format!("{name}.strings"));
        assert!(
            invoke(
                &input,
                &["--generate-strings-file", strings.to_str().unwrap()]
            )
            .status
            .success()
        );
        let text = fs::read_to_string(strings).unwrap();
        assert!(!text.contains("binding.ibShadowedIsNilPlaceholder"));
        assert!(text.contains("\"password-cell.placeholderString\" = \"Type a value\";"));
    }
}
