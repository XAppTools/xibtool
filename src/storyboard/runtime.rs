// Adapted from Paron, MIT. See LICENSE-Paron.
use super::*;

/// The properties an element sets by name, which the loader does last.
pub(super) fn runtime_attributes(
    graph: &mut Graph,
    element: &Element,
    object: usize,
) -> Result<(), String> {
    let declared = element
        .children_named("userDefinedRuntimeAttributes")
        .flat_map(|attributes| &attributes.children);
    controls::size_attribute(graph, element, object);
    for attribute in declared {
        let path = attribute
            .attribute("keyPath")
            .ok_or("a user-defined runtime attribute has no key path")?;
        let value = runtime_value(graph, attribute)
            .map_err(|error| format!("the runtime attribute '{path}': {error}"))?;
        graph.runtime_attribute(object, path, value);
    }
    Ok(())
}

fn runtime_value(graph: &mut Graph, attribute: &Element) -> Result<Value, String> {
    let text = attribute.attribute("value");
    // The rest are in a child of their own.
    let part = |name: &str| {
        let child = attribute
            .children
            .iter()
            .find(|child| child.is_for("value"))
            .ok_or("it has no value")?;
        number_attribute(child, name)?.ok_or_else(|| format!("its value has no {name}"))
    };
    let mut boxed = |kind, key, text: String| {
        let text = graph.string(&text);
        at(graph.add(
            "NSValue",
            vec![("NS.special", Value::Small(kind)), (key, at(text))],
        ))
    };
    Ok(match attribute.attribute("type").unwrap_or_default() {
        "nil" => Value::Nil,
        "boolean" => {
            let value = u8::from(text == Some("YES"));
            at(graph.add("NSNumber", vec![("NS.intval", Value::Small(value))]))
        }
        "number" => {
            let value = part("value")?;
            let value = match keyed(attribute, "integer", "value") {
                Some(_) => ("NS.intval", number(value as i64)),
                None => ("NS.dblval", Value::Double(value)),
            };
            at(graph.add("NSNumber", vec![value]))
        }
        "string" => {
            let text = text_of(attribute, "value")?.unwrap_or_default();
            let is_mutable = keyed(attribute, "mutableString", "value").is_some();
            let class = match is_mutable && text.contains(|letter| letter < ' ') {
                true => "NSMutableString",
                false => "NSString",
            };
            let bytes = Value::Bytes(text.into_bytes());
            at(graph.add(class, vec![("NS.bytes", bytes)]))
        }
        "point" => boxed(1, "NS.pointval", pair_text(part("x")?, part("y")?)),
        "size" => boxed(2, "NS.sizeval", pair_text(part("width")?, part("height")?)),
        "rect" => boxed(
            3,
            "NS.rectval",
            rect_text((part("x")?, part("y")?, part("width")?, part("height")?)),
        ),
        "range" => {
            let mut whole = |name| {
                let value = number(part(name)? as i64);
                Ok::<_, String>(at(graph.add("NSNumber", vec![("NS.intval", value)])))
            };
            let (length, location) = (whole("length")?, whole("location")?);
            at(graph.add(
                "NSValue",
                vec![
                    ("NS.special", Value::Small(4)),
                    ("NS.rangeval.length", length),
                    ("NS.rangeval.location", location),
                ],
            ))
        }
        "color" => at(colour_of(graph, attribute, "value")?.ok_or("it has no colour")?),
        "image" => at(image_object(
            graph,
            attribute,
            text.ok_or("it names no image")?,
            attribute.attribute("catalog"),
            false,
        )?),
        other => return Err(format!("the type '{other}' is not supported yet")),
    })
}

/// What an element tells assistive technology, and tests that look for it.
pub(super) fn accessibility(
    graph: &mut Graph,
    element: &Element,
    object: usize,
) -> Result<(), String> {
    /// The bit each trait is, in `UIAccessibilityTraits`.
    const TRAITS: [(&str, i64); 16] = [
        ("button", 1),
        ("link", 1 << 1),
        ("image", 1 << 2),
        ("selected", 1 << 3),
        ("playsSound", 1 << 4),
        ("keyboardKey", 1 << 5),
        ("staticText", 1 << 6),
        ("summaryElement", 1 << 7),
        ("notEnabled", 1 << 8),
        ("updatesFrequently", 1 << 9),
        ("searchField", 1 << 10),
        ("startsMediaSession", 1 << 11),
        ("adjustable", 1 << 12),
        ("allowsDirectInteraction", 1 << 13),
        ("causesPageTurn", 1 << 14),
        ("header", 1 << 16),
    ];
    /// The elements that a `.strings` file can translate the accessibility texts of.
    const TRANSLATED: [&str; 11] = [
        "button",
        "imageView",
        "label",
        "pickerView",
        "progressView",
        "slider",
        "switch",
        "tableViewCell",
        "textField",
        "textView",
        "view",
    ];
    let Some(settings) = keyed(element, "accessibility", "accessibilityConfiguration") else {
        return Ok(());
    };
    let is_translated = TRANSLATED.contains(&element.name.as_str());
    // The misspelling is in the format.
    let mut attributes = vec![("UIAccessibileObject", at(object))];
    for (name, key) in [
        ("hint", "UIAccessibilityHint"),
        ("identifier", "UIAccessibilityIdentifier"),
        ("label", "UIAccessibilityLabel"),
    ] {
        if let Some(text) = text_of(settings, name)? {
            let text = match name {
                "hint" if is_translated => graph.text(element, "accessibilityHint", &text)?,
                "label" if is_translated => graph.text(element, "accessibilityLabel", &text)?,
                _ => graph.string(&text),
            };
            attributes.push((key, at(text)));
        }
    }
    if let Some(traits) = settings.child("accessibilityTraits") {
        let bits = TRAITS
            .iter()
            .filter(|(name, _)| traits.attribute(name) == Some("YES"))
            .map(|(_, bit)| bit)
            .sum();
        let bits = graph.add("NSNumber", vec![("NS.intval", number(bits))]);
        attributes.push(("UIAccessibilityTraits", at(bits)));
    }
    if let Some(is_element) = keyed(settings, "bool", "isElement") {
        let value = u8::from(is_element.attribute("value") == Some("YES"));
        let value = graph.add("NSNumber", vec![("NS.intval", Value::Small(value))]);
        attributes.push(("UIIsAccessibilityElement", at(value)));
    }
    let settings = graph.add("UIRuntimeAccessibilityConfiguration", attributes);
    graph.accessibility.push(settings);
    Ok(())
}
