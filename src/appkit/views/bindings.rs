use super::*;

impl Archive {
    pub(super) fn binding_controller(
        &mut self,
        node: Node<'_, '_>,
        array: bool,
    ) -> Result<Dictionary> {
        let flags = [
            ("avoidsEmptySelection", "NSAvoidsEmptySelection"),
            ("preservesSelection", "NSPreservesSelection"),
            ("selectsInsertedObjects", "NSSelectsInsertedObjects"),
            ("filterRestrictsInsertion", "NSFilterRestrictsInsertion"),
            (
                "clearsFilterPredicateOnInsertion",
                "NSClearsFilterPredicateOnInsertion",
            ),
        ];
        let mut allowed = vec![
            "editable",
            "automaticallyPreparesContent",
            "objectClassName",
        ];
        if array {
            allowed.extend(flags.iter().map(|(key, _)| *key));
        }
        attributes(node, &allowed)?;
        ensure!(
            node.attribute("objectClassName")
                .is_none_or(|class| class == "NSMutableDictionary"),
            "Unsupported AppKit binding controller object class"
        );
        let proxy = self.object(&["_NSManagedProxy", "NSObject"], []);
        let mut fields = dictionary([
            ("NSEditable", boolean(node, "editable", true)?.into()),
            (
                "NSAutomaticallyPreparesContent",
                boolean(node, "automaticallyPreparesContent", true)?.into(),
            ),
            ("_NSManagedProxy", reference(proxy)),
        ]);
        if array {
            for (key, field) in flags {
                fields.insert(field.into(), boolean(node, key, true)?.into());
            }
        }
        Ok(fields)
    }
}
