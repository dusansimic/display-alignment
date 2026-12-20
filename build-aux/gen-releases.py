#!/usr/bin/env python3
# SPDX-License-Identifier: BSD-2-Clause
"""Fill the <releases> block of the metainfo file from annotated git tags.

The git tag is the only version source. For every stable tag vX.Y.Z (release
candidates are skipped) the script writes one <release version date> element,
newest first. The annotated tag message becomes the <description>.

With no matching tags (or no git) a single development release is written, so
the metainfo is still valid.

Usage: gen-releases.py [--git-dir DIR] INPUT OUTPUT
INPUT must contain the line `<!-- RELEASES -->`.
"""

import argparse
import datetime
import os
import re
import subprocess
import sys
from xml.sax.saxutils import escape, quoteattr

STABLE_TAG = re.compile(r"^v(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$")
PLACEHOLDER = "<!-- RELEASES -->"
SEP = "\x1f"
END = "\x1e"


def git_tags(git_dir):
    """Return [(tag, date, message)] for annotated stable tags, newest first."""
    fmt = SEP.join(
        ["%(refname:short)", "%(objecttype)", "%(taggerdate:short)", "%(contents)"]
    ) + END
    try:
        out = subprocess.run(
            [
                "git", "-C", git_dir, "for-each-ref",
                "--sort=-version:refname", f"--format={fmt}", "refs/tags/v*",
            ],
            check=True, capture_output=True, text=True,
        ).stdout
    except (OSError, subprocess.CalledProcessError):
        return []
    tags = []
    for record in out.split(END):
        record = record.strip("\n")
        if not record:
            continue
        name, kind, date, message = record.split(SEP, 3)
        if not STABLE_TAG.match(name):
            continue
        if kind != "tag":  # lightweight tag: no message, no tagger date
            continue
        tags.append((name, date, message.strip()))
    return tags


def fallback_date(git_dir):
    epoch = os.environ.get("SOURCE_DATE_EPOCH")
    if epoch:
        return datetime.datetime.fromtimestamp(int(epoch), datetime.timezone.utc).date().isoformat()
    try:
        out = subprocess.run(
            ["git", "-C", git_dir, "log", "-1", "--format=%cs"],
            check=True, capture_output=True, text=True,
        ).stdout.strip()
        if out:
            return out
    except (OSError, subprocess.CalledProcessError):
        pass
    return datetime.date.today().isoformat()


def description(message):
    """Turn a tag message into AppStream <description> markup."""
    # Drop a PGP signature block if the tag is signed.
    message = message.split("-----BEGIN PGP SIGNATURE-----")[0].strip()
    if not message:
        return ""
    parts = []
    for block in re.split(r"\n\s*\n", message):
        lines = [l.strip() for l in block.splitlines() if l.strip()]
        if lines and all(re.match(r"^[-*]\s+", l) for l in lines):
            items = "".join(
                f"<li>{escape(re.sub(r'^[-*]\s+', '', l))}</li>" for l in lines
            )
            parts.append(f"<ul>{items}</ul>")
        elif lines:
            parts.append(f"<p>{escape(' '.join(lines))}</p>")
    return "<description>" + "".join(parts) + "</description>" if parts else ""


def releases_xml(git_dir):
    tags = git_tags(git_dir)
    indent = "    "
    lines = ["<releases>"]
    if not tags:
        date = fallback_date(git_dir)
        lines.append(
            f'{indent}<release version="0.0.0-dev" date={quoteattr(date)} type="development"/>'
        )
    for name, date, message in tags:
        version = name[1:]
        desc = description(message)
        attrs = f"version={quoteattr(version)} date={quoteattr(date)}"
        if desc:
            lines.append(f"{indent}<release {attrs}>")
            lines.append(f"{indent}  {desc}")
            lines.append(f"{indent}</release>")
        else:
            lines.append(f"{indent}<release {attrs}/>")
    lines.append("  </releases>")
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--git-dir", default=".")
    parser.add_argument("input")
    parser.add_argument("output")
    args = parser.parse_args()

    with open(args.input, encoding="utf-8") as f:
        text = f.read()
    if PLACEHOLDER not in text:
        sys.exit(f"{args.input}: missing {PLACEHOLDER}")
    text = text.replace(PLACEHOLDER, releases_xml(args.git_dir))
    with open(args.output, "w", encoding="utf-8") as f:
        f.write(text)


if __name__ == "__main__":
    main()
