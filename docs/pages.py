# SPDX-FileCopyrightText: 2026 German Martinez
# SPDX-License-Identifier: MIT OR Apache-2.0
"""How the pages of the documentation are read, for `check` and `make-wiki`."""

import pathlib
import re

ROOT = pathlib.Path(__file__).resolve().parent.parent
DOCS = ROOT / "docs"
LINK = re.compile(r"\]\(([^)\s]+)\)")


def without_blocks(text):
    return re.sub(r"```.*?```", "", text, flags=re.S)


def anchors(text):
    """The names that GitHub and mdBook give to the titles of a page."""
    found = set()
    for title in re.findall(r"^#+ (.+)$", without_blocks(text), flags=re.M):
        title = re.sub(r"\[([^]]*)\]\([^)]*\)", r"\1", title).lower()
        anchor = re.sub(r"[^\w\- ]", "", title).strip().replace(" ", "-")
        count = 1
        name = anchor
        while name in found:
            name = f"{anchor}-{count}"
            count += 1
        found.add(name)
    return found
