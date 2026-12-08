"""Dataset provenance, cleaning and numerical experiments."""
from dataclasses import dataclass
from pathlib import Path
import re
import time

import h5py
import numpy as np
import pandas as pd
from scipy import signal
from scipy.integrate import trapezoid

SPECS = {
    "beef": ("Dataset for electronic", ".xlsx", "s", 60),
    "pork": ("The dataset for pork", ".csv", "s", 2),
    "nh3_h2": ("NH3H2", ".csv", "sample", 1),
    "explosives": ("Mixed explosives", ".h5", "s", 1),
    "polymer": ("Multi-Task", ".xlsx", "s", 30),
    "staircase": ("Staircase", ".xlsx", "V", .2),
    "calibration": ("Calibration chemicals", ".txt", "s", 1),
    "fruit": ("MOS-Based", ".csv", "timestamp", None),
}
MODELS = {"beef": ["TVC"], "pork": ["label"], "nh3_h2": ["Gas A", "Gas B"]}
FREQUENCY = {"s": "Hz", "sample": "cycles/sample", "V": "cycles/V"}


@dataclass
class RecordingV2:
    dataset: str
    name: str
    source: str
    axis: np.ndarray
    unit: str
    spacing: float | None
    gas: pd.DataFrame
    environment: pd.DataFrame
    targets: dict
    group: str

    def __post_init__(self):
        differences = np.diff(self.axis)
        if (self.spacing is not None and
                (not len(differences) or not np.allclose(differences, self.spacing))):
            self.spacing = None


def files_for(root, key):
    prefix, suffix, _, _ = SPECS[key]
    folders = [p for p in Path(root).iterdir() if p.is_dir() and p.name.startswith(prefix)]
    return sorted(p for folder in folders for p in folder.rglob(f"*{suffix}")
                  if not any(x.startswith(".") or x == "__MACOSX" for x in p.parts)
                  and (key != "calibration" or "data" in p.relative_to(folder).parts)
                  and (key != "staircase" or p.name.lower() == "data.xlsx"))


def numeric(frame):
    return frame.apply(pd.to_numeric, errors="coerce")


def numbered(frame, prefix="Sensor"):
    frame = frame.copy()
    frame.columns = [f"{prefix} {i+1}" for i in range(frame.shape[1])]
    return frame


def parse_recordings(root, key):
    _, _, unit, spacing = SPECS[key]

    def record(p, name, gas, env=None, targets=None, axis=None, group=None, unverified_index=False):
        if axis is None:
            axis = np.arange(len(gas), dtype=float) * spacing
        actual_unit, actual_spacing = ("sample", 1) if unverified_index else (unit, spacing)
        return RecordingV2(key, name, str(p), np.asarray(axis, dtype=float), actual_unit,
                           actual_spacing, numeric(gas).reset_index(drop=True),
                           numeric(env).reset_index(drop=True) if env is not None
                           else pd.DataFrame(index=range(len(gas))),
                           targets or {}, group or name)

    for p in files_for(root, key):
        if key == "pork":
            frame = pd.read_csv(p, header=None)
            label = p.stem.split("_")[0]
            yield record(p, p.stem, frame.iloc[:, :8].set_axis(["MQ2", "MQ4", "MQ6", "MQ9", "MQ135", "MQ136", "MQ137", "MQ138"], axis=1),
                         frame.iloc[:, 8:].set_axis(["Temperature", "RH"], axis=1),
                         {"label": label}, group=p.stem,
                         axis=np.arange(len(frame)) if len(frame) != 60 else None,
                         unverified_index=len(frame) != 60)
        elif key == "nh3_h2":
            frame = pd.read_csv(p)
            columns = list(frame.columns[:10])
            if len(frame) % 1501:
                raise ValueError("NH3-H2: unexpected block length")
            for i, start in enumerate(range(0, len(frame), 1501)):
                block = frame.iloc[start:start+1501]
                targets = {c: float(block[c].iloc[0]) for c in ("Gas A", "Gas B")}
                group = f"{targets['Gas A']}/{targets['Gas B']}"
                yield record(p, f"Block {i+1}", block[columns], targets=targets, group=group)
        elif key == "calibration":
            rows = [line.split()[:51] for line in p.read_bytes().decode("utf-8", "replace").splitlines()
                    if len(line.split()) >= 51]
            if not rows:
                continue
            frame = pd.DataFrame(rows)
            stamps = pd.to_datetime(frame[2] + " " + frame[3], errors="coerce")
            axis = (stamps - stamps.iloc[0]).dt.total_seconds()
            yield record(p, f"{p.parent.name}/{p.stem}", numbered(frame.iloc[:, 12:51]),
                         numbered(frame.iloc[:, 5:12], "Env"), axis=axis)
        elif key == "fruit":
            frame = pd.read_csv(p)
            frame.columns = frame.columns.str.strip().str.lower()
            if "label" not in frame:
                frame["label"] = frame["level"] if "level" in frame else pd.NA
            parts = frame.value.astype(str).str.split(":", n=1, expand=True)
            if parts.shape[1] == 1:
                parts = pd.DataFrame({0: p.parent.name, 1: frame.value.astype(str)}, index=frame.index)
            frame["sample_id"] = parts[0]
            values = parts[1].str.split(",", expand=True)
            for (sample, label), part in frame.groupby(["sample_id", "label"], dropna=False):
                stamps = pd.to_datetime(part.created_at, utc=True, errors="coerce")
                order = stamps.sort_values().index
                axis = (stamps.loc[order] - stamps.min()).dt.total_seconds()
                label = str(label) if pd.notna(label) else None
                yield record(p, f"{p.stem}/{sample}/{label or 'Unlabeled'}", numbered(values.loc[order], p.stem),
                             targets={"sample_id": f"{p.parent.name}/{sample}", "label": label}, axis=axis)
        elif key == "explosives":
            with h5py.File(p, "r") as handle:
                matches = []
                def inspect(name, entry):
                    if isinstance(entry, h5py.Dataset) and entry.shape == (420, 7, 300):
                        matches.append(name)
                handle.visititems(inspect)
                if len(matches) != 1:
                    raise ValueError("Expected one waveform array of shape 420×7×300")
                for i, waveform in enumerate(handle[matches[0]]):
                    yield record(p, f"Waveform {i+1}", numbered(pd.DataFrame(waveform.T)))
        elif key == "beef":
            for name, frame in pd.read_excel(p, sheet_name=None).items():
                gas_cols = [c for c in frame if re.search(r"\bMQ[\s_-]*\d", str(c), re.I)]
                if len(gas_cols) != 11:
                    raise ValueError(f"{name}: expected 11 MQ columns, found {gas_cols}")
                tvc = next((c for c in frame if "tvc" in str(c).lower()), None)
                env = frame[[c for c in frame if re.search("temp|humid", str(c), re.I)]]
                yield record(p, name, frame[gas_cols], env,
                             {"TVC": numeric(frame[[tvc]])[tvc].tolist()} if tvc else {},
                             axis=pd.to_numeric(frame["Minute"], errors="coerce")*60)
        elif key == "polymer":
            frame = pd.read_excel(p, sheet_name="Raw Data", header=None)
            if frame.shape != (3802, 56):
                raise ValueError("Raw Data does not match eight 3800×7 blocks")
            for i in range(8):
                block = frame.iloc[2:, 7*i:7*(i+1)]
                yield record(p, str(frame.iat[0, 7*i]), numbered(block))
        elif key == "staircase":
            frame = pd.read_excel(p, header=None)
            labels_file = p.with_name("label.xlsx")
            labels = pd.read_excel(labels_file, header=None).iloc[:, 0] if labels_file.is_file() else None
            if frame.shape[1] != 450:
                raise ValueError("Expected 30 sensors × 15 voltages per workbook row")
            voltage = np.linspace(2.6, 5.4, 15)
            for i, row in enumerate(numeric(frame).to_numpy()):
                targets = {"label": labels.iloc[i]} if labels is not None else {}
                yield record(p, f"Sample {i+1}", numbered(pd.DataFrame(row.reshape(30, 15).T)),
                             targets=targets, axis=voltage)


def capability(key, operation):
    if key not in SPECS:
        raise ValueError("Unknown dataset")
    if operation in {"model", "drift", "pca", "features", "welch", "stft", "hz_filter"} and key == "explosives":
        raise ValueError("Academic waveform DSP only")
    if operation == "model" and key not in MODELS:
        raise ValueError("Verified modeling groups/targets unavailable")
    if operation == "drift" and key != "calibration":
        raise ValueError("Cross-batch drift is Calibration only")
    if operation in {"fft", "welch", "stft"} and key == "fruit":
        raise ValueError("Asynchronous streams have no global sampling rate")
    if operation in {"stft", "hz_filter"} and SPECS[key][2] != "s":
        raise ValueError("Requires a calibrated time axis")


def clean(raw, key, max_gap=3, spike_threshold=10, baseline="none", baseline_points=5,
          detrend=False, baseline_start=0):
    raw = np.asarray(raw, dtype=float)
    x = raw.copy()
    invalid = ~np.isfinite(x) | ((key == "calibration") & (x == -5000))
    x[invalid] = np.nan
    # A step persists into adjacent samples. A spike disagrees with both neighbors.
    spikes = np.zeros(len(x), dtype=bool)
    if len(x) >= 3:
        changes = np.diff(x)
        finite = changes[np.isfinite(changes)]
        scale = np.median(np.abs(finite - np.median(finite))) * 1.4826 if len(finite) else 0
        floor = np.finfo(float).eps * max(1, np.max(np.abs(x[np.isfinite(x)]), initial=0))
        nonzero = np.abs(finite[np.abs(finite) > floor])
        quantized = key == "pork" and scale <= floor and len(nonzero) >= max(6, len(finite)//10)
        quantization_floor = 3*np.median(nonzero) if quantized else 0
        threshold = max(spike_threshold * max(scale, floor), quantization_floor)
        spikes[1:-1] = ((changes[:-1] * changes[1:] < 0)
                        & (np.abs(changes[:-1]) > threshold) & (np.abs(changes[1:]) > threshold))
    missing = invalid | spikes
    x[missing] = np.nan
    edges = np.flatnonzero(np.diff(np.r_[False, missing, False]))
    corrected = 0
    for start, end in edges.reshape(-1, 2):
        if start > 0 and end < len(x) and end-start <= max_gap:
            x[start:end] = np.linspace(x[start-1], x[end], end-start+2)[1:-1]
            corrected += end-start
    excluded = bool(np.isnan(x).any())
    finite = x[np.isfinite(x)]
    spread = float(np.std(finite)) if len(finite) else None
    quasi = spread is None or spread <= 1e-12 * max(1, np.max(np.abs(finite)))
    b = x[baseline_start:baseline_start+max(1, baseline_points)]
    baseline_std = float(np.std(b)) if np.isfinite(b).all() and len(b) else None
    if baseline != "none" and not excluded:
        mean = np.mean(b)
        denom = {"difference": 1, "relative": abs(mean), "zscore": baseline_std}[baseline]
        if abs(denom) <= 1e-12:
            raise ValueError("Baseline denominator is near zero")
        x = (x - mean) / denom
    if detrend and not excluded:
        x = signal.detrend(x)
    return x, {
        "n_invalid": int(invalid.sum()), "n_spikes": int(spikes.sum()), "n_corrected": corrected,
        "excluded": excluded, "quasi_constant": bool(quasi), "baseline_std": baseline_std,
        "repeat_pct": float(100*np.mean(np.diff(raw) == 0)) if len(raw) > 1 else None,
        "outlier_indices": np.flatnonzero(missing).tolist(),
    }


def manual_convolution(x, kernel):
    x, kernel = np.asarray(x, dtype=float), np.asarray(kernel, dtype=float)
    output = np.zeros(len(x)+len(kernel)-1)
    for shift, coefficient in enumerate(kernel):
        output[shift:shift+len(x)] += coefficient*x
    return output


def convolve(x, kernel, mode="same", boundary="zero"):
    kernel = np.asarray(kernel, dtype=float)
    if not len(kernel) or len(kernel) > len(x) or not np.isfinite(kernel).all():
        raise ValueError("Kernel length or coefficients invalid")
    if boundary == "zero" or mode == "valid":
        return signal.convolve(x, kernel, mode)
    pad = len(kernel)-1
    padded = np.pad(x, pad, mode=boundary)
    full = signal.convolve(padded, kernel, "valid")
    return full if mode == "full" else full[pad//2:pad//2+len(x)]


def response(taps, fs, sos=None, zero_phase=False):
    if sos is None:
        f, h = signal.freqz(taps, fs=fs)
    else:
        f, h = signal.sosfreqz(sos, fs=fs)
    if zero_phase:
        h = abs(h)**2
    phase = np.unwrap(np.angle(h))
    delay = -np.gradient(phase, f * (2*np.pi/fs))
    delay[abs(h) < 1e-8] = np.nan
    return {"frequency": f, "magnitude_db": 20*np.log10(np.maximum(abs(h), 1e-12)),
            "phase_rad": phase, "group_delay_samples": delay}


def axis_segments(rec):
    step = np.diff(rec.axis)
    accepted = np.isfinite(step) & (step > 0)
    if rec.unit == "timestamp" and accepted.any():
        accepted &= step <= 5*np.median(step[accepted])
    return step, accepted


def axis_auc(rec, x):
    step, accepted = axis_segments(rec)
    if not accepted.any():
        return None
    return np.sum((x[:-1][accepted]+x[1:][accepted])*.5*step[accepted])


def digital_filter(rec, raw, x, audit, method, width=5, cutoff=.1, high=.2,
                   order=4, kind="lowpass", zero_phase=False):
    if audit["excluded"]:
        raise ValueError("Unresolved invalid segment. Filtering excluded.")
    if width < 3 or width > len(x) or width % 2 != 1:
        raise ValueError("Window must be odd and fit the signal")
    start = time.perf_counter()
    taps = sos = None
    centered = False
    if method in {"moving_average", "gaussian", "savgol"}:
        taps = (np.ones(width)/width if method == "moving_average"
                else signal.windows.gaussian(width, std=max(1, width/6)) if method == "gaussian"
                else signal.savgol_coeffs(width, 2))
        taps /= taps.sum()
        y = convolve(x, taps, boundary="reflect")
        centered = True
    elif method == "detrend":
        y = signal.detrend(x)
    elif method in {"median", "hampel", "trimmed_mean"}:
        windows = np.lib.stride_tricks.sliding_window_view(np.pad(x, width//2, mode="reflect"), width)
        med = np.median(windows, axis=1)
        if method == "median":
            y = med
        elif method == "hampel":
            mad = 1.4826 * np.median(abs(windows-med[:, None]), axis=1)
            y = np.where(abs(x-med) > 3*np.maximum(mad, 1e-12), med, x)
        else:
            trim = max(1, width//5)
            y = np.sort(windows, axis=1)[:, trim:-trim].mean(axis=1)
    elif method.startswith("fir_") or method == "butterworth":
        capability(rec.dataset, "hz_filter")
        if rec.spacing is None or rec.unit != "s":
            raise ValueError("Unverified time sampling interval")
        fs = 1/rec.spacing
        kind = method[4:] if method.startswith("fir_") else kind
        edges = [cutoff, high] if kind == "bandpass" else cutoff
        if method == "butterworth":
            sos = signal.butter(order, edges, btype=kind, fs=fs, output="sos")
            y = signal.sosfiltfilt(sos, x) if zero_phase else signal.sosfilt(sos, x)
        else:
            taps = signal.firwin(width, edges, pass_zero=kind, fs=fs)
            y = signal.lfilter(taps, [1], x)
    else:
        raise ValueError("Unknown filter")
    residual = x-y
    auc, filtered_auc = axis_auc(rec, x), axis_auc(rec, y)
    ratio = np.linalg.norm(np.diff(y)) / max(np.linalg.norm(np.diff(x)), 1e-12)
    peak = int(np.argmax(abs(x)))
    peak_y = int(np.argmax(abs(y)))
    metrics = {
        "rms_raw": np.sqrt(np.mean(np.square(raw[np.isfinite(raw)]))),
        "rms_filtered": np.sqrt(np.mean(y*y)),
        "baseline_std": audit["baseline_std"], "roughness_ratio": ratio,
        "residual_rmse": np.sqrt(np.mean(residual**2)), "peak_shift_samples": peak_y-peak,
        "peak_amplitude_change_pct": 100*(abs(y[peak_y])-abs(x[peak]))/max(abs(x[peak]), 1e-12),
        "auc_change_pct": 100*(filtered_auc-auc)/abs(auc) if auc is not None and abs(auc) > 1e-12 else None,
        "execution_time_ms": 1e3*(time.perf_counter()-start),
    }
    if taps is not None:
        if centered:
            padded = np.pad(x, len(taps)-1, mode="reflect")
            full = manual_convolution(padded, taps)
            offset = len(taps)-1 + (len(taps)-1)//2
            comparison = full[offset:offset+len(x)]
        else:
            comparison = manual_convolution(x, taps)[:len(x)]
        metrics["manual_convolution_max_error"] = np.max(abs(y-comparison))
    result = {"filtered": y, "residual": residual, "metrics": metrics}
    if rec.spacing is not None and (taps is not None or sos is not None):
        diagnostic = response(taps, 1/rec.spacing, sos, zero_phase and sos is not None)
        if centered:
            delay = (width-1)/2
            diagnostic["phase_rad"] += 2*np.pi*diagnostic["frequency"]*rec.spacing*delay
            diagnostic["group_delay_samples"] -= delay
        result["response"] = diagnostic
    else:
        result["local_deviation"] = abs(residual)
        result["diagnostic"] = ("Non-LTI. No single H(f)." if taps is None and sos is None
                                else "Unverified axis spacing. No calibrated H(f).")
    return result


def spectrum(rec, x, method="fft", window="hann", nfft=None, nperseg=128, overlap=.5):
    capability(rec.dataset, method)
    if rec.spacing is None or not np.isfinite(x).all() or len(x) < 2:
        raise ValueError("Spectrum requires finite data on a verified regular axis")
    if method == "stft" and rec.unit != "s":
        raise ValueError("STFT requires a verified time axis")
    fs = 1/rec.spacing
    size = len(x)
    nfft = nfft or size
    if nfft < size or nfft > 262144:
        raise ValueError("FFT size must be between data length and 262144")
    result = {"frequency_unit": FREQUENCY[rec.unit], "df": fs/size}
    win = "boxcar" if window == "rectangular" else window
    if method == "fft":
        weights = signal.get_window(win, size)
        weighted = x*weights
        transform = np.fft.fft(weighted, nfft)
        amplitude = abs(transform[:nfft//2+1])/weights.sum()
        amplitude[1:(-1 if nfft % 2 == 0 else None)] *= 2
        result.update(frequency=np.fft.rfftfreq(nfft, rec.spacing), amplitude=amplitude,
                      grid_spacing=fs/nfft, energy_time=float(weighted @ weighted),
                      energy_frequency=float(np.sum(abs(transform)**2)/nfft))
        result["parseval_absolute_error"] = abs(result["energy_frequency"]-result["energy_time"])
        trial = weighted[:min(128, size)]
        result["manual_dft_check_samples"] = len(trial)
        result["manual_dft_max_error"] = np.max(abs(manual_dft(trial)-np.fft.fft(trial)))
    else:
        nperseg = min(int(nperseg), size)
        if nperseg < 2 or not 0 <= overlap < 1:
            raise ValueError("Invalid segment length or overlap")
        noverlap = int(nperseg*overlap)
        result.update(df=fs/nperseg, grid_spacing=fs/nperseg)
        if method == "welch":
            f, power = signal.welch(x, fs, window=win, nperseg=nperseg, noverlap=noverlap)
            result.update(frequency=f, power=power)
        elif method == "stft":
            f, t, z = signal.stft(x, fs, window=win, nperseg=nperseg, noverlap=noverlap)
            result.update(frequency=f, time=t, power=20*np.log10(np.maximum(abs(z), 1e-12)))
    return result


def manual_dft(x):
    x = np.asarray(x)
    return np.exp(-2j*np.pi*np.outer(np.arange(len(x)), np.arange(len(x)))/len(x)) @ x


def features(rec, x):
    capability(rec.dataset, "features")
    if not np.isfinite(x).all() or len(x) < 2:
        raise ValueError("Features require finite data")
    step, accepted = axis_segments(rec)
    derivatives = np.divide(np.diff(x), step, out=np.full(len(step), np.nan), where=accepted)
    out = dict(mean=np.mean(x), std=np.std(x), minimum=np.min(x), maximum=np.max(x),
               delta=x[-1]-x[0], auc=axis_auc(rec, x),
               max_abs_derivative=np.nanmax(abs(derivatives)) if np.isfinite(derivatives).any() else None)
    if rec.spacing is not None:
        f, p = signal.periodogram(x, fs=1/rec.spacing)
        power = p.sum()
        out.update(dominant_frequency=f[np.argmax(p)] if power > 0 else None,
                   spectral_centroid=(f@p)/power if power > 0 else None,
                   low_band_power=trapezoid(p[:max(2, len(f)//2)], f[:max(2, len(f)//2)]))
        for i, value in enumerate(np.fft.rfft(x)[:4]/len(x)):
            out[f"dft_{i}_real"] = value.real
            out[f"dft_{i}_imag"] = value.imag
    return out

