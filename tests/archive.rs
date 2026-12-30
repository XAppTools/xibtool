//! Independent, read-only NIBArchive decoder for compiled fixtures.
use std::{fs, path::Path, process::Command};

struct Record<'a> {
    class: &'a str,
    fields: Vec<(&'a str, u8, &'a [u8])>,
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
    let result = Command::new(env!("CARGO_BIN_EXE_xapp-ibtool"))
        .env("PATH", "")
        .args([
            "--module",
            "Demo",
            "--target-device",
            "iphone",
            "--minimum-deployment-target",
            "17.0",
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
    let src = temp.path().join("Adaptive.xib");
    let dest = temp.path().join("Adaptive.nib");
    let xml = include_str!("fixtures/Panel.xib").replace("</view>", r#"
        <subviews>
          <label id="title" text="Demo">
            <rect key="frame" x="0" y="0" width="100" height="40"/>
            <variation key="widthClass=compact" numberOfLines="3" alpha="0.5" clipsSubviews="YES"/>
          </label>
          <imageView id="art" image="Day">
            <rect key="frame" x="0" y="40" width="30" height="30"/>
            <variation key="userInterfaceStyle=dark" highlighted="YES">
              <imageReference key="highlightedImage" image="moon" catalog="system"/>
            </variation>
          </imageView>
        </subviews>
        <constraints>
          <constraint firstItem="title" firstAttribute="width" constant="100" priority="750" id="width">
            <variation key="widthClass=compact" priority="500" constant="80"/>
          </constraint>
        </constraints>
      </view>"#);
    fs::write(&src, xml).unwrap();
    compile(&src, &dest);
    let bytes = fs::read(&dest).unwrap();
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
