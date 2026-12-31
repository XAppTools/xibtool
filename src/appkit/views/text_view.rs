//! Plain NSTextView reference graphs using TextKit 1 storage and layout objects.
use super::{extras::view_attributes, *};

impl Archive {
    pub(super) fn text_view(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        index: usize,
        options: Options<'_>,
    ) -> Result<Dictionary> {
        view_attributes(
            node,
            &[
                "editable",
                "selectable",
                "importsGraphics",
                "richText",
                "verticallyResizable",
                "horizontallyResizable",
                "drawsBackground",
            ],
        )?;
        ensure!(
            !boolean(node, "horizontallyResizable", false)?,
            "Horizontal AppKit text view resizing is unsupported"
        );
        let frame = rect(child(node, "rect", "frame").context("Missing AppKit text view frame")?)?;
        let mut fields = self.view_fields(node, parent, index, options)?;
        let mut maximum = None;
        for key in ["minSize", "maxSize"] {
            if let Some(size) = child(node, "size", key) {
                attributes(size, &["key", "width", "height"])?;
                ensure!(
                    !size.children().any(|child| child.is_element()),
                    "Unexpected AppKit text view size"
                );
                let w = numeric(size, "width", 0.)?;
                let h = numeric(size, "height", 0.)?;
                ensure!(w >= 0. && h >= 0., "Invalid AppKit text view size");
                if key == "minSize" {
                    ensure!(
                        [w, h] == [frame[2], frame[3]],
                        "Only frame-sized AppKit text view minimum size is supported"
                    );
                } else {
                    maximum = Some(self.string(&size_value(w, h)));
                }
            }
        }
        let storage = self.text_storage(node)?;
        let container = self.add(Value::Dictionary(Dictionary::new()));
        let containers = self.array(&[container], true);
        let manager = self.object(
            &["NSLayoutManager", "NSObject"],
            [
                ("NSTextStorage", reference(storage)),
                ("NSTextContainers", containers),
                ("NSLMFlags", 102u64.into()),
                ("NSDelegate", reference(0)),
            ],
        );
        let class = reference(self.class(&["NSTextContainer", "NSObject"]));
        self.objects[container] = Value::Dictionary(dictionary([
            ("$class", class),
            ("NSLayoutManager", reference(manager)),
            ("NSTextLayoutManager", reference(0)),
            ("NSTextView", reference(index)),
            ("NSWidth", Value::Real(frame[2])),
            ("NSMinWidth", Value::Real(15.)),
            ("NSTCFlags", 1u64.into()),
        ]));
        fields.insert("NSTextContainer".into(), reference(container));
        let shared = self.text_view_shared_data(node)?;
        fields.insert("NSSharedData".into(), reference(shared));
        let flags = 0x84u64
            | if boolean(node, "verticallyResizable", true)? {
                2
            } else {
                0
            };
        fields.insert("NSTVFlags".into(), flags.into());
        if let Some(max) = maximum {
            fields.insert("NSMaxSize".into(), max);
        }
        fields.insert("NSDelegate".into(), reference(0));
        Ok(fields)
    }

    fn text_storage(&mut self, node: Node<'_, '_>) -> Result<usize> {
        let storage = child(node, "attributedString", "textStorage")
            .context("Missing AppKit text view storage")?;
        attributes(storage, &["key"])?;
        let mut contents = String::new();
        let mut attributes = Vec::new();
        let mut info = Vec::new();
        let mut empty_attributes = None;
        for fragment in storage.children().filter(Node::is_element) {
            let (content, attrs) = self.text_run(node, fragment)?;
            if content.is_empty() {
                empty_attributes = Some(attrs);
                continue;
            }
            contents.push_str(content);
            for mut value in [content.encode_utf16().count(), attributes.len()] {
                while value >= 128 {
                    info.push((value as u8 & 127) | 128);
                    value >>= 7;
                }
                info.push(value as u8);
            }
            attributes.push(attrs);
        }
        if attributes.is_empty() {
            attributes.push(empty_attributes.context("Missing AppKit text storage fragment")?);
        }
        let text = self.mutable_string(&contents);
        let multiple = attributes.len() > 1;
        let attrs = if !multiple {
            attributes.pop().unwrap()
        } else {
            let indices: Vec<_> = attributes
                .iter()
                .map(|value| value.as_uid().unwrap().get() as usize)
                .collect();
            self.array(&indices, true)
        };
        let mut fields = dictionary([
            ("NSString", text),
            ("NSAttributes", attrs),
            ("NSDelegate", reference(0)),
        ]);
        if multiple {
            // Attributed-string coding stores a UTF-16 run length and an
            // attribute dictionary index as unsigned variable-length integers.
            let data = self.object(
                &["NSMutableData", "NSData", "NSObject"],
                [("NS.data", Value::Data(info))],
            );
            fields.insert("NSAttributeInfo".into(), reference(data));
        }
        let class = self.class(&[
            "NSTextStorage",
            "NSMutableAttributedString",
            "NSAttributedString",
            "NSObject",
        ]);
        fields.insert("$class".into(), reference(class));
        Ok(self.add(Value::Dictionary(fields)))
    }

    fn text_run<'a, 'input>(
        &mut self,
        node: Node<'a, 'input>,
        fragment: Node<'a, 'input>,
    ) -> Result<(&'a str, Value)> {
        attributes(fragment, &[])?;
        ensure!(
            fragment.has_tag_name("fragment"),
            "Unsupported AppKit text storage fragment"
        );
        let content = child(fragment, "mutableString", "content")
            .context("Missing AppKit text view storage content")?;
        attributes(content, &["key"])?;
        ensure!(
            !content.children().any(|child| child.is_element()),
            "Unexpected AppKit text storage content"
        );
        let text = content.text().unwrap_or("");
        let attributes_node = children(fragment, "attributes")
            .next()
            .context("Missing AppKit text storage attributes")?;
        attributes(attributes_node, &[])?;
        let mut seen = BTreeSet::new();
        for attr in attributes_node.children().filter(Node::is_element) {
            let key = attr.attribute("key").unwrap_or("");
            ensure!(
                seen.insert(key)
                    && matches!(
                        (attr.tag_name().name(), key),
                        ("color", "NSColor")
                            | ("font", "NSFont")
                            | ("paragraphStyle", "NSParagraphStyle")
                            | ("integer", "NSUnderline" | "NSStrikethrough")
                            | ("real", "NSKern")
                    ),
                "Unsupported or duplicate AppKit text storage attribute {key}"
            );
        }
        ensure!(
            fragment.children().filter(Node::is_element).count() == 2,
            "Unsupported extra AppKit text storage fragment feature"
        );
        let color = if child(attributes_node, "color", "NSColor").is_some() {
            self.named_color(attributes_node, "NSColor", "textColor")?
        } else {
            self.named_color(node, "textColor", "textColor")?
        };
        let font = self.font_node(child(attributes_node, "font", "NSFont"), 0, false)?;
        let mut alignment = 0u64;
        if let Some(style) = child(attributes_node, "paragraphStyle", "NSParagraphStyle") {
            attributes(
                style,
                &["key", "alignment", "lineBreakMode", "baseWritingDirection"],
            )?;
            alignment = match style.attribute("alignment").unwrap_or("left") {
                "left" => 0,
                "center" => 2,
                other => bail!("Unsupported AppKit text storage alignment {other}"),
            };
            ensure!(
                style
                    .attribute("lineBreakMode")
                    .is_none_or(|value| value == "wordWrapping")
                    && style
                        .attribute("baseWritingDirection")
                        .is_none_or(|value| value == "natural")
                    && !style.children().any(|child| child.is_element()),
                "Unsupported AppKit text storage paragraph style"
            );
        }
        let mut paragraph_fields = vec![
            (
                "NSTighteningFactorForTruncation",
                Value::Real(0.05f32 as f64),
            ),
            ("NSTabStops", reference(0)),
            ("NSAllowsTighteningForTruncation", 1u64.into()),
        ];
        if alignment != 0 {
            paragraph_fields.push(("NSAlignment", alignment.into()));
        }
        let paragraph = reference(self.object(&["NSParagraphStyle", "NSObject"], paragraph_fields));
        let mut entries = vec![
            ("NSColor", color),
            ("NSFont", font),
            ("NSParagraphStyle", paragraph),
        ];
        for key in ["NSUnderline", "NSStrikethrough"] {
            if let Some(value) = child(attributes_node, "integer", key) {
                attributes(value, &["key", "value"])?;
                ensure!(
                    !value.children().any(|child| child.is_element()),
                    "Unexpected nested AppKit text storage attribute {key}"
                );
                let raw: i64 = value
                    .attribute("value")
                    .context("Missing AppKit text style value")?
                    .parse()?;
                ensure!(raw >= 0, "Invalid AppKit text style value {key}");
                entries.push((key, reference(self.add(raw.into()))));
            }
        }
        if let Some(value) = child(attributes_node, "real", "NSKern") {
            attributes(value, &["key", "value"])?;
            ensure!(
                !value.children().any(|child| child.is_element())
                    && value.attribute("value").is_some(),
                "Invalid AppKit text kerning"
            );
            entries.push((
                "NSKern",
                reference(self.add(Value::Real(numeric(value, "value", 0.)?))),
            ));
        }
        let attrs = self.text_attributes(&entries);
        Ok((text, attrs))
    }

    fn text_attributes(&mut self, entries: &[(&str, Value)]) -> Value {
        let keys = entries.iter().map(|(key, _)| self.string(key)).collect();
        let values = entries.iter().map(|(_, value)| value.clone()).collect();
        reference(self.object(
            &["NSDictionary", "NSObject"],
            [
                ("NS.keys", Value::Array(keys)),
                ("NS.objects", Value::Array(values)),
            ],
        ))
    }

    fn text_view_shared_data(&mut self, node: Node<'_, '_>) -> Result<usize> {
        // Captured AppKit defaults have 0x100 set; the basic NSTextView
        // editing and background bits agree with the public compatible decoder.
        let mut flags = 0x100u64;
        for (attr, default, bit) in [
            ("selectable", true, 0),
            ("editable", true, 1),
            ("richText", false, 2),
            ("importsGraphics", false, 3),
            ("drawsBackground", true, 11),
        ] {
            if boolean(node, attr, default)? {
                flags |= 1 << bit;
            }
        }
        let background = self.named_color(node, "backgroundColor", "textBackgroundColor")?;

        let selected_bg =
            self.named_color(node, "selectionBackground", "selectedTextBackgroundColor")?;
        let selected_text = self.named_color(node, "selectionText", "selectedTextColor")?;
        let selected = self.text_attributes(&[
            ("NSBackgroundColor", selected_bg),
            ("NSColor", selected_text),
        ]);
        let blue = self.srgb_components([0., 0., 1.], 1.)?;
        let system_blue = self.catalog_color_value("systemBlueColor", blue.clone());
        let insertion = self.catalog_color_value("textInsertionPointColor", system_blue);
        let link = self.catalog_color_value("linkColor", blue);
        let hotspot = self.string("{8, -8}");
        let cursor = reference(self.object(
            &["NSCursor", "NSObject"],
            [("NSHotSpot", hotspot), ("NSCursorType", 13u64.into())],
        ));
        let underline = reference(self.add(1u64.into()));
        let link = self.text_attributes(&[
            ("NSColor", link),
            ("NSCursor", cursor),
            ("NSUnderline", underline),
        ]);
        Ok(self.object(
            &["NSTextViewSharedData", "NSObject"],
            [
                ("NSAutomaticTextCompletionDisabled", false.into()),
                ("NSFlags", flags.into()),
                ("NSMoreFlags", 1u64.into()),
                ("NSTextCheckingTypes", 0u64.into()),
                ("NSMarkedAttributes", reference(0)),
                ("NSBackgroundColor", background),
                ("NSSelectedAttributes", selected),
                ("NSInsertionColor", insertion),
                ("NSLinkAttributes", link),
                ("NSDefaultParagraphStyle", reference(0)),
                ("NSTextFinder", reference(0)),
                ("NSPreferredTextFinderStyle", 0u64.into()),
                ("NSTextHighlightAttributes", reference(0)),
                ("NSWritingToolsFlags", 256u64.into()),
            ],
        ))
    }

    fn catalog_color_value(&mut self, name: &str, fallback: Value) -> Value {
        let catalog = self.string("System");
        let name = self.string(name);
        reference(self.object(
            &["NSColor", "NSObject"],
            [
                ("NSCatalogName", catalog),
                ("NSColorName", name),
                ("NSColorSpace", 6u64.into()),
                ("NSColor", fallback),
            ],
        ))
    }
}
