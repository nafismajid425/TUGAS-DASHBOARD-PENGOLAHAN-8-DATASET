"""Persistent line-delimited JSON process. Numerical work stays here."""
import json
from pathlib import Path
import sys
import tempfile
from zipfile import ZipFile, ZIP_DEFLATED
from uuid import uuid4
import tomllib
import traceback

import numpy as np
import pandas as pd

import lab
from validation import validate


def serial(value):
    if isinstance(value, np.ndarray):
        return serial(value.tolist())
    if isinstance(value, np.generic):
        return serial(value.item())
    if isinstance(value, float) and not np.isfinite(value):
        return None
    if isinstance(value, dict):
        return {str(k): serial(v) for k, v in value.items()}
    if isinstance(value, (tuple, list)):
        return [serial(v) for v in value]
    return value


def export(root, rec, data, feature_row):
    import matplotlib
    matplotlib.use("Agg")
    from matplotlib import pyplot as plt

    from PIL import Image
    from xml.etree import ElementTree

    root.mkdir(parents=True, exist_ok=True)
    final = root / f"{rec.dataset}-{uuid4().hex[:12]}"
    with tempfile.TemporaryDirectory(prefix=".staged-", dir=root) as stage:
        out = Path(stage) / "result"
        out.mkdir()
        names = [name for name in ("raw", "cleaned", "filtered", "residual") if name in data]
        axis = data["axis"]
        fig, (ax, residual_ax) = plt.subplots(2, 1, sharex=True, figsize=(9, 4),
            gridspec_kw={"height_ratios": [3, 1]}, facecolor="white", layout="constrained")
        palette = {"raw":"#6b7d95", "cleaned":"#238cca", "filtered":"#007c72", "residual":"#c15b17"}
        try:
            for name in names:
                values = data[name]
                path = out / f"{name}.csv"
                pd.DataFrame({"axis": axis, name: values}).to_csv(path, index=False)
                if pd.read_csv(path).shape != (len(axis), 2):
                    raise OSError(f"Invalid export shape: {name}")
                if name == "residual":
                    residual_ax.plot(axis, values, color=palette[name], linewidth=.8)
                else:
                    ax.plot(axis, values, label=name.capitalize(), color=palette[name], linewidth=.9)
            fig.suptitle("E-Nose Signal Variations")
            ax.set(ylabel="Sensor response", title=f"{rec.name} · {data['channel']}", xmargin=0)
            unit = {"s": "Time (s)", "V": "Heater voltage (V)", "sample": "Sample index",
                    "timestamp": "Elapsed timestamp (s)"}.get(rec.unit, rec.unit)
            residual_ax.set(xlabel=unit, ylabel="Residual", xmargin=0)
            residual_ax.axhline(0, color="#42586c", linestyle="--", linewidth=.8, zorder=1)
            for pane in (ax, residual_ax):
                pane.minorticks_on()
                pane.grid(which="major", color="#91a7bc", alpha=.55, linewidth=.65)
                pane.grid(which="minor", color="#d5e3ee", alpha=.65, linewidth=.36)
                pane.spines[["top", "right"]].set_visible(False)
            ax.legend(loc="upper right", ncols=3, frameon=False)
            for ext in ("png", "svg"):
                fig.savefig(out/f"signal.{ext}", dpi=300, facecolor="white")
        finally:
            plt.close(fig)
        with Image.open(out/"signal.png") as png:
            if png.size != (2700, 1200) or not np.allclose(png.info.get("dpi", (0, 0)), 300, atol=.05):
                raise OSError("PNG dimensions/DPI verification failed")
            png.verify()
        if not ElementTree.parse(out/"signal.svg").getroot().tag.endswith("}svg"):
            raise OSError("Invalid SVG root")
        if feature_row:
            pd.DataFrame([feature_row]).to_csv(out/"features.csv", index=False)
        path = out / "summary.json"
        path.write_text(json.dumps(serial({"dataset": rec.dataset, "recording": rec.name,
            "source": rec.source, "axis_unit": rec.unit, "audit": data["audit"],
            "metrics": data.get("metrics"), "parameters": data.get("parameters")}),
            indent=2, allow_nan=False), encoding="utf-8")
        json.loads(path.read_text(encoding="utf-8"))
        from plot_gnuplot import find_gnuplot, render
        executable = find_gnuplot()
        if executable:
            render(out, rec.unit, executable)
        files = sorted(p.name for p in out.iterdir())
        bundle = "enose-results.zip"
        with ZipFile(out/bundle, "w", compression=ZIP_DEFLATED) as archive:
            for file in files:
                archive.write(out/file, arcname=file)
        with ZipFile(out/bundle) as archive:
            if archive.testzip() is not None or sorted(archive.namelist()) != files:
                raise OSError("Export bundle verification failed")
        files.append(bundle)
        out.rename(final)
    return {"files": [str((final/p).resolve()) for p in files]}


class Worker:
    def __init__(self, root, export_root):
        self.root = root
        self.export_root = export_root
        self.cache = {}
        self.generation = -1
        self.dataset = None

    def recordings(self, key):
        if key not in self.cache:
            found = list(lab.parse_recordings(self.root, key))
            if not found:
                raise ValueError(f"No recognized records for {key} under {self.root}")
            self.cache[key] = found
        return self.cache[key]

    def handle(self, q):
        op = q["op"]
        if op == "hello":
            return {"root": str(self.root), "datasets": list(lab.SPECS)}
        if op == "validate":
            return validate()
        key = q["dataset"]
        generation = int(q["dataset_generation"])
        if op == "load":
            if generation < self.generation:
                raise ValueError("Stale dataset generation")
            self.dataset, self.generation = key, generation
            records = self.recordings(key)
            return {"recordings": [r.name for r in records], "capabilities": validate()["capabilities"][key],
                    "files": len(lab.files_for(self.root, key)), "targets": lab.MODELS.get(key, [])}
        if (generation, key) != (self.generation, self.dataset):
            raise ValueError("Stale dataset generation")
        records = self.recordings(key)
        if op in {"pca", "model", "drift"} or (op == "dataset" and key == "fruit"):
            import analysis_tasks as tasks
        if op == "pca":
            return tasks.pca(key, records)
        if op == "model":
            return tasks.model(key, records, q["target"], q["model"])
        if op == "drift":
            return tasks.drift(key, records, q["drift"])
        if op == "dataset":
            notes = {
                "beef": "60 s acquisition interval. TVC readings stay aligned with workbook rows.",
                "pork": "Codes S000–S100 preserve the source labels. The module interprets codes as pork percentage. The dataset PDF describes intermediate recipes in grams of beef and lists the endpoint recipes separately. S010 and S090 files have 120 rows and use sample index. Modeling uses the first 60 rows for every recording.",
                "nh3_h2": "No verified acquisition interval. Gas A and Gas B remain regression targets. Spectral units are cycles/sample.",
                "explosives": "Generic waveform DSP. Target labels are never loaded.",
                "polymer": "Resistance traces from Raw Data. Workbook has no modeling target.",
                "staircase": "Heater voltage ramp. Gradient is dR/dV. Spectrum is cycles/V.",
                "calibration": "Environmental and gas channels are separate. Device error code: -5000.",
                "fruit": "Asynchronous MOS/NIR streams. Feature join uses sample_id plus label.",
            }
            selected = records[int(q.get("recording", 0))]
            col = q.get("channel")
            channels = pd.concat([selected.gas, selected.environment], axis=1)
            sample = channels[col] if col in channels else channels.iloc[:, 0]
            out = {"note": notes[key], "record_count": len(records), "active_record": selected.name}
            if key == "beef":
                tvc = np.asarray(selected.targets.get("TVC", []), dtype=float)
                finite = tvc[np.isfinite(tvc)]
                out.update(tvc_min=finite.min() if len(finite) else None,
                           tvc_max=finite.max() if len(finite) else None,
                           tvc_distinct=int(len(np.unique(finite))))
            elif key == "pork":
                out.update(source_code=selected.targets["label"], rows=len(sample),
                           unique_signal_levels=int(sample.nunique()), axis=selected.unit)
            elif key == "nh3_h2":
                out.update(selected.targets)
                out["block_rows"] = len(sample)
            elif key == "explosives":
                out.update(waveform_length=len(sample), generic_channels=selected.gas.shape[1])
            elif key == "polymer":
                out.update(channels=selected.gas.shape[1], sample_count=len(sample),
                           span_hours=(selected.axis[-1]-selected.axis[0])/3600)
            elif key == "staircase":
                gradient = np.gradient(sample, selected.axis)
                out.update(max_abs_dR_dV=np.max(abs(gradient)), peak_response_voltage=selected.axis[np.argmax(sample)],
                           voltage=selected.axis, gradient=gradient)
            elif key == "calibration":
                out.update(record_error_code_count=int((selected.gas == -5000).sum().sum()),
                           batch=selected.name.split("/", 1)[0], valid_uniform_records=sum(r.spacing is not None for r in records))
            elif key == "fruit":
                out.update(joined_features=tasks.fruit_features(records),
                           sample_id=selected.targets["sample_id"], label=selected.targets["label"])
            return out

        rec = records[int(q.get("recording", 0))]
        channels = pd.concat([rec.gas, rec.environment], axis=1)
        name = q.get("channel") or str(channels.columns[0])
        raw = channels[name].to_numpy(dtype=float)
        phase_edges = [0, *(int(q.get(k, 0)) for k in ("preparation_end", "baseline_end", "exposure_end")), len(raw)]
        phase_enabled = q.get("phase_enabled", False)
        if phase_enabled and phase_edges != sorted(phase_edges):
            raise ValueError("Phase boundaries must be ordered within the recording")
        baseline_start = phase_edges[1] if phase_enabled and phase_edges[1] < phase_edges[2] else 0
        baseline_points = phase_edges[2]-phase_edges[1] if phase_enabled and phase_edges[1] < phase_edges[2] else int(q.get("baseline_points", 5))
        x, audit = lab.clean(raw, key, max_gap=int(q.get("gap", 3)),
                             baseline=q.get("baseline", "none"),
                             baseline_points=baseline_points, baseline_start=baseline_start,
                             detrend=q.get("pre_detrend", False))
        data = {"axis": rec.axis, "axis_unit": rec.unit, "channel": name, "channels": list(channels),
                "gas_channels": list(rec.gas), "environment_channels": list(rec.environment),
                "raw": raw, "cleaned": x, "audit": audit, "source": rec.source, "name": rec.name,
                "spacing": rec.spacing, "n_duplicate_rows": int(channels.duplicated().sum())}
        if rec.spacing is not None:
            data["frequency_unit"] = lab.FREQUENCY[rec.unit]
        if op == "record":
            data["hz_verified"] = rec.spacing is not None and rec.unit == "s"
            differences = np.diff(rec.axis)
            positive = differences[np.isfinite(differences) & (differences > 0)]
            data["sampling"] = {"nominal_spacing": lab.SPECS[key][3],
                                "verified_spacing": rec.spacing,
                                "axis_unit": rec.unit,
                                "median_positive_step": np.median(positive) if len(positive) else None,
                                "max_step": np.max(positive) if len(positive) else None,
                                "non_increasing_steps": np.count_nonzero(differences <= 0),
                                "timing_source": ("provided timestamps" if key in {"fruit", "calibration"}
                                                  else "module and dataset documentation")}
            data["targets"] = {k: v for k, v in rec.targets.items() if not isinstance(v, list)}
            if phase_enabled:
                ends = phase_edges
                data["phases"] = [{"phase": name, "start": a, "end_exclusive": b,
                                   "axis_start": rec.axis[a] if a < b else None}
                                  for name, a, b in zip(("preparation","baseline","exposure","recovery"),ends,ends[1:])]
            data["overlay"] = {col: channels[col].to_numpy(dtype=float) for col in channels.columns[:12]}
            return data
        opts = {k: q[k] for k in ("width", "cutoff", "high", "order", "kind", "zero_phase") if k in q}
        method = q.get("filter", "moving_average")
        if op in {"features", "fft", "welch", "stft"}:
            lab.capability(key, op)
            stage = q.get("analysis_source", "Cleaned")
            source = lab.digital_filter(rec, raw, x, audit, method, **opts)["filtered"] if stage == "Filtered" else x
            if op == "features":
                return {"features": lab.features(rec, source), "axis_unit": rec.unit, "source_stage": stage}
            return {"source_stage": stage, **lab.spectrum(rec, source, op, q.get("window", "hann"),
                    q.get("nfft"), int(q.get("nperseg", 128)), float(q.get("overlap", .5)))}
        if op in {"filter", "export", "compare"}:
            if op == "compare":
                rows = []
                candidates = ["moving_average", "gaussian", "savgol", "median", "hampel", "trimmed_mean"]
                if rec.spacing is not None and rec.unit == "s" and key != "explosives":
                    candidates.extend(["fir_lowpass", "fir_highpass", "fir_bandpass", "butterworth"])
                for candidate in candidates:
                    try:
                        result = lab.digital_filter(rec, raw, x, audit, candidate, **opts)
                    except ValueError:
                        if not rows:
                            raise
                        continue
                    m = result["metrics"]
                    score = (1-m["roughness_ratio"] - abs(m["peak_amplitude_change_pct"])/100
                             - abs(m["auc_change_pct"] or 0)/100 - abs(m["peak_shift_samples"])/len(x))
                    rows.append({"method": candidate, "score": score, **m})
                return {"ranking": sorted(rows, key=lambda r: -r["score"])}
            data.update(lab.digital_filter(rec, raw, x, audit, method, **opts))
            data["parameters"] = {"method": method, **opts, "baseline": q.get("baseline", "none"),
                                  "baseline_start": baseline_start, "baseline_points": baseline_points,
                                  "max_gap": int(q.get("gap", 3)), "pre_detrend": q.get("pre_detrend", False)}
            if op == "export":
                row = None if key == "explosives" else lab.features(rec, data["filtered"])
                return export(self.export_root, rec, data, row)
            return data
        if audit["excluded"]:
            raise ValueError("Unresolved invalid segment")
        if op == "convolve":
            kernel = [float(k) for k in q["kernel"].split(",")]
            mode = q["mode"]
            y = lab.convolve(x, kernel, mode, q["boundary"])
            offset = {"full": 0, "same": (len(kernel)-1)//2, "valid": len(kernel)-1}[mode]
            if rec.spacing is None and mode == "full":
                raise ValueError("Full convolution cannot extend an irregular axis")
            output_axis = (rec.axis[0]+(np.arange(len(y))+offset)*rec.spacing
                           if rec.spacing is not None else rec.axis[offset:offset+len(y)])
            data.update(output=y, output_axis=output_axis,
                        kernel_delay_samples=(len(kernel)-1)/2)
            if rec.spacing is not None:
                data["response"] = lab.response(kernel, 1/rec.spacing)
            return data
        if op == "operations":
            method = q["operation"]
            if method == "diff":
                data.update(output=np.diff(x), output_axis=rec.axis[1:])
                return data
            other = q.get("other_channel") or name
            y, other_audit = lab.clean(channels[other], key)
            if other_audit["excluded"]:
                raise ValueError("Second channel has unresolved invalid segment")
            result = {"+": np.add, "-": np.subtract, "*": np.multiply,
                      "weighted": lambda a, b: a*q["weight"] + b*(1-q["weight"])}[method](x, y)
            data.update(output=result, output_axis=rec.axis)
            return data
        raise ValueError(f"Unknown operation: {op}")


def main():
    path = Path(__file__).resolve().parent
    config = tomllib.loads((path/"config.toml").read_text(encoding="utf-8"))["lab"]
    if len(sys.argv) > 1:
        root = Path(sys.argv[1]).resolve()
    else:
        roots = [path/config["dataset_root"], path/"local-data/Datasets", path/"../../work/Datasets"]
        root = next((p for p in roots if p.is_dir()), roots[0]).resolve()
    engine = Worker(root, (path/config["export_root"]).resolve())
    for line in sys.stdin:
        request = {}
        try:
            request = json.loads(line)
            payload = {"data": engine.handle(request)}
        except Exception as exc:
            print(traceback.format_exc(), file=sys.stderr, flush=True)
            payload = {"error": str(exc)}
        payload.update(id=request.get("id"), dataset_generation=request.get("dataset_generation"))
        print(json.dumps(serial(payload), allow_nan=False), flush=True)


if __name__ == "__main__":
    main()

