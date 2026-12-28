#!/usr/bin/env python3
"""Compara capturas de wlwm con las de referencia. Uso: compare.py [--md] [--list=ARCHIVO] CARPETA [REFERENCIA]

CARPETA tiene las capturas de wlwm y REFERENCIA las de Windows (por defecto, reference/).
ARCHIVO, o compare.json, lista qué se mide en las dos:
  edges:  posiciones aproximadas de unos bordes, en px. `axis` es el eje que se recorre y `line`
          la franja perpendicular que se promedia. `mine` da las posiciones en la de wlwm si no
          son las mismas; ahí se comparan las distancias al primer borde.
  colors: rectángulos planos [x0, y0, x1, y1], con otro en `mine` si cambia de lugar.
Con --md escribe la tabla en Markdown. Termina con 1 si algo pasa de 1 px o de ΔE2000 3.
"""
import json
import sys
from pathlib import Path

import numpy as np
from PIL import Image

HERE = Path(__file__).resolve().parent
MAX_PX, MAX_DE = 1, 3.0


def load(path, cache={}):
    if path not in cache:
        cache[path] = np.asarray(Image.open(path).convert("RGB")).astype(float)
    return cache[path]


def find(image, axis, line, at, tol):
    a, b = line
    strip = np.median(image[a:b], axis=0) if axis == "x" else np.median(image[:, a:b], axis=1)
    grad = np.abs(np.diff(strip, axis=0)).sum(axis=1)
    found = []
    for pos in at:
        low = max(0, pos - 1 - tol)
        zone = grad[low : pos + tol]
        # Un borde más débil que esto es ruido del JPEG.
        found.append(low + int(np.argmax(zone)) + 1 if zone.max() >= 6 else None)
    return found


def median(image, rect):
    x0, y0, x1, y1 = rect
    return np.median(image[y0:y1, x0:x1].reshape(-1, 3), axis=0)


def lab(rgb):
    c = np.asarray(rgb) / 255
    c = np.where(c > 0.04045, ((c + 0.055) / 1.055) ** 2.4, c / 12.92)
    m = [[0.4124564, 0.3575761, 0.1804375], [0.2126729, 0.7151522, 0.0721750], [0.0193339, 0.1191920, 0.9503041]]
    t = m @ c / np.array([0.95047, 1.0, 1.08883])
    f = np.where(t > 216 / 24389, np.cbrt(t), (24389 / 27 * t + 16) / 116)
    return 116 * f[1] - 16, 500 * (f[0] - f[1]), 200 * (f[1] - f[2])


def delta_e(one, two):
    """CIEDE2000."""
    (l1, a1, b1), (l2, a2, b2) = lab(one), lab(two)
    c = (np.hypot(a1, b1) + np.hypot(a2, b2)) / 2
    g = 0.5 * (1 - np.sqrt(c**7 / (c**7 + 25**7)))
    a1, a2 = a1 * (1 + g), a2 * (1 + g)
    c1, c2 = np.hypot(a1, b1), np.hypot(a2, b2)
    h1, h2 = np.degrees(np.arctan2(b1, a1)) % 360, np.degrees(np.arctan2(b2, a2)) % 360
    dh = 0 if c1 * c2 == 0 else (h2 - h1 + 180) % 360 - 180
    dl, dc = l2 - l1, c2 - c1
    dhh = 2 * np.sqrt(c1 * c2) * np.sin(np.radians(dh / 2))
    lm, cm = (l1 + l2) / 2, (c1 + c2) / 2
    hm = h1 + h2 if c1 * c2 == 0 else (h1 + dh / 2) % 360
    t = (1 - 0.17 * np.cos(np.radians(hm - 30)) + 0.24 * np.cos(np.radians(2 * hm))
         + 0.32 * np.cos(np.radians(3 * hm + 6)) - 0.20 * np.cos(np.radians(4 * hm - 63)))
    sl = 1 + 0.015 * (lm - 50) ** 2 / np.sqrt(20 + (lm - 50) ** 2)
    sc, sh = 1 + 0.045 * cm, 1 + 0.015 * cm * t
    rt = (-2 * np.sqrt(cm**7 / (cm**7 + 25**7))
          * np.sin(np.radians(60 * np.exp(-(((hm - 275) / 25) ** 2)))))
    return float(np.sqrt((dl / sl) ** 2 + (dc / sc) ** 2 + (dhh / sh) ** 2 + rt * dc / sc * dhh / sh))


def main():
    args = [arg for arg in sys.argv[1:] if not arg.startswith("--")]
    lists = [arg.split("=", 1)[1] for arg in sys.argv[1:] if arg.startswith("--list=")]
    if not args:
        sys.exit(__doc__)
    ours = Path(args[0])
    theirs = Path(args[1]) if len(args) > 1 else HERE.parents[1] / "reference"
    rows, failed = [], 0
    for item in json.loads((HERE / (lists or ["compare.json"])[0]).read_text()):
        one, two = load(theirs / item["reference"]), load(ours / item["image"])
        note = item.get("note", "")
        for edge in item.get("edges", []):
            at, tol = edge["at"], edge.get("tol", 3)
            mine = edge.get("mine", {})
            a = find(one, edge["axis"], edge["line"], at, tol)
            b = find(two, edge["axis"], mine.get("line", edge["line"]), mine.get("at", at), tol)
            if None in a or None in b:
                rows.append((item["image"], edge["name"], a, b, "sin borde", False))
                failed += 1
                continue
            if mine:
                a, b = [v - a[0] for v in a], [v - b[0] for v in b]
            worst = max(abs(x - y) for x, y in zip(a, b))
            ok = worst <= MAX_PX
            failed += not ok
            rows.append((item["image"], edge["name"], a, b, f"{worst} px", ok))
        for color in item.get("colors", []):
            a, b = median(one, color["rect"]), median(two, color.get("mine", color["rect"]))
            difference = delta_e(a, b)
            ok = difference <= MAX_DE
            failed += not ok
            name = lambda c: "#%02x%02x%02x" % tuple(int(round(v)) for v in c)
            rows.append((item["image"], color["name"], name(a), name(b), f"ΔE {difference:.1f}", ok))
    text = lambda v: " ".join(map(str, v)) if isinstance(v, list) else v
    if "--md" in sys.argv:
        print("| Captura | Elemento | Windows | wlwm | Diferencia | |\n|---|---|---|---|---|---|")
        for image, name, a, b, difference, ok in rows:
            print(f"| {image} | {name} | {text(a)} | {text(b)} | {difference} | {'✓' if ok else '✗'} |")
    else:
        for image, name, a, b, difference, ok in rows:
            print("  " if ok else "✗ ", f"{image:18} {name:34} {difference:10} {text(a)}  /  {text(b)}")
    print(f"\n{len(rows) - failed} de {len(rows)} dentro de {MAX_PX} px y ΔE {MAX_DE:g}")
    sys.exit(failed > 0)


if __name__ == "__main__":
    main()
