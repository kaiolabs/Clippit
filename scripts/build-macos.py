#!/usr/bin/env python3
"""Compila Clippit.app para desenvolvimento local, com assinatura ad hoc e hardened runtime."""

import argparse
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--configuration", choices=("debug", "release"), default="debug")
    parser.add_argument("--output", type=Path, default=Path("dist/Clippit.app"))
    parser.add_argument("--replace", action="store_true", help="Substitui somente pacote Clippit gerado anteriormente.")
    args = parser.parse_args()
    if sys.platform != "darwin":
        parser.error("Este pacote exige macOS.")
    root = Path(__file__).resolve().parents[1]
    output = args.output.expanduser().absolute()
    if output.suffix != ".app" or output.is_symlink():
        parser.error("Escolha um caminho .app que não seja link simbólico.")
    if output.exists():
        if not args.replace:
            parser.error("Pacote já existe. Use --replace para reconstruir ou escolha outro --output.")
        try:
            with (output / "Contents/Info.plist").open("rb") as file:
                previous = plistlib.load(file)
            if previous.get("CFBundleIdentifier") != "com.clippit.macos":
                parser.error("Pacote existente não pertence ao Clippit; não foi alterado.")
        except (OSError, plistlib.InvalidFileException):
            parser.error("Não consegui validar pacote existente; não foi alterado.")
    env = dict(os.environ)
    cargo_bin = Path.home() / ".cargo/bin"
    if (cargo_bin / "rustup").exists():
        env["PATH"] = str(cargo_bin) + os.pathsep + env.get("PATH", "")

    def run(arguments, **kwargs):
        return subprocess.run(arguments, cwd=root, env=env, check=True, **kwargs)

    cargo = ["cargo", "build", "--locked", "-p", "clippit-daemon"]
    if args.configuration == "release":
        cargo.append("--release")
    run(cargo)
    swift = ["swift", "build", "--package-path", str(root / "apps/macos"),
             "--configuration", args.configuration]
    run(swift + ["--product", "Clippit", "-Xswiftc", "-warnings-as-errors"])
    swift_bin = Path(run(swift + ["--show-bin-path"], capture_output=True, text=True).stdout.strip())
    metadata = json.loads(run(
        ["cargo", "metadata", "--no-deps", "--format-version", "1"], capture_output=True, text=True,
    ).stdout)
    daemon = Path(metadata["target_directory"]) / args.configuration / "clippit-daemon"
    version = re.search(r'^version\s*=\s*"([^"]+)"', (root / "Cargo.toml").read_text(), re.MULTILINE)
    if version is None:
        raise RuntimeError("Versão não encontrada no workspace.")
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="clippit-package-", dir=output.parent) as staging:
        bundle = Path(staging) / "Clippit.app"
        contents = bundle / "Contents"
        binaries = contents / "MacOS"
        resources = contents / "Resources"
        binaries.mkdir(parents=True)
        resources.mkdir()
        shutil.copy2(swift_bin / "Clippit", binaries / "Clippit")
        shutil.copy2(daemon, binaries / "clippit-daemon")
        shutil.copy2(root / "apps/macos/README.md", resources / "README.md")
        ai = resources / "ai"
        ai.mkdir()
        shutil.copy2(root / "scripts/clippit-macos-ai.py", ai / "clippit-macos-ai.py")
        shutil.copytree(root / "scripts/clippit_ia", ai / "clippit_ia",
                        ignore=shutil.ignore_patterns("__pycache__", "*.pyc"))
        info = {
            "CFBundleIdentifier": "com.clippit.macos",
            "CFBundleName": "Clippit",
            "CFBundleDisplayName": "Clippit",
            "CFBundleExecutable": "Clippit",
            "CFBundlePackageType": "APPL",
            "CFBundleShortVersionString": version.group(1),
            "CFBundleVersion": version.group(1),
            "LSMinimumSystemVersion": "14.0",
            "LSUIElement": True,
            "NSHighResolutionCapable": True,
            "NSPrincipalClass": "NSApplication",
        }
        with (contents / "Info.plist").open("wb") as file:
            plistlib.dump(info, file)
        for target in (binaries / "clippit-daemon", bundle):
            run(["codesign", "--force", "--sign", "-", "--options", "runtime", str(target)])
        run(["codesign", "--verify", "--deep", "--strict", str(bundle)])
        with (contents / "Info.plist").open("rb") as file:
            assert plistlib.load(file)["CFBundleExecutable"] == "Clippit"
        assert os.access(binaries / "Clippit", os.X_OK)
        assert os.access(binaries / "clippit-daemon", os.X_OK)
        assert (ai / "clippit-macos-ai.py").is_file()
        assert (ai / "clippit_ia/catalogo.json").is_file()
        backup = Path(staging) / "previous.app"
        if output.exists():
            output.rename(backup)
        try:
            bundle.rename(output)
        except BaseException:
            if backup.exists():
                backup.rename(output)
            raise
    print(f"Pacote criado: {output}")
    print("Assinatura ad hoc: uso local, sem Developer ID ou notarização. Nenhum app foi aberto.")


if __name__ == "__main__":
    main()
