#!/usr/bin/env python3
"""Mide las capturas de referencia. Uso: measure.py [--md]

Lee measures.json. Cada medida apunta a una captura de reference/:
  span:  distancia entre dos bordes. `at` son las posiciones aproximadas y `line`
         la franja perpendicular que se promedia; cada borde se ajusta al
         gradiente máximo a +-`tol` px.
  pitch: separación media entre los centros de los símbolos de `rect`, que son las
         columnas que difieren del fondo en más de `threshold`.
  color: mediana de un rectángulo plano [x0, y0, x1, y1].
Las longitudes se dividen por la escala de la captura (px lógicos al 100 %).
"""
import json
import sys
from pathlib import Path

import numpy as np
from PIL import Image

HERE = Path(__file__).resolve().parent
REF = HERE.parents[1] / "reference"


def load(name, cache={}):
    if name not in cache:
        cache[name] = np.asarray(Image.open(REF / name).convert("RGB")).astype(float)
    return cache[name]


def edge(profile, pos, tol):
    grad = np.abs(np.diff(profile, axis=0)).sum(axis=1)
    lo, hi = max(0, pos - 1 - tol), min(len(grad), pos + tol)
    best = lo + int(np.argmax(grad[lo:hi]))
    return best + 1, float(grad[best])


def measure(m, scale):
    a = load(m["file"])
    if m["kind"] == "color":
        x0, y0, x1, y1 = m["rect"]
        zone = a[y0:y1, x0:x1].reshape(-1, 3)
        med = np.median(zone, axis=0)
        spread = float(np.abs(zone - med).mean())
        return "#%02x%02x%02x" % tuple(int(round(v)) for v in med), round(spread, 1)
    if m["kind"] == "pitch":
        x0, y0, x1, y1 = m["rect"]
        zone = a[y0:y1, x0:x1].mean(axis=2)
        cols = np.where((np.abs(zone - np.median(zone)) > m["threshold"]).any(axis=0))[0]
        glyphs = np.split(cols, np.where(np.diff(cols) > 8)[0] + 1)
        centers = [(g[0] + g[-1]) / 2 for g in glyphs]
        steps = np.diff(centers)
        return round(float(steps.mean()) / scale, 1), round(float(steps.max() - steps.min()), 1)
    l0, l1 = m["line"]
    strip = np.median(a[l0:l1], axis=0) if m["axis"] == "x" else np.median(a[:, l0:l1], axis=1)
    found = []
    for p in m["at"]:
        if p in (0, len(strip)):
            found.append((p, 999.0))
        else:
            found.append(edge(strip, p, m.get("tol", 4)))
    length = (found[1][0] - found[0][0]) / scale
    return round(length, 1), round(min(f[1] for f in found))


def main():
    captures = {c["file"]: c for c in json.loads((HERE / "captures.json").read_text())}
    rows = []
    for m in json.loads((HERE / "measures.json").read_text()):
        scale = captures[m["file"]]["scale"]
        if m["kind"] != "color" and not scale:
            sys.exit(f"{m['id']}: {m['file']} está reescalada; solo sirve para color")
        value, quality = measure(m, scale)
        rows.append((m["id"], value, quality, m["file"]))
    if "--md" in sys.argv:
        print("| Medida | Valor | Calidad | Captura |\n|---|---|---|---|")
        for r in rows:
            print("| {} | {} | {} | `{}` |".format(*r))
    else:
        for r in rows:
            print("%-44s %-9s %-6s %s" % r)


if __name__ == "__main__":
    main()
