"""Collect the notices belonging to this locked build, on the maintainer's Mac."""
import json
from pathlib import Path
import shutil
import subprocess
import sys


def output(*args):
    return subprocess.check_output(args, text=True).strip()


dest = Path(sys.argv[1])
dest.mkdir()
shutil.copyfile("LICENSE", dest / "Tideframe.txt")
packages = json.loads(output("./scripts/cargo", "metadata", "--format-version=1", "--locked", "--offline"))
with (dest / "Rust packages.txt").open("w", encoding="utf-8") as notices:
    for package in packages["packages"]:
        if package["id"] in packages["workspace_members"]:
            continue
        manifest = Path(package["manifest_path"])
        if package["license"] not in {"MIT", "MIT OR Apache-2.0", "Unlicense OR MIT",
                                      "(MIT OR Apache-2.0) AND Unicode-3.0"}:
            raise SystemExit(f"Review the licence for {package['name']} before shipping.")
        print(package["name"], package["version"], file=notices)
        print(manifest.with_name("LICENSE-MIT").read_text(), file=notices)
        if "Unicode-3.0" in package["license"]:
            print(manifest.with_name("LICENSE-UNICODE").read_text(), file=notices)

rustc = output("rustup", "which", "--toolchain", "stable", "rustc") if shutil.which("rustup") else "rustc"
docs = Path(output(rustc, "--print", "sysroot")) / "share/doc/rust"
shutil.copyfile(docs / "COPYRIGHT-library.html", dest / "Rust standard library.html")
