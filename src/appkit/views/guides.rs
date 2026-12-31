//! AppKit safe-area and implicit layout-margins guides reference graphs.
use super::*;

impl Archive {
    pub(super) fn allocate_system_guide(&mut self, node: Node<'_, '_>) -> Result<()> {
        attributes(node, &["key"])?;
        ensure!(
            !node.children().any(|child| child.is_element()),
            "Unexpected nested AppKit system layout guide"
        );
        let id = node
            .attribute("id")
            .context("Missing AppKit system layout guide id")?;
        ensure!(
            !self.ids.contains_key(id),
            "Duplicate AppKit system layout guide id {id}"
        );
        let index = self.add(Value::Dictionary(Dictionary::new()));
        self.ids.insert(id.into(), index);
        self.layout_guides.insert(index);
        Ok(())
    }

    pub(super) fn system_guides(
        &mut self,
        node: Node<'_, '_>,
        fields: &mut Dictionary,
    ) -> Result<()> {
        let safe = child(node, "viewLayoutGuide", "safeArea");
        let margins = child(node, "viewLayoutGuide", "layoutMargins");
        if safe.is_none() && margins.is_none() {
            return Ok(());
        }
        let class = self.class(&["NSLayoutGuide", "NSObject"]);
        let mut ids = Vec::new();
        for (guide, identifier, info_key, kind) in [
            (
                safe,
                "NSViewSafeAreaLayoutGuide",
                "IBNSSafeAreaLayoutGuide",
                2u64,
            ),
            (
                margins,
                "NSViewLayoutMarginsGuide",
                "IBNSLayoutMarginsGuide",
                1u64,
            ),
        ] {
            if guide.is_none() && (kind == 2 || safe.is_none()) {
                continue;
            }
            let mut value = self.guide_fields(identifier);
            value.insert("$class".into(), reference(class));
            let id = if let Some(guide) = guide {
                let id = self.ids[guide.attribute("id").unwrap()];
                self.objects[id] = Value::Dictionary(value);
                id
            } else {
                self.add(Value::Dictionary(value))
            };
            ids.push(id);
            let info = self.object(
                &["IBNSViewAutolayoutGuide", "NSObject"],
                [("IBNSLayoutGuideSystemType", kind.into())],
            );
            fields.insert(info_key.into(), reference(info));
        }
        fields.insert("NSViewLayoutGuides".into(), self.array(&ids, false));
        Ok(())
    }

    fn guide_fields(&mut self, identifier: &str) -> Dictionary {
        dictionary([
            ("NSLayoutGuideIdentifier", self.string(identifier)),
            ("NSShouldBeArchived", true.into()),
            ("NSLayoutGuideNegativeSize", true.into()),
            ("NSLayoutGuideLockedToOwningView", true.into()),
            ("NSLayoutGuideSystemConstraints", self.array(&[], true)),
        ])
    }
}
