"""Check the Finder layout recorded in a mounted Orka installer."""

import re
import subprocess
import sys
import tempfile
from pathlib import Path

from ds_store import DSStore
from mac_alias import Alias, Bookmark, kBookmarkCNIDPath, kBookmarkPath, kBookmarkVolumeUUID


def require(condition, message):
    if not condition:
        raise ValueError(message)


def check_background(background, view, bookmark):
    require(view["backgroundType"] == 2, "expected an image background")
    alias = Alias.from_bytes(view["backgroundImageAlias"]).target
    require(
        alias.posix_path == "/" + background.name and alias.cnid == background.stat().st_ino,
        "Finder background alias must reference the artwork on this volume",
    )
    mounted = Bookmark.for_file(str(background))
    for field in (kBookmarkPath, kBookmarkCNIDPath, kBookmarkVolumeUUID):
        require(
            bookmark[field] == mounted[field],
            "Finder background bookmark must reference the artwork on this volume",
        )

    # Force both TIFF representations to decode before checking their dimensions.
    with tempfile.TemporaryDirectory() as directory:
        decoded = str(Path(directory) / "background.tiff")
        subprocess.run(
            ["/usr/bin/tiffutil", "-none", str(background), "-out", decoded],
            check=True,
            stdout=subprocess.DEVNULL,
        )
        info = subprocess.check_output(
            ["/usr/bin/tiffutil", "-info", decoded], stderr=subprocess.STDOUT, text=True
        )
    images = re.findall(r"Image Width: (\d+) Image Length: (\d+)", info)
    require(
        images == [("640", "400"), ("1280", "800")],
        "expected 1× and 2× installer artwork",
    )


def check_layout(mount):
    with DSStore.open(str(mount / ".DS_Store"), "r") as store:
        root = store["."]
        require(root["icvl"] == (b"type", b"icnv"), "Finder must open in icon view")

        window = root["bwsp"]
        window_bounds = r"\{\{-?\d+,\s*-?\d+\},\s*\{640,\s*432\}\}"
        require(
            re.fullmatch(window_bounds, window["WindowBounds"]),
            "expected a 640 × 432 Finder window",
        )
        for bar in ("ShowToolbar", "ShowSidebar", "ShowStatusBar", "ShowPathbar", "ShowTabView"):
            require(window[bar] is False, f"expected {bar} to be off")

        view = root["icvp"]
        require(
            view["iconSize"] == 128 and view["arrangeBy"] == "none",
            "expected freely positioned 128 pt icons",
        )
        for item, position in (("Orka.app", (180, 190)), ("Applications", (460, 190))):
            require(store[item]["Iloc"] == position, f"expected {item} at {position}")
        check_background(mount / ".background.tiff", view, root["pBBk"])


if __name__ == "__main__":
    try:
        check_layout(Path(sys.argv[1]).resolve())
    except Exception as error:
        sys.exit(f"Installer check failed: invalid Finder layout ({error})")
