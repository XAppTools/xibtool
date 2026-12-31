//! AppKit accessibility connectors and named image resources.
use super::*;

pub(in crate::appkit) fn validate_resources(root: Node<'_, '_>) -> Result<()> {
    let mut groups = children(root, "resources");
    if let Some(group) = groups.next() {
        ensure!(groups.next().is_none(), "Duplicate AppKit resources group");
        attributes(group, &[])?;
        let mut names = BTreeSet::new();
        for resource in group.children().filter(Node::is_element) {
            attributes(resource, &["name", "width", "height"])?;
            ensure!(
                resource.has_tag_name("image")
                    && !resource.children().any(|child| child.is_element()),
                "Unsupported AppKit resource <{}>",
                resource.tag_name().name()
            );
            let name = resource
                .attribute("name")
                .context("Missing AppKit resource name")?;
            ensure!(
                !name.is_empty() && names.insert(name),
                "Invalid or duplicate AppKit image resource {name}"
            );
            let width = numeric(resource, "width", 0.)?;
            let height = numeric(resource, "height", 0.)?;
            ensure!(
                width >= 0. && height >= 0.,
                "Invalid AppKit image resource dimensions"
            );
        }
    }
    Ok(())
}

impl Archive {
    pub(super) fn accessibility_attributes(
        &mut self,
        node: Node<'_, '_>,
        index: usize,
        options: Options<'_>,
    ) -> Result<()> {
        let Some(accessibility) = children(node, "accessibility").next() else {
            return Ok(());
        };
        attributes(accessibility, &["description", "help", "identifier"])?;
        ensure!(
            !accessibility.children().any(|child| child.is_element()),
            "Unsupported nested AppKit accessibility attributes"
        );
        for (attribute, type_name, localization) in [
            (
                "description",
                "AXDescription",
                Some("ibExternalAccessibilityDescription"),
            ),
            ("help", "AXHelp", Some("ibExternalAccessibilityHelp")),
            ("identifier", "AXIdentifier", None),
        ] {
            let Some(text) = accessibility.attribute(attribute) else {
                continue;
            };
            let kind = self.mutable_string(type_name);
            let value = match localization {
                Some(key) => self.localizable(node, key, text, options),
                None => self.string(text),
            };
            let connector = self.object(
                &["NSNibAXAttributeConnector", "NSObject"],
                [
                    ("AXDestinationArchiveKey", reference(index)),
                    ("AXAttributeTypeArchiveKey", kind),
                    ("AXAttributeValueArchiveKey", value),
                ],
            );
            self.accessibility.push(connector);
        }
        Ok(())
    }

    pub(super) fn image_resource(&mut self, node: Node<'_, '_>, name: &str) -> Result<Value> {
        let root = node.document().root_element();
        let resource = children(root, "resources")
            .next()
            .and_then(|group| {
                children(group, "image").find(|image| image.attribute("name") == Some(name))
            })
            .with_context(|| format!("Unknown AppKit image resource {name}"))?;
        let width = numeric(resource, "width", 0.)?;
        let height = numeric(resource, "height", 0.)?;
        let size = self.size_archive(width, height);
        let class = self.string("NSImage");
        let namespace = if name == "NSComputer" {
            self.string("system")
        } else {
            reference(0)
        };
        let resource = self.string(name);
        Ok(reference(self.object(
            &["NSCustomResource", "%NSCustomResource", "NSObject"],
            [
                ("NSClassName", class),
                ("NSResourceName", resource),
                ("IBNamespaceID", namespace),
                ("IBDesignSize", size),
                ("IBDesignImageConfiguration", reference(0)),
            ],
        )))
    }
}
