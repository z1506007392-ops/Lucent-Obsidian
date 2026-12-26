"""The widget picker's icons, cut from the user's render (« LUCENT - ICONES APPLE-STYLE »).

design/picker-icons.jpg: nine tiles, three rows of three, in picker sidebar order (Tous … « n dans le dock »).
Each tile is cropped, its corners cut away with an anti-aliased rounded square (the render's own corner radius) so the
sheet's background never shows, and saved at 256 px.

Run: python -P scripts/gen_picker_icons.py  (writes crates/lucent-app/assets/picker/<id>.png)
"""

import os

import numpy as np
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
ASSETS = os.path.join(ROOT, "crates", "lucent-app", "assets")

# (sheet, output folder, tile side px, column x, row y, names): tile top-left corners measured from the sheet.
SHEETS = [
    ("picker-icons.jpg", "picker", 178, [544, 910, 1277], [201, 498, 796],
     [["all", "apps", "ai"], ["media", "productivity", "social"], ["system", "utilities", "dock"]]),
]
RADIUS = 0.235  # of the side, as drawn in the renders
INSET = 3  # px of the sheet trimmed off each edge: the tile's rim blends into the background there
SIZE = 256


def rounded_mask(n: int, radius: float) -> np.ndarray:
    """Coverage 0..1 of a rounded square n px wide, 4x4 supersampled for smooth corners."""
    s = 4
    c = (np.arange(n * s) + 0.5) / s
    x, y = np.meshgrid(c, c)
    # Distance outside the inner square of the rounded rect (SDF of a rounded box, inside <= 0).
    qx = np.abs(x - n / 2) - (n / 2 - radius)
    qy = np.abs(y - n / 2) - (n / 2 - radius)
    d = np.hypot(np.maximum(qx, 0), np.maximum(qy, 0)) + np.minimum(np.maximum(qx, qy), 0) - radius
    return (d <= 0).reshape(n, s, n, s).mean(axis=(1, 3))


def main() -> None:
    mask = rounded_mask(SIZE, RADIUS * SIZE)
    for file, folder, side, cols, rows, names in SHEETS:
        sheet = Image.open(os.path.join(ROOT, "design", file)).convert("RGB")
        out = os.path.join(ASSETS, folder)
        os.makedirs(out, exist_ok=True)
        for r, y in enumerate(rows):
            for c, x in enumerate(cols):
                tile = sheet.crop((x + INSET, y + INSET, x + side - INSET, y + side - INSET)).resize((SIZE, SIZE), Image.LANCZOS)
                rgba = np.dstack([np.asarray(tile, dtype=np.float64), mask * 255])
                Image.fromarray(np.round(rgba).astype(np.uint8), "RGBA").save(os.path.join(out, f"{names[r][c]}.png"))
                print(folder, names[r][c])


if __name__ == "__main__":
    main()
