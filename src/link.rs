//! Link flat iOS storyboard packages. NIBs already contain the placeholder
//! objects. Resolve their indexes before publishing any package.
use anyhow::{Context, Result, bail, ensure};
use plist::Value;
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
};

const NAMES: &str = "UIViewControllerIdentifiersToNibNames";
const REFS: &str = "UIViewControllerIdentifiersToExternalStoryboardReferences";
const ENTRY: &str = "UIStoryboardDesignatedEntryPointIdentifier";
const MAC_NAMES: &str = "NSViewControllerIdentifiersToNibNames";
const MAC_REFS: &str = "NSViewControllerIdentifiersToExternalStoryboardReferences";
const MAC_ENTRY: &str = "NSStoryboardDesignatedEntryPointIdentifier";

struct Package {
    index: Value,
    files: Vec<PathBuf>,
    destination: PathBuf,
    mac: bool,
}

fn read_package(src: &Path, destination: PathBuf) -> Result<Package> {
    ensure!(
        src.extension().is_some_and(|s| s == "storyboardc") && fs::symlink_metadata(src)?.is_dir(),
        "Serve una cartella .storyboardc"
    );
    let mut files = Vec::new();
    let mut names = HashSet::new();
    let mut index = None;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .context("Nome non UTF-8")?;
        ensure!(
            entry.file_type()?.is_file() && names.insert(name.to_lowercase()),
            "File non valido o duplicato: {name}"
        );
        if name == "Info.plist" {
            ensure!(
                entry.metadata()?.len() <= 32 * 1024 * 1024,
                "Indice oltre 32 MiB"
            );
            index = Some(Value::from_file(&path)?);
        } else {
            ensure!(name.ends_with(".nib"), "File inatteso: {name}");
            let file = fs::File::open(&path)?;
            crate::nib::validate(&mut std::io::BufReader::new(file))
                .with_context(|| format!("NIB non valido: {name}"))?;
        }
        files.push(path);
    }
    let index = index.context("Info.plist mancante")?;
    let info = index.as_dictionary().context("Info.plist non valido")?;
    let mac = info.contains_key("NSStoryboardVersion");
    let (version, names_key, entry_key) = if mac {
        ("NSStoryboardVersion", MAC_NAMES, MAC_ENTRY)
    } else {
        ("UIStoryboardVersion", NAMES, ENTRY)
    };
    ensure!(
        info.get(version).and_then(Value::as_signed_integer) == Some(1),
        "Versione storyboard non supportata"
    );
    let controllers = info
        .get(names_key)
        .and_then(Value::as_dictionary)
        .context(names_key)?;
    for (id, name) in controllers {
        let name = name.as_string().context("Nome NIB non valido")?;
        ensure!(
            names.contains(&format!("{name}.nib").to_lowercase()),
            "NIB mancante per {id}: {name}"
        );
    }
    if let Some(entry) = info.get(entry_key) {
        ensure!(
            controllers.contains_key(entry.as_string().context(entry_key)?),
            "Controller iniziale mancante"
        );
    }
    if mac {
        let refs = info
            .get(MAC_REFS)
            .map(|refs| refs.as_dictionary().context(MAC_REFS))
            .transpose()?;
        let uuids = info
            .get("NSViewControllerIdentifiersToUUIDs")
            .and_then(Value::as_dictionary)
            .context("NSViewControllerIdentifiersToUUIDs")?;
        let mut unique = HashSet::new();
        for (id, value) in uuids {
            let uuid = value
                .as_string()
                .context("Invalid AppKit storyboard UUID")?;
            ensure!(
                controllers.contains_key(id) && unique.insert(uuid),
                "Invalid or repeated AppKit storyboard UUID: {id}"
            );
        }
        for id in controllers.keys().filter(|id| id.as_str() != "MainMenu") {
            ensure!(
                uuids.contains_key(id) || refs.is_some_and(|refs| refs.contains_key(id)),
                "Missing AppKit storyboard UUID: {id}"
            );
        }
        if let Some(refs) = refs {
            for id in refs.keys() {
                ensure!(
                    controllers.contains_key(id) && !uuids.contains_key(id),
                    "Invalid AppKit storyboard reference: {id}"
                );
            }
        }
    }
    Ok(Package {
        index,
        files,
        destination,
        mac,
    })
}

fn resolve(packages: &BTreeMap<(String, String), Package>) -> Result<()> {
    for ((locale, name), package) in packages {
        let info = package.index.as_dictionary().unwrap();
        let (refs_key, storyboard_key, bundle_key, controller_key, entry_key, names_key) =
            if package.mac {
                (
                    MAC_REFS,
                    "NSReferencedStoryboardName",
                    "NSReferencedBundleIdentifier",
                    "NSReferencedControllerIdentifier",
                    MAC_ENTRY,
                    MAC_NAMES,
                )
            } else {
                (
                    REFS,
                    "UIReferencedStoryboardName",
                    "UIReferencedBundleIdentifier",
                    "UIReferencedControllerIdentifier",
                    ENTRY,
                    NAMES,
                )
            };
        let Some(refs) = info.get(refs_key) else {
            continue;
        };
        for (alias, reference) in refs.as_dictionary().context(refs_key)? {
            let reference = reference.as_dictionary().context(refs_key)?;
            let target = reference
                .get(storyboard_key)
                .and_then(Value::as_string)
                .filter(|s| !s.is_empty())
                .context("Nome storyboard mancante")?;
            if let Some(bundle) = reference.get(bundle_key) {
                ensure!(
                    bundle.as_string().is_some_and(|s| !s.is_empty()),
                    "Bundle non valido"
                );
                continue;
            }
            let other = [locale.as_str(), "Base.lproj", ""]
                .into_iter()
                .find_map(|lang| packages.get(&(lang.to_owned(), target.to_owned())))
                .with_context(|| format!("{name}/{alias}: storyboard mancante: {target}"))?;
            ensure!(
                other.mac == package.mac,
                "Referenced storyboard has a different platform: {target}"
            );
            let index = other.index.as_dictionary().unwrap();
            let id = reference
                .get(controller_key)
                .or_else(|| index.get(entry_key))
                .and_then(Value::as_string)
                .with_context(|| format!("{target}: controller iniziale mancante"))?;
            ensure!(
                index[names_key].as_dictionary().unwrap().contains_key(id),
                "{name}/{alias}: controller mancante: {target}/{id}"
            );
        }
    }
    Ok(())
}

pub fn link(
    inputs: &[PathBuf],
    output: &Path,
    platform: Option<&str>,
    mut notice: impl FnMut(&Path),
) -> Result<()> {
    let mut packages = BTreeMap::new();
    let mut destinations = HashSet::new();
    for src in inputs {
        let locale = src
            .parent()
            .filter(|p| p.extension().is_some_and(|s| s == "lproj"))
            .and_then(Path::file_name)
            .map(|s| s.to_str().context("Lingua non UTF-8"))
            .transpose()?
            .unwrap_or("");
        let name = src
            .file_stem()
            .and_then(|s| s.to_str())
            .context("Nome storyboard non valido")?;
        let dest = output.join(locale).join(src.file_name().unwrap());
        ensure!(
            destinations.insert(dest.to_string_lossy().to_lowercase()) && !dest.try_exists()?,
            "Destinazione duplicata o esistente: {}",
            dest.display()
        );
        let package = read_package(src, dest).with_context(|| src.display().to_string())?;
        ensure!(
            platform.is_none_or(|platform| (platform == "macosx") == package.mac),
            "Storyboard platform mismatch: {}",
            src.display()
        );
        packages.insert((locale.to_owned(), name.to_owned()), package);
    }
    resolve(&packages)?;
    let mut created = Vec::new();
    for package in packages.values() {
        let dest = &package.destination;
        let mut publish = || -> Result<()> {
            let parent = dest.parent().context("Destinazione non valida")?;
            fs::create_dir_all(parent)?;
            ensure!(
                fs::symlink_metadata(parent)?.is_dir(),
                "Cartella di destinazione non valida"
            );
            fs::create_dir(dest)?;
            created.push(dest);
            for src in &package.files {
                let mut input = fs::File::open(src)?;
                let mut file = fs::File::create_new(dest.join(src.file_name().unwrap()))?;
                std::io::copy(&mut input, &mut file)?;
                file.flush()?;
            }
            Ok(())
        };
        if let Err(error) = publish() {
            for path in created {
                fs::remove_dir_all(path)
                    .with_context(|| format!("Pulizia fallita dopo {error}"))?;
            }
            bail!("{}: {error:#}", dest.display());
        }
    }
    for path in created {
        notice(path);
    }
    Ok(())
}
