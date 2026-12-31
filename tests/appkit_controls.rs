use plist::{Dictionary, Value};
use std::process::Command;

fn compile(name: &str) -> Vec<Value> {
    let tmp = tempfile::tempdir().unwrap();
    let output = tmp.path().join("Control.nib");
    let result = Command::new(env!("CARGO_BIN_EXE_xibtool"))
        .args(["--platform", "macosx", "--compile"])
        .arg(&output)
        .arg(format!("tests/fixtures/AppKitControls{name}.xib"))
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    Value::from_file(output).unwrap().as_dictionary().unwrap()["$objects"]
        .as_array()
        .unwrap()
        .clone()
}

fn object<'a>(table: &'a [Value], value: &Value) -> &'a Value {
    &table[value.as_uid().unwrap().get() as usize]
}

fn class<'a>(table: &'a [Value], fields: &Dictionary) -> &'a str {
    object(table, &fields["$class"]).as_dictionary().unwrap()["$classname"]
        .as_string()
        .unwrap()
}

fn objects<'a>(table: &'a [Value], name: &str) -> Vec<&'a Dictionary> {
    table
        .iter()
        .filter_map(Value::as_dictionary)
        .filter(|fields| fields.contains_key("$class") && class(table, fields) == name)
        .collect()
}

#[test]
fn appkit_progress_preserves_observed_spinner_and_bar_fields() {
    let table = compile("Progress");
    let indicators = objects(&table, "NSProgressIndicator");
    assert_eq!(indicators.len(), 2);
    let spinner = indicators[0];
    let bar = indicators[1];
    assert_eq!(spinner["NSpiFlags"].as_unsigned_integer(), Some(0x5106));
    assert_eq!(spinner["NSMaxValue"].as_real(), Some(100.));
    assert_eq!(
        object(&table, &spinner["NSHuggingPriority"]).as_string(),
        Some("{750, 750}")
    );
    assert_eq!(bar["NSpiFlags"].as_unsigned_integer(), Some(0x6005));
    assert_eq!(bar["NSMinValue"].as_real(), Some(10.));
    assert_eq!(bar["NSMaxValue"].as_real(), Some(80.));
    assert_eq!(bar["NSProgressIndicatorDoubleValue"].as_real(), Some(30.));
    assert_eq!(spinner["NSSuperview"], bar["NSSuperview"]);
    assert_eq!(spinner["NSSuperview"], spinner["NSNextResponder"]);
}

#[test]
fn appkit_choice_buttons_preserve_cell_image_and_state() {
    let table = compile("Buttons");
    let buttons = objects(&table, "NSButton");
    assert_eq!(buttons.len(), 2);
    for (button, (image, kind, flags)) in buttons.iter().zip([
        ("NSSwitch", 3, 0x8400_0000u32 as i32 as i64),
        ("NSRadioButton", 4, 0x0400_0000),
    ]) {
        let cell = object(&table, &button["NSCell"]).as_dictionary().unwrap();
        assert_eq!(class(&table, cell), "NSButtonCell");
        assert_eq!(cell["NSCellFlags"].as_signed_integer(), Some(flags));
        assert_eq!(
            cell["NSButtonFlags"].as_unsigned_integer(),
            Some(0x4838_5100)
        );
        assert_eq!(cell["NSAuxButtonType"].as_unsigned_integer(), Some(kind));
        assert_eq!(
            object(&table, &cell["NSControlView"])
                .as_dictionary()
                .unwrap(),
            *button
        );
        let source = object(&table, &cell["NSAlternateImage"])
            .as_dictionary()
            .unwrap();
        assert_eq!(class(&table, source), "NSButtonImageSource");
        assert_eq!(
            object(&table, &source["NSImageName"]).as_string(),
            Some(image)
        );
    }
}

#[test]
fn appkit_controller_keeps_view_identity_and_archive_parent() {
    let table = compile("Controller");
    let controllers = objects(&table, "NSViewController");
    assert_eq!(controllers.len(), 1);
    let controller = controllers[0];
    let view_ref = &controller["NSView"];
    let view = object(&table, view_ref).as_dictionary().unwrap();
    assert_eq!(class(&table, view), "NSView");
    assert_eq!(
        controller["showSeguePresentationStyle"].as_unsigned_integer(),
        Some(0)
    );
    let root = objects(&table, "NSIBObjectData")[0];
    let keys = object(&table, &root["NSObjectsKeys"])
        .as_dictionary()
        .unwrap()["NS.objects"]
        .as_array()
        .unwrap();
    let parents = object(&table, &root["NSObjectsValues"])
        .as_dictionary()
        .unwrap()["NS.objects"]
        .as_array()
        .unwrap();
    let index = keys.iter().position(|key| key == view_ref).unwrap();
    assert_eq!(
        object(&table, &parents[index]).as_dictionary().unwrap(),
        controller
    );
}

#[test]
fn appkit_numeric_cells_preserve_ranges_and_control_identity() {
    for (name, values, mask) in [
        ("Slider", (10., 80., 30.), 70),
        ("Stepper", (2., 20., 4.), 65538),
    ] {
        let table = compile(name);
        let class_name = format!("NS{name}");
        let cell_class = format!("{class_name}Cell");
        let control = objects(&table, &class_name)[0];
        let cell = object(&table, &control["NSCell"]).as_dictionary().unwrap();
        assert_eq!(class(&table, cell), cell_class);
        assert_eq!(
            control["NSControlSendActionMask"].as_unsigned_integer(),
            Some(mask)
        );
        assert_eq!(
            object(&table, &cell["NSControlView"])
                .as_dictionary()
                .unwrap(),
            control
        );
        assert_eq!(cell["NSMinValue"].as_real(), Some(values.0));
        assert_eq!(cell["NSMaxValue"].as_real(), Some(values.1));
        assert_eq!(cell["NSValue"].as_real(), Some(values.2));
        if name == "Stepper" {
            assert_eq!(cell["NSIncrement"].as_real(), Some(2.));
            assert_eq!(cell["NSAutorepeat"].as_boolean(), Some(true));
        }
    }
}

#[test]
fn appkit_container_and_cellless_controls_preserve_reference_properties() {
    let table = compile("Split");
    let split = objects(&table, "NSSplitView")[0];
    assert_eq!(split["NSIsVertical"].as_boolean(), Some(true));
    assert_eq!(split["NSDividerStyle"].as_unsigned_integer(), Some(2));
    let children = object(&table, &split["NSSubviews"])
        .as_dictionary()
        .unwrap()["NS.objects"]
        .as_array()
        .unwrap();
    assert_eq!(children.len(), 2);
    for child in children {
        let fields = object(&table, child).as_dictionary().unwrap();
        assert_eq!(
            object(&table, &fields["NSSuperview"])
                .as_dictionary()
                .unwrap(),
            split
        );
        assert_eq!(
            fields["NSViewClipsToBoundsKeyName"].as_boolean(),
            Some(true)
        );
    }

    let table = compile("Switch");
    let switch = objects(&table, "NSSwitch")[0];
    assert!(!switch.contains_key("NSCell"));
    assert_eq!(
        object(&table, &switch["NSControlContents"]).as_unsigned_integer(),
        Some(1)
    );

    let table = compile("VisualEffect");
    let effect = objects(&table, "NSVisualEffectView")[0];
    assert_eq!(
        effect["NSVisualEffectViewMaterial"].as_unsigned_integer(),
        Some(7)
    );
    assert_eq!(
        effect["NSVisualEffectViewBlendingMode"].as_unsigned_integer(),
        Some(0)
    );
    assert_eq!(
        effect["NSVisualEffectViewState"].as_unsigned_integer(),
        Some(0)
    );
}

#[test]
fn appkit_secure_text_and_image_cell_subclasses_are_preserved() {
    let table = compile("Secure");
    let text_field = objects(&table, "NSSecureTextField")[0];
    let cell = object(&table, &text_field["NSCell"])
        .as_dictionary()
        .unwrap();
    assert_eq!(class(&table, cell), "NSSecureTextFieldCell");
    assert_eq!(cell["NSCellFlags"].as_unsigned_integer(), Some(0x1470_0001));
    let locales = object(&table, &cell["NSAllowedInputLocales"])
        .as_dictionary()
        .unwrap()["NS.objects"]
        .as_array()
        .unwrap();
    assert_eq!(
        object(&table, &locales[0]).as_string(),
        Some("NSAllRomanInputSourcesLocaleIdentifier")
    );

    let table = compile("Image");
    let image = objects(&table, "NSImageView")[0];
    let cell = object(&table, &image["NSCell"]).as_dictionary().unwrap();
    assert_eq!(class(&table, cell), "NSImageCell");
    assert_eq!(cell["NSScale"].as_unsigned_integer(), Some(0));
    let types = object(&table, &image["NSDragTypes"])
        .as_dictionary()
        .unwrap()["NS.objects"]
        .as_array()
        .unwrap();
    assert_eq!(types.len(), 8);
}
