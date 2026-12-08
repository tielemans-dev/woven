import re
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw

PLATE = (243, 240, 232, 255)
INK = (22, 22, 24, 255)
SIZE = 1024
# Windows picks these for the taskbar, Start and title bar; the unplated twin is the same art.
TARGET_SIZES = [16, 24, 32, 48]
RADIUS = 0.2 * SIZE
OUTLINES = Path(__file__).resolve().parents[3] / "branding" / "outline"


def drawing(size: int) -> str:
    return "knot-16" if size < 24 else "knot-32" if size < 40 else "knot"


def icon(size: int) -> Image.Image:
    image = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    ImageDraw.Draw(image).rounded_rectangle((0, 0, SIZE - 1, SIZE - 1), RADIUS, fill=PLATE)
    d = re.search(r' d="([^"]+)"', (OUTLINES / f"{drawing(size)}.svg").read_text()).group(1)
    knot = Image.new("1", (SIZE, SIZE))
    for piece in d.split("M")[1:]:
        points = [tuple(map(float, point.split())) for point in piece.rstrip("Z").split("L")]
        one = Image.new("1", (SIZE, SIZE))
        ImageDraw.Draw(one).polygon(points, fill=1)
        knot = ImageChops.logical_xor(knot, one)
    image.paste(INK, mask=knot)
    return image.resize((size, size), Image.LANCZOS)


def main() -> None:
    assets = Path(__file__).resolve().parent / "Assets"
    assets.mkdir(exist_ok=True)
    for name, size in [("Square44x44Logo", 44), ("Square150x150Logo", 150), ("StoreLogo", 50)]:
        icon(size).save(assets / f"{name}.png", optimize=True)
    for size in TARGET_SIZES:
        for suffix in ("", "_altform-unplated"):
            icon(size).save(assets / f"Square44x44Logo.targetsize-{size}{suffix}.png", optimize=True)
    sizes = [16, 20, 24, 32, 40, 48, 64, 256]
    icon(256).save(
        assets / "woven.ico",
        sizes=[(s, s) for s in sizes],
        append_images=[icon(s) for s in sizes[:-1]],
    )


main()
