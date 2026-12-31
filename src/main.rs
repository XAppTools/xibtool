mod appkit;
mod colour;
mod diagnostics;
mod link;
mod nib;
mod storyboard;
mod xml;
use clap::Parser;
use diagnostics::Diagnostics;

use anyhow::{Context, Result, bail, ensure};
use roxmltree::{Document, Node, ParsingOptions};
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashSet},
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

#[derive(Parser)]
#[command(version)]
struct Options {
    #[command(flatten)]
    action: Action,
    #[arg(long)]
    module: Option<String>,
    #[arg(long)]
    minimum_deployment_target: Option<String>,
    #[arg(long, value_parser=["iphone","ipad","mac"])]
    target_device: Vec<String>,
    #[arg(long)]
    warnings: bool,
    #[arg(long)]
    errors: bool,
    #[arg(long)]
    notices: bool,
    #[arg(long, value_parser=["human-readable-text","xml1","binary1"])]
    output_format: Option<String>,
    #[arg(long, value_parser=["iphoneos","iphonesimulator","macosx"])]
    platform: Option<String>,
    /// Choose the UIKit archive format. Both modes run locally.
    #[arg(long, value_enum)]
    cocoatouch_compiler_mode: Option<storyboard::CompilerMode>,
    #[arg(long, value_parser=["YES"], conflicts_with_all=["link","generate_strings_file","localizable_strings"])]
    flatten: Option<String>,
    #[arg(long, conflicts_with_all=["link","generate_strings_file","localizable_strings"])]
    reference_external_strings_file: bool,
    #[arg(long, value_name="LOCALE:FILE", conflicts_with_all=["link","generate_strings_file","localizable_strings"])]
    companion_strings_file: Vec<String>,
    /// Apply translations to the compiled resource.
    #[arg(long, conflicts_with_all=["link","generate_strings_file","localizable_strings","reference_external_strings_file","companion_strings_file"])]
    import_strings_file: Option<PathBuf>,
    #[arg(required = true)]
    input: Vec<PathBuf>,
}

#[derive(clap::Args)]
#[group(multiple = false)]
struct Action {
    /// Compile one XIB or storyboard to a new output path.
    #[arg(long)]
    compile: Option<PathBuf>,
    /// Derive the NIB or storyboardc name from the source file.
    #[arg(long)]
    compilation_directory: Option<PathBuf>,
    /// Export the localizable keys and development text in UTF-8.
    #[arg(long)]
    generate_strings_file: Option<PathBuf>,
    /// Print translatable properties grouped by object identifier.
    #[arg(long)]
    localizable_strings: bool,
    /// Resolve storyboard references and publish the packages in a resource directory.
    #[arg(long)]
    link: Option<PathBuf>,
}

fn run(args: &Options, log: &mut Diagnostics) -> Result<()> {
    if let Some(dir) = &args.action.link {
        ensure!(
            args.platform.as_deref() != Some("macosx"),
            "AppKit storyboard linking is unsupported"
        );
        storyboard::check_target(args.minimum_deployment_target.as_deref())
            .map_err(anyhow::Error::msg)?;
        return link::link(&args.input, dir, |path| {
            if args.notices {
                log.notice(path, "storyboard collegato");
            }
        });
    }
    let [input] = args.input.as_slice() else {
        bail!("Specifica un solo documento da compilare")
    };
    let out = if let Some(dir) = &args.action.compilation_directory {
        let ext = match input.extension().and_then(|e| e.to_str()) {
            Some("storyboard") => "storyboardc",
            Some("xib") => "nib",
            _ => bail!("Usa un file .xib o .storyboard"),
        };
        Some(
            dir.join(input.file_name().context("Nome input mancante")?)
                .with_extension(ext),
        )
    } else {
        args.action
            .compile
            .clone()
            .or_else(|| args.action.generate_strings_file.clone())
    };
    if let Some(path) = &out {
        match fs::symlink_metadata(path) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => (),
            Err(err) => return Err(err.into()),
            Ok(_) => bail!("Destinazione già esistente: {}", path.display()),
        }
    } else {
        ensure!(
            args.action.localizable_strings || args.warnings || args.errors || args.notices,
            "Specifica un'azione o una verifica"
        );
        ensure!(
            args.companion_strings_file.is_empty()
                && args.import_strings_file.is_none()
                && !args.reference_external_strings_file
                && args.flatten.is_none(),
            "Specifica una destinazione di compilazione"
        );
    }
    compile(args, input, out.as_deref(), log).with_context(|| input.display().to_string())?;
    if let Some(path) = out.filter(|_| args.notices) {
        log.notice(input, &path.display().to_string());
    }
    Ok(())
}

fn compile(args: &Options, input: &Path, out: Option<&Path>, log: &mut Diagnostics) -> Result<()> {
    let mut xml = String::new();
    const LIMIT: u64 = 32 * 1024 * 1024;
    fs::File::open(input)?
        .take(LIMIT + 1)
        .read_to_string(&mut xml)?;
    ensure!(
        xml.len() <= LIMIT as usize,
        "Documento Interface Builder oltre 32 MiB"
    );
    let doc = Document::parse_with_options(
        &xml,
        ParsingOptions {
            allow_dtd: false,
            nodes_limit: 250_000,
            ..Default::default()
        },
    )?;
    let root = doc.root_element();
    ensure!(
        root.has_tag_name("document")
            && matches!(
                root.attribute("targetRuntime"),
                Some("iOS.CocoaTouch" | "iOS.CocoaTouch.iPad" | "MacOSX.Cocoa")
            ),
        "Serve un documento Interface Builder iOS o macOS"
    );
    let mac = root.attribute("targetRuntime") == Some("MacOSX.Cocoa");
    ensure!(
        args.platform
            .as_deref()
            .is_none_or(|platform| (platform == "macosx") == mac),
        "Interface Builder document runtime does not match --platform"
    );
    ensure!(
        args.target_device
            .iter()
            .all(|device| (device == "mac") == mac),
        "Interface Builder document runtime does not match --target-device"
    );
    if mac {
        ensure!(
            args.cocoatouch_compiler_mode.is_none(),
            "Cocoa Touch compiler mode is unavailable for AppKit"
        );
        ensure!(
            root.attribute("launchScreen") != Some("YES"),
            "AppKit does not support iOS launch screens"
        );
    }
    if root.attribute("targetRuntime") == Some("iOS.CocoaTouch.iPad")
        && !args.target_device.is_empty()
    {
        ensure!(
            args.target_device.iter().any(|d| d == "ipad"),
            "Il documento richiede --target-device ipad"
        );
    }
    let mut ids = HashSet::new();
    for e in root.descendants().filter(Node::is_element) {
        ensure!(
            e.tag_name().namespace().is_none() && e.attributes().all(|a| a.namespace().is_none()),
            "Namespace XML non supportato"
        );
        ensure!(
            e.ancestors().take(129).count() <= 128,
            "Documento troppo profondo"
        );
        if let Some(id) = e.attribute("id") {
            ensure!(!id.contains(['/', '\\', ':']), "ID non valido: {id}");

            ensure!(
                !id.is_empty() && ids.insert(id),
                "ID vuoto o duplicato: {id}"
            );
        }
        for key in ["width", "height", "x", "y", "priority", "constant", "alpha"] {
            if let Some(value) = e.attribute(key)
                && (e.has_tag_name("rect") || e.has_tag_name("constraint") || key == "alpha")
            {
                ensure!(
                    value.parse::<f32>().is_ok_and(f32::is_finite),
                    "Numero non valido: {value}"
                );
            }
        }
        if let Some(m) = e.attribute("multiplier") {
            ensure!(
                storyboard::ratio(m).is_some_and(|v| v.is_finite() && v > 0.),
                "Moltiplicatore non valido"
            );
        }
        if e.has_tag_name("constraint")
            && let Some(priority) = e.attribute("priority")
        {
            ensure!(
                priority
                    .parse::<f32>()
                    .is_ok_and(|v| (1.0..=1000.0).contains(&v)),
                "Priorità non valida"
            );
        }
    }
    let is_storyboard = input.extension().is_some_and(|x| x == "storyboard");
    ensure!(
        is_storyboard || input.extension().is_some_and(|x| x == "xib"),
        "Usa un file .xib o .storyboard"
    );
    ensure!(
        is_storyboard == root.children().any(|e| e.has_tag_name("scenes")),
        "Tipo di documento errato"
    );
    for e in root.descendants().filter(Node::is_element) {
        for k in [
            "destination",
            "firstItem",
            "secondItem",
            "initialViewController",
        ] {
            if let Some(id) = e.attribute(k) {
                ensure!(ids.contains(id), "Riferimento {k} mancante: {id}");
            }
        }
        if root.attribute("launchScreen") == Some("YES") {
            ensure!(
                !e.has_tag_name("connections") && !e.has_tag_name("userDefinedRuntimeAttributes"),
                "Rimuovi le connessioni e gli attributi runtime dalla schermata di avvio"
            );
            ensure!(
                !e.has_attribute("customClass") || e.has_tag_name("placeholder"),
                "Rimuovi le classi personalizzate dalla schermata di avvio"
            );
        }
    }
    let mut document = xml::Element::from_node(root, &Default::default());
    if root.attribute("launchScreen") == Some("YES") {
        storyboard::prepare_launch(&mut document).map_err(anyhow::Error::msg)?;
    } else if is_storyboard {
        for view in root
            .descendants()
            .filter(|n| n.has_tag_name("view") && n.attribute("key") == Some("view"))
        {
            ensure!(
                view.children()
                    .any(|e| e.has_tag_name("rect") && e.attribute("key") == Some("frame")),
                "Frame mancante nello storyboard"
            );
        }
    }
    let strings = (args.action.generate_strings_file.is_some() || args.action.localizable_strings)
        .then(|| RefCell::new(BTreeMap::new()));
    let imported = args
        .import_strings_file
        .as_deref()
        .map(|path| read_translations(path).with_context(|| path.display().to_string()))
        .transpose()?;
    let options = storyboard::Options {
        mode: args.cocoatouch_compiler_mode,
        imported: imported.as_ref(),
        module: args.module.as_deref(),
        minimum_os: args.minimum_deployment_target.as_deref(),
        is_base: strings.is_some()
            || args.reference_external_strings_file
            || !args.companion_strings_file.is_empty()
            || (imported.is_none() && storyboard::is_base(input, out.unwrap_or(input))),
        strings: strings.as_ref(),
    };
    let name = input
        .file_stem()
        .and_then(|s| s.to_str())
        .context("Nome non UTF-8")?;
    let compiled = if mac {
        appkit::compile(root, name, options)?
    } else {
        let compiled =
            storyboard::compile_for(&document, name, options).map_err(anyhow::Error::msg)?;
        let unused = storyboard::unused_settings(&document);
        ensure!(unused.is_empty(), "{}", unused.join("\n"));
        compiled
    };
    if args.warnings && !mac {
        for warning in storyboard::target_warning(options.minimum_os)
            .into_iter()
            .chain(storyboard::warnings(&document, options))
        {
            log.warning(input, &warning);
        }
    }
    let Some(out) = out else {
        if let Some(strings) = strings {
            log.strings(strings.into_inner())?;
        }
        return Ok(());
    };
    if let Some(strings) = strings {
        let mut file = tempfile::NamedTempFile::new_in(
            out.parent().context("Percorso di output non valido")?,
        )?;
        let mut entries = BTreeMap::new();
        for (id, values) in strings.into_inner() {
            for (property, value) in values {
                let key = format!("{id}.{property}");
                ensure!(
                    entries.insert(key.clone(), value).is_none(),
                    "Chiave duplicata: {key}"
                );
            }
        }
        for (key, value) in entries {
            writeln!(
                file,
                "\"{}\" = \"{}\";",
                escape_string(&key),
                escape_string(&value)
            )?;
        }
        file.persist_noclobber(out)?;
        return Ok(());
    }
    if let Some(dir) = &args.action.compilation_directory {
        fs::create_dir_all(dir)?;
    }
    let companions = publish_translations(&args.companion_strings_file, out)?;
    if let Err(error) = publish_document(input, out, compiled.files) {
        for path in companions {
            fs::remove_file(&path)
                .with_context(|| format!("Pulizia di {} dopo {error}", path.display()))?;
        }
        return Err(error);
    }
    Ok(())
}

fn read_translations(path: &Path) -> Result<BTreeMap<String, String>> {
    const LIMIT: u64 = 32 * 1024 * 1024;
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= LIMIT,
        "File di traduzioni oltre 32 MiB"
    );
    if bytes.starts_with(b"bplist00") {
        return Ok(plist::from_bytes(&bytes)?);
    }
    let text = if bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]) {
        let (pairs, remainder) = bytes[2..].as_chunks::<2>();
        ensure!(remainder.is_empty(), "Testo UTF-16 incompleto");
        let decode = if bytes[0] == 0xff {
            u16::from_le_bytes
        } else {
            u16::from_be_bytes
        };
        let units = pairs.iter().copied().map(decode);
        char::decode_utf16(units).collect::<Result<String, _>>()?
    } else {
        String::from_utf8(bytes)?
    };
    let text = text.trim_start_matches('\u{feff}').trim_start();
    if text.starts_with('<') {
        return Ok(plist::from_reader_xml(text.as_bytes())?);
    }
    // A .strings file is the body of an OpenStep dictionary.
    let reader = b"{\n"
        .as_slice()
        .chain(text.as_bytes())
        .chain(b"\n}".as_slice());
    Ok(plist::from_reader_ascii(reader)?)
}

fn publish_translations(entries: &[String], out: &Path) -> Result<Vec<PathBuf>> {
    if entries.is_empty() {
        return Ok(Vec::new());
    }
    let base = out
        .parent()
        .filter(|p| p.ends_with("Base.lproj"))
        .context("Usa una destinazione in Base.lproj per --companion-strings-file")?;
    let root = base.parent().context("Cartella delle risorse mancante")?;
    let name =
        Path::new(out.file_name().context("Nome output mancante")?).with_extension("strings");
    let mut locales = HashSet::new();
    let mut staged = Vec::new();
    for entry in entries {
        let (locale, source) = entry
            .split_once(':')
            .context("Usa LOCALE:FILE per --companion-strings-file")?;
        ensure!(
            !locale.is_empty()
                && locale
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
                && !locale.eq_ignore_ascii_case("Base")
                && locales.insert(locale.to_ascii_lowercase()),
            "Lingua non valida o duplicata: {locale}"
        );
        let mut input = fs::File::open(source).with_context(|| source.to_owned())?;
        ensure!(input.metadata()?.is_file(), "Serve un file di traduzioni");
        let dir = root.join(format!("{locale}.lproj"));
        fs::create_dir_all(&dir)?;
        ensure!(
            fs::symlink_metadata(&dir)?.is_dir(),
            "Cartella lingua non valida"
        );
        let mut temp = tempfile::NamedTempFile::new_in(&dir)?;
        std::io::copy(&mut input, &mut temp)?;
        staged.push((temp, dir.join(&name)));
    }
    let mut created = Vec::new();
    for (temp, path) in staged {
        if let Err(error) = temp.persist_noclobber(&path) {
            for file in created {
                fs::remove_file(file).with_context(|| format!("Pulizia dopo {error}"))?;
            }
            return Err(error).with_context(|| path.display().to_string());
        }
        created.push(path);
    }
    Ok(created)
}

fn publish_document(input: &Path, out: &Path, files: Vec<storyboard::CompiledFile>) -> Result<()> {
    match input.extension().and_then(|s| s.to_str()) {
        Some("xib") => {
            let [file] = files.as_slice() else {
                bail!("Numero di file NIB non valido")
            };
            let bytes = &file.bytes;
            let mut file = tempfile::NamedTempFile::new_in(
                out.parent().context("Percorso di output non valido")?,
            )?;
            file.write_all(bytes)?;
            file.persist_noclobber(out)?;
        }
        Some("storyboard") => {
            let mut names = HashSet::new();
            for f in &files {
                ensure!(
                    !f.name
                        .contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
                        && names.insert(f.name.to_lowercase()),
                    "Nome file non valido o duplicato: {}",
                    f.name
                );
            }
            fs::create_dir(out)?;
            for storyboard::CompiledFile { name, bytes } in files {
                if let Err(err) =
                    fs::File::create_new(out.join(&name)).and_then(|mut f| f.write_all(&bytes))
                {
                    fs::remove_dir_all(out).context("Rimozione dello storyboard incompleto")?;
                    return Err(err).context(name);
                }
            }
        }
        _ => bail!("Usa un file .xib o .storyboard"),
    }
    Ok(())
}
fn escape_string(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
        .replace('\t', "\\t")
}

fn main() -> Result<std::process::ExitCode> {
    let args = Options::parse();
    std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(move || {
            let mut log = Diagnostics::new(
                args.output_format
                    .as_deref()
                    .or(args.action.localizable_strings.then_some("xml1")),
            );
            let result = run(&args, &mut log);
            if let Err(error) = result {
                if !args.errors && args.output_format.is_none() && !args.action.localizable_strings
                {
                    return Err(error);
                }
                log.error(&args.input[0], &format!("{error:#}"));
                log.finish()?;
                return Ok(std::process::ExitCode::FAILURE);
            }
            log.finish()?;
            Ok(std::process::ExitCode::SUCCESS)
        })?
        .join()
        .map_err(|_| anyhow::anyhow!("Errore interno del compilatore"))?
}
