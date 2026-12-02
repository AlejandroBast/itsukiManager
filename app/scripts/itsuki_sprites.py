"""Genera las hojas de sprites de Itsuki masticando a partir de ItsukiManager_Assets.zip.

Uso: python app/scripts/itsuki_sprites.py <carpeta itsuki/ del zip>

Recorta todos los cuadros al mismo recuadro (el que cubre todos), los reduce y los
junta en una hoja WebP por estado (rejilla de COLS columnas). También crea una
tira pequeña de `chewing` para los indicadores dentro de los botones.
"""

import json
import sys
from pathlib import Path

from PIL import Image

STATES = ["chewing", "blink", "finish_chewing", "smile"]
BIG = 256  # cuadro de la pantalla de carga
SMALL = 48  # cuadro de los botones
COLS = 8
OUT = Path(__file__).resolve().parent.parent / "src" / "assets" / "images" / "itsuki"


def main(src: Path) -> None:
    config = json.loads((src / "animations.json").read_text(encoding="utf-8"))
    frames = {s: [Image.open(src / f).convert("RGBA") for f in config["states"][s]["frames"]] for s in STATES}

    # Recuadro común: misma escala y posición en todos los cuadros.
    box = None
    for imgs in frames.values():
        for im in imgs:
            b = im.getchannel("A").getbbox()
            box = b if box is None else (min(box[0], b[0]), min(box[1], b[1]), max(box[2], b[2]), max(box[3], b[3]))
    side = max(box[2] - box[0], box[3] - box[1])
    cx, cy = (box[0] + box[2]) // 2, (box[1] + box[3]) // 2
    square = (cx - side // 2, cy - side // 2, cx - side // 2 + side, cy - side // 2 + side)

    def cut(im: Image.Image, size: int) -> Image.Image:
        return im.crop(square).resize((size, size), Image.LANCZOS)

    OUT.mkdir(parents=True, exist_ok=True)
    for state, imgs in frames.items():
        rows = -(-len(imgs) // COLS)
        sheet = Image.new("RGBA", (COLS * BIG, rows * BIG), (0, 0, 0, 0))
        for i, im in enumerate(imgs):
            sheet.paste(cut(im, BIG), ((i % COLS) * BIG, (i // COLS) * BIG))
        sheet.save(OUT / f"{state}.webp", "WEBP", quality=88, method=6)

    chew = frames["chewing"]
    strip = Image.new("RGBA", (len(chew) * SMALL, SMALL), (0, 0, 0, 0))
    for i, im in enumerate(chew):
        strip.paste(cut(im, SMALL), (i * SMALL, 0))
    strip.save(OUT / "chewing-small.webp", "WEBP", quality=90, method=6)

    for f in sorted(OUT.iterdir()):
        print(f.name, f.stat().st_size)


if __name__ == "__main__":
    main(Path(sys.argv[1]))
