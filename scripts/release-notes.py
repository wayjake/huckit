#!/usr/bin/env python3
"""Print the GitHub release notes for a version, from its CHANGELOG.md entry.

    scripts/release-notes.py [version]       # default: the version in Cargo.toml
    gh release create v<version> ... --notes-file <(scripts/release-notes.py)
    gh release edit v<version> --notes-file <(scripts/release-notes.py <version>)

The notes are the entry itself (its summary line, then its points) and a short
footer. Everything that's the same for every release (requirements, install
steps, known limits) lives in the README, so the footer links there instead
of repeating it. GitHub turns a newline into a line break, so wrapped lines are
joined.
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REPO = "https://github.com/wayjake/huckit"


def cargo_version():
    m = re.search(r'^version = "([^"]+)"', (ROOT / "Cargo.toml").read_text(), re.M)
    return m.group(1)


def entry(version):
    """The entry's lines, wrapped lines joined, or None if there isn't one."""
    blocks, found = [], False
    for line in (ROOT / "CHANGELOG.md").read_text().splitlines():
        if line.startswith("## "):
            if found:
                break
            found = line[3:].split(" · ")[0].strip() == version
            continue
        if not found:
            continue
        if not line.strip():
            blocks.append("")
        elif line.startswith(("- ", "### ")) or not blocks or not blocks[-1]:
            blocks.append(line.strip())
        else:
            blocks[-1] += " " + line.strip()
    if not found:
        return None
    # One blank line between paragraphs, none between points.
    out = []
    for b in blocks:
        if not b:
            continue
        if out and not (b.startswith("- ") and out[-1].startswith("- ")):
            out.append("")
        out.append(b)
    return out


def order(version):
    """A version as something that sorts: 0.1.0-alpha.5 < 0.1.0-beta.1 < 0.1.0."""
    core, _, pre = version.partition("-")
    kind, _, n = pre.partition(".")
    rank = {"alpha": 0, "beta": 1}.get(kind, 2)
    return (*map(int, core.split(".")), rank, int(n or 0))


def main():
    version = sys.argv[1] if len(sys.argv) > 1 else cargo_version()
    lines = entry(version)
    if not lines:
        sys.exit(f"release-notes: no CHANGELOG.md entry for {version}")
    install = "To install, download the `.dmg` below, open it, and drag the app onto Applications."
    # Builds before 0.1.0-alpha.5 were nu-shell, which can't update to Huckit.
    if order(version) >= order("0.1.0-alpha.5"):
        install += " If you already have Huckit, it offers new releases in its sidebar footer."
    footer = [
        "",
        "---",
        "",
        install,
        "",
        f"Requirements and known limits are in the [README]({REPO}/blob/v{version}/README.md#install), "
        f"every release is in the [changelog]({REPO}/blob/main/CHANGELOG.md), "
        f"and bug reports and ideas go in [Issues]({REPO}/issues).",
    ]
    print("\n".join(lines + footer))


if __name__ == "__main__":
    main()
