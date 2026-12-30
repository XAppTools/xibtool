// Adapted from Paron, MIT. See LICENSE-Paron.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

/// An element: its name, attributes, children and text.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Element {
    pub name: String,
    pub attributes: BTreeMap<String, String>,
    pub children: Vec<Element>,
    /// The element's own text, with entities decoded.
    pub text: String,
    pub(crate) asked: Asked,
}

/// The names that a program asked for, by the name of the element.
type Names = BTreeMap<String, BTreeSet<String>>;

/// What a program asked the elements of a document for. They and their copies share this, so that
/// the program can say in the end what it never looked at.
#[derive(Debug, Default, Clone)]
pub(crate) struct Asked {
    attributes: Rc<RefCell<Names>>,
    keys: Rc<RefCell<Names>>,
}

/// It says nothing about the document.
impl PartialEq for Asked {
    fn eq(&self, _: &Asked) -> bool {
        true
    }
}

fn note(names: &RefCell<Names>, element: &str, name: &str) {
    if !has(names, element, name) {
        let mut names = names.borrow_mut();
        let names = names.entry(element.to_string()).or_default();
        names.insert(name.to_string());
    }
}

fn has(names: &RefCell<Names>, element: &str, name: &str) -> bool {
    let names = names.borrow();
    names.get(element).is_some_and(|names| names.contains(name))
}

impl Element {
    /// Whether the element is what its parent has for a key.
    pub fn is_for(&self, key: &str) -> bool {
        note(&self.asked.keys, &self.name, key);
        self.attribute("key") == Some(key)
    }

    /// The attributes that nobody asked an element with this name for.
    pub fn unasked(&self) -> impl Iterator<Item = &str> {
        let names = self.attributes.keys().map(String::as_str);
        names.filter(|name| !has(&self.asked.attributes, &self.name, name))
    }

    /// Whether nobody looked for an element with this name and this key.
    pub fn is_unasked_for(&self, key: &str) -> bool {
        !has(&self.asked.keys, &self.name, key)
    }

    /// An attribute, if the element has it.
    pub fn attribute(&self, name: &str) -> Option<&str> {
        note(&self.asked.attributes, &self.name, name);
        self.attributes.get(name).map(|value| value.as_str())
    }

    /// The first child with this name.
    pub fn child(&self, name: &str) -> Option<&Element> {
        self.children.iter().find(|child| child.name == name)
    }

    /// Every child with this name.
    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> {
        self.children.iter().filter(move |child| child.name == name)
    }
}

pub(crate) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

impl Element {
    pub fn from_node(node: roxmltree::Node<'_, '_>, asked: &Asked) -> Self {
        Self {
            name: node.tag_name().name().into(),
            attributes: node
                .attributes()
                .map(|a| (a.name().into(), a.value().into()))
                .collect(),
            children: node
                .children()
                .filter(|n| n.is_element())
                .map(|n| Self::from_node(n, asked))
                .collect(),
            text: node
                .children()
                .filter(|n| n.is_text())
                .filter_map(|n| n.text())
                .collect(),
            asked: asked.clone(),
        }
    }
}
