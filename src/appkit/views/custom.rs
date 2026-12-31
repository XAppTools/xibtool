//! Class substitution and runtime attribute connectors from Apple AppKit archives.
use super::*;

impl Archive {
    pub(super) fn custom_or_plain_view(
        &mut self,
        node: Node<'_, '_>,
        parent: usize,
        index: usize,
        options: Options<'_>,
    ) -> Result<(&'static [&'static str], Dictionary)> {
        let mut fields = self.view(node, parent, index, options)?;
        let custom = node.has_tag_name("customView");
        let Some(class) = node.attribute("customClass") else {
            ensure!(
                node.attribute("customModule").is_none()
                    && node.attribute("customModuleProvider").is_none(),
                "Missing AppKit view custom class"
            );
            if custom {
                fields.insert("NSClassName".into(), self.string("NSView"));
                return Ok((
                    &["NSCustomView", "NSView", "NSResponder", "NSObject"],
                    fields,
                ));
            }
            return Ok((&["NSView", "NSResponder", "NSObject"], fields));
        };
        ensure!(!class.is_empty(), "Empty AppKit view custom class");
        let module = match node.attribute("customModuleProvider") {
            Some("target") => Some(
                options
                    .module
                    .or(node.attribute("customModule"))
                    .context("AppKit custom view class requires a module")?,
            ),
            None | Some("") => node.attribute("customModule"),
            Some(other) => bail!("Unsupported AppKit custom view module provider {other}"),
        };
        let runtime_class =
            module.map_or_else(|| class.to_owned(), |module| format!("{module}.{class}"));
        fields.insert("NSClassName".into(), self.string(&runtime_class));
        if custom {
            let class_name = self.string(class);
            let module = module.map_or(reference(0), |module| self.string(module));
            let class_reference = self.object(
                &["IBClassReference", "NSObject"],
                [
                    ("IBClassName", class_name),
                    ("IBModuleName", module),
                    ("IBModuleProvider", reference(0)),
                ],
            );
            fields.insert("IBClassReference".into(), reference(class_reference));
            Ok((
                &["NSCustomView", "NSView", "NSResponder", "NSObject"],
                fields,
            ))
        } else {
            fields.insert("NSOriginalClassName".into(), self.string("NSView"));
            Ok((&["NSClassSwapper", "NSObject"], fields))
        }
    }

    pub(super) fn runtime_attributes(&mut self, node: Node<'_, '_>, index: usize) -> Result<()> {
        let Some(group) = children(node, "userDefinedRuntimeAttributes").next() else {
            return Ok(());
        };
        attributes(group, &[])?;
        let mut paths = Vec::new();
        let mut values = Vec::new();
        let mut seen = BTreeSet::new();
        for entry in group.children().filter(Node::is_element) {
            attributes(entry, &["type", "keyPath", "value"])?;
            ensure!(
                entry.has_tag_name("userDefinedRuntimeAttribute"),
                "Unsupported nested AppKit runtime attribute"
            );
            let path = entry
                .attribute("keyPath")
                .context("Missing AppKit runtime attribute keyPath")?;
            ensure!(
                !path.is_empty() && seen.insert(path),
                "Invalid or duplicate AppKit runtime attribute keyPath {path}"
            );
            let value = self
                .runtime_attribute_value(entry)
                .with_context(|| format!("AppKit runtime attribute {path}"))?;
            paths.push(self.add(path.into()));
            values.push(value);
        }
        if !paths.is_empty() {
            self.runtime_attribute_connector(index, &paths, &values);
        }
        Ok(())
    }

    fn runtime_attribute_value(&mut self, entry: Node<'_, '_>) -> Result<usize> {
        let kind = entry
            .attribute("type")
            .context("Missing AppKit runtime attribute type")?;
        let mut elements = entry.children().filter(Node::is_element);
        let element = elements.next();
        ensure!(
            elements.next().is_none(),
            "Duplicate AppKit runtime attribute value"
        );
        if matches!(kind, "string" | "boolean") {
            ensure!(
                element.is_none(),
                "Unsupported nested AppKit {kind} runtime attribute"
            );
            let value = entry
                .attribute("value")
                .context("Missing AppKit runtime attribute value")?;
            return Ok(self.add(if kind == "boolean" {
                boolean(entry, "value", false)?.into()
            } else {
                value.into()
            }));
        }
        ensure!(
            entry.attribute("value").is_none(),
            "Duplicate AppKit runtime attribute value"
        );
        let value = element.context("Missing nested AppKit runtime attribute value")?;
        ensure!(
            value.attribute("key") == Some("value")
                && !value.children().any(|child| child.is_element()),
            "Invalid AppKit runtime attribute value"
        );
        let number = |name| -> Result<f64> {
            ensure!(
                value.attribute(name).is_some(),
                "Missing AppKit runtime attribute {name}"
            );
            numeric(value, name, 0.)
        };
        let whole = |name| -> Result<i64> {
            Ok(value
                .attribute(name)
                .with_context(|| format!("Missing AppKit runtime attribute {name}"))?
                .parse()?)
        };
        let boxed = match (kind, value.tag_name().name()) {
            ("number", "integer") => {
                attributes(value, &["key", "value"])?;
                return Ok(self.add(whole("value")?.into()));
            }
            ("number", "real") => {
                attributes(value, &["key", "value"])?;
                return Ok(self.add(Value::Real(number("value")?)));
            }
            ("point", "point") => {
                attributes(value, &["key", "x", "y"])?;
                (1u64, "NS.pointval", size_value(number("x")?, number("y")?))
            }
            ("size", "size") => {
                attributes(value, &["key", "width", "height"])?;
                (
                    2,
                    "NS.sizeval",
                    size_value(number("width")?, number("height")?),
                )
            }
            ("rect", "rect") => {
                attributes(value, &["key", "x", "y", "width", "height"])?;
                (
                    3,
                    "NS.rectval",
                    rect_value([
                        number("x")?,
                        number("y")?,
                        number("width")?,
                        number("height")?,
                    ]),
                )
            }
            ("range", "range") => {
                attributes(value, &["key", "location", "length"])?;
                let location = whole("location")?;
                let length = whole("length")?;
                ensure!(
                    location >= 0 && length >= 0 && location.checked_add(length).is_some(),
                    "Invalid AppKit runtime range"
                );
                let location = reference(self.add(location.into()));
                let length = reference(self.add(length.into()));
                return Ok(self.object(
                    &["NSValue", "NSObject"],
                    [
                        ("NS.special", 4u64.into()),
                        ("NS.rangeval.location", location),
                        ("NS.rangeval.length", length),
                    ],
                ));
            }
            ("color", "color") => {
                let color = self.named_color(entry, "value", "controlColor")?;
                return Ok(color.as_uid().unwrap().get() as usize);
            }
            _ => bail!(
                "Unsupported AppKit runtime attribute type {kind:?} with <{}>",
                value.tag_name().name()
            ),
        };
        let (special, key, text) = boxed;
        let text = self.string(&text);
        Ok(self.object(
            &["NSValue", "NSObject"],
            [("NS.special", special.into()), (key, text)],
        ))
    }

    fn runtime_attribute_connector(&mut self, owner: usize, paths: &[usize], values: &[usize]) {
        let paths = self.array(paths, false);
        let values = self.array(values, false);
        let object = self.object(
            &["NSIBUserDefinedRuntimeAttributesConnector", "NSObject"],
            [
                ("NSObject", reference(owner)),
                ("NSValues", values),
                ("NSKeyPaths", paths),
            ],
        );
        self.connections.push(object);
    }

    pub(super) fn window_controller(
        &mut self,
        node: Node<'_, '_>,
        index: usize,
        options: Options<'_>,
    ) -> Result<Dictionary> {
        attributes(node, &["key"])?;
        let window =
            child(node, "window", "window").context("Missing AppKit window controller window")?;
        self.populate(window, index, options)?;
        let window_id = self.ids[window.attribute("id").unwrap()];
        // A standalone window controller encodes its template and clears
        // the content-view-controller property via an NSNull connector.
        let null = self.object(&["NSNull", "NSObject"], []);
        let path = self.add("contentViewController".into());
        self.runtime_attribute_connector(window_id, &[path], &[null]);
        Ok(dictionary([
            ("IBWindowTemplate", reference(window_id)),
            ("showSeguePresentationStyle", 0u64.into()),
        ]))
    }
}
