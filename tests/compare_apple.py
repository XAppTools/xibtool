"""Capture with Xcode on a Mac. Compare the same sources offline on any host."""
import argparse
import hashlib
import json
from pathlib import Path
import plistlib
import subprocess
import tempfile
import xml.etree.ElementTree as ET


def inventory(root):
    return {p.relative_to(root).as_posix(): p for p in root.rglob("*") if p.is_file()}


def prepare(folder):
    """Make versioned copies of the minimal local fixtures for both compilers."""
    folder.mkdir()
    for source in sorted((Path(__file__).parent / "fixtures").iterdir()):
        if source.suffix not in (".xib", ".storyboard"):
            continue
        xml = source.read_text(encoding="utf-8")
        # This comparison invokes ibtool for iPhone. AppKit has a separate capture.
        if ET.fromstring(xml).get("type") in {
            "com.apple.InterfaceBuilder3.Cocoa.XIB",
            "com.apple.InterfaceBuilder3.Cocoa.Storyboard.XIB",
        }:
            continue
        header, body = xml.split(">", 1)
        for key, value in (("version", "3.0"), ("toolsVersion", "22505"),
                           ("propertyAccessControl", "none"), ("colorMatched", "YES")):
            if f' {key}="' not in header:
                header += f' {key}="{value}"'
        if source.suffix == ".storyboard":
            if "<dependencies>" not in body:
                body = ('<dependencies><deployment identifier="iOS"/>'
                        '<plugIn identifier="com.apple.InterfaceBuilder.IBCocoaTouchPlugin" '
                        'version="22504"/></dependencies>' + body)
            if 'placeholderIdentifier="IBFirstResponder"' not in body:
                parts = body.split("</objects>")
                body = "".join(part + f'<placeholder placeholderIdentifier="IBFirstResponder" '
                               f'id="responder-{i}" sceneMemberID="firstResponder"/></objects>'
                               for i, part in enumerate(parts[:-1])) + parts[-1]
        elif 'placeholderIdentifier="IBFirstResponder"' not in body:
            body = body.replace("</objects>", '<placeholder placeholderIdentifier="IBFirstResponder" '
                                'id="-2" customClass="UIResponder"/></objects>')
        (folder / source.name).write_bytes((header + ">" + body).encode("utf-8"))


def compile_all(command, sources, output, target):
    failures = 0
    for source in sorted(sources.iterdir()):
        name = source.name
        suffix = ".nib" if source.suffix == ".xib" else ".storyboardc"
        dest = output / source.with_suffix(suffix).name
        result = subprocess.run([*command, "--errors", "--warnings", "--module", "Demo", "--target-device", "iphone",
                                 "--minimum-deployment-target", target, "--compile", dest, source])
        if result.returncode or not dest.exists():
            print(f"{target} {name} compilation failed ({result.returncode})")
            failures += 1
    return failures


def compare(reference, actual):
    expected = inventory(reference)
    found = inventory(actual)
    exact = missing = unexpected = equivalent = 0
    for name in sorted(expected.keys() | found.keys()):
        if name not in expected:
            unexpected += 1
            status = "unexpected"
        elif name not in found:
            missing += 1
            status = "missing"
        else:
            left, right = expected[name].read_bytes(), found[name].read_bytes()
            if left == right:
                exact += 1
                continue
            status = "different bytes"
            if name.endswith(".plist"):
                equal = plistlib.loads(left) == plistlib.loads(right)
                equivalent += int(equal)
                status += ", equal plist values" if equal else ", different plist values"
        print(name, status)
    different = len(expected) - exact - missing
    print(f"{len(expected)} reference files, {exact} identical, {different} different "
          f"({equivalent} equivalent plists), {missing} missing, {unexpected} unexpected")
    return different + missing + unexpected


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference", type=Path)
    action = parser.add_mutually_exclusive_group(required=True)
    action.add_argument("--capture", choices=["26.0", "27.0"])
    action.add_argument("--compiler", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        fixtures = Path(work) / "sources"
        prepare(fixtures)
        return check(args, parser, fixtures)


def check(args, parser, fixtures):
    sources = {p.name: hashlib.sha256(p.read_bytes().replace(b"\r\n", b"\n")).hexdigest()
               for p in sorted(fixtures.iterdir()) if p.suffix in {".xib", ".storyboard"}}
    if not sources:
        parser.error("No fixtures")
    manifest = args.reference / "manifest.json"
    files = args.reference / "compiled"
    if args.capture:
        version = subprocess.check_output(["xcodebuild", "-version"], text=True).strip()
        if version.split()[1].split(".")[0] != args.capture.split(".")[0]:
            parser.error("Select the matching Xcode with DEVELOPER_DIR")
        args.reference.mkdir(parents=True, exist_ok=False)
        files.mkdir()
        if compile_all(["xcrun", "ibtool"], fixtures, files, args.capture):
            return 1
        manifest.write_text(json.dumps(dict(target=args.capture, xcode=version, sources=sources),
                                       indent=2), encoding="utf-8")
        return 0
    data = json.loads(manifest.read_text(encoding="utf-8"))
    if data["sources"] != sources or data["target"] not in ("26.0", "27.0") or not inventory(files):
        parser.error("Incomplete or stale reference set")
    print(data["xcode"])
    with tempfile.TemporaryDirectory() as tmp:
        failures = compile_all([args.compiler.resolve(strict=True)], fixtures, Path(tmp), data["target"])
        differences = compare(files, Path(tmp))
        return int(bool(failures or differences))


if __name__ == "__main__":
    raise SystemExit(main())
