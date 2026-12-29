#!/usr/bin/env python3
"""Write the third-party list (THIRD_PARTY.md) and license texts (THIRD_PARTY_LICENSES.txt).

    python3 -I scripts/third_party.py [--npm-dir DIR] [--composer-dir DIR] [--check]

Offline, standard library only. Everything is read from what is already installed: the cargo
registry (through `cargo metadata --offline --locked`), the Go module cache, the installed npm and
Composer packages, the Rust and Go toolchains, and web/. Nothing is typed in by hand, so a new
dependency shows up on the next run. The output carries no timestamp and no local path.

A package that ships no license file is listed with the place to get the text from. To add such a
text, save it under scripts/license-texts/<name>-<version>/ and run again.

Exit status: 0 ok, 1 --check found a difference (or an input is missing), 2 a component needs
review (copyleft, no license, or a license or text the script does not recognise).
"""
import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
from pathlib import Path

LIST_NAME = "THIRD_PARTY.md"
TEXTS_NAME = "THIRD_PARTY_LICENSES.txt"
TARGET = "x86_64-unknown-linux-gnu"
CARGO_MANIFESTS = ("Cargo.toml", "readers/rust/Cargo.toml")

# SPDX ids that may be distributed with only attribution. Anything else is put up for review.
PERMISSIVE = {
    "MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "Unlicense", "0BSD",
    "BSL-1.0", "CC0-1.0", "Unicode-3.0", "Unicode-DFS-2016", "OFL-1.1",
}
# Of those, the ones every release reader will expect; the rest get their own short section.
USUAL = {"MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "Unlicense", "0BSD"}

LICENSE_NAME = re.compile(r"(?i)^(licen[sc]e|copying|copyright|notice|unlicense|patents|third.?party)")
CODE_SUFFIXES = {
    ".rs", ".c", ".h", ".cc", ".cpp", ".js", ".mjs", ".cjs", ".ts", ".py", ".go", ".php",
    ".json", ".scm", ".toml", ".yml", ".yaml", ".html",
}
SKIP_DIRS = {"node_modules", "target", ".git"}  # not compiled into or shipped with our builds

# Phrases that identify a license text (matched on lower-cased, whitespace-collapsed text).
TEXT_MARKS = (
    ("MIT", "permission is hereby granted, free of charge"),
    ("Apache-2.0", "apache license version 2.0"),
    ("Apache-2.0", "apache license, version 2.0"),
    ("BSD", "redistribution and use in source and binary forms"),
    ("ISC", "permission to use, copy, modify, and/or distribute this software"),
    ("Zlib", "this software is provided 'as-is', without any express or implied warranty"),
    ("Unlicense", "this is free and unencumbered software released into the public domain"),
    ("CC0-1.0", "cc0 1.0 universal"),
    ("Unicode", "unicode license v3"),
    ("Unicode", "unicode, inc. license agreement"),
    ("OFL-1.1", "sil open font license"),
    ("CC-BY-4.0", "creative commons attribution 4.0"),
    ("patent grant", "additional ip rights grant"),
    ("pointer", "dual-licensed under"),
    ("pointer", "licensed under the terms of both"),
    ("pointer", "licensed under either of"),
    ("pointer", "licensed under the mit license"),
    ("pointer", "mit-licensed projects"),
    ("pointer", "see license for the mit license text"),
)
# Headings of licenses that cannot go into a permissively licensed release without a decision.
# Matched as whole lines so that a passing mention inside a notice file does not count.
COPYLEFT_HEADING = re.compile(
    r"(?im)^\W*(GNU (AFFERO |LESSER |LIBRARY )?GENERAL PUBLIC LICENSE|MOZILLA PUBLIC LICENSE(,? VERSION [0-9.]+)?|"
    r"SERVER SIDE PUBLIC LICENSE)\W*$|SPDX-License-Identifier:\s*[^\n]*\b(A|L)?GPL-|"
    r"Creative Commons [^\n]*(ShareAlike|NonCommercial)"
)


# What looking at the upstream repositories showed (2026-12-14), for packages that ship no text.
# Keyed by name-version, so a note drops out when the version changes.
NO_TEXT_UPSTREAM = "no license file upstream either"
UPSTREAM_NOTES = {
    "tree-sitter-diff-0.1.0": "moved to https://github.com/the-mikedavis/tree-sitter-diff (LICENSE at the same commit)",
    "tree-sitter-gleam-1.0.0": "moved to https://github.com/gleam-lang/tree-sitter-gleam (LICENSE at the same commit)",
    "tree-sitter-crystal-0.1.0": NO_TEXT_UPSTREAM,
    "tree-sitter-groovy-0.1.2": NO_TEXT_UPSTREAM,
    "tree-sitter-jinja2-0.0.16": NO_TEXT_UPSTREAM,
    "tree-sitter-nim-0.1.0": NO_TEXT_UPSTREAM,
}


class Component:
    def __init__(self, group, name, version, license_expr, files, source="", authors=""):
        self.group, self.name, self.version = group, name, version
        self.license = license_expr  # SPDX expression as declared, or recognised from the text
        self.files = files  # [(relative path, bytes)]
        self.source = source  # where to get the text when the package has none
        self.authors = authors

    @property
    def label(self):
        return f"{self.name} {self.version}".strip()


def fail(message):
    print(f"third_party: {message}", file=sys.stderr)
    sys.exit(1)


def run(cmd, cwd=None, env=None):
    try:
        done = subprocess.run(cmd, cwd=cwd, env=env, capture_output=True, text=True, check=True)
    except FileNotFoundError:
        fail(f"{cmd[0]} is not installed")
    except subprocess.CalledProcessError as err:
        fail(f"{' '.join(cmd[:3])} failed:\n{err.stderr.strip()}")
    return done.stdout


def clean(data):
    """Same wording, stable bytes: drop a BOM, use LF, end with one newline."""
    data = data.removeprefix(b"\xef\xbb\xbf").replace(b"\r\n", b"\n").replace(b"\r", b"\n")
    return data.rstrip() + b"\n"


def license_files(package_dir, extra=()):
    """License, notice and patent files anywhere in a package, as (relative path, bytes)."""
    found = {}
    for root, dirs, files in os.walk(package_dir):
        dirs[:] = sorted(d for d in dirs if d not in SKIP_DIRS)
        for name in files:
            if LICENSE_NAME.match(name) and Path(name).suffix.lower() not in CODE_SUFFIXES:
                path = Path(root, name)
                found[path.relative_to(package_dir).as_posix()] = path
    for rel in extra:
        path = Path(package_dir, rel)
        if path.is_file():
            found[Path(os.path.normpath(rel)).as_posix()] = path
    return [(rel, clean(found[rel].read_bytes())) for rel in sorted(found)]


def recognise(data):
    text = " ".join(data.decode("utf-8", "replace").lower().split())
    found = {name for name, mark in TEXT_MARKS if mark in text}
    if "OFL-1.1" in found:
        found.discard("MIT")  # the OFL opens its grant with the same words
    if len(text) < 80 and text and all(t.upper() in ("OR", "AND") or t.upper() in map(str.upper, PERMISSIVE)
                                       for t in text.split()):
        found.add("pointer")  # a file that only names the licenses
    return found


# ---------------------------------------------------------------- Rust

def cargo_components(root):
    """(linked into our programs, used only while building) from every workspace."""
    linked, built = {}, {}
    for manifest in CARGO_MANIFESTS:
        meta = json.loads(run([
            "cargo", "metadata", "--offline", "--locked", "--format-version", "1",
            "--filter-platform", TARGET, "--manifest-path", str(root / manifest),
        ]))
        packages = {p["id"]: p for p in meta["packages"]}
        deps = {n["id"]: n["deps"] for n in meta["resolve"]["nodes"]}
        members = set(meta["workspace_members"])

        def proc_macro(pid):
            return any("proc-macro" in t["kind"] for t in packages[pid]["targets"])

        def reach(follow):
            seen, todo = set(), list(members)
            while todo:
                for dep in deps[todo.pop()]:
                    pid = dep["pkg"]
                    if pid not in seen and follow(pid, {k["kind"] for k in dep["dep_kinds"]}):
                        seen.add(pid)
                        todo.append(pid)
            return seen - members

        # kind None = normal dependency. Proc macros run inside the compiler and are not linked.
        in_binary = reach(lambda pid, kinds: None in kinds and not proc_macro(pid))
        any_use = reach(lambda pid, kinds: bool(kinds - {"dev"}))
        for pid in any_use:
            package = packages[pid]
            key = (package["name"], package["version"])
            (linked if pid in in_binary else built)[key] = package
    built = {k: v for k, v in built.items() if k not in linked}
    return linked, built


def cargo_component(group, package):
    package_dir = Path(package["manifest_path"]).parent
    declared = package.get("license") or ""
    named = [package["license_file"]] if package.get("license_file") else []
    repo = (package.get("repository") or "").rstrip("/").removesuffix(".git")
    commit, sub = "", ""
    vcs = package_dir / ".cargo_vcs_info.json"
    if vcs.is_file():
        info = json.loads(vcs.read_text(encoding="utf-8"))
        commit, sub = info.get("git", {}).get("sha1", ""), info.get("path_in_vcs", "")
    if not repo:
        source = f"crates.io/crates/{package['name']}/{package['version']} (no repository given)"
    elif commit and repo.startswith("https://github.com/"):
        source = f"{repo}/tree/{commit}" + (f"/{sub}" if sub else "")
    elif commit:
        source = f"{repo} at commit {commit}" + (f", folder {sub}" if sub else "")
    else:
        source = f"{repo} at the tag for {package['version']}"
    authors = ", ".join(re.sub(r"\s*<[^>]*>", "", a) for a in package.get("authors", []))
    return Component(group, package["name"], package["version"], declared,
                     license_files(package_dir, named), source, authors)


def rust_std_components():
    """The standard library is linked into every Rust program."""
    sysroot = Path(run(["rustc", "--print", "sysroot"]).strip())
    version = dict(line.split(": ", 1) for line in run(["rustc", "-vV"]).splitlines() if ": " in line)["release"]
    docs = [sysroot / "share/licenses/rust", sysroot / "share/doc/rust"]
    license_dir = next((d for d in docs if (d / "LICENSE-MIT").is_file() and (d / "LICENSE-APACHE").is_file()), None)
    if license_dir is None:
        fail("Rust license files not found under the toolchain's share/licenses/rust or share/doc/rust")
    files = [(n, clean((license_dir / n).read_bytes()))
             for n in ("COPYRIGHT", "LICENSE-APACHE", "LICENSE-MIT") if (license_dir / n).is_file()]
    unicode_text = sysroot / "share/doc/rust/licenses/Unicode-3.0.txt"
    if unicode_text.is_file():
        files.append(("licenses/Unicode-3.0.txt", clean(unicode_text.read_bytes())))

    library = sysroot / "lib/rustlib/src/rust/library"
    if not (library / "vendor").is_dir():
        fail("the rust-src component is needed for the license files of the standard library's dependencies")
    for part in ("backtrace", "portable-simd", "stdarch"):
        files += [(f"library/{part}/{rel}", data) for rel, data in license_files(library / part)]
    out = [Component("std", "Rust standard library", version, "MIT OR Apache-2.0", files)]

    # compiler-builtins lives in the same tree but has terms of its own.
    builtins = library / "compiler-builtins"
    manifest = (builtins / "compiler-builtins/Cargo.toml").read_text(encoding="utf-8")
    out.append(Component("std", "compiler-builtins", re.search(r'(?m)^version = "([^"]+)"', manifest).group(1),
                         re.search(r'(?m)^license = "([^"]+)"', manifest).group(1), license_files(builtins),
                         "github.com/rust-lang/compiler-builtins"))

    # A vendored crate is linked if the toolchain ships a compiled library of it for our target.
    compiled = {p.name[3:].rsplit("-", 1)[0]
                for p in (sysroot / "lib/rustlib" / TARGET / "lib").glob("lib*.rlib")}
    for crate_dir in sorted((library / "vendor").iterdir()):
        manifest = (crate_dir / "Cargo.toml").read_text(encoding="utf-8")
        name = re.search(r'(?m)^name = "([^"]+)"', manifest).group(1)
        if name.replace("-", "_") not in compiled:
            continue
        crate_version = re.search(r'(?m)^version = "([^"]+)"', manifest).group(1)
        declared = re.search(r'(?m)^license = "([^"]+)"', manifest)
        out.append(Component("std", name, crate_version, declared.group(1) if declared else "",
                             license_files(crate_dir), f"crates.io/crates/{name}/{crate_version}"))
    return out


# ---------------------------------------------------------------- Go

def go_components(root):
    go_mod = (root / "readers/go/go.mod").read_text(encoding="utf-8")
    go_version = re.search(r"(?m)^go (\S+)", go_mod).group(1)
    requires = []
    for block, single in re.findall(r"(?ms)^require \((.*?)^\)|^require ([^(\n]+)$", go_mod):
        for line in (block or single).splitlines():
            parts = line.split("//")[0].split()
            if parts:
                requires.append((parts[0], parts[1]))

    env = dict(os.environ, GOTOOLCHAIN="local")  # never download a toolchain
    goroot, modcache = run(["go", "env", "GOROOT", "GOMODCACHE"], cwd=os.sep, env=env).split("\n")[:2]
    candidates = [Path(modcache, f"golang.org/toolchain@v0.0.1-go{go_version}.linux-amd64"),
                  Path(goroot), Path(goroot).parents[1] / "share/doc/golang"]
    std_dir = next((d for d in candidates if (d / "LICENSE").is_file()), None)
    if std_dir is None:
        fail("the LICENSE of the Go toolchain was not found")
    std_files = [(n, clean((std_dir / n).read_bytes())) for n in ("LICENSE", "PATENTS") if (std_dir / n).is_file()]
    out = [Component("go", "Go standard library and runtime", go_version, from_text(std_files), std_files)]

    for module, version in sorted(requires):
        escaped = re.sub(r"[A-Z]", lambda m: "!" + m.group(0).lower(), f"{module}@{version}")
        module_dir = Path(modcache, escaped)
        if not module_dir.is_dir():
            fail(f"Go module {module}@{version} is not in the module cache")
        files = license_files(module_dir)
        out.append(Component("go", module, version, from_text(files), files,
                             f"https://pkg.go.dev/{module}@{version}?tab=licenses"))
    return out


def from_text(files):
    """Go modules declare no license, so read it off the LICENSE file."""
    for rel, data in files:
        if "LICENSE" in Path(rel).name.upper():
            found = recognise(data)
            if found == {"BSD"}:
                clauses = 3 if b"Neither the name" in data else 2
                return f"BSD-{clauses}-Clause"
            return " AND ".join(sorted(found - {"pointer", "patent grant"}))
    return ""


# ---------------------------------------------------------------- npm and Composer

def npm_components(root, npm_dir):
    """Returns (components shipped on Linux x64, names of the other platforms' packages)."""
    lock = json.loads((root / "readers/ts/package-lock.json").read_text(encoding="utf-8"))
    out, others = [], []
    for key, entry in sorted(lock["packages"].items()):
        if not key or entry.get("dev"):
            continue
        name = key.rpartition("node_modules/")[2]
        if "linux" not in entry.get("os", ["linux"]) or "x64" not in entry.get("cpu", ["x64"]):
            others.append(name)
            continue
        package_dir = npm_dir / key
        if not (package_dir / "package.json").is_file():
            fail(f"npm package {name} is not installed under --npm-dir (run `npm ci` there)")
        installed = json.loads((package_dir / "package.json").read_text(encoding="utf-8"))
        if installed["version"] != entry["version"]:
            fail(f"npm package {name}: installed {installed['version']}, lock file says {entry['version']}")
        real = installed["name"]  # aliases such as ts6 -> typescript
        label = name if real == name else f"{name} (= {real})"
        out.append(Component("npm", label, entry["version"], entry.get("license", ""),
                             license_files(package_dir), entry.get("resolved", "")))
    return out, others


def composer_components(root, composer_dir):
    lock = json.loads((root / "readers/php/composer.lock").read_text(encoding="utf-8"))
    vendor = composer_dir / "vendor"
    installed_file = vendor / "composer/installed.json"
    if not installed_file.is_file():
        fail("Composer packages are not installed under --composer-dir (run `composer install --no-dev` there)")
    installed = {p["name"]: p["version"] for p in json.loads(installed_file.read_text(encoding="utf-8"))["packages"]}
    out = []
    for package in sorted(lock["packages"], key=lambda p: p["name"]):
        name, version = package["name"], package["version"]
        if installed.get(name) != version:
            fail(f"Composer package {name}: installed {installed.get(name)}, lock file says {version}")
        source = package.get("source", {})
        out.append(Component("composer", name, version, " OR ".join(package.get("license", [])),
                             license_files(vendor / name),
                             f"{source.get('url', '')} at commit {source.get('reference', '')}"))
    loader = vendor / "composer/LICENSE"
    if not loader.is_file():
        fail("vendor/composer/LICENSE (Composer autoloader) is missing")
    files = [("vendor/composer/LICENSE", clean(loader.read_bytes()))]
    out.append(Component("composer", "Composer autoloader (generated files in vendor/composer)", "", "MIT", files))
    return out


# ---------------------------------------------------------------- web/

def web_components(root, problems):
    """Fonts need a <Family>-LICENSE.txt beside them; any other unfamiliar file is put up for review."""
    web = root / "web"
    ours = {"app.js", "index.html", "style.css"}
    out, used = [], set()
    for path in sorted(p for p in web.rglob("*") if p.is_file()):
        rel = path.relative_to(web).as_posix()
        if path.suffix.lower() in (".woff", ".woff2", ".ttf", ".otf"):
            notices = [p for p in path.parent.glob("*-LICENSE.txt")
                       if path.name.startswith(p.name.removesuffix("-LICENSE.txt"))]
            if not notices:
                problems.append((f"web/{rel}", "", "font without a license file"))
                continue
            notice = max(notices, key=lambda p: len(p.name))
            used.add(notice)
            files = [(notice.relative_to(web).as_posix(), clean(notice.read_bytes()))]
            family = notice.name.removesuffix("-LICENSE.txt")
            digest = hashlib.sha256(path.read_bytes()).hexdigest()
            out.append(Component("web", f"{family} font ({rel})", f"sha256 {digest[:16]}",
                                 from_text(files), files))
        elif rel in ours:
            text = path.read_text(encoding="utf-8")
            if re.search(r"""(<script[^>]+src=|<link[^>]+href=|@import\s+(url\()?|url\()\s*["']?(https?:)?//""", text):
                problems.append((f"web/{rel}", "", "loads something from another host"))
    for path in sorted(p for p in web.rglob("*") if p.is_file()):
        rel = path.relative_to(web).as_posix()
        font = path.suffix.lower() in (".woff", ".woff2", ".ttf", ".otf")
        if rel not in ours and not font and path not in used:
            problems.append((f"web/{rel}", "", "file in web/ that is neither ours nor a licensed font"))
    return out


# ---------------------------------------------------------------- judging

def tokens(expr):
    expr = expr.replace("/", " OR ")
    return re.findall(r"\(|\)|[^\s()]+", expr)


def evaluate(expr, allowed=PERMISSIVE):
    """True if the SPDX expression can be satisfied with the allowed licenses only."""
    todo = tokens(expr)

    def either():
        ok = both()
        while todo and todo[0].upper() == "OR":
            todo.pop(0)
            right = both()
            ok = ok or right
        return ok

    def both():
        ok = atom()
        while todo and todo[0].upper() == "AND":
            todo.pop(0)
            right = atom()
            ok = ok and right
        return ok

    def atom():
        if not todo:
            return False
        token = todo.pop(0)
        if token == "(":
            ok = either()
            if todo:
                todo.pop(0)
            return ok
        ok = token in allowed
        if todo and todo[0].upper() == "WITH":
            todo.pop(0)
            ok = todo.pop(0) == "LLVM-exception" and ok
        return ok

    ok = either()
    return ok and not todo


def judge(component):
    """Reasons this component needs a person to look at it."""
    reasons = []
    if not component.files and UPSTREAM_NOTES.get(f"{component.name}-{component.version}") == NO_TEXT_UPSTREAM:
        reasons.append("declared in package metadata only; no license text in the package or its repository")
    if not component.license:
        reasons.append("no license declared or recognised")
    elif not evaluate(component.license):
        copyleft = re.search(r"\b(A|L)?GPL|SSPL|MPL|EPL|CC-BY-(SA|NC)", component.license)
        reasons.append("copyleft license" if copyleft else "unknown license id")
    for rel, data in component.files:
        if COPYLEFT_HEADING.search(data.decode("utf-8", "replace")):
            reasons.append(f"copyleft text in {rel}")
        elif not recognise(data):
            reasons.append(f"unrecognised text in {rel}")
    return reasons


def beyond_usual(component):
    notes = []
    if component.license and not evaluate(component.license, USUAL):
        notes.append(f"declared {component.license}")
    for rel, data in component.files:
        found = recognise(data)
        if "CC-BY-4.0" in found:
            notes.append(f"{rel} includes material under Creative Commons Attribution 4.0")
        if "Unicode" in found and "Unicode" not in component.license:
            notes.append(f"{rel} includes material under a Unicode license")
    return notes


# ---------------------------------------------------------------- output

def cell(text):
    return str(text).replace("|", "\\|").replace("\n", " ")


def table(header, rows):
    if not rows:
        return ["None."]
    lines = ["| " + " | ".join(header) + " |", "|" + "---|" * len(header)]
    return lines + ["| " + " | ".join(cell(v) for v in row) + " |" for row in rows]


def render_list(groups, build_only, review, other_platforms, python_pins):
    everything = [c for _, _, members in groups for c in members]  # what we distribute
    missing = [c for c in everything if not c.files]
    lines = [
        "# Third-party software",
        "",
        "Generated by `python3 -I scripts/third_party.py`. Do not edit by hand.",
        f"Full license and notice texts: [{TEXTS_NAME}]({TEXTS_NAME}).",
        "",
        "## Needs review",
        "",
        "Copyleft, missing or unrecognised licenses.",
        "",
        *table(("component", "license", "why"), review),
        "",
        "## Terms beyond MIT, Apache-2.0, BSD, ISC, Zlib and Unlicense",
        "",
        *table(("component", "note"), [(c.label, n) for c in everything for n in beyond_usual(c)]),
        "",
        f"## No license file in the package ({len(missing)})",
        "",
        "These declare a license but ship no text. Get the text from the place shown and save it under",
        "`scripts/license-texts/<name>-<version>/` before releasing binaries. The address is the one in the",
        "package's own metadata; the note says where that turned out to be wrong or empty.",
        "",
        *table(("component", "declared license", "authors", "get the text from", "note"),
               [(c.label, c.license, c.authors, c.source, UPSTREAM_NOTES.get(f"{c.name}-{c.version}", ""))
                for c in missing]),
    ]
    after = ("Used only while building (not distributed)",
             "Build scripts and procedural macros. No texts are reproduced for these.", build_only)
    for title, note, members in [*groups, after]:
        lines += ["", f"## {title} ({len(members)})", ""]
        if note:
            lines += [note, ""]
        lines += table(("component", "version", "license", "text"),
                       [(c.name, c.version, c.license, "yes" if c.files else "NO") for c in members])
    lines += [
        "", "## Not covered here", "",
        "Not part of the files built from this repository, so their licenses are not collected. If a release",
        "bundle ever carries one of them, its license has to be added.",
        "",
        "- System libraries the programs link to at run time (glibc, libgcc).",
        "- Tools the type-aware readers call when present: Node.js, PHP, a JDK, rust-analyzer.",
    ]
    lines += [f"- Python package `{pin}` (readers/py/requirements.txt), installed separately." for pin in python_pins]
    if other_platforms:
        lines.append(f"- npm packages for other platforms in the lock file ({len(other_platforms)}): "
                     + ", ".join(f"`{n}`" for n in other_platforms) + ".")
    return ("\n".join(lines) + "\n").encode("utf-8")


def render_texts(groups):
    blocks = {}  # identical texts are printed once, with every component they apply to
    for _, _, members in groups:
        for c in members:
            for rel, data in c.files:
                blocks.setdefault(data, []).append(f"{c.label} ({rel})")
    out = [b"THIRD-PARTY LICENSE AND NOTICE TEXTS\n",
           b"Generated by scripts/third_party.py. Do not edit by hand. The list is in THIRD_PARTY.md.\n"]
    for data, users in sorted(blocks.items(), key=lambda kv: (sorted(kv[1]), kv[0])):
        out.append(b"\n" + b"=" * 80 + b"\nApplies to:\n")
        out += [f"  {u}\n".encode("utf-8") for u in sorted(users)]
        out.append(b"-" * 80 + b"\n\n" + data)
    return b"".join(out)


def main():
    default_root = Path(__file__).resolve().parent.parent
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--root", type=Path, default=default_root, help="repository to read")
    parser.add_argument("--npm-dir", type=Path, help="folder with the installed node_modules (default: readers/ts)")
    parser.add_argument("--composer-dir", type=Path, help="folder with the installed vendor/ (default: readers/php)")
    parser.add_argument("--out-dir", type=Path, help="where to write (default: the repository root)")
    parser.add_argument("--check", action="store_true", help="write nothing; fail if the files are out of date")
    args = parser.parse_args()
    root = args.root.resolve()
    out_dir = args.out_dir or root

    linked, built = cargo_components(root)
    rust = [cargo_component("rust", linked[k]) for k in sorted(linked)]
    build_only = [cargo_component("build", built[k]) for k in sorted(built)]
    npm, other_platforms = npm_components(root, args.npm_dir or root / "readers/ts")
    problems = []
    groups = [
        ("Rust crates linked into the programs", "code-lanes, code-lanesd, code-lanes-hook, code-lanes-tsread and code-lanes-rsyn.", rust),
        ("Rust standard library",
         "Statically linked into the same programs. The list follows the libraries the toolchain ships for "
         "this target, so it may name one that only the test harness uses.", rust_std_components()),
        ("Go reader", "Statically linked into code-lanes-golite.", go_components(root)),
        ("TypeScript reader (npm, Linux x64)", "", npm),
        ("PHP reader (Composer)", "", composer_components(root, args.composer_dir or root / "readers/php")),
        ("Web screen", "Scripts and styles under web/ are our own; only fonts come from elsewhere.",
         web_components(root, problems)),
    ]

    # Texts fetched by hand for packages that ship none.
    for _, _, members in groups:
        for c in members:
            extra = root / "scripts/license-texts" / f"{c.name.replace('/', '_')}-{c.version}"
            if not c.files and extra.is_dir():
                c.files = [(f"scripts/license-texts/{extra.name}/{p.name}", clean(p.read_bytes()))
                           for p in sorted(extra.iterdir()) if p.is_file()]

    review = list(problems)
    for c in [c for _, _, members in groups for c in members] + build_only:
        review += [(c.label, c.license, reason) for reason in judge(c)]
    pins_file = root / "readers/py/requirements.txt"
    pins = [line.strip() for line in pins_file.read_text(encoding="utf-8").splitlines()
            if line.strip() and not line.startswith("#")] if pins_file.is_file() else []

    outputs = {LIST_NAME: render_list(groups, build_only, review, other_platforms, pins),
               TEXTS_NAME: render_texts(groups)}

    missing = sum(1 for _, _, members in groups for c in members if not c.files)
    total = sum(len(members) for _, _, members in groups)
    print(f"components distributed: {total}, without a license file: {missing}, "
          f"build only: {len(build_only)}, needing review: {len(review)}", file=sys.stderr)
    for row in review:
        print(f"  review: {row[0]} [{row[1]}] {row[2]}", file=sys.stderr)

    if args.check:
        stale = [n for n, data in outputs.items()
                 if not (out_dir / n).is_file() or (out_dir / n).read_bytes() != data]
        if stale:
            fail("out of date: " + ", ".join(stale))
    else:
        out_dir.mkdir(parents=True, exist_ok=True)
        for name, data in outputs.items():
            (out_dir / name).write_bytes(data)
    sys.exit(2 if review else 0)


if __name__ == "__main__":
    main()
