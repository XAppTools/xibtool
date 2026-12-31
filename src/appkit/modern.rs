//! Serialize the shared AppKit object graph in the modern NIBArchive format.
//! The macOS 26.5 Apple captures use an NSObject root and inline Foundation
//! collections. Object references retain their identity, including cycles.
use super::{Archive, reference};
use crate::nib::{Attribute, ClassEntry, Nib, Object, Value as Field};
use anyhow::{Context, Result, bail, ensure};
use plist::Value;
use std::collections::BTreeMap;

pub(super) fn write(archive: &mut Archive) -> Result<Vec<u8>> {
    let data = archive.object_data();
    let root = archive.object(
        &["NSObject"],
        [
            ("IB.objectdata", reference(data)),
            ("IB.systemFontUpdateVersion", 1u64.into()),
        ],
    );
    let mut encoder = Encoder {
        source: &archive.objects,
        objects: BTreeMap::new(),
        classes: BTreeMap::new(),
        keys: BTreeMap::new(),
        fields: Vec::new(),
        nib: Nib {
            objects: Vec::new(),
            keys: Vec::new(),
            values: Vec::new(),
            classes: Vec::new(),
            header_constant: 10,
            trailer: Vec::new(),
        },
    };
    ensure!(encoder.object(root)? == 0, "Invalid AppKit archive root");
    for (object, fields) in encoder.nib.objects.iter_mut().zip(encoder.fields) {
        if !fields.is_empty() {
            object.first_value = encoder.nib.values.len() as u32;
            object.value_count = fields.len() as u32;
            encoder.nib.values.extend(fields);
        }
    }
    let bytes = encoder.nib.write();
    crate::nib::validate(&mut bytes.as_slice())?;
    Ok(bytes)
}

struct Encoder<'a> {
    source: &'a [Value],
    objects: BTreeMap<usize, u32>,
    classes: BTreeMap<String, u32>,
    keys: BTreeMap<String, u32>,
    fields: Vec<Vec<Attribute>>,
    nib: Nib,
}

fn integer(value: i64) -> Field {
    match value {
        0..=127 => Field::Small(value as u8),
        128..=32767 => Field::Short(value as i16),
        32768..=2147483647 => Field::Long(value as i32),
        _ => Field::Eight(value.to_le_bytes()),
    }
}

impl Encoder<'_> {
    fn class(&mut self, name: &str) -> u32 {
        *self.classes.entry(name.to_owned()).or_insert_with(|| {
            let index = self.nib.classes.len() as u32;
            self.nib.classes.push(ClassEntry {
                name: name.to_owned(),
                extra: None,
            });
            index
        })
    }

    fn key(&mut self, name: &str) -> u32 {
        *self.keys.entry(name.to_owned()).or_insert_with(|| {
            let index = self.nib.keys.len() as u32;
            self.nib.keys.push(name.to_owned());
            index
        })
    }

    fn field(&mut self, name: &str, value: &Value) -> Result<Attribute> {
        let value = match value {
            Value::Uid(uid) if uid.get() == 0 => Field::Nil,
            Value::Uid(uid) => Field::Integer(self.object(uid.get() as usize)? as i32),
            Value::Boolean(false) => Field::Flag,
            Value::Boolean(true) => Field::Empty,
            Value::Integer(value) => {
                integer(value.as_signed().context("AppKit integer exceeds i64")?)
            }
            Value::Real(value)
                if matches!(
                    name,
                    "NSInteritemSpacing"
                        | "NSLineSpacing"
                        | "NSOutlineViewIndentationPerLevelKey"
                        | "NSStackViewVerticalClippingResistance"
                        | "NSStackViewHorizontalClippingResistance"
                        | "NSStackViewVerticalHugging"
                        | "NSStackViewHorizontalHugging"
                        | "NSStackViewSpacing"
                        | "NSStackViewEdgeInsets.top"
                        | "NSStackViewEdgeInsets.left"
                        | "NSStackViewEdgeInsets.right"
                        | "NSStackViewEdgeInsets.bottom"
                ) =>
            {
                let number = *value as f32;
                ensure!(
                    number.is_finite(),
                    "AppKit floating-point value exceeds f32 for {name}"
                );
                Field::Number(number)
            }
            Value::Real(value) => Field::Double(*value),
            Value::String(value) => Field::Bytes(value.as_bytes().to_vec()),
            Value::Data(value) => Field::Bytes(value.clone()),
            _ => bail!("Unsupported AppKit archive value for {name}"),
        };
        Ok(Attribute {
            key: self.key(name),
            value,
        })
    }

    fn object(&mut self, source: usize) -> Result<u32> {
        if let Some(&id) = self.objects.get(&source) {
            return Ok(id);
        }
        let object = self
            .source
            .get(source)
            .context("Missing AppKit archive object")?;
        let id = self.nib.objects.len() as u32;
        self.objects.insert(source, id);
        self.nib.objects.push(Object {
            class: 0,
            first_value: 0,
            value_count: 0,
        });
        self.fields.push(Vec::new());
        let (class, fields) = match object {
            Value::String(text) => (
                "NSString",
                vec![Attribute {
                    key: self.key("NS.bytes"),
                    value: Field::Bytes(text.as_bytes().to_vec()),
                }],
            ),
            Value::Integer(value) => (
                "NSNumber",
                vec![Attribute {
                    key: self.key("NS.intval"),
                    value: integer(value.as_signed().context("AppKit integer exceeds i64")?),
                }],
            ),
            Value::Boolean(value) => (
                "NSNumber",
                vec![Attribute {
                    key: self.key("NS.boolval"),
                    value: if *value { Field::Empty } else { Field::Flag },
                }],
            ),
            Value::Real(value) => (
                "NSNumber",
                vec![Attribute {
                    key: self.key("NS.dblval"),
                    value: Field::Double(*value),
                }],
            ),
            Value::Data(bytes) => (
                "NSData",
                vec![Attribute {
                    key: self.key("NS.bytes"),
                    value: Field::Bytes(bytes.clone()),
                }],
            ),
            Value::Dictionary(values) => {
                let class_id = values
                    .get("$class")
                    .and_then(Value::as_uid)
                    .context("AppKit object has no class")?
                    .get() as usize;
                let class = self
                    .source
                    .get(class_id)
                    .and_then(Value::as_dictionary)
                    .and_then(|d| d.get("$classname"))
                    .and_then(Value::as_string)
                    .context("Invalid AppKit archive class")?;
                let mut fields = Vec::new();
                if class == "NSMutableString" {
                    let text = values
                        .get("NS.string")
                        .and_then(Value::as_string)
                        .context("Invalid AppKit mutable string")?;
                    fields.push(Attribute {
                        key: self.key("NS.bytes"),
                        value: Field::Bytes(text.as_bytes().to_vec()),
                    });
                } else if class == "NSMutableData" {
                    let bytes = values
                        .get("NS.data")
                        .and_then(Value::as_data)
                        .context("Invalid AppKit mutable data")?;
                    fields.push(Attribute {
                        key: self.key("NS.bytes"),
                        value: Field::Bytes(bytes.to_vec()),
                    });
                } else if matches!(
                    class,
                    "NSArray"
                        | "NSMutableArray"
                        | "NSSet"
                        | "NSMutableSet"
                        | "NSDictionary"
                        | "NSMutableDictionary"
                ) {
                    fields.push(Attribute {
                        key: self.key("NSInlinedValue"),
                        value: Field::Empty,
                    });
                    let entries = values
                        .get("NS.objects")
                        .and_then(Value::as_array)
                        .context("Missing AppKit collection entries")?;
                    if let Some(keys) = values.get("NS.keys").and_then(Value::as_array) {
                        ensure!(
                            keys.len() == entries.len(),
                            "Mismatched AppKit dictionary entries"
                        );
                        for (key, value) in keys.iter().zip(entries) {
                            fields.push(self.field("UINibEncoderEmptyKey", key)?);
                            fields.push(self.field("UINibEncoderEmptyKey", value)?);
                        }
                    } else {
                        for value in entries {
                            fields.push(self.field("UINibEncoderEmptyKey", value)?);
                        }
                    }
                } else {
                    for (key, value) in values.iter().filter(|(key, _)| *key != "$class") {
                        fields.push(self.field(key, value)?);
                    }
                }
                (class, fields)
            }
            _ => bail!("Unsupported AppKit archive object {source}"),
        };
        let class = self.class(class);
        self.nib.objects[id as usize].class = class;
        self.fields[id as usize] = fields;
        Ok(id)
    }
}
