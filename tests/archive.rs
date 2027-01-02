//! Independent, read-only NIBArchive decoder for compiled fixtures.
use std::{fs, path::Path, process::Command};

struct Record<'a> {
    class: &'a str,
    fields: Vec<(&'a str, u8, &'a [u8])>,
}

#[test]
fn appkit_storyboard_generates_modern_scene_archives() {
    let temp = tempfile::tempdir().unwrap();
    let output = temp.path().join("Main.storyboardc");
    let result = Command::new(env!("CARGO_BIN_EXE_xibtool"))
        .args([
            "--platform",
            "macosx",
            "--minimum-deployment-target",
            "13.0",
            "--compile",
        ])
        .arg(&output)
        .arg("tests/fixtures/AppKitStoryboard.storyboard")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let index = plist::Value::from_file(output.join("Info.plist")).unwrap();
    let index = index.as_dictionary().unwrap();
    let name = "NSWindowController-Win-Ct-a01";
    assert_eq!(
        index["NSStoryboardDesignatedEntryPointIdentifier"].as_string(),
        Some(name)
    );
    assert_eq!(index["NSStoryboardMainMenu"].as_string(), Some("MainMenu"));
    let uuids = index["NSViewControllerIdentifiersToUUIDs"]
        .as_dictionary()
        .unwrap();
    let uuid = uuids[name].as_string().unwrap();
    let window = fs::read(output.join(format!("{name}.nib"))).unwrap();
    let window_graph = read(&window);
    let controller = window_graph
        .iter()
        .find(|r| r.class == "NSWindowController")
        .unwrap();
    assert_eq!(
        window_graph[controller.link("uniqueIdentifierForStoryboardCompilation")].get("NS.bytes"),
        Some(uuid.as_bytes())
    );
    assert_eq!(
        window_graph[controller.link("IBWindowTemplate")].class,
        "NSWindowTemplate"
    );
    let view_controller = &window_graph[controller.link("IBWindowTemplateContentViewController")];
    let view_name = window_graph[view_controller.link("NSNibName")]
        .get("NS.bytes")
        .unwrap();
    assert_eq!(view_name, b"Viw-Ct-a01-view-Viw-Ob-a01");
    let view = fs::read(output.join("Viw-Ct-a01-view-Viw-Ob-a01.nib")).unwrap();
    let view_graph = read(&view);
    assert!(view_graph.iter().any(|r| r.class == "NSView"));
    let menu = fs::read(output.join("MainMenu.nib")).unwrap();
    let menu_graph = read(&menu);
    assert!(menu_graph.iter().any(|r| r.class == "NSMenu"));
}
#[test]
fn appkit_storyboard_container_relationships_preserve_child_controllers() {
    let temp = tempfile::tempdir().unwrap();
    for (name, class, item_class) in [
        ("TabController", "NSTabView", "NSTabViewItem"),
        ("SplitController", "NSSplitView", "NSSplitViewItem"),
        ("WindowTabController", "NSTabView", "NSTabViewItem"),
        ("WindowSplitController", "NSSplitView", "NSSplitViewItem"),
    ] {
        let output = temp.path().join(format!("{name}.storyboardc"));
        let result = Command::new(env!("CARGO_BIN_EXE_xibtool"))
            .args([
                "--platform",
                "macosx",
                "--minimum-deployment-target",
                "13.0",
                "--compile",
            ])
            .arg(&output)
            .arg(format!("tests/fixtures/AppKit{name}.storyboard"))
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let bytes = fs::read(output.join(if name.starts_with("Window") {
            "NSWindowController-Win-Ct-a01.nib"
        } else {
            "Container.nib"
        }))
        .unwrap();
        let graph = read(&bytes);
        let controller = graph
            .iter()
            .find(|r| r.get("privateRelationshipSegueTrackingItems").is_some())
            .unwrap();
        assert_eq!(graph[controller.link(class)].class, class);
        let items = &graph[controller.link("privateRelationshipSegueTrackingItems")];
        let entries = items
            .fields
            .iter()
            .filter(|(k, t, _)| *k == "UINibEncoderEmptyKey" && *t == 10)
            .map(|(_, _, bytes)| u32::from_le_bytes((*bytes).try_into().unwrap()) as usize)
            .collect::<Vec<_>>();
        assert_eq!(entries.len(), 2);
        for item in entries {
            assert_eq!(graph[item].class, item_class);
            let connector = graph
                .iter()
                .find(|r| r.class == "NSNibOutletConnector" && r.link("NSSource") == item)
                .unwrap();
            assert_eq!(
                graph[connector.link("NSDestination")].class,
                "NSClassSwapper"
            );
        }
    }
}

#[test]
fn appkit_storyboard_controller_outlets_use_upstream_placeholder() {
    let temp = tempfile::tempdir().unwrap();
    let output = temp.path().join("Outlets.storyboardc");
    let result = Command::new(env!("CARGO_BIN_EXE_xibtool"))
        .args([
            "--platform",
            "macosx",
            "--minimum-deployment-target",
            "13.0",
            "--compile",
        ])
        .arg(&output)
        .arg("tests/fixtures/AppKitControllerOutlets.storyboard")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let bytes = fs::read(output.join("Standalone.nib")).unwrap();
    let graph = read(&bytes);
    let (index, controller) = graph
        .iter()
        .enumerate()
        .find(|(_, r)| r.class == "NSClassSwapper")
        .unwrap();
    let table = &graph[controller.link("NSExternalObjectsTableForViewLoading")];
    let entries: Vec<_> = table
        .fields
        .iter()
        .filter(|(k, t, _)| *k == "UINibEncoderEmptyKey" && *t == 10)
        .map(|(_, _, bytes)| u32::from_le_bytes((*bytes).try_into().unwrap()) as usize)
        .collect();
    assert_eq!(entries[1], index);
    assert_eq!(
        graph[entries[0]].get("NS.bytes"),
        Some(b"UpstreamPlaceholder-1".as_slice())
    );
    let bytes = fs::read(output.join("Viw-Ct-a01-view-Viw-Ob-a01.nib")).unwrap();
    let view = read(&bytes);
    let connector = view
        .iter()
        .find(|r| {
            r.class == "NSNibOutletConnector"
                && view[r.link("NSLabel")].get("NS.bytes") == Some(b"firstView".as_slice())
        })
        .unwrap();
    assert_eq!(
        view[connector.link("NSSource")].class,
        "NSNibExternalObjectPlaceholder"
    );
    let input = temp.path().join("Collection.storyboard");
    let xml = fs::read_to_string("tests/fixtures/AppKitControllerOutlets.storyboard").unwrap().replace(
        r#"<outlet property="firstView" destination="Outlet-View-A" id="Outlet-One-a01" />"#,
        r#"<outletCollection property="views" destination="Outlet-View-A" id="Outlet-One-a01" collectionClass="NSArray"/><outletCollection property="views" destination="Outlet-View-B" id="Outlet-Two-a01" collectionClass="NSArray"/>"#,
    );
    fs::write(&input, xml).unwrap();
    let output = temp.path().join("Collection.storyboardc");
    let result = Command::new(env!("CARGO_BIN_EXE_xibtool"))
        .args([
            "--platform",
            "macosx",
            "--minimum-deployment-target",
            "13.0",
            "--compile",
        ])
        .arg(&output)
        .arg(input)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let bytes = fs::read(output.join("Viw-Ct-a01-view-Viw-Ob-a01.nib")).unwrap();
    let view = read(&bytes);
    let collection = view
        .iter()
        .find(|r| r.class == "NSNibOutletCollectionConnector")
        .unwrap();
    assert_eq!(
        view[collection.link("NSSource")].class,
        "NSNibExternalObjectPlaceholder"
    );
    let destination = &view[collection.link("NSDestination")];
    assert_eq!(
        destination
            .fields
            .iter()
            .filter(|(k, t, _)| *k == "UINibEncoderEmptyKey" && *t == 10)
            .count(),
        2
    );
}

#[test]
fn appkit_button_segue_without_identifier_keeps_trigger() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("Button.storyboard");
    let output = dir.path().join("Button.storyboardc");
    fs::write(
        &input,
        include_str!("fixtures/AppKitButtonSegue.storyboard")
            .replace(r#" identifier="ToDetail""#, "")
            .replace(
                r#"type="push""#,
                r#"type="push" imageScaling="proportionallyDown""#,
            ),
    )
    .unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_xibtool"))
        .args(["--platform", "macosx", "--compile"])
        .arg(&output)
        .arg(input)
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    let bytes = fs::read(output.join("Viw-Ct-a01-view-Viw-Ob-a01.nib")).unwrap();
    let view = read(&bytes);
    let cell = view.iter().find(|r| r.class == "NSButtonCell").unwrap();
    assert_eq!(cell.get("NSButtonFlags2").unwrap()[0], 129);
    assert!(cell.get("NSAlternateImage").is_none());
    let bytes = fs::read(output.join("Standalone.nib")).unwrap();
    let graph = read(&bytes);
    let template = graph
        .iter()
        .find(|r| r.class == "NSStoryboardShowSegueTemplate")
        .unwrap();
    assert!(
        template
            .fields
            .iter()
            .any(|(key, ty, _)| *key == "NSIdentifier" && *ty == 9)
    );
    assert_eq!(
        graph[template.link("NSTrigger")].get("NS.bytes"),
        Some(b"IBSegueTriggerAction".as_slice())
    );
}

#[test]
fn appkit_storyboard_segue_templates_preserve_destinations_and_triggers() {
    let temp = tempfile::tempdir().unwrap();
    for (name, class) in [
        ("SegueShow", "NSStoryboardShowSegueTemplate"),
        ("SegueModal", "NSStoryboardModalSegueTemplate"),
        ("SegueSheet", "NSStoryboardSheetSegueTemplate"),
        ("SeguePopover", "NSStoryboardPopoverSegueTemplate"),
        ("SegueCustom", "NSStoryboardSegueTemplate"),
        ("ButtonSegue", "NSStoryboardShowSegueTemplate"),
        ("ExternalReference", "NSStoryboardShowSegueTemplate"),
    ] {
        let output = temp.path().join(format!("{name}.storyboardc"));
        let result = Command::new(env!("CARGO_BIN_EXE_xibtool"))
            .args([
                "--platform",
                "macosx",
                "--minimum-deployment-target",
                "13.0",
                "--compile",
            ])
            .arg(&output)
            .arg(format!("tests/fixtures/AppKit{name}.storyboard"))
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        let bytes = fs::read(output.join("Standalone.nib")).unwrap();
        let graph = read(&bytes);
        let template = graph.iter().find(|r| r.class == class).unwrap();
        let button = name == "ButtonSegue";
        let external = name == "ExternalReference";
        assert_eq!(
            graph[template.link("NSIdentifier")].get("NS.bytes"),
            Some(if external {
                b"ToExternal".as_slice()
            } else {
                b"ToDetail".as_slice()
            })
        );
        assert_eq!(
            graph[template.link("NSTrigger")].get("NS.bytes"),
            Some(if button {
                b"IBSegueTriggerAction".as_slice()
            } else {
                b"IBSegueTriggerManual".as_slice()
            })
        );
        let destination = if external {
            "NSViewController-Ref-Ctl-a01"
        } else {
            "Detail"
        };
        assert_eq!(
            graph[template.link("NSDestinationControllerIdentifier")].get("NS.bytes"),
            Some(destination.as_bytes())
        );
        if class == "NSStoryboardShowSegueTemplate" && !external {
            let index = plist::Value::from_file(output.join("Info.plist")).unwrap();
            let expected = index.as_dictionary().unwrap()["NSViewControllerIdentifiersToUUIDs"]
                .as_dictionary()
                .unwrap()[destination]
                .as_string()
                .unwrap();
            assert_eq!(
                graph[template.link("NSUniqueControllerIdentifier")].get("NS.bytes"),
                Some(expected.as_bytes())
            );
        }
        if button {
            let bytes = fs::read(output.join("Viw-Ct-a01-view-Viw-Ob-a01.nib")).unwrap();
            let view = read(&bytes);
            let connector = view
                .iter()
                .find(|r| r.class == "NSNibControlConnector")
                .unwrap();
            assert_eq!(
                view[connector.link("NSLabel")].get("NS.bytes"),
                Some(b"perform:".as_slice())
            );
            assert_eq!(view[connector.link("NSSource")].class, "NSButton");
        }
    }
}

impl<'a> Record<'a> {
    fn get(&self, key: &str) -> Option<&'a [u8]> {
        self.fields.iter().find(|f| f.0 == key).map(|f| f.2)
    }
    fn link(&self, key: &str) -> usize {
        let (_, _, bytes) = self
            .fields
            .iter()
            .find(|f| f.0 == key && f.1 == 10)
            .unwrap();
        u32::from_le_bytes((*bytes).try_into().unwrap()) as usize
    }
}
fn read(bytes: &[u8]) -> Vec<Record<'_>> {
    assert_eq!(&bytes[..10], b"NIBArchive");
    let word = |i| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) as usize;
    assert_eq!((word(10), word(14), word(22)), (1, 10, 50));
    let mut at = 50;
    let mut take = |n: usize| {
        let a = at;
        at += n;
        &bytes[a..at]
    };
    fn var<'a>(take: &mut impl FnMut(usize) -> &'a [u8]) -> usize {
        let mut v = 0;
        for shift in (0..35).step_by(7) {
            let b = take(1)[0];
            v |= usize::from(b & 127) << shift;
            if b >= 128 {
                return v;
            }
        }
        panic!("unterminated varint")
    }
    let records: Vec<_> = (0..word(18))
        .map(|_| (var(&mut take), var(&mut take), var(&mut take)))
        .collect();
    let mut keys = vec![];
    for _ in 0..word(26) {
        let n = var(&mut take);
        keys.push(std::str::from_utf8(take(n)).unwrap());
    }
    let mut fields = vec![];
    for _ in 0..word(34) {
        let key = keys[var(&mut take)];
        let ty = take(1)[0];
        let n = if ty == 8 {
            var(&mut take)
        } else {
            [1, 2, 4, 8, 0, 0, 4, 8, 0, 0, 4][ty as usize]
        };
        let value = take(n);
        if ty == 10 {
            assert!((u32::from_le_bytes(value.try_into().unwrap()) as usize) < records.len());
        }
        fields.push((key, ty, value));
    }
    let mut classes = vec![];
    for _ in 0..word(42) {
        let n = var(&mut take);
        let parents = var(&mut take);
        for _ in 0..parents {
            assert!((u32::from_le_bytes(take(4).try_into().unwrap()) as usize) < word(42));
        }
        let name = take(n);
        assert_eq!(name[n - 1], 0);
        classes.push(std::str::from_utf8(&name[..n - 1]).unwrap());
    }
    assert!(matches!(&bytes[at..], b"" | b"LNE\0" | b"LSE\0"));
    let mut end = 0;
    let decoded = records
        .into_iter()
        .map(|(class, start, len)| {
            assert_eq!(start, if len == 0 { 0 } else { end });
            end += len;
            Record {
                class: classes[class],
                fields: fields[start..start + len].to_vec(),
            }
        })
        .collect();
    assert_eq!(end, fields.len());
    decoded
}

fn compile(src: &Path, out: &Path) {
    compile_for(src, out, "17.0")
}

fn compile_for(src: &Path, out: &Path, target: &str) {
    let result = Command::new(env!("CARGO_BIN_EXE_xibtool"))
        .env("PATH", "")
        .args([
            "--module",
            "Demo",
            "--target-device",
            "iphone",
            "--minimum-deployment-target",
            target,
            "--compile",
        ])
        .arg(out)
        .arg(src)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn navigation_graph_and_safe_area() {
    let tmp = tempfile::tempdir().unwrap();
    let input = Path::new("tests/fixtures/Navigation.storyboard");
    let dir = tmp.path().join("A.storyboardc");
    let other = tmp.path().join("B.storyboardc");
    compile(input, &dir);
    compile(input, &other);
    for f in fs::read_dir(&dir).unwrap() {
        let f = f.unwrap();
        assert_eq!(
            fs::read(f.path()).unwrap(),
            fs::read(other.join(f.file_name())).unwrap()
        );
    }
    let info = plist::Value::from_file(dir.join("Info.plist"))
        .unwrap()
        .into_dictionary()
        .unwrap();
    assert_eq!(
        info["UIStoryboardDesignatedEntryPointIdentifier"].as_string(),
        Some("Start")
    );
    let names = info["UIViewControllerIdentifiersToNibNames"]
        .as_dictionary()
        .unwrap();
    for id in ["Start", "Detail"] {
        let data = fs::read(dir.join(format!("{}.nib", names[id].as_string().unwrap()))).unwrap();
        let objects = read(&data);
        assert!(objects.iter().any(|o| o.get("UINibName").is_some_and(|_| {
            let name =
                std::str::from_utf8(objects[o.link("UINibName")].get("NS.bytes").unwrap()).unwrap();
            let view = fs::read(dir.join(format!("{name}.nib"))).unwrap();
            read(&view).iter().any(|v| v.class == "UIView")
        })));
        if id == "Start" {
            assert!(
                objects
                    .iter()
                    .any(|o| o.class == "UIStoryboardShowSegueTemplate")
            );
            assert!(
                objects
                    .iter()
                    .any(|o| o.get("NS.bytes") == Some(b"_TtC4Demo9Dashboard"))
            );
        }
    }
    let data = fs::read(dir.join("home-view-main.nib")).unwrap();
    let objects = read(&data);
    let labeled = |label: &[u8]| {
        objects
            .iter()
            .find(|o| {
                o.get("UILabel").is_some()
                    && objects[o.link("UILabel")].get("NS.bytes") == Some(label)
            })
            .unwrap()
    };
    let event = labeled(b"didTap:");
    let button = event.link("UISource");
    assert_eq!(event.class, "UIRuntimeEventConnection");
    assert_eq!(objects[button].class, "UIButton");
    assert_eq!(event.get("UIEventMask").unwrap(), [64]);
    assert_eq!(labeled(b"openButton").link("UIDestination"), button);
    assert_eq!(
        labeled(b"openButton").link("UISource"),
        event.link("UIDestination")
    );
    assert_eq!(
        labeled(b"controls").class,
        "UIRuntimeOutletCollectionConnection"
    );
    let ratio = objects
        .iter()
        .find(|o| o.get("NSMultiplier").is_some())
        .unwrap();
    assert_eq!(ratio.get("NSMultiplier").unwrap(), 2f64.to_le_bytes());
    assert_eq!(
        (ratio.link("NSFirstItem"), ratio.link("NSSecondItem")),
        (button, button)
    );
    let top = objects
        .iter()
        .find(|o| o.get("NSPriority") == Some(&750i16.to_le_bytes()))
        .unwrap();
    assert_eq!(top.link("NSFirstItem"), button);
    assert_eq!(objects[top.link("NSSecondItem")].class, "UILayoutGuide");
    assert_eq!(top.get("NSConstantV2").unwrap(), 16f64.to_le_bytes());
}

#[test]
fn controls_in_scroll_view() {
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("Controls.xib");
    let output = tmp.path().join("Controls.nib");
    let controls = [
        ("switch", "UISwitch", ""),
        ("slider", "UISlider", ""),
        ("stepper", "UIStepper", ""),
        ("textField", "UITextField", ""),
        ("textView", "UITextView", ""),
        ("datePicker", "UIDatePicker", ""),
        ("pickerView", "UIPickerView", ""),
        ("progressView", "UIProgressView", ""),
        ("activityIndicatorView", "UIActivityIndicatorView", ""),
        ("searchBar", "UISearchBar", ""),
        (
            "segmentedControl",
            "UISegmentedControl",
            r#"<segments><segment title="One"/><segment title="Two"/></segments>"#,
        ),
        (
            "wkWebView",
            "WKWebView",
            r#"<wkWebViewConfiguration key="configuration"><wkPreferences key="preferences"/></wkWebViewConfiguration>"#,
        ),
    ];
    let mut xml=r#"<document type="com.apple.InterfaceBuilder3.CocoaTouch.XIB" toolsVersion="22505" targetRuntime="iOS.CocoaTouch" useAutolayout="YES"><objects><placeholder placeholderIdentifier="IBFilesOwner" id="owner"/><scrollView id="root"><rect key="frame" x="0" y="0" width="320" height="600"/><subviews>"#.to_string();
    for (i, (tag, _, children)) in controls.iter().enumerate() {
        xml.push_str(&format!(r#"<{tag} id="item{i}"><rect key="frame" x="0" y="{}" width="300" height="40"/>{children}</{tag}>"#,i*45));
    }
    xml.push_str("</subviews></scrollView></objects></document>");
    fs::write(&input, xml).unwrap();
    compile(&input, &output);
    let data = fs::read(output).unwrap();
    let objects = read(&data);
    let scroll = objects.iter().find(|o| o.class == "UIScrollView").unwrap();
    let sub = &objects[scroll.link("UISubviews")];
    let children: Vec<_> = sub
        .fields
        .iter()
        .filter(|f| f.1 == 10)
        .map(|f| objects[u32::from_le_bytes(f.2.try_into().unwrap()) as usize].class)
        .collect();
    assert_eq!(children, controls.map(|c| c.1));
}

#[test]
fn controller_guides_follow_root_geometry() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("Guides.storyboard");
    let dir = temp.path().join("Guides.storyboardc");
    fs::write(&input,r#"<document type="com.apple.InterfaceBuilder3.CocoaTouch.Storyboard.XIB" version="3.0" targetRuntime="iOS.CocoaTouch" useAutolayout="YES" initialViewController="vc">
 <scenes><scene sceneID="scene"><objects><viewController id="vc" sceneMemberID="viewController">
 <layoutGuides><viewControllerLayoutGuide id="top" type="top"/><viewControllerLayoutGuide id="bottom" type="bottom"/></layoutGuides>
 <view key="view" id="root"><rect key="frame" x="0" y="0" width="320" height="640"/>
 <subviews><view id="body" translatesAutoresizingMaskIntoConstraints="NO"><rect key="frame" x="0" y="80" width="320" height="510"/></view></subviews>
 <constraints>
 <constraint firstItem="bottom" firstAttribute="top" secondItem="body" secondAttribute="bottom" id="low"/>
 <constraint firstItem="body" firstAttribute="top" secondItem="top" secondAttribute="bottom" id="high"/>
 </constraints></view></viewController></objects></scene></scenes></document>"#).unwrap();
    compile(&input, &dir);
    let bytes = fs::read(dir.join("vc-view-root.nib")).unwrap();
    let objects = read(&bytes);
    let constraints: Vec<_> = objects
        .iter()
        .filter(|o| o.class == "NSLayoutConstraint")
        .collect();
    // Three intrinsic constraints per guide precede the two document edges.
    assert_eq!(constraints.len(), 8);
    let top = constraints[0].link("NSFirstItem");
    let bottom = constraints[3].link("NSFirstItem");
    assert_ne!(top, bottom);
    for guide in [top, bottom] {
        assert_eq!(objects[guide].class, "_UILayoutGuide");
    }
    let body = constraints[6].link("NSFirstItem");
    assert_eq!(objects[body].class, "UIView");
    assert_ne!(body, constraints[0].link("NSSecondItem"));
    assert_eq!(constraints[6].link("NSSecondItem"), top);
    assert_eq!(constraints[7].link("NSFirstItem"), bottom);
    assert_eq!(constraints[7].link("NSSecondItem"), body);
}

#[test]
fn menu_identifiers_and_font_sized_symbols() {
    let temp = tempfile::tempdir().unwrap();
    let src = temp.path().join("Actions.xib");
    let dest = temp.path().join("Actions.nib");
    let xml = include_str!("fixtures/Controls.xib").replace("</button>",r#"
          <menu key="menu" id="actions" title="Actions" accessibilityIdentifier="actionList">
            <children><command title="Open" id="open" accessibilityIdentifier="openItem"/></children>
          </menu>
        </button>
        <imageView id="art" image="moon" catalog="system">
          <rect key="frame" x="0" y="0" width="30" height="30"/>
          <preferredSymbolConfiguration key="preferredSymbolConfiguration" configurationType="font">
            <fontDescription key="fontDescription" type="system" pointSize="22" weight="semibold"/>
          </preferredSymbolConfiguration>
        </imageView>"#);
    fs::write(&src, xml).unwrap();
    compile(&src, &dest);
    let bytes = fs::read(&dest).unwrap();
    let objects = read(&bytes);
    let find = |name: &str| objects.iter().find(|r| r.class == name).unwrap();
    for (class, id) in [("UIMenu", "actionList"), ("UICommand", "openItem")] {
        assert_eq!(
            objects[find(class).link("accessibilityIdentifier")]
                .get("NS.bytes")
                .unwrap(),
            id.as_bytes()
        );
    }
    let config = &objects[find("UIImageView").link("UIPreferredSymbolConfiguration")];
    assert_eq!(config.get("UIPointSize").unwrap(), 22_f32.to_le_bytes());
    assert_eq!(config.get("UISymbolWeight").unwrap(), [6]);
}

#[test]
fn adaptive_values_and_symbol_references() {
    let temp = tempfile::tempdir().unwrap();
    let src = Path::new("tests/fixtures/Adaptive.xib");
    for target in ["17.0", "26.0", "27.0"] {
        let output = temp.path().join(format!("Adaptive-{target}.nib"));
        compile_for(src, &output, target);
        check_adaptive(&output);
    }
}

fn check_adaptive(dest: &Path) {
    let bytes = fs::read(dest).unwrap();
    let objects = read(&bytes);
    let values = |path: &str| {
        let storage = objects
            .iter()
            .find(|r| {
                r.class == "_UIAttributeTraitStorage"
                    && objects[r.link("UIKeyPath")].get("NS.bytes") == Some(path.as_bytes())
            })
            .unwrap();
        let records = &objects[storage.link("UIRecords")];
        let mut entries = records
            .fields
            .iter()
            .filter(|f| f.0 == "UINibEncoderEmptyKey" && f.1 == 10);
        let pair = [0, 1].map(|_| {
            &objects[u32::from_le_bytes(entries.next().unwrap().2.try_into().unwrap()) as usize]
        });
        assert!(entries.next().is_none());
        pair
    };
    // Equal NSNumbers share the first representation in the archive.
    for (path, expected) in [
        ("alpha", [0.5_f64, 1.]),
        ("contentMode", [1., 0.]),
        ("textAlignment", [2., 4.]),
        ("userInteractionEnabled", [0., 1.]),
        ("autoresizesSubviews", [0., 1.]),
        ("multipleTouchEnabled", [1., 0.]),
        ("clearsContextBeforeDrawing", [0., 1.]),
        ("priority", [500., 750.]),
        ("numberOfLines", [3., 1.]),
        ("clipsToBounds", [1., 0.]),
        ("highlighted", [1., 0.]),
    ] {
        let actual = values(path).map(|r| {
            let value = &objects[r.link("UIValue")];
            assert_eq!(value.class, "NSNumber");
            match value.get("NS.dblval") {
                Some(bytes) => f64::from_le_bytes(bytes.try_into().unwrap()),
                None => f64::from(value.get("NS.intval").unwrap()[0]),
            }
        });
        assert_eq!(actual, expected);
    }
    let margins = &objects[values("directionalLayoutMargins")[0].link("UIValue")];
    assert_eq!(margins.class, "NSValue");
    for (edge, value) in [
        ("top", 1.),
        ("leading", 2.),
        ("bottom", 3.),
        ("trailing", 4.),
    ] {
        let field = margins.get(&format!("NS.dirEdgeVal.{edge}")).unwrap();
        assert_eq!(f64::from_le_bytes(field.try_into().unwrap()), value);
    }
    let image = &objects[values("highlightedImage")[0].link("UIValue")];
    assert_eq!(
        objects[image.link("UISystemSymbolResourceName")]
            .get("NS.bytes")
            .unwrap(),
        b"moon"
    );
    let constant = &objects[values("encodedConstant")[0].link("UIValue")];
    assert_eq!(
        constant.get("UINumericConstant").unwrap(),
        80_f64.to_le_bytes()
    );
}

#[test]
fn detached_panel_trait_candidates() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("Panels.storyboard");
    let dir = temp.path().join("Panels.storyboardc");
    fs::write(&input,r#"<document type="com.apple.InterfaceBuilder3.CocoaTouch.Storyboard.XIB" version="3.0" targetRuntime="iOS.CocoaTouch" useAutolayout="YES" useTraitCollections="YES" useSafeAreas="YES" initialViewController="vc">
<scenes><scene sceneID="scene"><objects><viewController id="vc" sceneMemberID="viewController">
<view key="view" id="root"><rect key="frame" x="0" y="0" width="320" height="640"/>
<subviews>
<view id="main" translatesAutoresizingMaskIntoConstraints="NO"><rect key="frame" x="0" y="0" width="320" height="150"/></view>
<view id="aside" translatesAutoresizingMaskIntoConstraints="NO"><rect key="frame" x="0" y="0" width="60" height="60"/></view>
</subviews>
<viewLayoutGuide key="safeArea" id="safe"/>
<constraints>
<constraint firstItem="safe" firstAttribute="trailing" secondItem="main" secondAttribute="trailing" id="right"/>
<constraint firstItem="safe" firstAttribute="bottom" secondItem="aside" secondAttribute="bottom" id="lower"/>
<constraint firstItem="aside" firstAttribute="top" secondItem="main" secondAttribute="bottom" id="edge"/>
<constraint firstItem="main" firstAttribute="top" secondItem="root" secondAttribute="top" id="upper"/>
</constraints>
<variation key="default"><mask key="subviews"><exclude reference="aside"/></mask></variation>
<variation key="widthClass=regular"><mask key="subviews"><include reference="aside"/></mask></variation>
</view></viewController></objects></scene></scenes></document>"#).unwrap();
    compile(&input, &dir);
    let bytes = fs::read(dir.join("vc-view-root.nib")).unwrap();
    let objects = read(&bytes);
    let candidates = objects
        .iter()
        .find(|r| r.class == "NSOrderedSet" && r.fields.len() == 4)
        .unwrap();
    let [edge, upper, lower, right] =
        [0, 1, 2, 3].map(|i| candidates.link(&format!("NS.object.{i}")));
    let aside = objects[edge].link("NSFirstItem");
    let main = objects[upper].link("NSFirstItem");
    assert_ne!(main, aside);
    assert_eq!(objects[edge].link("NSSecondItem"), main);
    assert_eq!(objects[lower].link("NSSecondItem"), aside);
    assert_eq!(objects[right].link("NSSecondItem"), main);
    let guide = objects[right].link("NSFirstItem");
    assert_eq!(objects[guide].class, "UILayoutGuide");
    assert_eq!(objects[lower].link("NSFirstItem"), guide);
    let changes = objects
        .iter()
        .filter(|o| o.class == "NSSet" && o.fields.len() == 2)
        .collect::<Vec<_>>();
    assert_eq!(changes.len(), 2);
    for set in changes {
        let mut members = [set.link("NS.object.0"), set.link("NS.object.1")];
        members.sort();
        assert_eq!(members, [edge.min(lower), edge.max(lower)]);
    }
}

#[test]
fn simulator_keeps_content_guides_used_outside_the_effect() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("Effect.xib");
    let xml=include_str!("fixtures/Panel.xib").replacen("<document ",r#"<document toolsVersion="22505" "#,1).replace("</view>",r#"<subviews>
      <visualEffectView id="effect">
        <rect key="frame" x="0" y="0" width="100" height="100"/>
        <view key="contentView" id="content">
          <rect key="frame" x="0" y="0" width="100" height="100"/>
          <viewLayoutGuide key="safeArea" id="inside"/>
        </view>
        <blurEffect style="light"/>
      </visualEffectView>
      <view id="sibling"><rect key="frame" x="1" y="1" width="10" height="10"/></view>
    </subviews><constraints><constraint firstItem="sibling" firstAttribute="leading" secondItem="inside" secondAttribute="leading" id="edge"/></constraints></view>"#);
    fs::write(&src, xml).unwrap();
    let out = dir.path().join("Effect.nib");
    compile_for(&src, &out, "26.0");
    let bytes = fs::read(out).unwrap();
    let objects = read(&bytes);
    let content = objects
        .iter()
        .find(|r| r.class == "_UIVisualEffectContentView")
        .unwrap();
    let guide = objects
        .iter()
        .find(|r| r.class == "NSLayoutConstraint" && r.get("NSFirstAttribute") == Some(&[5]))
        .unwrap()
        .link("NSSecondItem");
    assert_eq!(
        objects[content.link("UIViewLayoutGuides")].link("UINibEncoderEmptyKey"),
        guide
    );
}

#[test]
fn masked_parent_keeps_fixed_constraints_in_the_simulator() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("Sizes.xib");
    let xml = include_str!("fixtures/Panel.xib")
        .replacen("<document ", r#"<document toolsVersion="22505" "#, 1)
        .replace(
            "</view>",
            r#"<subviews><view id="child" translatesAutoresizingMaskIntoConstraints="NO">
        <rect key="frame" x="0" y="0" width="70" height="80"/></view></subviews>
        <constraints>
        <constraint firstItem="child" firstAttribute="width" constant="70" id="width"/>
        <constraint firstItem="child" firstAttribute="height" constant="80" id="height"/>
        </constraints></view>"#,
        );
    for masked in [false, true] {
        let document = if masked {
            xml.replace("</constraints>",r#"</constraints><variation key="default"><mask key="constraints"><exclude reference="height"/></mask></variation>"#)
        } else {
            xml.clone()
        };
        fs::write(&src, document).unwrap();
        let out = dir.path().join(format!("{masked}.nib"));
        compile_for(&src, &out, "26.0");
        let bytes = fs::read(out).unwrap();
        let objects = read(&bytes);
        let width = objects
            .iter()
            .find(|r| r.class == "NSLayoutConstraint" && r.get("NSFirstAttribute") == Some(&[7]))
            .unwrap();
        let child = &objects[width.link("NSFirstItem")];
        assert_eq!(child.get("UIViewAutolayoutConstraints").is_none(), masked);
        let parent = objects
            .iter()
            .find(|r| r.class == "UIView" && r.get("UISubviews").is_some())
            .unwrap();
        assert_eq!(parent.get("UIViewAutolayoutConstraints").is_some(), masked);
    }
}

#[test]
fn versioned_controls_and_menu_references() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("Controls.xib");
    let xml=include_str!("fixtures/Panel.xib")
        .replacen("<document ",r#"<document toolsVersion="22505" colorMatched="YES" "#,1)
        .replace("</view>",r#"<subviews>
        <switch id="toggle" preferredStyle="checkbox">
          <rect key="frame" x="10" y="12" width="51" height="31"/>
          <color key="tintColor" white="0.5" alpha="1" colorSpace="custom" customColorSpace="genericGamma22GrayColorSpace"/>
        </switch>
        <stepper id="step"><rect key="frame" x="10" y="45" width="140" height="32"/></stepper>
        <datePicker id="calendar" style="inline" datePickerMode="date"><rect key="frame" x="0" y="0" width="240" height="80"/></datePicker>
        <datePicker id="clock" style="inline" datePickerMode="time"><rect key="frame" x="0" y="0" width="390" height="180"/></datePicker>
        <datePicker id="combined" style="inline" datePickerMode="dateAndTime"><rect key="frame" x="0" y="0" width="420" height="500"/></datePicker>
        <textField id="field" text="Demo"><rect key="frame" x="10" y="80" width="100" height="30"/></textField>
        <button id="options" buttonType="system" showsMenuAsPrimaryAction="YES" changesSelectionAsPrimaryAction="YES">
          <state key="normal" title="Order"/>
          <menu key="menu" id="sort" title="Sorting"><children>
            <command id="byName" title="Name" menuElementState="on">
              <menuElementAttributes key="attributes" destructive="YES"/>
              <connections><action selector="choose:" destination="-1" id="choose"/></connections>
            </command>
          </children></menu>
        </button>
        </subviews></view>"#);
    fs::write(&src, xml).unwrap();
    for (target, simulator) in [("26.0", true), ("27.0", false)] {
        let out = dir.path().join(format!("{target}.nib"));
        compile_for(&src, &out, target);
        let bytes = fs::read(out).unwrap();
        let objects = read(&bytes);
        let find = |name: &str| objects.iter().find(|r| r.class == name).unwrap();
        let size = |record: &Record| {
            let rect = record.get("UIBounds").unwrap();
            let at = |i| f64::from_le_bytes(rect[i..i + 8].try_into().unwrap());
            (at(17), at(25))
        };
        let bounds = |name: &str| size(find(name));
        let dates = objects
            .iter()
            .filter(|r| r.class == "UIDatePicker")
            .map(size)
            .collect::<Vec<_>>();
        assert_eq!(
            dates,
            if simulator {
                [(320., 325.), (390., 52.), (320., 367.)]
            } else {
                [(240., 80.), (390., 180.), (420., 500.)]
            }
        );
        assert_eq!(
            bounds("UISwitch"),
            if simulator {
                (63.0, 28.0)
            } else {
                (51.0, 31.0)
            }
        );
        assert_eq!(
            bounds("UIStepper"),
            if simulator {
                (94.0, 32.0)
            } else {
                (140.0, 32.0)
            }
        );
        assert_eq!(
            find("UISwitch").get("UISwitchStyle").unwrap(),
            if simulator { [2] } else { [1] }
        );
        assert_eq!(
            objects[find("UISwitch").link("UISwitchTintColor")].class,
            "UIColor"
        );
        assert_eq!(
            objects[find("UITextField").link("UIText")].class,
            if simulator {
                "NSMutableString"
            } else {
                "NSString"
            }
        );
        let menu = &objects[find("UIButton").link("UIButtonMenu")];
        let children = &objects[menu.link("children")];
        let command = children.link("UINibEncoderEmptyKey");
        let source = find("UIRuntimeEventConnection").link("UISource");
        assert_eq!(objects[source].class, "UICommand");
        assert_eq!(source != command, simulator);
        assert_eq!(
            objects[source].link("title"),
            objects[command].link("title")
        );
        assert_eq!(
            children.class,
            if simulator {
                "NSArray"
            } else {
                "NSMutableArray"
            }
        );
        let title = objects[find("UIButtonContent").link("UITitle")]
            .get("NS.bytes")
            .unwrap();
        assert_eq!(
            title,
            if simulator {
                b"Name".as_slice()
            } else {
                b"Order".as_slice()
            }
        );
    }
}

#[test]
fn text_view_content_size_and_keyboard_order() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("Text.xib");
    let xml = include_str!("fixtures/Panel.xib")
        .replacen("<document ", r#"<document toolsVersion="22505" colorMatched="YES" "#, 1)
        .replace("</view>", r#"<subviews>
        <textView id="lines"><rect key="frame" x="0" y="0" width="200" height="80"/>
          <string key="text">One&#10;Two</string>
          <fontDescription key="fontDescription" type="system" pointSize="17"/>
        </textView>
        <textView id="fixed" scrollEnabled="NO"><rect key="frame" x="0" y="80" width="180" height="40"/>
          <string key="text">Demo</string>
          <fontDescription key="fontDescription" type="system" pointSize="14"/>
        </textView>
        <textView id="wrapped" text="Hello world Hello world"><rect key="frame" x="0" y="0" width="92" height="80"/>
          <fontDescription key="fontDescription" type="system" pointSize="14"/>
        </textView>
        <textView id="styled" usesAttributedText="YES"><rect key="frame" x="0" y="0" width="160" height="80"/>
          <attributedString key="attributedText">
            <fragment content="Small"><attributes>
              <font key="NSFont" size="14" metaFont="system"/>
              <color key="NSColor" name="First"/>
              <paragraphStyle key="NSParagraphStyle" alignment="center"/>
            </attributes></fragment>
            <fragment content="Big"><attributes>
              <font key="NSFont" size="20" metaFont="systemBold"/>
              <color key="NSColor" name="Second"/>
            </attributes></fragment>
          </attributedString>
        </textView></subviews></view>"#)
        .replace("</document>",r#"<resources>
          <namedColor name="First"><color colorSpace="custom" customColorSpace="sRGB" red="0.5" green="0.25" blue="1" alpha="1"/></namedColor>
          <namedColor name="Second"><color colorSpace="custom" customColorSpace="sRGB" red="0.75" green="0.25" blue="1" alpha="1"/></namedColor>
        </resources></document>"#);
    fs::write(&src, xml).unwrap();
    for target in ["26.0", "27.0"] {
        let out = dir.path().join(format!("{target}.nib"));
        compile_for(&src, &out, target);
        let bytes = fs::read(out).unwrap();
        let objects = read(&bytes);
        let views: Vec<_> = objects.iter().filter(|o| o.class == "UITextView").collect();
        assert_eq!(views.len(), 4);
        let reds: Vec<_> = objects
            .iter()
            .filter(|o| o.get("UIDynamicCatalogName").is_some())
            .map(|o| f32::from_le_bytes(o.get("UIRed").unwrap().try_into().unwrap()))
            .collect();
        assert_eq!(reds, [0.5, 0.75]);
        for (view, expected) in
            views
                .iter()
                .zip([(200., 57.), (180., 40.), (92., 50.), (160., 40.)])
        {
            let position = |name: &str| view.fields.iter().position(|f| f.0 == name).unwrap();
            assert_eq!(
                position("UITextAllowsNumberPadPopover") < position("UITextHighlightAttributes"),
                target == "26.0"
            );
            if target == "26.0" {
                let size = view.get("UIContentSize").unwrap();
                let at = |i| f64::from_le_bytes(size[i..i + 8].try_into().unwrap());
                assert_eq!((at(1), at(9)), expected);
            } else {
                assert!(view.get("UIContentSize").is_none());
            }
        }
    }
}

#[test]
fn segmented_control_preserves_encoder_specific_draw_order() {
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("Choice.xib");
    fs::write(&input,r#"<document type="com.apple.InterfaceBuilder3.CocoaTouch.XIB" version="3.0" toolsVersion="22505" targetRuntime="iOS.CocoaTouch">
 <objects><placeholder placeholderIdentifier="IBFilesOwner" id="-1"/>
 <segmentedControl selectedSegmentIndex="0" id="choice"><rect key="frame" x="0" y="0" width="200" height="32"/><segments><segment title="One"/><segment title="Two"/></segments></segmentedControl></objects></document>"#).unwrap();
    for target in ["26.0", "27.0"] {
        let out = tmp.path().join(format!("{target}.nib"));
        compile_for(&input, &out, target);
        let bytes = fs::read(out).unwrap();
        let objects = read(&bytes);
        let control = objects
            .iter()
            .find(|r| r.class == "UISegmentedControl")
            .unwrap();
        let members = |r: &Record| {
            r.fields
                .iter()
                .filter(|(k, _, _)| *k == "UINibEncoderEmptyKey")
                .map(|(_, _, b)| u32::from_le_bytes((*b).try_into().unwrap()) as usize)
                .collect::<Vec<_>>()
        };
        let mut drawn = members(&objects[control.link("UISubviews")]);
        if target == "26.0" {
            assert_eq!(objects[drawn[0]].class, "UIView");
            let outer = &objects[drawn[1]];
            assert_eq!(outer.get("UITag").unwrap(), (-2031i64).to_le_bytes());
            let inner = &objects[members(&objects[outer.link("UISubviews")])[0]];
            assert_eq!(inner.get("UITag").unwrap(), (-2032i64).to_le_bytes());
            drawn = members(&objects[inner.link("UISubviews")]);
        }
        let logical = members(&objects[control.link("UISegments")]);
        assert_eq!(logical.len(), 2);
        if target == "26.0" {
            assert_eq!(drawn, logical);
        } else {
            assert_eq!(drawn, [logical[1], logical[0]]);
        }
    }
}

#[test]
fn list_configuration_preserves_encoder_specific_defaults() {
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("List.xib");
    fs::write(&input,r#"<document toolsVersion="22505" type="com.apple.InterfaceBuilder3.CocoaTouch.XIB" version="3.0" targetRuntime="iOS.CocoaTouch"><objects>
<placeholder placeholderIdentifier="IBFilesOwner" id="-1"/>
<placeholder placeholderIdentifier="IBFirstResponder" id="-2" customClass="UIResponder"/>
<tableViewCell id="cell"><rect key="frame" width="320" height="44"/>
<tableViewCellContentView key="contentView" id="content" tableViewCell="cell"><rect key="frame" width="320" height="44"/></tableViewCellContentView>
<listContentConfiguration key="contentConfiguration" style="valueCell" text="Item" secondaryText="Price"/>
</tableViewCell></objects></document>"#).unwrap();
    for (target, margins) in [("26.0", "{15, 16, 15, 8}"), ("27.0", "{11, 16, 11, 8}")] {
        let out = tmp.path().join(format!("{target}.nib"));
        compile_for(&input, &out, target);
        let bytes = fs::read(out).unwrap();
        let objects = read(&bytes);
        let config = objects
            .iter()
            .find(|r| r.class == "UIListContentConfiguration")
            .unwrap();
        assert_eq!(
            objects[config.link("directionalLayoutMargins")].get("NS.bytes"),
            Some(margins.as_bytes())
        );
        let keys = config.fields.iter().map(|f| f.0).collect::<Vec<_>>();
        let position = |name| keys.iter().position(|k| *k == name).unwrap();
        assert_eq!(
            position("defaultStyle_v2") < position("defaultStyle"),
            target == "26.0"
        );
        for key in [
            "imageProperties",
            "textProperties",
            "secondaryTextProperties",
        ] {
            let properties = &objects[config.link(key)];
            assert_eq!(
                properties.get("monochromaticTreatment").is_some(),
                target == "26.0"
            );
        }
    }
}
