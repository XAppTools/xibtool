use plist::{Dictionary, Value};
use std::process::Command;

fn compile(name: &str) -> Vec<Value> {
    compile_path(&format!("tests/fixtures/AppKitControls{name}.xib"))
}

fn compile_path(path: &str) -> Vec<Value> {
    let tmp = tempfile::tempdir().unwrap();
    let output = tmp.path().join("Control.nib");
    let result = Command::new(env!("CARGO_BIN_EXE_xibtool"))
        .args(["--platform", "macosx", "--compile"])
        .arg(&output)
        .arg(path)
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
fn appkit_bevel_button_scales_and_highlights_contents() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Bevel.xib");
    std::fs::write(
        &path,
        include_str!("fixtures/AppKitExtendedButtonregularSquare.xib")
            .replace(
                r#"type="push""#,
                r#"type="bevel" imageScaling="proportionallyUpOrDown""#,
            )
            .replace(
                r#"lightByBackground="YES" lightByGray="YES""#,
                r#"changeContents="YES" lightByContents="YES""#,
            ),
    )
    .unwrap();
    let table = compile_path(path.to_str().unwrap());
    let cell = objects(&table, "NSButtonCell")[0];
    assert_eq!(
        cell["NSButtonFlags"].as_signed_integer(),
        Some(0xc8804000u32 as i32 as i64)
    );
    assert_eq!(cell["NSButtonFlags2"].as_unsigned_integer(), Some(66));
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
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Image.xib");
    std::fs::write(
        &path,
        include_str!("fixtures/AppKitControlsImage.xib")
            .replace(
                "</imageView>",
                r#"<point key="canvasLocation" x="56" y="464"/></imageView>"#,
            )
            .replace(
                "proportionallyDown",
                r#"proportionallyUpOrDown" alignment="left" refusesFirstResponder="YES"#,
            ),
    )
    .unwrap();
    let table = compile_path(path.to_str().unwrap());
    let cell = objects(&table, "NSImageCell")[0];
    assert_eq!(cell["NSScale"].as_unsigned_integer(), Some(3));
    assert_eq!(
        cell["NSCellFlags2"].as_unsigned_integer(),
        Some(0x0200_0000)
    );
}

#[test]
fn appkit_search_field_and_box_keep_the_apple_internal_objects() {
    let table = compile("Search");
    let field = objects(&table, "NSSearchField")[0];
    let cell = object(&table, &field["NSCell"]).as_dictionary().unwrap();
    assert_eq!(class(&table, cell), "NSSearchFieldCell");
    assert_eq!(
        cell["NSSearchFieldFlags"].as_data(),
        Some([6, 0, 0, 0].as_slice())
    );
    for (key, selector) in [
        ("NSSearchButtonCell", "_searchFieldSearch:"),
        ("NSCancelButtonCell", "_searchFieldCancel:"),
    ] {
        let button = object(&table, &cell[key]).as_dictionary().unwrap();
        assert_eq!(class(&table, button), "NSButtonCell");
        assert_eq!(
            object(&table, &button["NSTarget"]).as_dictionary().unwrap(),
            cell
        );
        assert_eq!(
            object(&table, &button["NSAction"]).as_string(),
            Some(selector)
        );
    }

    let table = compile("Box");
    let container = objects(&table, "NSBox")[0];
    let views = object(&table, &container["NSSubviews"])
        .as_dictionary()
        .unwrap()["NS.objects"]
        .as_array()
        .unwrap();
    assert_eq!(views, &[container["NSContentView"].clone()]);
    let content = object(&table, &container["NSContentView"])
        .as_dictionary()
        .unwrap();
    assert_eq!(
        object(&table, &content["NSFrameSize"]).as_string(),
        Some("{180, 88}")
    );
    let title = object(&table, &container["NSTitleCell"])
        .as_dictionary()
        .unwrap();
    assert_eq!(class(&table, title), "NSTextFieldCell");
    assert_eq!(
        object(&table, &title["NSContents"]).as_string(),
        Some("Group")
    );
}

#[test]
fn appkit_custom_view_runtime_attributes_and_window_controller_are_connected() {
    let table = compile("CustomView");
    let custom = objects(&table, "NSCustomView")[0];
    assert_eq!(
        object(&table, &custom["NSClassName"]).as_string(),
        Some("ReferenceView")
    );
    let class_ref = object(&table, &custom["IBClassReference"])
        .as_dictionary()
        .unwrap();
    assert_eq!(
        object(&table, &class_ref["IBClassName"]).as_string(),
        Some("ReferenceView")
    );
    let children = object(&table, &custom["NSSubviews"])
        .as_dictionary()
        .unwrap()["NS.objects"]
        .as_array()
        .unwrap();
    let child = object(&table, &children[0]).as_dictionary().unwrap();
    assert_eq!(
        object(&table, &child["NSSuperview"])
            .as_dictionary()
            .unwrap(),
        custom
    );

    let table = compile("RuntimeAttributes");
    let custom = objects(&table, "NSClassSwapper")[0];
    let connector = objects(&table, "NSIBUserDefinedRuntimeAttributesConnector")[0];
    assert_eq!(
        object(&table, &connector["NSObject"])
            .as_dictionary()
            .unwrap(),
        custom
    );
    let paths = object(&table, &connector["NSKeyPaths"])
        .as_dictionary()
        .unwrap()["NS.objects"]
        .as_array()
        .unwrap();
    let values = object(&table, &connector["NSValues"])
        .as_dictionary()
        .unwrap()["NS.objects"]
        .as_array()
        .unwrap();
    assert_eq!(
        paths
            .iter()
            .map(|value| object(&table, value).as_string().unwrap())
            .collect::<Vec<_>>(),
        ["fixtureText", "fixtureEnabled"]
    );
    assert_eq!(
        object(&table, &values[0]).as_string(),
        Some("Original runtime value")
    );
    assert_eq!(object(&table, &values[1]).as_boolean(), Some(true));

    let table = compile("WindowController");
    let controller = objects(&table, "NSWindowController")[0];
    let template = object(&table, &controller["IBWindowTemplate"])
        .as_dictionary()
        .unwrap();
    assert_eq!(class(&table, template), "NSWindowTemplate");
    assert_eq!(
        object(&table, &template["NSWindowRect"]).as_string(),
        Some("{{810, 450}, {300, 180}}")
    );
    let connector = objects(&table, "NSIBUserDefinedRuntimeAttributesConnector")[0];
    assert_eq!(
        object(&table, &connector["NSObject"])
            .as_dictionary()
            .unwrap(),
        template
    );
}

#[test]
fn appkit_standard_control_cells_keep_segments_dates_and_menu_targets() {
    let table = compile("Path");
    let path = objects(&table, "NSPathControl")[0];
    let cell = object(&table, &path["NSCell"]).as_dictionary().unwrap();
    assert_eq!(class(&table, cell), "NSPathCell");
    assert_eq!(cell["NSDelegate"], cell["NSControlView"]);

    let table = compile("Segmented");
    let control = objects(&table, "NSSegmentedControl")[0];
    let cell = object(&table, &control["NSCell"]).as_dictionary().unwrap();
    let items = object(&table, &cell["NSSegmentImages"])
        .as_dictionary()
        .unwrap()["NS.objects"]
        .as_array()
        .unwrap();
    assert_eq!(items.len(), 2);
    let first = object(&table, &items[0]).as_dictionary().unwrap();
    assert_eq!(first["NSSegmentItemSelected"].as_boolean(), Some(true));
    assert_eq!(first["NSSegmentItemWidth"].as_real(), Some(60.));
    assert_eq!(
        object(&table, &first["NSSegmentItemLabel"]).as_string(),
        Some("First")
    );

    let table = compile("DatePicker");
    let control = objects(&table, "NSDatePicker")[0];
    let cell = object(&table, &control["NSCell"]).as_dictionary().unwrap();
    let date = object(&table, &cell["NSContents"]).as_dictionary().unwrap();
    assert_eq!(class(&table, date), "NSDate");
    assert_eq!(date["NS.time"].as_real(), Some(0.));

    let table = compile("PopUp");
    let control = objects(&table, "NSPopUpButton")[0];
    let cell = object(&table, &control["NSCell"]).as_dictionary().unwrap();
    let menu = object(&table, &cell["NSMenu"]).as_dictionary().unwrap();
    let items = object(&table, &menu["NSMenuItems"])
        .as_dictionary()
        .unwrap()["NS.objects"]
        .as_array()
        .unwrap();
    assert_eq!(items.len(), 2);
    for item in items {
        let item = object(&table, item).as_dictionary().unwrap();
        assert_eq!(
            object(&table, &item["NSTarget"]).as_dictionary().unwrap(),
            cell
        );
        assert_eq!(
            object(&table, &item["NSAction"]).as_string(),
            Some("_popUpItemAction:")
        );
    }
}

#[test]
fn appkit_tab_and_scroll_containers_preserve_active_and_document_views() {
    let table = compile("Tab");
    let tabs = objects(&table, "NSTabView")[0];
    let items = object(&table, &tabs["NSTabViewItems"])
        .as_dictionary()
        .unwrap()["NS.objects"]
        .as_array()
        .unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(tabs["NSSelectedTabViewItem"], items[0]);
    let first = object(&table, &items[0]).as_dictionary().unwrap();
    let second = object(&table, &items[1]).as_dictionary().unwrap();
    let views = object(&table, &tabs["NSSubviews"]).as_dictionary().unwrap()["NS.objects"]
        .as_array()
        .unwrap();
    assert_eq!(views, &[first["NSView"].clone()]);
    let first_view = object(&table, &first["NSView"]).as_dictionary().unwrap();
    let second_view = object(&table, &second["NSView"]).as_dictionary().unwrap();
    assert_eq!(
        object(&table, &first_view["NSSuperview"])
            .as_dictionary()
            .unwrap(),
        tabs
    );
    assert!(!second_view.contains_key("NSSuperview"));
    assert_eq!(
        object(&table, &first_view["NSFrame"]).as_string(),
        Some("{{10, 33}, {160, 54}}")
    );

    let table = compile("Scroll");
    let scroll = objects(&table, "NSScrollView")[0];
    let clip = object(&table, &scroll["NSContentView"])
        .as_dictionary()
        .unwrap();
    let document = object(&table, &clip["NSDocView"]).as_dictionary().unwrap();
    let scroller = object(&table, &scroll["NSVScroller"])
        .as_dictionary()
        .unwrap();
    assert_eq!(class(&table, clip), "NSClipView");
    assert_eq!(
        object(&table, &document["NSSuperview"])
            .as_dictionary()
            .unwrap(),
        clip
    );
    assert_eq!(
        object(&table, &scroller["NSTarget"])
            .as_dictionary()
            .unwrap(),
        scroll
    );
    assert_eq!(scroller["NSPercent"].as_real(), Some(0.4));
    assert_eq!(
        object(&table, &clip["NSFrameSize"]).as_string(),
        Some("{163, 100}")
    );
    assert_eq!(
        object(&table, &scroller["NSFrame"]).as_string(),
        Some("{{163, 0}, {17, 92.5}}")
    );
    let gestures = object(&table, &scroll["NSGestureRecognizers"])
        .as_dictionary()
        .unwrap()["NS.objects"]
        .as_array()
        .unwrap();
    let pan = object(&table, &gestures[0]).as_dictionary().unwrap();
    assert_eq!(class(&table, pan), "NSPanGestureRecognizer");
    assert_eq!(
        object(&table, &pan["NSGestureRecognizer.target"])
            .as_dictionary()
            .unwrap(),
        scroll
    );
}

#[test]
fn appkit_color_well_retains_srgb_components_and_valid_profile() {
    let table = compile("ColorWell");
    let well = objects(&table, "NSColorWell")[0];
    let color = object(&table, &well["NSColor"]).as_dictionary().unwrap();
    assert_eq!(color["NSColorSpace"].as_unsigned_integer(), Some(1));
    assert_eq!(
        color["NSComponents"].as_data(),
        Some(b"0.2 0.4 0.6 1".as_slice())
    );
    let legacy = std::str::from_utf8(color["NSRGB"].as_data().unwrap())
        .unwrap()
        .trim_end_matches('\0');
    let components = legacy
        .split_whitespace()
        .map(|value| value.parse::<f64>().unwrap())
        .collect::<Vec<_>>();
    for (actual, expected) in components
        .iter()
        .zip([0.1558162719, 0.3198637366, 0.5289341807])
    {
        assert!((actual - expected).abs() < 0.0001, "{actual} != {expected}");
    }
    let space = object(&table, &color["NSCustomColorSpace"])
        .as_dictionary()
        .unwrap();
    assert_eq!(space["NSID"].as_unsigned_integer(), Some(7));
    let profile = object(&table, &space["NSICC"]).as_data().unwrap();
    assert_eq!(profile.len(), 480);
    assert_eq!(&profile[36..40], b"acsp");
}

#[test]
fn appkit_combo_box_items_and_internal_table_cycle_remain_connected() {
    let table = compile("ComboBox");
    let combo = objects(&table, "NSComboBox")[0];
    let cell = object(&table, &combo["NSCell"]).as_dictionary().unwrap();
    assert_eq!(class(&table, cell), "NSComboBoxCell");
    assert_eq!(cell["NSVisibleItemCount"].as_unsigned_integer(), Some(5));
    let items = object(&table, &cell["NSPopUpListData"])
        .as_dictionary()
        .unwrap()["NS.objects"]
        .as_array()
        .unwrap();
    assert_eq!(
        items
            .iter()
            .map(|value| object(&table, value).as_string().unwrap())
            .collect::<Vec<_>>(),
        ["First", "Second"]
    );
    let list = object(&table, &cell["NSTableView"])
        .as_dictionary()
        .unwrap();
    assert_eq!(class(&table, list), "NSComboTableView");
    assert_eq!(
        object(&table, &list["NSDataSource"])
            .as_dictionary()
            .unwrap(),
        cell
    );
    let columns = object(&table, &list["NSTableColumns"])
        .as_dictionary()
        .unwrap()["NS.objects"]
        .as_array()
        .unwrap();
    let column = object(&table, &columns[0]).as_dictionary().unwrap();
    assert_eq!(class(&table, column), "NSTableColumn");
    assert_eq!(
        object(&table, &column["NSTableView"])
            .as_dictionary()
            .unwrap(),
        list
    );
    let data = object(&table, &column["NSDataCell"])
        .as_dictionary()
        .unwrap();
    assert_eq!(
        object(&table, &data["NSControlView"])
            .as_dictionary()
            .unwrap(),
        list
    );
}

#[test]
fn appkit_storyboard_controls_encode_numeric_and_data_foundation_objects() {
    let source = include_str!("fixtures/AppKitStoryboard.storyboard");
    let controls = [
        include_str!("fixtures/AppKitControlsColorWell.xib"),
        include_str!("fixtures/AppKitControlsComboBox.xib"),
    ]
    .map(|xml| {
        let start = xml
            .find("<customObject id=\"-3\" userLabel=\"Application\"/>")
            .unwrap();
        let trailing = &xml[start..];
        let first = trailing.find("/>").unwrap() + 2;
        let last = trailing.find("</objects>").unwrap();
        &trailing[first..last]
    });
    let marker = r#"<view key="view" id="Viw-Ob-a01">"#;
    let offset = source.find(marker).unwrap();
    let end = offset + source[offset..].find("</view>").unwrap();
    let input = format!(
        "{}<subviews>{}{}</subviews>{}",
        &source[..end],
        controls[0],
        controls[1],
        &source[end..]
    );
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("Controls.storyboard");
    let output = tmp.path().join("Controls.storyboardc");
    std::fs::write(&source, input).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_xibtool"))
        .args(["--platform", "macosx", "--compile"])
        .arg(&output)
        .arg(&source)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let bytes = std::fs::read(output.join("Viw-Ct-a01-view-Viw-Ob-a01.nib")).unwrap();
    assert!(bytes.starts_with(b"NIBArchive"));
    for field in [
        b"NSColorWell".as_slice(),
        b"NSComboTableView",
        b"NS.dblval",
        b"NSData",
        b"acsp",
    ] {
        assert!(
            bytes.windows(field.len()).any(|window| window == field),
            "missing {:?}",
            field
        );
    }
}

#[test]
fn appkit_resources_accessibility_default_view_and_explicit_popup_are_preserved() {
    let table = compile("DefaultCustomView");
    let view = objects(&table, "NSCustomView")[0];
    assert_eq!(
        object(&table, &view["NSClassName"]).as_string(),
        Some("NSView")
    );
    assert!(!view.contains_key("IBClassReference"));

    let table = compile("ImageResource");
    let image = objects(&table, "NSImageCell")[0];
    let resource = object(&table, &image["NSContents"])
        .as_dictionary()
        .unwrap();
    assert_eq!(class(&table, resource), "NSCustomResource");
    assert_eq!(
        object(&table, &resource["NSResourceName"]).as_string(),
        Some("NSComputer")
    );
    assert_eq!(
        object(&table, &resource["IBNamespaceID"]).as_string(),
        Some("system")
    );

    let table = compile("Accessibility");
    let connector = objects(&table, "NSNibAXAttributeConnector")[0];
    assert_eq!(
        object(&table, &connector["AXAttributeValueArchiveKey"]).as_string(),
        Some("Confirm selection")
    );
    assert_eq!(
        class(
            &table,
            object(&table, &connector["AXDestinationArchiveKey"])
                .as_dictionary()
                .unwrap()
        ),
        "NSButton"
    );
    let root = objects(&table, "NSIBObjectData")[0];
    let connectors = object(&table, &root["NSAccessibilityConnectors"])
        .as_dictionary()
        .unwrap()["NS.objects"]
        .as_array()
        .unwrap();
    assert_eq!(
        object(&table, &connectors[0]).as_dictionary().unwrap(),
        connector
    );

    let table = compile("PopUpSecond");
    let cell = objects(&table, "NSPopUpButtonCell")[0];
    assert_eq!(cell["NSSelectedIndex"].as_signed_integer(), Some(1));
    let selected = object(&table, &cell["NSMenuItem"]).as_dictionary().unwrap();
    assert_eq!(selected["NSState"].as_unsigned_integer(), Some(1));
    assert_eq!(
        object(&table, &selected["NSTitle"]).as_string(),
        Some("Second")
    );
}

#[test]
fn appkit_stack_collection_and_layout_guides_keep_the_reference_graph() {
    let table = compile("LayoutGuide");
    let guides = objects(&table, "NSLayoutGuide");
    assert_eq!(guides.len(), 2);
    let constraint = objects(&table, "NSLayoutConstraint")[0];
    let guide = object(&table, &constraint["NSSecondItem"])
        .as_dictionary()
        .unwrap();
    assert_eq!(
        object(&table, &guide["NSLayoutGuideIdentifier"]).as_string(),
        Some("NSViewSafeAreaLayoutGuide")
    );

    let table = compile("Stack");
    let stack = objects(&table, "NSStackView")[0];
    let container = object(&table, &stack["NSStackViewBeginningContainer"])
        .as_dictionary()
        .unwrap();
    assert_eq!(class(&table, container), "NSStackViewContainer");
    assert_eq!(
        object(&table, &container["NSStackViewContainerStackView"])
            .as_dictionary()
            .unwrap(),
        stack
    );
    assert_eq!(stack["NSStackViewSpacing"].as_real(), Some(8.));
    assert_eq!(
        object(&table, &stack["NSFrame"]).as_string(),
        Some("{{0, 48}, {180, 52}}")
    );
    let views = objects(&table, "NSView");
    for (view, expected) in views
        .iter()
        .zip(["{{0, -48}, {180, 40}}", "{{0, -48}, {180, 52}}"])
    {
        assert_eq!(object(&table, &view["NSFrame"]).as_string(), Some(expected));
    }
    let table = compile("StackLarge");
    let stack = objects(&table, "NSStackView")[0];
    assert_eq!(
        object(&table, &stack["NSFrame"]).as_string(),
        Some("{{0, 40}, {240, 80}}")
    );
    let views = objects(&table, "NSView");
    for (view, expected) in views
        .iter()
        .zip(["{{0, -40}, {240, 32}}", "{{0, -40}, {240, 80}}"])
    {
        assert_eq!(object(&table, &view["NSFrame"]).as_string(), Some(expected));
    }

    let table = compile("Collection");
    let collection = objects(&table, "NSCollectionView")[0];
    let core = object(&table, &collection["NSCollectionViewCore"])
        .as_dictionary()
        .unwrap();
    let layout = object(&table, &core["UICollectionLayout"])
        .as_dictionary()
        .unwrap();
    assert_eq!(class(&table, layout), "NSCollectionViewFlowLayout");
    assert_eq!(layout["NSInteritemSpacing"].as_real(), Some(8.));

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Collection.xib");
    std::fs::write(&path,include_str!("fixtures/AppKitControlsCollection.xib").replace("<size key=",r#"<edgeInsets key="sectionInset" left="10" top="12" right="14" bottom="16"/><size key="#)).unwrap();
    let table = compile_path(path.to_str().unwrap());
    let flow = objects(&table, "NSCollectionViewFlowLayout")[0];
    let insets = object(&table, &flow["NSSectionInset"])
        .as_dictionary()
        .unwrap();
    assert_eq!(class(&table, insets), "NSValue");
    assert_eq!(insets["NS.special"].as_unsigned_integer(), Some(12));
    for (side, expected) in [("left", 10.), ("top", 12.), ("right", 14.), ("bottom", 16.)] {
        assert_eq!(
            insets[&format!("NS.edgeval.{side}")].as_real(),
            Some(expected)
        );
    }
    let table = compile("CollectionItem");
    let item = objects(&table, "NSCollectionViewItem")[0];
    assert_eq!(
        class(
            &table,
            object(&table, &item["NSView"]).as_dictionary().unwrap()
        ),
        "NSView"
    );
}

#[test]
fn appkit_table_outline_toolbar_and_text_views_preserve_owner_relationships() {
    for name in ["Table", "Outline"] {
        let table = compile(name);
        let class_name = if name == "Table" {
            "NSTableView"
        } else {
            "NSOutlineView"
        };
        let view = objects(&table, class_name)[0];
        let column = objects(&table, "NSTableColumn")[0];
        let data = object(&table, &column["NSDataCell"])
            .as_dictionary()
            .unwrap();
        assert_eq!(
            object(&table, &column["NSTableView"])
                .as_dictionary()
                .unwrap(),
            view
        );
        assert_eq!(
            object(&table, &data["NSControlView"])
                .as_dictionary()
                .unwrap(),
            view
        );
        assert_eq!(column["NSWidth"].as_real(), Some(180.));
    }
    let table = compile("TableCellView");
    let cell = objects(&table, "NSTableCellView")[0];
    let connection = objects(&table, "NSNibOutletConnector")[0];
    assert_eq!(
        object(&table, &connection["NSSource"])
            .as_dictionary()
            .unwrap(),
        cell
    );
    assert_eq!(
        object(&table, &connection["NSLabel"]).as_string(),
        Some("textField")
    );

    let table = compile("Toolbar");
    let window = objects(&table, "NSWindowTemplate")[0];
    let toolbar = object(&table, &window["NSViewClass"])
        .as_dictionary()
        .unwrap();
    assert_eq!(class(&table, toolbar), "NSToolbar");
    let items = object(&table, &toolbar["NSToolbarIBDefaultItems"])
        .as_dictionary()
        .unwrap()["NS.objects"]
        .as_array()
        .unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(
        class(&table, object(&table, &items[1]).as_dictionary().unwrap()),
        "NSToolbarFlexibleSpaceItem"
    );

    let table = compile("TextView");
    let text_view = objects(&table, "NSTextView")[0];
    let container = object(&table, &text_view["NSTextContainer"])
        .as_dictionary()
        .unwrap();
    assert_eq!(
        object(&table, &container["NSTextView"])
            .as_dictionary()
            .unwrap(),
        text_view
    );
    let manager = object(&table, &container["NSLayoutManager"])
        .as_dictionary()
        .unwrap();
    let storage = object(&table, &manager["NSTextStorage"])
        .as_dictionary()
        .unwrap();
    let string = object(&table, &storage["NSString"])
        .as_dictionary()
        .unwrap();
    assert_eq!(
        string["NS.string"].as_string(),
        Some("Original fixture document.")
    );

    let table = compile("ColorWellNamed");
    let well = objects(&table, "NSColorWell")[0];
    let color = object(&table, &well["NSColor"]).as_dictionary().unwrap();
    assert_eq!(
        object(&table, &color["NSColorName"]).as_string(),
        Some("controlTextColor")
    );
}

#[test]
fn appkit_outlet_collections_group_by_property_and_keep_order() {
    let table = compile_path("tests/fixtures/AppKitOutletCollection.xib");
    let connectors = objects(&table, "NSNibOutletCollectionConnector");
    assert_eq!(connectors.len(), 2);
    for (connector, property, class, append) in [
        (connectors[0], "views", "NSArray", false),
        (connectors[1], "existingViews", "NSMutableArray", true),
    ] {
        assert_eq!(
            object(&table, &connector["NSLabel"]).as_string(),
            Some(property)
        );
        assert_eq!(
            object(&table, &connector["NSRuntimeCollectionClassName"]).as_string(),
            Some(class)
        );
        assert_eq!(
            connector["NSAddsContentToExistingCollection"].as_boolean(),
            Some(append)
        );
        let destinations = object(&table, &connector["NSDestination"])
            .as_dictionary()
            .unwrap()["NS.objects"]
            .as_array()
            .unwrap();
        assert_eq!(destinations.len(), 2);
        for (destination, frame) in destinations.iter().zip(["{20, 10}", "{30, 10}"]) {
            let view = object(&table, destination).as_dictionary().unwrap();
            assert_eq!(
                object(&table, &view["NSFrameSize"]).as_string(),
                Some(frame)
            );
        }
    }
    let invalid = include_str!("fixtures/AppKitOutletCollection.xib")
        .replace("collectionClass=\"NSArray\"", "collectionClass=\"NSSet\"");
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("Invalid.xib");
    let output = tmp.path().join("Invalid.nib");
    std::fs::write(&source, invalid).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_xibtool"))
        .args(["--compile"])
        .arg(&output)
        .arg(&source)
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(
        String::from_utf8_lossy(&result.stderr)
            .contains("Unsupported AppKit outlet collection class NSSet")
    );
    assert!(!output.exists());
}
#[test]
fn appkit_reference_variants_compile_and_preserve_extended_fields() {
    for name in [
        "BoxLarge",
        "TabLarge",
        "ScrollLarge",
        "StackHorizontal",
        "TableTwoColumns",
        "ImageNamed",
        "LayoutMargins",
        "TextFieldPlaceholder",
        "TextViewAttributed",
        "ToggleButton",
        "ViewIdentifier",
        "WindowRestore",
    ] {
        compile(name);
    }
    let table = compile("TextViewAttributed");
    let storage = objects(&table, "NSTextStorage")[0];
    let info = object(&table, &storage["NSAttributeInfo"])
        .as_dictionary()
        .unwrap();
    assert_eq!(info["NS.data"].as_data(), Some(&[17, 0, 14, 1][..]));
    let attrs = object(&table, &storage["NSAttributes"])
        .as_dictionary()
        .unwrap();
    assert_eq!(attrs["NS.objects"].as_array().unwrap().len(), 2);
    let table = compile("StackHorizontal");
    let stack = objects(&table, "NSStackView")[0];
    assert_eq!(
        stack["NSStackViewOrientation"].as_unsigned_integer(),
        Some(0)
    );
    assert_eq!(stack["NSStackViewAlignment"].as_unsigned_integer(), Some(3));
    let table = compile("LayoutMargins");
    let guides = objects(&table, "NSLayoutGuide");
    assert_eq!(guides.len(), 1);
    assert_eq!(
        object(&table, &guides[0]["NSLayoutGuideIdentifier"]).as_string(),
        Some("NSViewLayoutMarginsGuide")
    );
}
#[test]
fn appkit_bezel_scroll_view_preserves_two_scrollers_and_content_geometry() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Autohide.xib");
    let source = include_str!("fixtures/AppKitControlsScrollBoth.xib")
        .replace(
            r#"borderType="bezel" hasVerticalScroller="YES" hasHorizontalScroller="YES""#,
            r#"autohidesScrollers="YES" usesPredominantAxisScrolling="NO""#,
        )
        .replace("<scroller ", r#"<scroller hidden="YES" "#)
        .replace(r#"width="260" height="250""#, r#"width="178" height="98""#)
        .replace(r#"width="165" height="85""#, r#"width="178" height="98""#);
    std::fs::write(&path, source).unwrap();
    let table = compile_path(path.to_str().unwrap());
    assert_eq!(
        objects(&table, "NSScrollView")[0]["NSsFlags"].as_unsigned_integer(),
        Some(133682)
    );
    let clip = objects(&table, "NSClipView")[0];
    assert_eq!(
        object(&table, &clip["NSFrame"]).as_string(),
        Some("{{1, 1}, {178, 98}}")
    );
    let table = compile("ScrollBoth");
    let scroll = objects(&table, "NSScrollView")[0];
    assert_eq!(scroll["NSsFlags"].as_unsigned_integer(), Some(198898));
    let clip = object(&table, &scroll["NSContentView"])
        .as_dictionary()
        .unwrap();
    let document = object(&table, &clip["NSDocView"]).as_dictionary().unwrap();
    let horizontal = object(&table, &scroll["NSHScroller"])
        .as_dictionary()
        .unwrap();
    let vertical = object(&table, &scroll["NSVScroller"])
        .as_dictionary()
        .unwrap();
    for (view, frame) in [
        (clip, "{{1, 1}, {161, 81}}"),
        (document, "{{0, -4}, {260, 250}}"),
        (horizontal, "{{8.5, 82}, {153.5, 17}}"),
        (vertical, "{{162, 1}, {17, 81}}"),
    ] {
        assert_eq!(object(&table, &view["NSFrame"]).as_string(), Some(frame));
    }
    assert_eq!(
        object(&table, &clip["NSBounds"]).as_string(),
        Some("{{0, 15}, {161, 81}}")
    );
    assert_eq!(horizontal["NSsFlags"].as_unsigned_integer(), Some(1));
    assert!(!horizontal.contains_key("NSCurValue"));
    assert_eq!(horizontal["NSPercent"].as_real(), Some(161. / 260.));
    assert_eq!(vertical["NSPercent"].as_real(), Some(81. / 250.));
    assert!((vertical["NSCurValue"].as_real().unwrap() - 0.8875739644970414).abs() < 1e-12);
}
#[test]
fn stack_distributions_and_flat_spacing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Stack.xib");
    let source = include_str!("fixtures/AppKitExtendedStackEqual.xib");
    let start = source.find("<subviews>").unwrap();
    let end = source.find("</stackView>").unwrap();
    std::fs::write(&path, format!("{}{}", &source[..start], &source[end..])).unwrap();
    let table = compile_path(path.to_str().unwrap());
    let container = objects(&table, "NSStackViewContainer")[0];
    assert!(
        object(&table, &container["NSStackViewContainerNonDroppedViews"])
            .as_dictionary()
            .unwrap()["NS.objects"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    for (orientation, alignment) in [("horizontal", "top"), ("vertical", "leading")] {
        for (name, expected) in [
            ("fillEqually", 1),
            ("fillProportionally", 2),
            ("equalSpacing", 3),
            ("equalCentering", 4),
        ] {
            std::fs::write(
                &path,
                source
                    .replace("horizontal", orientation)
                    .replace("alignment=\"top\"", &format!("alignment=\"{alignment}\""))
                    .replace("fillEqually", name)
                    .replace("3.4028234663852886e+38", "18"),
            )
            .unwrap();
            let table = compile_path(path.to_str().unwrap());
            let stack = objects(&table, "NSStackView")[0];
            assert_eq!(
                stack["NSStackViewOrientation"].as_unsigned_integer(),
                Some(u64::from(orientation == "vertical"))
            );
            assert_eq!(
                stack["NSStackViewdistribution"].as_unsigned_integer(),
                Some(expected)
            );
            let container = objects(&table, "NSStackViewContainer")[0];
            assert_eq!(
                container["NSStackViewContainerViewToCustomAfterSpaceMap"]
                    .as_uid()
                    .unwrap()
                    .get(),
                0
            );
        }
    }
}
#[test]
fn appkit_extended_reference_cases_compile_and_keep_runtime_fields() {
    for name in [
        "ArrayBinding",
        "ObjectBinding",
        "ButtonCustom",
        "Buttondisclosure",
        "ButtonhelpButton",
        "Buttonrecessed",
        "ButtonregularSquare",
        "ButtonroundedDisclosure",
        "ButtonsmallSquare",
        "ButtontexturedRounded",
        "FieldCustom",
        "FontLabel",
        "FontMenu",
        "FontMessage",
        "FontMini",
        "FontTitle",
        "GuideExplicit",
        "RuntimeColor",
        "RuntimeInteger",
        "RuntimeNumber",
        "RuntimePoint",
        "RuntimeRange",
        "RuntimeRect",
        "RuntimeSize",
        "SplitPriority",
        "StackCenter",
        "StackEqual",
        "StackVisibility",
        "TextAlignment",
        "TextColor",
        "TextColorRun",
        "TextFieldRight",
        "TextKern",
        "TextStrike",
        "TextUnderline",
        "ViewControllerCustom",
        "WindowAnimation",
        "Windowbottom",
        "WindowControllerCustom",
        "WindowCustom",
        "WindowFullStyle",
        "Windowleft",
        "WindowPanel",
        "Windowright",
        "Windowtop",
    ] {
        compile_path(&format!("tests/fixtures/AppKitExtended{name}.xib"));
    }
    let table = compile_path("tests/fixtures/AppKitExtendedRuntimePoint.xib");
    let value = objects(&table, "NSValue")[0];
    assert_eq!(value["NS.special"].as_unsigned_integer(), Some(1));
    assert_eq!(
        object(&table, &value["NS.pointval"]).as_string(),
        Some("{12, 34}")
    );
    let table = compile_path("tests/fixtures/AppKitExtendedRuntimeRange.xib");
    let value = objects(&table, "NSValue")[0];
    assert_eq!(
        object(&table, &value["NS.rangeval.location"]).as_unsigned_integer(),
        Some(4)
    );
    assert_eq!(
        object(&table, &value["NS.rangeval.length"]).as_unsigned_integer(),
        Some(12)
    );
    let table = compile_path("tests/fixtures/AppKitExtendedStackCenter.xib");
    let view = objects(&table, "NSStackView")[0];
    assert_eq!(view["NSStackViewAlignment"].as_unsigned_integer(), Some(10));
    assert_eq!(
        view["NSStackViewSecondaryAlignment"].as_unsigned_integer(),
        Some(3)
    );
    let table = compile_path("tests/fixtures/AppKitExtendedStackVisibility.xib");
    let map = objects(&table, "NSMapTable")[0];
    assert_eq!(map["NS.count"].as_unsigned_integer(), Some(2));
    assert_eq!(object(&table, &map["$3"]).as_real(), Some(750.));
    let table = compile_path("tests/fixtures/AppKitExtendedSplitPriority.xib");
    let split = objects(&table, "NSSplitView")[0];
    let priorities = object(&table, &split["NSHoldingPriorities"])
        .as_dictionary()
        .unwrap();
    assert_eq!(priorities["NS.keys"].as_array().unwrap().len(), 2);
    let table = compile_path("tests/fixtures/AppKitExtendedWindowright.xib");
    let window = objects(&table, "NSWindowTemplate")[0];
    assert_eq!(window["NSWTFlags"].as_unsigned_integer(), Some(1617963008));
    assert_eq!(
        object(&table, &window["NSWindowRect"]).as_string(),
        Some("{{20, 450}, {300, 180}}")
    );
    let table = compile_path("tests/fixtures/AppKitExtendedWindowAnimation.xib");
    let window = objects(&table, "NSWindowTemplate")[0];
    assert_eq!(
        window["NSWindowAnimationBehavior"].as_unsigned_integer(),
        Some(3)
    );
    assert_eq!(
        object(&table, &window["NSWindowSubtitle"]).as_string(),
        Some("Fixture subtitle")
    );
    let table = compile_path("tests/fixtures/AppKitExtendedButtonCustom.xib");
    let button = objects(&table, "NSClassSwapper")[0];
    assert_eq!(
        object(&table, &button["NSClassName"]).as_string(),
        Some("ReferenceButton")
    );
    assert_eq!(
        object(&table, &button["NSOriginalClassName"]).as_string(),
        Some("NSButton")
    );
    let table = compile_path("tests/fixtures/AppKitExtendedArrayBinding.xib");
    let controller = objects(&table, "NSArrayController")[0];
    let connector = objects(&table, "NSNibBindingConnector")[0];
    assert_eq!(
        object(&table, &connector["NSDestination"])
            .as_dictionary()
            .unwrap(),
        controller
    );
}
#[test]
fn appkit_table_prototype_contains_reusable_native_nib() {
    let table = compile_path("tests/fixtures/AppKitExtendedTablePrototype.xib");
    let view = objects(&table, "NSTableView")[0];
    let prototypes = object(&table, &view["NSTableViewArchivedReusableViewsKey"])
        .as_dictionary()
        .unwrap();
    let keys = prototypes["NS.keys"].as_array().unwrap();
    let values = prototypes["NS.objects"].as_array().unwrap();
    assert_eq!(keys.len(), 1);
    assert_eq!(object(&table, &keys[0]).as_string(), Some("FixtureCell"));
    let nib = object(&table, &values[0]).as_dictionary().unwrap();
    assert_eq!(class(&table, nib), "NSNib");
    assert_eq!(nib["NSNibFileIsKeyed"].as_boolean(), Some(true));
    assert_eq!(nib["NSNibFileUseParentBundle"].as_boolean(), Some(true));
    let data = object(&table, &nib["NSNibFileData"]).as_data().unwrap();
    assert!(data.starts_with(b"NIBArchive"));
    assert!(
        data.windows("FixtureCell".len())
            .any(|bytes| bytes == b"FixtureCell")
    );
    let prototype = objects(&table, "NSTableCellView")[0];
    assert_eq!(
        object(&table, &prototype["NSFrame"]).as_string(),
        Some("{{11, 1}, {189, 24}}")
    );
}
#[test]
fn appkit_accessibility_multiple_attributes_keep_separate_connectors() {
    let table = compile_path("tests/fixtures/AppKitExtendedAccessibilityMore.xib");
    let connectors = objects(&table, "NSNibAXAttributeConnector");
    assert_eq!(connectors.len(), 3);
    for (connector, (name, value)) in connectors.iter().zip([
        ("AXDescription", "Confirm selection"),
        ("AXHelp", "Confirm help"),
        ("AXIdentifier", "FixtureAX"),
    ]) {
        let kind = object(&table, &connector["AXAttributeTypeArchiveKey"])
            .as_dictionary()
            .unwrap();
        assert_eq!(kind["NS.string"].as_string(), Some(name));
        assert_eq!(
            object(&table, &connector["AXAttributeValueArchiveKey"]).as_string(),
            Some(value)
        );
    }
}
#[test]
fn appkit_window_position_masks_follow_all_apple_reference_combinations() {
    // All sixteen captured source combinations with the source position
    // {20,30}, content size {300,180} and design screen {1920,1080}.
    let masks = [
        0x60782800, 0x60682800, 0x60702800, 0x60782800, 0x60382800, 0x60282800, 0x60302800,
        0x60382800, 0x60582800, 0x60002800, 0x60502800, 0x60582800, 0x60782800, 0x60682800,
        0x60702800, 0x60782800,
    ];
    for (index, expected) in masks.into_iter().enumerate() {
        let table = compile_path(&format!(
            "tests/fixtures/AppKitExtendedWindowMask{index}.xib"
        ));
        let window = objects(&table, "NSWindowTemplate")[0];
        let x = if index & 3 == 0 { 810 } else { 20 };
        let y = if index & 12 == 0 { 450 } else { 30 };
        let frame = format!("{{{{{x}, {y}}}, {{300, 180}}}}");
        assert_eq!(window["NSWTFlags"].as_unsigned_integer(), Some(expected));
        assert_eq!(
            object(&table, &window["NSWindowRect"]).as_string(),
            Some(frame.as_str())
        );
    }
    for (name, behavior) in [("none", 2), ("utilityWindow", 4), ("alertPanel", 5)] {
        let table = compile_path(&format!(
            "tests/fixtures/AppKitExtendedWindowAnimation{name}.xib"
        ));
        assert_eq!(
            objects(&table, "NSWindowTemplate")[0]["NSWindowAnimationBehavior"]
                .as_unsigned_integer(),
            Some(behavior)
        );
    }
}

#[test]
fn appkit_extended_controller_flags_and_prototype_size_follow_reference() {
    let table = compile_path("tests/fixtures/AppKitExtendedObjectBindingManual.xib");
    let controller = objects(&table, "NSObjectController")[0];
    assert!(!controller.contains_key("NSEditable"));
    assert!(!controller.contains_key("NSAutomaticallyPreparesContent"));
    let table = compile_path("tests/fixtures/AppKitExtendedArrayBindingFlags.xib");
    let controller = objects(&table, "NSArrayController")[0];
    assert!(!controller.contains_key("NSAvoidsEmptySelection"));
    assert!(!controller.contains_key("NSPreservesSelection"));
    assert!(!controller.contains_key("NSSelectsInsertedObjects"));
    assert!(!controller.contains_key("NSClearsFilterPredicateOnInsertion"));
    assert_eq!(
        controller["NSFilterRestrictsInsertion"].as_boolean(),
        Some(true)
    );
    let table = compile_path("tests/fixtures/AppKitExtendedObjectBindingClass.xib");
    let controller = objects(&table, "NSObjectController")[0];
    assert_eq!(
        object(&table, &controller["NSObjectClassName"]).as_string(),
        Some("NSString")
    );
    let table = compile_path("tests/fixtures/AppKitExtendedTablePrototypeLarge.xib");
    let prototype = objects(&table, "NSTableCellView")[0];
    assert_eq!(
        object(&table, &prototype["NSFrame"]).as_string(),
        Some("{{11, 1}, {309, 28}}")
    );
}
#[test]
fn appkit_extended_scroll_tab_collection_and_binding_graphs() {
    for (name, flags, clip_size, horizontal, vertical) in [
        ("ScrollBezelH", 198818, "{178, 98}", true, false),
        ("ScrollBezelV", 198738, "{161, 98}", false, true),
        ("ScrollLineBoth", 198897, "{161, 81}", true, true),
        ("ScrollLineV", 198737, "{161, 98}", false, true),
        ("ScrollNoneBoth", 198896, "{163, 83}", true, true),
        ("ScrollNoneH", 198816, "{180, 83}", true, false),
        ("ScrollNoScollers", 198656, "{180, 100}", false, false),
    ] {
        let table = compile_path(&format!("tests/fixtures/AppKitExtended{name}.xib"));
        let scroll = objects(&table, "NSScrollView")[0];
        let clip = object(&table, &scroll["NSContentView"])
            .as_dictionary()
            .unwrap();
        let size = clip
            .get("NSFrameSize")
            .or_else(|| clip.get("NSFrame"))
            .unwrap();
        assert!(
            object(&table, size)
                .as_string()
                .unwrap()
                .contains(clip_size)
        );
        assert_eq!(scroll["NSsFlags"].as_unsigned_integer(), Some(flags));
        assert_eq!(scroll.contains_key("NSHScroller"), horizontal);
        assert_eq!(scroll.contains_key("NSVScroller"), vertical);
    }
    for (style, flags, frame) in [
        ("bottomTabsBezelBorder", 2, "{{10, 7}, {160, 62}}"),
        ("noTabsBezelBorder", 4, "{{10, 7}, {160, 80}}"),
        ("noTabsLineBorder", 5, "{{1, 1}, {178, 98}}"),
        ("noTabsNoBorder", 6, "{180, 100}"),
    ] {
        let table = compile_path(&format!("tests/fixtures/AppKitExtendedTab{style}.xib"));
        let tabs = objects(&table, "NSTabView")[0];
        assert_eq!(tabs["NSTvFlags"].as_unsigned_integer(), Some(flags));
        let selected = object(&table, &tabs["NSNextKeyView"])
            .as_dictionary()
            .unwrap();
        let size = selected
            .get("NSFrameSize")
            .or_else(|| selected.get("NSFrame"))
            .unwrap();
        assert_eq!(object(&table, size).as_string(), Some(frame));
    }
    let table = compile_path("tests/fixtures/AppKitExtendedCollectionHorizontal.xib");
    assert_eq!(
        objects(&table, "NSCollectionViewFlowLayout")[0]["NSScrollDirection"].as_unsigned_integer(),
        Some(1)
    );
    let table = compile_path("tests/fixtures/AppKitExtendedCollectionHeader.xib");
    let flow = objects(&table, "NSCollectionViewFlowLayout")[0];
    for (key, size) in [
        ("NSHeaderReferenceSize", "{100, 20}"),
        ("NSFooterReferenceSize", "{100, 16}"),
    ] {
        let value = object(&table, &flow[key]).as_dictionary().unwrap();
        assert_eq!(object(&table, &value["NS.sizeval"]).as_string(), Some(size));
    }
    let table = compile_path("tests/fixtures/AppKitExtendedCollectionSelection.xib");
    let collection = objects(&table, "NSCollectionView")[0];
    assert_eq!(
        collection["NSAllowsMultipleSelection"].as_boolean(),
        Some(true)
    );
    assert_eq!(
        collection["NSAvoidsEmptySelection"].as_boolean(),
        Some(true)
    );
    for name in ["BindingReal", "BindingDictionary", "UserDefaultsBinding"] {
        let table = compile_path(&format!("tests/fixtures/AppKitExtended{name}.xib"));
        let binding = objects(&table, "NSNibBindingConnector")[0];
        let options = object(&table, &binding["NSOptions"])
            .as_dictionary()
            .unwrap();
        let value = object(&table, &options["NS.objects"].as_array().unwrap()[0]);
        match name {
            "BindingReal" => assert_eq!(value.as_real(), Some(12.5)),
            "BindingDictionary" => {
                let dictionary = value.as_dictionary().unwrap();
                assert_eq!(class(&table, dictionary), "NSDictionary");
                assert_eq!(
                    object(&table, &dictionary["NS.objects"].as_array().unwrap()[0]).as_string(),
                    Some("Empty")
                );
            }
            "UserDefaultsBinding" => {
                let controller = object(&table, &binding["NSDestination"])
                    .as_dictionary()
                    .unwrap();
                assert_eq!(class(&table, controller), "NSUserDefaultsController");
                assert_eq!(controller["NSSharedInstance"].as_boolean(), Some(true));
            }
            _ => unreachable!(),
        }
    }
}
#[test]
fn appkit_canvas_guides_do_not_modify_the_runtime_archive() {
    let baseline = compile("LayoutGuide");
    let canvas = compile_path("tests/fixtures/AppKitExtendedGuideCanvas.xib");
    assert_eq!(canvas, baseline);
}
#[test]
fn appkit_multicolumn_table_prototypes_preserve_per_column_and_row_frames() {
    for (name, expected) in [
        (
            "TablePrototypeTwoColumns",
            vec!["{{11, 1}, {125, 24}}", "{{139, 1}, {144, 24}}"],
        ),
        (
            "TablePrototypeEqualColumns",
            vec!["{{11, 1}, {145, 24}}", "{{159, 1}, {144, 24}}"],
        ),
        (
            "TablePrototypeUnequalColumns",
            vec!["{{14, 1}, {82, 24}}", "{{105, 1}, {221, 24}}"],
        ),
        (
            "TablePrototypeTwoRows",
            vec!["{{11, 1}, {189, 24}}", "{{11, 27}, {189, 30}}"],
        ),
        (
            "OutlinePrototypeTwoColumns",
            vec!["{{11, 1}, {125, 24}}", "{{139, 1}, {144, 24}}"],
        ),
        (
            "TablePrototypeThreeColumns",
            vec![
                "{{11, 1}, {125, 24}}",
                "{{139, 1}, {140, 24}}",
                "{{282, 1}, {114, 24}}",
            ],
        ),
        (
            "TablePrototypeEvenSpacing",
            vec!["{{12, 2}, {124, 24}}", "{{140, 2}, {144, 24}}"],
        ),
        (
            "TablePrototypeNarrow",
            vec!["{{11, 1}, {125, 24}}", "{{139, 1}, {144, 24}}"],
        ),
        (
            "TablePrototypeMixedRows",
            vec![
                "{{11, 1}, {125, 24}}",
                "{{11, 27}, {125, 30}}",
                "{{139, 1}, {144, 24}}",
            ],
        ),
    ] {
        let table = compile_path(&format!("tests/fixtures/AppKitExtended{name}.xib"));
        let prototypes = objects(&table, "NSTableCellView");
        assert_eq!(prototypes.len(), expected.len(), "{name}");
        for (prototype, frame) in prototypes.iter().zip(expected) {
            assert_eq!(
                object(&table, &prototype["NSFrame"]).as_string(),
                Some(frame),
                "{name}"
            );
        }
        let views = objects(
            &table,
            if name.starts_with("Outline") {
                "NSOutlineView"
            } else {
                "NSTableView"
            },
        );
        let reusable = object(&table, &views[0]["NSTableViewArchivedReusableViewsKey"])
            .as_dictionary()
            .unwrap();
        assert_eq!(
            reusable["NS.objects"].as_array().unwrap().len(),
            prototypes.len(),
            "{name}"
        );
    }
}
#[test]
fn appkit_side_tabs_preserve_authored_frame_and_verified_content_insets() {
    for (name, width, height, style) in [
        ("TableftHeight160", 280, 160, 1),
        ("TableftHeight260", 280, 260, 1),
        ("TableftHeight480", 280, 480, 1),
        ("TableftShortLabels", 180, 100, 1),
        ("TableftTallLongLabels", 280, 480, 1),
        ("TabrightHeight160", 280, 160, 3),
        ("TabrightHeight260", 280, 260, 3),
        ("TabrightHeight480", 280, 480, 3),
        ("TabrightShortLabels", 180, 100, 3),
        ("TabrightTallLongLabels", 280, 480, 3),
        ("TableftTallOneLongLabel", 280, 480, 1),
        ("TableftTallThreeLongLabels", 280, 480, 1),
        ("TableftTallFourLongLabels", 280, 480, 1),
        ("TableftTallNoTruncation", 280, 480, 1),
    ] {
        let table = compile_path(&format!("tests/fixtures/AppKitExtended{name}.xib"));
        let tab = objects(&table, "NSTabView")[0];
        assert_eq!(tab["NSTvFlags"].as_unsigned_integer(), Some(style));
        assert_eq!(
            object(&table, &tab["NSFrameSize"]).as_string(),
            Some(format!("{{{width}, {height}}}").as_str())
        );
        let selected = object(&table, &tab["NSNextKeyView"])
            .as_dictionary()
            .unwrap();
        let (x, inset) = if style == 1 { (32, 42) } else { (10, 41) };
        let frame = format!("{{{{{x}, 7}}, {{{}, {}}}}}", width - inset, height - 20);
        assert_eq!(
            object(&table, &selected["NSFrame"]).as_string(),
            Some(frame.as_str()),
            "{name}"
        );
    }
}
