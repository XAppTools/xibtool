//! AppKit safe-area and implicit layout-margins guides reference graphs.
use super::*;

impl Archive {
    pub(super) fn allocate_safe_area_guide(&mut self, node: Node<'_, '_>) -> Result<()> {
        attributes(node, &["key"])?;
        ensure!(
            !node.children().any(|child| child.is_element()),
            "Unexpected nested AppKit safe area guide"
        );
        let id = node
            .attribute("id")
            .context("Missing AppKit safe area guide id")?;
        ensure!(
            !self.ids.contains_key(id),
            "Duplicate AppKit safe area guide id {id}"
        );
        let index = self.add(Value::Dictionary(Dictionary::new()));
        self.ids.insert(id.into(), index);
        self.layout_guides.insert(index);
        Ok(())
    }

    pub(super) fn safe_area_guide(
        &mut self,
        node: Node<'_, '_>,
        fields: &mut Dictionary,
    ) -> Result<()> {
        let Some(guide) = child(node, "viewLayoutGuide", "safeArea") else {
            return Ok(());
        };
        let safe_id = self.ids[guide.attribute("id").unwrap()];
        let safe = self.guide_fields("NSViewSafeAreaLayoutGuide");
        let class = self.class(&["NSLayoutGuide", "NSObject"]);
        let mut safe = safe;
        safe.insert("$class".into(), reference(class));
        self.objects[safe_id] = Value::Dictionary(safe);
        let mut margins = self.guide_fields("NSViewLayoutMarginsGuide");
        margins.insert("$class".into(), reference(class));
        let margins_id = self.add(Value::Dictionary(margins));
        fields.insert(
            "NSViewLayoutGuides".into(),
            self.array(&[safe_id, margins_id], false),
        );
        let safe_info = self.object(
            &["IBNSViewAutolayoutGuide", "NSObject"],
            [("IBNSLayoutGuideSystemType", 2u64.into())],
        );
        let margins_info = self.object(
            &["IBNSViewAutolayoutGuide", "NSObject"],
            [("IBNSLayoutGuideSystemType", 1u64.into())],
        );
        fields.insert("IBNSSafeAreaLayoutGuide".into(), reference(safe_info));
        fields.insert("IBNSLayoutMarginsGuide".into(), reference(margins_info));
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
