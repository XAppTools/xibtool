"""Compare UIKit loading of Apple and xapp resources on a temporary simulator."""
import argparse
import json
from pathlib import Path
import platform
import plistlib
import shutil
import struct
import zlib
import subprocess
from compare_apple import prepare
import tempfile


def sim(*args, **kwargs):
    return subprocess.check_output(["xcrun", "simctl", *args], text=True, **kwargs).strip()


def runtime_for(target):
    runtimes = json.loads(sim("list", "runtimes", "--json"))["runtimes"]
    sdk = subprocess.check_output(["xcrun", "--sdk", "iphonesimulator", "--show-sdk-version"],text=True).strip()
    for runtime in sorted(runtimes, key=lambda r: r["version"] != sdk):
        if runtime["isAvailable"] and runtime["name"].startswith("iOS " + target.split(".")[0] + "."):
            for device in runtime.get("supportedDeviceTypes", []):
                if device["productFamily"] == "iPhone":
                    return device["identifier"], runtime["identifier"]
    raise RuntimeError(f"Install a matching iPhone simulator for {target}")


def build(folder, target, name, compiler, resources=None):
    bundle = "org.example.ibprobe." + name
    app = folder / (name + ".app")
    app.mkdir()
    info = dict(CFBundleExecutable="Probe", CFBundleIdentifier=bundle, CFBundleName=name,
                CFBundlePackageType="APPL", CFBundleVersion="1", CFBundleShortVersionString="1.0",
                MinimumOSVersion=target, UIDeviceFamily=[1], UIApplicationSceneManifest={"UIApplicationSupportsMultipleScenes": False, "UISceneConfigurations": {
                    "UIWindowSceneSessionRoleApplication": [
                        {"UISceneConfigurationName": "Probe", "UISceneDelegateClassName": "ProbeScene"}
                    ]
                }},
                UILaunchScreen={})
    (app / "Info.plist").write_bytes(plistlib.dumps(info))
    # Adaptive.xib references a named image. Supply a small RGB PNG.
    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))

    header = struct.pack(">IIBBBBB", 1, 1, 8, 2, 0, 0, 0)
    (app / "Day.png").write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
                                  + chunk(b"IDAT", zlib.compress(bytes([0, 32, 96, 192])))
                                  + chunk(b"IEND", b""))
    sources = Path(__file__).parent
    subprocess.run(["xcrun", "--sdk", "iphonesimulator", "clang", "-target",
                    f"{platform.machine()}-apple-ios{target}-simulator", "-fobjc-arc",
                    "-framework", "UIKit", "-framework", "Foundation", sources / "UIKitProbe.m",
                    "-o", app / "Probe"], check=True)
    for source in ("Panel.xib", "Adaptive.xib", "Launch.storyboard"):
        suffix = ".nib" if source.endswith(".xib") else ".storyboardc"
        if resources:
            resource = resources / Path(source).with_suffix(suffix)
            if resource.is_dir():
                shutil.copytree(resource, app / resource.name)
            else:
                shutil.copyfile(resource, app / resource.name)
            continue
        subprocess.run([*compiler, "--minimum-deployment-target", target, "--target-device", "iphone",
                        "--module", "Demo", "--compile", app / Path(source).with_suffix(suffix),
                        folder / "sources" / source], check=True)
    subprocess.run(["codesign", "--force", "--sign", "-", app], check=True)
    return app, bundle


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target", choices=["26.0", "27.0"])
    parser.add_argument("compiler", type=Path, nargs="?")
    parser.add_argument("--resources", type=Path)
    args = parser.parse_args()
    if bool(args.compiler) == bool(args.resources):
        parser.error("Choose a compiler or a compiled resource directory")
    runtime = runtime_for(args.target)
    print(runtime)
    with tempfile.TemporaryDirectory() as work:
        prepare(Path(work) / "sources")
        apps = [build(Path(work), args.target, "apple", ["xcrun", "ibtool"])]
        if args.compiler:
            apps.append(build(Path(work), args.target, "local", [args.compiler.resolve(strict=True)]))
        else:
            apps.append(build(Path(work), args.target, "captured", [], args.resources))
        device = sim("create", "xibtool-check", *runtime)
        try:
            sim("bootstatus", device, "-b", timeout=300)
            results = []
            for app, bundle in apps:
                sim("install", device, app)
                log = sim("launch", "--console", device, bundle, timeout=90)
                print(bundle, log)
                container = Path(sim("get_app_container", device, bundle, "data"))
                report = container / "Documents/probe.txt"
                line = report.read_text() if report.exists() else "delegate did not start"
                print("Report", line)
                if not line.startswith("UIKIT_RESULT "):
                    for crash in (Path.home() / "Library/Logs/DiagnosticReports").glob("Probe*.ips"):
                        info = json.loads(crash.read_text().split("\n", 1)[1])
                        print(info.get("exception"), info.get("termination"), info.get("asi"))
                        print(info.get("lastExceptionBacktrace", [])[:10])
                    print(sim("spawn", device, "log", "show", "--last", "2m", "--style", "compact",
                              "--predicate", 'process == "Probe"')[-6000:])
                    raise RuntimeError(f"Missing UIKit result for {bundle}: {line}")
                results.append(line)
            if results[0] != results[1]:
                raise RuntimeError("UIKit values differ")
        finally:
            sim("delete", device)


if __name__ == "__main__":
    main()
