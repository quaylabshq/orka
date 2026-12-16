from io import BytesIO
from pathlib import Path
from shutil import copyfile
from struct import pack

from PIL import Image, ImageChops, ImageDraw


def inset_icon(source, size, inset):
    extent = size - 2 * inset
    canvas = Image.new("RGBA", (size, size))
    artwork = source.resize((extent, extent), Image.Resampling.LANCZOS)
    canvas.paste(artwork, (inset, inset))
    return canvas


def icns_chunk(tag, payload):
    return tag + pack(">I", len(payload) + 8) + payload


def write_icns(source, destination):
    # Fill the rounded macOS tile on the 1024 px grid. macOS can fit this
    # silhouette to the Dock instead of placing it on a fallback plate.
    tile_mask = Image.new("L", (824, 824))
    ImageDraw.Draw(tile_mask).rounded_rectangle((0, 0, 823, 823), radius=185, fill=255)

    # Equivalent standard and Retina slots share the same encoded image.
    tags_by_size = {
        16: (b"icp4",),
        32: (b"icp5", b"ic11"),
        64: (b"ic12",),
        128: (b"ic07",),
        256: (b"ic08", b"ic13"),
        512: (b"ic09", b"ic14"),
    }
    layers = []
    for size, tags in tags_by_size.items():
        inset = round(size * 100 / 1024)
        extent = size - 2 * inset
        artwork = source.resize((extent, extent), Image.Resampling.LANCZOS)
        mask = tile_mask.resize(artwork.size, Image.Resampling.BOX)
        artwork.putalpha(ImageChops.multiply(artwork.getchannel("A"), mask))
        canvas = Image.new("RGBA", (size, size))
        canvas.paste(artwork, (inset, inset))
        png = BytesIO()
        canvas.save(png, format="PNG")
        layers.extend(icns_chunk(tag, png.getvalue()) for tag in tags)
    destination.write_bytes(icns_chunk(b"icns", b"".join(layers)))


def main():
    app = Path(__file__).resolve().parents[1] / "apps" / "mac"
    icons = app / "src-tauri" / "icons"
    with Image.open(icons / "thencee-app-icon-painted-508.png") as original:
        source = original.convert("RGBA")

    for filename, size in (
        ("32x32.png", 32),
        ("128x128.png", 128),
        ("128x128@2x.png", 256),
        ("icon.png", 512),
    ):
        source.resize((size, size), Image.Resampling.LANCZOS).save(icons / filename)
    copyfile(icons / "32x32.png", app / "public" / "favicon.png")

    windows_sizes = [(size, size) for size in (16, 24, 32, 48, 64, 128, 256)]
    source.save(icons / "icon.ico", sizes=windows_sizes)
    write_icns(source, icons / "icon.icns")

    with Image.open(icons / "thencee-mark-ink-1024.png") as mark:
        inset_icon(mark.convert("RGBA"), 44, 3).save(icons / "menu-bar.png")


if __name__ == "__main__":
    main()
