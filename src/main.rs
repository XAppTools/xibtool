mod colour;
mod link;
mod nib;
mod storyboard;
mod xml;
use clap::Parser;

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
#[command(name = "xapp-ibtool", version)]
struct Options {
    #[command(flatten)]
    action: Action,
    #[arg(long)]
    module: Option<String>,
    #[arg(long)]
    minimum_deployment_target: Option<String>,
    #[arg(long, value_parser=["iphone","ipad"])]
    target_device: Vec<String>,
    #[arg(long)]
    warnings: bool,
    #[arg(long)]
    errors: bool,
    #[arg(long)]
    notices: bool,
    #[arg(long, value_parser=["human-readable-text"])]
    output_format: Option<String>,
    #[arg(long, value_parser=["iphoneos","iphonesimulator"])]
    platform: Option<String>,
    #[arg(required = true)]
    input: Vec<PathBuf>,
}

#[derive(clap::Args)]
#[group(required = true, multiple = false)]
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
    /// Resolve storyboard references and publish the packages in a resource directory.
    #[arg(long)]
    link: Option<PathBuf>,
}

fn run(args: &Options) -> Result<()> {
    if let Some(dir) = &args.action.link {
        storyboard::check_target(args.minimum_deployment_target.as_deref())
            .map_err(anyhow::Error::msg)?;
        return link::link(&args.input, dir, args.notices);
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
        dir.join(input.file_name().context("Nome input mancante")?)
            .with_extension(ext)
    } else {
        args.action
            .compile
            .as_ref()
            .or(args.action.generate_strings_file.as_ref())
            .context("Destinazione mancante")?
            .clone()
    };
    compile(args, input, &out).with_context(|| input.display().to_string())?;
    if args.notices {
        eprintln!("{}: note: {}", input.display(), out.display());
    }
    Ok(())
}

fn compile(args: &Options, input: &Path, out: &Path) -> Result<()> {
    match fs::symlink_metadata(out) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => (),
        Err(err) => return Err(err.into()),
        Ok(_) => bail!("Destinazione già esistente: {}", out.display()),
    }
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
                Some("iOS.CocoaTouch" | "iOS.CocoaTouch.iPad")
            ),
        "Serve un documento Interface Builder iOS"
    );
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
    let strings = args
        .action
        .generate_strings_file
        .as_ref()
        .map(|_| RefCell::new(BTreeMap::new()));
    let options = storyboard::Options {
        module: args.module.as_deref(),
        minimum_os: args.minimum_deployment_target.as_deref(),
        is_base: strings.is_some() || storyboard::is_base(input, out),
        strings: strings.as_ref(),
    };
    let name = input
        .file_stem()
        .and_then(|s| s.to_str())
        .context("Nome non UTF-8")?;
    let compiled = storyboard::compile_for(&document, name, options).map_err(anyhow::Error::msg)?;
    let unused = storyboard::unused_settings(&document);
    ensure!(unused.is_empty(), "{}", unused.join("\n"));
    if args.warnings {
        for warning in storyboard::target_warning(options.minimum_os)
            .into_iter()
            .chain(storyboard::warnings(&document, options.is_base))
        {
            if args.output_format.is_some() {
                eprintln!("{}: warning: {warning}", input.display());
            } else {
                eprintln!("warning: {warning}");
            }
        }
    }
    if let Some(strings) = strings {
        let mut file = tempfile::NamedTempFile::new_in(
            out.parent().context("Percorso di output non valido")?,
        )?;
        for (key, value) in strings.into_inner() {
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
    match input.extension().and_then(|s| s.to_str()) {
        Some("xib") => {
            let [file] = compiled.files.as_slice() else {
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
            for f in &compiled.files {
                ensure!(
                    !f.name
                        .contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
                        && names.insert(f.name.to_lowercase()),
                    "Nome file non valido o duplicato: {}",
                    f.name
                );
            }
            fs::create_dir(out)?;
            for storyboard::CompiledFile { name, bytes } in compiled.files {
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
        .spawn(move || match run(&args) {
            Err(error) if args.errors || args.output_format.is_some() => {
                eprintln!("{}: error: {error:#}", args.input[0].display());
                Ok(std::process::ExitCode::FAILURE)
            }
            result => result.map(|_| std::process::ExitCode::SUCCESS),
        })?
        .join()
        .map_err(|_| anyhow::anyhow!("Errore interno del compilatore"))?
}
