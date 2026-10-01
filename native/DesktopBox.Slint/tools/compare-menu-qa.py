"""Combine existing reference and own-renderer images for scoped menu QA.

This is evidence compositing, not app screenshot capture or background generation.
Images are never modified in place. Transparent renderer output is composited on
a neutral background; the separate DWM backdrop cannot be inferred from it.
"""
import argparse
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont


def board(folder, reference, filename, panels):
    images = []
    for title, path in panels:
        raster = Image.open(path).convert("RGBA")
        images.append((title, raster))
    gap, margin, caption = 24, 24, 52
    width = sum(im.width for _, im in images) + gap * (len(images) - 1) + 2 * margin
    height = max(im.height for _, im in images) + caption + 2 * margin
    output = Image.new("RGBA", (width, height), "#161c25")
    draw = ImageDraw.Draw(output)
    font = ImageFont.truetype("C:/Windows/Fonts/arial.ttf", 13)
    x = margin
    for title, raster in images:
        draw.text((x, margin), title, font=font, fill="#edf3fa")
        draw.text((x, margin + 19), f"{raster.width} x {raster.height} px, no rescale", font=font, fill="#aabbca")
        output.alpha_composite(raster, (x, margin + caption))
        x += raster.width + gap
    output.convert("RGB").save(folder / filename)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("folder", type=Path)
    parser.add_argument("reference", type=Path)
    args = parser.parse_args()
    board(args.folder, args.reference, "comparison-full.png", [
        ("User menu (redesign input)", args.reference),
        ("Accepted box language", args.folder / "box-solid.png"),
        ("Menu, solid", args.folder / "menu-solid.png"),
        ("Menu, GPU blur 96*", args.folder / "menu-acrylic-96.png"),
        ("Rename, text + actions", args.folder / "rename-visible.png"),
    ])
    if not (args.folder / "menu-short-bottom.png").exists():
        return
    board(args.folder, args.reference, "comparison-details.png", [
        ("Rename, text + actions", args.folder / "rename-visible.png"),
        ("Short viewport, scrolled", args.folder / "menu-short-bottom.png"),
        ("About / return / exit", args.folder / "menu-about.png"),
    ])


if __name__ == "__main__":
    main()
