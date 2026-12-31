"""Compile and compare the pinned Paron StoryboardSample documents."""
import argparse
from pathlib import Path
import shutil
import subprocess
import tempfile
from compare_apple import compare


def compile_all(command, sources, output, target):
    failures = 0
    docs = sorted(p for p in sources.iterdir() if p.suffix in (".xib", ".storyboard"))
    if not docs:
        raise ValueError("No source documents")
    for doc in docs:
        suffix = ".nib" if doc.suffix == ".xib" else ".storyboardc"
        options = ["--target-device", "iphone", "--target-device", "ipad",
                   "--minimum-deployment-target", target, "--errors"]
        if doc.stem in ("Scenes", "Segues", "TextInputs"):
            options.extend(["--module", "SceneApp"])
        dest = output / doc.with_suffix(suffix).name
        result = subprocess.run([*command, *options, "--compile", dest, doc])
        if result.returncode or not dest.exists():
            print(f"{doc.name}: failed ({result.returncode})")
            failures += 1
    print(f"{len(docs)} documents, {failures} failures")
    return failures


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("corpus", type=Path)
    action = parser.add_mutually_exclusive_group(required=True)
    action.add_argument("--capture", type=Path)
    action.add_argument("--compiler", type=Path)
    parser.add_argument("--target", choices=["26.0", "27.0"])
    args = parser.parse_args()
    sources = args.corpus / "sources"
    reference = args.corpus / "compiled"
    if args.capture:
        if not args.target:
            parser.error("Specify --target")
        sources.mkdir(parents=True)
        reference.mkdir()
        (args.corpus / "target.txt").write_text(args.target)
        for doc in args.capture.iterdir():
            if doc.suffix in (".storyboard", ".xib") and doc.is_file():
                shutil.copyfile(doc, sources / doc.name)
        return compile_all(["xcrun", "ibtool"], sources, reference, args.target)
    with tempfile.TemporaryDirectory() as work:
        target = (args.corpus / "target.txt").read_text().strip()
        if target not in ("26.0","27.0"):
            parser.error("Unexpected target")
        errors = compile_all([args.compiler.resolve(strict=True)], sources, Path(work), target)
        differences = compare(reference, Path(work))
        return int(bool(errors or differences))


if __name__ == "__main__":
    raise SystemExit(main())
