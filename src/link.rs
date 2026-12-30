//! Link flat iOS storyboard packages. NIBs already contain the placeholder
//! objects. Resolve their indexes before publishing any package.
use anyhow::{Context, Result, bail, ensure};
use plist::Value;
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

const NAMES: &str = "UIViewControllerIdentifiersToNibNames";
const REFS: &str = "UIViewControllerIdentifiersToExternalStoryboardReferences";
const ENTRY: &str = "UIStoryboardDesignatedEntryPointIdentifier";

struct Package {
    index: Value,
    files: Vec<PathBuf>,
    destination: PathBuf,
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
            let mut header = [0; 50];
            let mut file = fs::File::open(&path)?;
            file.read_exact(&mut header)
                .with_context(|| format!("NIB incompleto: {name}"))?;
            let word = |i| u32::from_le_bytes(header[i..i + 4].try_into().unwrap());
            let offsets = [22, 30, 38, 46].map(word);
            ensure!(
                header.starts_with(b"NIBArchive")
                    && word(10) == 1
                    && offsets[0] == 50
                    && offsets.windows(2).all(|p| p[0] < p[1])
                    && u64::from(offsets[3]) < file.metadata()?.len(),
                "Intestazione NIB non valida: {name}"
            );
        }
        files.push(path);
    }
    let index = index.context("Info.plist mancante")?;
    let info = index.as_dictionary().context("Info.plist non valido")?;
    ensure!(
        info.get("UIStoryboardVersion")
            .and_then(Value::as_signed_integer)
            == Some(1),
        "Versione storyboard non supportata"
    );
    let controllers = info
        .get(NAMES)
        .and_then(Value::as_dictionary)
        .context(NAMES)?;
    for (id, name) in controllers {
        let name = name.as_string().context("Nome NIB non valido")?;
        ensure!(
            names.contains(&format!("{name}.nib").to_lowercase()),
            "NIB mancante per {id}: {name}"
        );
    }
    if let Some(entry) = info.get(ENTRY) {
        ensure!(
            controllers.contains_key(entry.as_string().context(ENTRY)?),
            "Controller iniziale mancante"
        );
    }
    Ok(Package {
        index,
        files,
        destination,
    })
}

fn resolve(packages: &BTreeMap<(String, String), Package>) -> Result<()> {
    for ((locale, name), package) in packages {
        let info = package.index.as_dictionary().unwrap();
        let Some(refs) = info.get(REFS) else { continue };
        for (alias, reference) in refs.as_dictionary().context(REFS)? {
            let reference = reference.as_dictionary().context(REFS)?;
            let target = reference
                .get("UIReferencedStoryboardName")
                .and_then(Value::as_string)
                .filter(|s| !s.is_empty())
                .context("Nome storyboard mancante")?;
            if let Some(bundle) = reference.get("UIReferencedBundleIdentifier") {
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
            let index = other.index.as_dictionary().unwrap();
            let id = reference
                .get("UIReferencedControllerIdentifier")
                .or_else(|| index.get(ENTRY))
                .and_then(Value::as_string)
                .with_context(|| format!("{target}: controller iniziale mancante"))?;
            ensure!(
                index[NAMES].as_dictionary().unwrap().contains_key(id),
                "{name}/{alias}: controller mancante: {target}/{id}"
            );
        }
    }
    Ok(())
}

pub fn link(inputs: &[PathBuf], output: &Path, notices: bool) -> Result<()> {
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
    if notices {
        for path in created {
            eprintln!("{}: note: storyboard collegato", path.display());
        }
    }
    Ok(())
}
