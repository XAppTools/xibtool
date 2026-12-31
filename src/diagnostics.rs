use anyhow::Result;
use plist::{Dictionary, Value};
use std::{
    collections::BTreeMap,
    io::{self, Write},
    path::Path,
};

pub struct Diagnostics<'a> {
    format: Option<&'a str>,
    messages: BTreeMap<String, Value>,
}

impl<'a> Diagnostics<'a> {
    pub fn new(format: Option<&'a str>) -> Self {
        Self {
            format,
            messages: BTreeMap::new(),
        }
    }

    pub fn notice(&mut self, path: &Path, message: &str) {
        self.record(path, "note", "notices", message);
    }

    pub fn warning(&mut self, path: &Path, message: &str) {
        self.record(path, "warning", "warnings", message);
    }

    pub fn error(&mut self, path: &Path, message: &str) {
        self.record(path, "error", "errors", message);
    }

    fn record(&mut self, path: &Path, kind: &str, group: &str, message: &str) {
        match self.format {
            Some("xml1" | "binary1") => {
                let mut item = Dictionary::new();
                item.insert("message".into(), message.into());
                item.insert("type".into(), kind.into());
                let key = format!("com.apple.ibtool.document.{group}");
                self.messages
                    .entry(key)
                    .or_insert_with(|| Value::Array(Vec::new()))
                    .as_array_mut()
                    .unwrap()
                    .push(Value::Dictionary(item));
            }
            None if kind == "warning" => eprintln!("warning: {message}"),
            _ => eprintln!("{}: {kind}: {message}", path.display()),
        }
    }

    pub fn strings(&mut self, strings: crate::storyboard::Translations) -> Result<()> {
        if self.format == Some("human-readable-text") {
            for (id, properties) in strings {
                for (property, value) in properties {
                    println!("{id}.{property} = {value:?}");
                }
            }
        } else {
            self.messages.insert(
                "com.apple.ibtool.document.localizable-strings".into(),
                plist::to_value(&strings)?,
            );
        }
        Ok(())
    }

    pub fn finish(self) -> Result<()> {
        let mut out = io::stdout().lock();
        match self.format {
            Some("xml1") => plist::to_writer_xml(&mut out, &self.messages)?,
            Some("binary1") => plist::to_writer_binary(&mut out, &self.messages)?,
            _ => return Ok(()),
        }
        out.flush()?;
        Ok(())
    }
}
