"""Generate the distributable notices from the locked native dependency trees."""

import argparse
import json
import re
import subprocess
from collections import defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
TARGETS = (
    ("x86_64-pc-windows-msvc", "dx12"),
    ("x86_64-pc-windows-msvc", "vulkan"),
    ("aarch64-apple-darwin", "metal"),
    ("x86_64-apple-darwin", "metal"),
)

# These crate archives omit the upstream license file. Review new versions explicitly.
SUPPLEMENTS = {
    "block2 0.6.2": "objc2.txt",
    "objc-sys 0.3.5": "objc2.txt",
    "objc2 0.5.3": "objc2.txt",
    "objc2 0.6.5": "objc2.txt",
    "objc2-app-kit 0.2.2": "objc2.txt",
    "objc2-encode 4.1.0": "objc2.txt",
    "objc2-foundation 0.2.2": "objc2.txt",
    "objc2-foundation 0.3.2": "objc2.txt",
    "clipboard-win 5.5.1": "boost.txt",
    "taffy 0.17.0": "taffy.txt",
}


def cargo(command, *args):
    return subprocess.check_output(
        ["cargo", command, "--locked", "--offline", *args], cwd=ROOT, encoding="utf-8"
    )


def decode(data):
    r"""Keep punctuation in both modern notices and older Windows text files.

    >>> decode(b'\x93Affiliate\x94')
    '“Affiliate”'
    >>> decode("© Unicode".encode())
    '© Unicode'
    """
    try:
        return data.decode("utf-8-sig")
    except UnicodeDecodeError:
        # rav1e publishes the AOM patent terms with Windows-1252 quotation marks.
        return data.decode("cp1252")


def read(path):
    text = decode(path.read_bytes())
    if not text.strip():
        raise ValueError(f"Empty license file: {path}")
    return "\n".join(line.rstrip() for line in text.splitlines()).rstrip()


def native_packages(metadata):
    packages = {}
    for package in metadata["packages"]:
        key = f"{package['name']} {package['version']}"
        if key in packages:
            raise ValueError(f"Ambiguous package source for {key}")
        packages[key] = package

    selected = set()
    for target, backend in TARGETS:
        tree = cargo(
            "tree", "-p", "gfx_ui", "--target", target, "--features", backend,
            "--edges", "normal,no-proc-macro", "--prefix", "none", "--format", "{p}|{f}",
        )
        for line in tree.splitlines():
            label, features = line.removesuffix(" (*)").split("|")
            name, version = label.split()[:2]
            key = f"{name} {version.removeprefix('v')}"
            if packages[key]["id"] in metadata["workspace_members"]:
                continue
            if name == "dpi" and "std" not in features.split(","):
                raise ValueError("Review dpi's bundled libm notices before disabling std")
            selected.add(key)
    return {key: packages[key] for key in sorted(selected)}


def selected_license(key, expression):
    """Choose a permitted branch only for a simple list of alternatives.

    >>> selected_license("self_cell 1.2.2", "Apache-2.0 OR GPL-2.0-only")
    'Apache-2.0'
    >>> selected_license("other 1.0", "MIT AND BSD-2-Clause OR Apache-2.0")
    Traceback (most recent call last):
    ...
    ValueError: Review other 1.0: MIT AND BSD-2-Clause OR Apache-2.0
    """
    if key == "dpi 0.1.2" and expression == "Apache-2.0 AND MIT":
        # dpi's README excludes its libm implementation when std is enabled.
        return "Apache-2.0"
    if key == "tileink 0.2.0" and expression == "(MIT OR Apache-2.0) AND BSD-3-Clause AND W3C":
        # The package also distributes the individual shader and filter notices below.
        return "MIT"
    choices = re.split(" OR |/", expression)
    if not all(re.fullmatch(r"[a-zA-Z0-9.+-]+", term) for term in choices):
        raise ValueError(f"Review {key}: {expression}")
    if "Apache-2.0" in choices and key.split()[0] not in {"tileink", "tileink-cosmic-text"}:
        return "Apache-2.0"
    license_id = "MIT" if "MIT" in choices else expression
    if license_id not in {"MIT", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "BSL-1.0", "Unicode-3.0"}:
        raise ValueError(f"Review {key}: {expression}")
    return license_id


def license_file(key, license_id, folder):
    if license_id == "Apache-2.0":
        return ROOT / "LICENSE-APACHE"
    if key in SUPPLEMENTS:
        return HERE / SUPPLEMENTS[key]
    for filename in ("LICENSE-" + license_id, "LICENSE-MOTION", "LICENSE", "LICENSE.txt", "LICENSE.md"):
        if (folder / filename).is_file():
            return folder / filename
    raise ValueError(f"No license text for {key}")


def leading_notice(path):
    """Read a complete leading license comment without copying implementation code."""
    text = read(path)
    header, end, _ = text.partition("*/")
    if not end or not header.startswith("/*") or not header[2:].strip():
        raise ValueError(f"Missing leading notice in {path}")
    return header[2:].strip()


def jpeg_notice(path):
    # IJG requires a direct acknowledgement in the documentation for executable releases.
    return (
        "This software is based in part on the work of the Independent JPEG Group.\n\n"
        + leading_notice(path)
    )


def cursor_notice(path):
    # Preserve the source attribution as well as the full license and short notice.
    match = re.search(
        r"^// This file contains a portion of the CSS Basic User Interface.*?"
        r"^// -+ END OF W3C SHORT NOTICE$",
        read(path), re.MULTILINE | re.DOTALL,
    )
    if not match:
        raise ValueError(f"Missing W3C notice in {path}")
    return re.sub(r"^// ?", "", match.group(), flags=re.MULTILINE)


def source_copyrights(directory):
    lines = {
        line.removeprefix("// ")
        for path in directory.rglob("*.rs")
        for line in read(path).splitlines()
        if line.startswith("// Copyright ")
    }
    if not lines:
        raise ValueError(f"Missing source copyrights in {directory}")
    return "\n".join(sorted(lines))


def tileink_notices(folder):
    filenames = (
        "Skia-BSD-3-Clause.txt",
        "Liquid-Glass-Studio-MIT.txt",
        "GLSL-Color-Functions-MIT.txt",
        "W3C-SVG-Turbulence.txt",
    )
    return "\n\n".join(read(folder / name) for name in filenames)


# A crate's chosen SPDX branch does not cover every port or data source inside it.
# Pin each extraction to the reviewed layout so an upgrade cannot drop it silently.
SOURCE_NOTICES = {
    "color_quant": ("1.1.0", "src/lib.rs", leading_notice),
    "cursor-icon": ("1.2.0", "src/lib.rs", cursor_notice),
    "glam": ("0.34.4", "ATTRIBUTION.md", read),
    "image": ("0.25.10", "src/codecs/jpeg/transform.rs", jpeg_notice),
    "tileink": ("0.2.0", "licenses", tileink_notices),
    "tiny-skia-path": ("0.12.0", "src", source_copyrights),
}


def notices(packages):
    groups = defaultdict(list)
    for key, package in packages.items():
        folder = Path(package["manifest_path"]).parent
        license_id = selected_license(key, package["license"] or "")
        path = license_file(key, license_id, folder)
        if (package["source"] or "").startswith("git+"):
            key += " @ " + package["source"].split("#")[-1]
        groups[license_id, read(path)].append(key)
        if rule := SOURCE_NOTICES.get(package["name"]):
            version, source, extract = rule
            if package["version"] != version:
                raise ValueError(f"Review source notices for {key} (previously {version})")
            groups[f"Additional notices from {source}", extract(folder / source)].append(key)
        for file in sorted(folder.iterdir()):
            if file.stem.upper() in {"NOTICE", "PATENTS", "COPYRIGHT"}:
                groups[file.name, read(file)].append(key)

    sections = [
        "gfx_ui third-party notices\n\n"
        "This file lists ordinary dependencies for Windows x64 (DX12 and Vulkan)\n"
        "and macOS (Apple silicon and Intel, Metal) plus source and data credits.\n"
        "Individual applications may use a subset of the packages listed here.",
        read(HERE / "chromium-styled-stroke.txt"),
        read(HERE / "flutter-hit-test.txt"),
        "Unicode data used in text shaping, including HarfRust emoji tables\n"
        "https://www.unicode.org/license.txt\n\n" + read(HERE / "unicode.txt"),
    ]
    for (label, body), names in sorted(groups.items(), key=lambda item: (item[0][0], item[1])):
        sections.append(label + "\n\n" + "\n".join(names) + "\n\n" + body)
    return ("\n\n" + "=" * 72 + "\n\n").join(sections) + "\n"


def outputs():
    metadata = json.loads(cargo("metadata", "--all-features", "--format-version", "1"))
    files = {ROOT / "THIRD_PARTY_NOTICES.txt": notices(native_packages(metadata))}
    # Cargo omits files above a package root when archiving an individual member.
    dual = "MIT OR Apache-2.0"
    license_text = "\n\n".join([
        f"SPDX-License-Identifier: {dual}\nChoose either license below.",
        read(ROOT / "LICENSE-MIT"), read(ROOT / "LICENSE-APACHE"),
    ]) + "\n"
    for package in metadata["packages"]:
        if package["id"] in metadata["workspace_members"] and package["name"] != "gfx_ui":
            if package["license"] != dual:
                raise ValueError(f"Review project license for {package['name']}")
            files[Path(package["manifest_path"]).parent / "LICENSE"] = license_text
    return files


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="fail if notices are stale")
    args = parser.parse_args()
    for path, expected in outputs().items():
        if path.exists() and path.read_text(encoding="utf-8") == expected:
            continue
        if args.check:
            raise SystemExit(f"Stale or missing {path.name}. Run python third_party_licenses/generate.py")
        path.write_text(expected, encoding="utf-8", newline="\n")
