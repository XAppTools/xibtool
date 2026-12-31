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
                entry.has_tag_name("userDefinedRuntimeAttribute")
                    && !entry.children().any(|node| node.is_element()),
                "Unsupported nested AppKit runtime attribute"
            );
            let path = entry
                .attribute("keyPath")
                .context("Missing AppKit runtime attribute keyPath")?;
            ensure!(
                !path.is_empty() && seen.insert(path),
                "Invalid or duplicate AppKit runtime attribute keyPath {path}"
            );
            let value = match entry.attribute("type") {
                Some("string") => entry
                    .attribute("value")
                    .context("Missing AppKit runtime string value")?
                    .into(),
                Some("boolean") => {
                    ensure!(
                        entry.attribute("value").is_some(),
                        "Missing AppKit runtime Boolean value"
                    );
                    boolean(entry, "value", false)?.into()
                }
                other => bail!("Unsupported AppKit runtime attribute type {other:?}"),
            };
            paths.push(self.add(path.into()));
            values.push(self.add(value));
        }
        if !paths.is_empty() {
            self.runtime_attribute_connector(index, &paths, &values);
        }
        Ok(())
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
