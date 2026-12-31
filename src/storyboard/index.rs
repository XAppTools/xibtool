//! Binary storyboard index. Interface Builder assigns object references by
//! identity. The plist crate interns equal strings, which merges generated
//! controller names with their separate NIB names and entry-point strings.
use super::Scene;
use crate::nib::key_order;
use std::collections::BTreeMap;

enum Item<'a> {
    Dictionary(Vec<(usize, usize)>),
    Text(&'a str),
    Version,
}

fn width(n: usize) -> usize {
    match n {
        0..=255 => 1,
        256..=65535 => 2,
        _ if u32::try_from(n).is_ok() => 4,
        _ => 8,
    }
}

fn number(bytes: &mut Vec<u8>, value: usize, size: usize) {
    bytes.extend_from_slice(&(value as u64).to_be_bytes()[8 - size..]);
}

fn marker(bytes: &mut Vec<u8>, tag: u8, len: usize) {
    if len < 15 {
        bytes.push(tag | len as u8);
    } else {
        bytes.push(tag | 15);
        let size = width(len);
        bytes.push(0x10 | size.trailing_zeros() as u8);
        number(bytes, len, size);
    }
}

fn write(items: &[Item<'_>]) -> Vec<u8> {
    let mut bytes = b"bplist00".to_vec();
    let mut offsets = Vec::with_capacity(items.len());
    let refs = width(items.len() - 1);
    for item in items {
        offsets.push(bytes.len());
        match item {
            Item::Dictionary(entries) => {
                marker(&mut bytes, 0xd0, entries.len());
                for (key, _) in entries {
                    number(&mut bytes, *key, refs);
                }
                for (_, value) in entries {
                    number(&mut bytes, *value, refs);
                }
            }
            Item::Text(s) if s.is_ascii() => {
                marker(&mut bytes, 0x50, s.len());
                bytes.extend_from_slice(s.as_bytes());
            }
            Item::Text(s) => {
                marker(&mut bytes, 0x60, s.encode_utf16().count());
                bytes.extend(s.encode_utf16().flat_map(u16::to_be_bytes));
            }
            Item::Version => bytes.extend_from_slice(&[0x10, 1]),
        }
    }
    let table = bytes.len();
    let size = width(table);
    for offset in offsets {
        number(&mut bytes, offset, size);
    }
    bytes.extend_from_slice(&[0, 0, 0, 0, 0, 0, size as u8, refs as u8]);
    number(&mut bytes, items.len(), 8);
    number(&mut bytes, 0, 8);
    number(&mut bytes, table, 8);
    bytes
}

#[derive(Default)]
struct Index<'a> {
    items: Vec<Item<'a>>,
    shared: BTreeMap<&'a str, usize>,
}

impl<'a> Index<'a> {
    fn push(&mut self, item: Item<'a>) -> usize {
        let id = self.items.len();
        self.items.push(item);
        id
    }

    fn text(&mut self, text: &'a str, shared: bool) -> usize {
        if shared && let Some(id) = self.shared.get(text) {
            return *id;
        }
        let id = self.push(Item::Text(text));
        if shared {
            self.shared.insert(text, id);
        }
        id
    }

    /// The dictionary precedes its keys, then its values. Reuse identifiers
    /// taken from the XML, but give each generated name a distinct reference.
    fn dictionary<T: Copy>(
        &mut self,
        entries: Vec<(&'a str, bool, T)>,
        mut emit: impl FnMut(&mut Self, T) -> usize,
    ) -> usize {
        let id = self.push(Item::Dictionary(Vec::new()));
        let mut keys = Vec::new();
        let mut values = BTreeMap::new();
        for (name, shared, value) in entries {
            if values.insert(name, (shared, value)).is_none() {
                keys.push(name);
            }
        }
        let ordered = key_order(keys, true);
        let keys: Vec<_> = ordered
            .iter()
            .map(|name| self.text(name, values[name].0))
            .collect();
        let pairs = keys
            .into_iter()
            .zip(ordered.into_iter().map(|name| emit(self, values[name].1)))
            .collect();
        self.items[id] = Item::Dictionary(pairs);
        id
    }
}

pub(super) fn encode(scenes: &[&Scene], others: &[&Scene]) -> Result<Vec<u8>, String> {
    const NAMES: &str = "UIViewControllerIdentifiersToNibNames";
    const ENTRY: &str = "UIStoryboardDesignatedEntryPointIdentifier";
    const VERSION: &str = "UIStoryboardVersion";
    const REFS: &str = "UIViewControllerIdentifiersToExternalStoryboardReferences";
    let initial = scenes.iter().find(|s| s.is_initial);
    let mut keys = vec![(NAMES, true, NAMES)];
    if initial.is_some() {
        keys.push((ENTRY, true, ENTRY));
    }
    keys.push((VERSION, true, VERSION));
    if !others.is_empty() {
        keys.push((REFS, true, REFS));
    }
    let identifier = |s: &&Scene| s.controller.attribute("storyboardIdentifier").is_some();
    let mut names = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for scene in scenes {
        if !seen.insert(&scene.name) {
            return Err(format!("Duplicate controller identifier: {}", scene.name));
        }
        names.push((scene.name.as_str(), identifier(scene), scene.name.as_str()));
    }
    let mut index = Index::default();
    index.dictionary(keys, |index, key| match key {
        NAMES => index.dictionary(std::mem::take(&mut names), |index, name| {
            index.text(name, false)
        }),
        ENTRY => {
            let scene = initial.unwrap();
            index.text(&scene.name, identifier(scene))
        }
        VERSION => index.push(Item::Version),
        REFS => index.dictionary(
            others
                .iter()
                .map(|s| (s.name.as_str(), identifier(s), s.controller))
                .collect(),
            |index, controller| {
                let fields = [
                    ("UIReferencedBundleIdentifier", "bundleIdentifier"),
                    ("UIReferencedControllerIdentifier", "referencedIdentifier"),
                    ("UIReferencedStoryboardName", "storyboardName"),
                ]
                .into_iter()
                .filter_map(|(key, attr)| controller.attribute(attr).map(|v| (key, true, v)))
                .collect();
                index.dictionary(fields, |index, text| index.text(text, true))
            },
        ),
        _ => unreachable!(),
    });
    Ok(write(&index.items))
}
