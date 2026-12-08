"""Render exported E-Nose traces using a local Gnuplot installation."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
from xml.etree import ElementTree

from PIL import Image

FALLBACK = Path("D:/SPS TUBES/gnuplot/bin/gnuplot.exe")
SCRIPT = Path(__file__).with_name("enose_plot.gp")


def find_gnuplot():
    configured = os.environ.get("ENOSE_GNUPLOT")
    if configured:
        found = shutil.which(configured)
        if not found:
            raise FileNotFoundError(f"ENOSE_GNUPLOT points to an unavailable executable: {configured}")
        return found
    return shutil.which("gnuplot") or (str(FALLBACK) if FALLBACK.is_file() else None)


def render(folder, unit, executable):
    folder = Path(folder).resolve()
    for name in ("raw", "cleaned", "filtered", "residual"):
        if not (folder/f"{name}.csv").is_file():
            raise FileNotFoundError(f"Missing trace: {folder/name}.csv")
    if unit not in {"s", "sample", "V", "timestamp"}:
        raise ValueError(f"Unknown axis unit: {unit}")
    outputs = []
    for ext, terminal in (("svg", "svg size 1100,650"),
                          ("png", "pngcairo size 2700,1200")):
        name = f"signal-gnuplot.{ext}"
        # Only fixed filenames and validated units enter the Gnuplot command.
        setup = f'set terminal {terminal}; set output "{name}"; axis_unit="{unit}"'
        run = subprocess.run([executable, "-e", setup, str(SCRIPT)], cwd=folder,
                             shell=False, capture_output=True, text=True, errors="replace",
                             timeout=30)
        if run.returncode:
            raise RuntimeError(run.stderr.strip() or f"Gnuplot exited with status {run.returncode}")
        path = folder/name
        if ext == "svg":
            if not ElementTree.parse(path).getroot().tag.endswith("}svg"):
                raise ValueError("Invalid Gnuplot SVG")
        else:
            with Image.open(path) as graph:
                if graph.size != (2700, 1200):
                    raise ValueError("Unexpected Gnuplot PNG dimensions")
                graph.load()
            graph.save(path, dpi=(300, 300))
            with Image.open(path) as verified:
                if any(abs(dpi-300) > .05 for dpi in verified.info.get("dpi", (0, 0))):
                    raise ValueError("Gnuplot PNG DPI verification failed")
                verified.verify()
        outputs.append(path)
    return outputs


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--unit", choices=("s", "sample", "V", "timestamp"))
    args = parser.parse_args()
    if args.unit is None:
        import json
        summary = json.loads((args.folder/"summary.json").read_text(encoding="utf-8"))
        args.unit = summary["axis_unit"]
    command = find_gnuplot()
    if not command:
        parser.error("Install Gnuplot or set ENOSE_GNUPLOT to the full path of gnuplot.exe.")
    for result in render(args.folder, args.unit, command):
        print(result)

