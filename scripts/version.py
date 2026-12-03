"""Set or check the project version everywhere it is written (docs/VERSIONING.md).

  python scripts/version.py                 # print the version and check every file agrees
  python scripts/version.py 0.2.0           # set it everywhere (then add a CHANGELOG.md entry)
  python scripts/version.py --check v0.2.0  # release check: files agree with the tag and CHANGELOG.md has an entry

Versions are SemVer 2.0.0: MAJOR.MINOR.PATCH with an optional pre-release (-alpha.N, -beta.N, -rc.N).
"""
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SEMVER = re.compile(r"^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(-(alpha|beta|rc)\.[1-9]\d*)?$")
CRATES = ["stlr-format", "stlr-decode", "stlr-encode", "stlr-capi", "stlr-cli", "stlr-wasm"]


def places():
    """(file, regex with one group around the version) for every place the version is written."""
    out = [(ROOT / "Cargo.toml", r'\[workspace\.package\]\nversion = "([^"]+)"'),
           (ROOT / "bindings/python/pyproject.toml", r'\nversion = "([^"]+)"'),
           (ROOT / "bindings/js/package.json", r'"version": "([^"]+)"')]
    for c in CRATES:   # path dependencies on our own crates carry the version for crates.io
        f = ROOT / "crates" / c / "Cargo.toml"
        for m in re.finditer(r'stlr-[a-z]+ = \{ path = "[^"]+", version = "([^"]+)"', f.read_text(encoding="utf-8")):
            out.append((f, re.escape(m.group(0)).replace(re.escape(m.group(1)), "([^\"]+)")))
    return out


def current():
    found = {}
    for f, pat in places():
        for m in re.finditer(pat, f.read_text(encoding="utf-8")):
            found.setdefault(m.group(1), []).append(str(f.relative_to(ROOT)))
    return found


def set_version(v):
    for f, pat in places():
        text = f.read_text(encoding="utf-8")
        new = re.sub(pat, lambda m: m.group(0).replace(m.group(1), v), text)
        f.write_text(new, encoding="utf-8", newline="\n")


def main():
    args = sys.argv[1:]
    want = None
    if args and args[0] == "--check":
        want = args[1].removeprefix("v")
    elif args:
        if not SEMVER.match(args[0]):
            sys.exit(f"not a version: {args[0]} (MAJOR.MINOR.PATCH, optionally -alpha.N / -beta.N / -rc.N)")
        set_version(args[0])
        print(f"version set to {args[0]}; add a '## [{args[0]}]' entry to CHANGELOG.md")
    found = current()
    if len(found) != 1:
        sys.exit("versions disagree: " + json.dumps(found, indent=1))
    v = next(iter(found))
    print(v)
    if want is not None:
        if not SEMVER.match(want):
            sys.exit(f"tag {want} is not a SemVer version")
        if want != v:
            sys.exit(f"tag {want} does not match the files ({v}); run scripts/version.py {want}")
        if f"## [{v}]" not in (ROOT / "CHANGELOG.md").read_text(encoding="utf-8"):
            sys.exit(f"CHANGELOG.md has no '## [{v}]' entry")


if __name__ == "__main__":
    main()
