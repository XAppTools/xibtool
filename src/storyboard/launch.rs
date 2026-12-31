// Adapted from Paron, MIT. See LICENSE-Paron.
use super::*;

// Preserve the launch document's canonical filenames and defaults for
// frameless launch art. Explicit settings always win.
pub fn prepare_launch(document: &mut Element) -> Result<(), String> {
    let versioned = document.attribute("toolsVersion").is_some();
    let scenes = document
        .children
        .iter_mut()
        .find(|e| e.name == "scenes")
        .ok_or("Missing launch scenes")?;
    let [scene] = scenes.children.as_mut_slice() else {
        return Err("Expected one launch scene".into());
    };
    let controller = scene
        .children
        .iter_mut()
        .find(|e| e.name == "objects")
        .and_then(|o| o.children.iter_mut().find(|e| e.name == "viewController"))
        .ok_or("Missing launch controller")?;
    let vc = id_of(controller)?.to_owned();
    let view = controller
        .children
        .iter_mut()
        .find(|e| e.name == "view")
        .ok_or("Missing launch view")?;
    let root = id_of(view)?.to_owned();
    // Xcode documents retain their IDs and use the standard layout defaults.
    // Handwritten launch templates keep their historical resource names.
    if versioned {
        return Ok(());
    }
    if view.child("rect").is_none() {
        view.children.push(Element {
            name: "rect".into(),
            attributes: [
                ("key", "frame"),
                ("x", "0"),
                ("y", "0"),
                ("width", "393"),
                ("height", "852"),
            ]
            .map(|(k, v)| (k.into(), v.into()))
            .into(),
            ..Default::default()
        });
    }
    if view.child("autoresizingMask").is_none() {
        view.children.push(Element {
            name: "autoresizingMask".into(),
            attributes: [
                ("key", "autoresizingMask"),
                ("widthSizable", "YES"),
                ("heightSizable", "YES"),
            ]
            .map(|(k, v)| (k.into(), v.into()))
            .into(),
            ..Default::default()
        });
    }
    if let Some(subs) = view.children.iter_mut().find(|e| e.name == "subviews") {
        let count = subs.children.len();
        for (i, image) in subs.children.iter_mut().enumerate() {
            if image.name != "imageView" || image.child("rect").is_some() {
                continue;
            }
            let mut default = |k: &str, v: &str| {
                image.attributes.entry(k.into()).or_insert_with(|| v.into());
            };
            default("clipsSubviews", "YES");
            default("translatesAutoresizingMaskIntoConstraints", "NO");
            if count == 2 && i == 0 {
                default("userInteractionEnabled", "NO");
            } else {
                default("opaque", "NO");
                default("multipleTouchEnabled", "YES");
            }
        }
    }
    fn rename(e: &mut Element, vc: &str, root: &str) -> Result<(), String> {
        for key in [
            "id",
            "initialViewController",
            "firstItem",
            "secondItem",
            "destination",
            "reference",
        ] {
            if let Some(value) = e.attributes.get_mut(key) {
                if value == vc {
                    *value = "01J-lp-oVM".into();
                } else if value == root {
                    *value = "Ze5-6b-2t3".into();
                } else if key == "id" && matches!(value.as_str(), "01J-lp-oVM" | "Ze5-6b-2t3") {
                    return Err("Launch identifier collision".into());
                }
            }
        }
        e.children.iter_mut().try_for_each(|c| rename(c, vc, root))
    }
    rename(document, &vc, &root)
}
