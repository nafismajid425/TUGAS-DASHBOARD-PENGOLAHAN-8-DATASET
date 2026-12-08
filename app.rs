use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};

use eframe::egui::{self, Color32, RichText, Ui};
use serde_json::{json, Value};

use crate::{
    components as widgets,
    icons::{DATASETS, MODULES},
    theme,
};

#[derive(Default)]
struct WorkerLink {
    tx: Option<Sender<Value>>,
    rx: Option<Receiver<Value>>,
}

impl WorkerLink {
    fn start(&mut self, ctx: egui::Context) {
        let (request_tx, request_rx) = mpsc::channel::<Value>();
        let (response_tx, response_rx) = mpsc::channel();
        self.tx = Some(request_tx);
        self.rx = Some(response_rx);
        std::thread::spawn(move || {
            let result = (|| -> Result<(), String> {
                let app_dir = std::env::current_exe()
                    .ok()
                    .and_then(|path| path.parent().map(std::path::Path::to_path_buf))
                    .filter(|dir| dir.join("worker.py").is_file())
                    .unwrap_or(std::env::current_dir().map_err(|error| error.to_string())?);
                let python = std::env::var_os("ENOSE_PYTHON").unwrap_or_else(|| {
                    let configured = std::fs::read_to_string(app_dir.join("python-runtime.txt"))
                        .ok()
                        .map(|value| std::path::PathBuf::from(value.trim()))
                        .filter(|path| path.is_absolute() && path.is_file());
                    configured
                        .into_iter()
                        .chain([
                            app_dir.join(".venv/Scripts/python.exe"),
                            app_dir.join("../../work/venv/Scripts/python.exe"),
                        ])
                        .find(|p| p.is_file())
                        .map_or_else(|| "python".into(), |p| p.into_os_string())
                });
                let script = std::env::var_os("ENOSE_WORKER")
                    .unwrap_or_else(|| app_dir.join("worker.py").into_os_string());
                let mut cmd = Command::new(python);
                cmd.arg("-B").arg("-u").arg(script);
                if let Some(root) = std::env::var_os("ENOSE_DATASETS") {
                    cmd.arg(root);
                }
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    cmd.creation_flags(0x0800_0000);
                }
                let mut proc = cmd
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::inherit())
                    .spawn()
                    .map_err(|err| err.to_string())?;
                let mut input = proc.stdin.take().ok_or("Missing worker input")?;
                let mut output = BufReader::new(proc.stdout.take().ok_or("Missing worker output")?);
                for request in request_rx {
                    writeln!(input, "{request}").map_err(|err| err.to_string())?;
                    input.flush().map_err(|err| err.to_string())?;
                    let mut line = String::new();
                    if output.read_line(&mut line).map_err(|err| err.to_string())? == 0 {
                        return Err("Python worker exited".into());
                    }
                    let mut response: Value =
                        serde_json::from_str(&line).map_err(|err| err.to_string())?;
                    response["op"] = request["op"].clone();
                    response_tx.send(response).map_err(|err| err.to_string())?;
                    ctx.request_repaint();
                }
                let _ = proc.kill();
                let _ = proc.wait();
                Ok(())
            })();
            if let Err(error) = result {
                let _ = response_tx.send(json!({"fatal": error}));
                ctx.request_repaint();
            }
        });
    }
}

pub struct LabApp {
    worker: WorkerLink,
    first_frame: bool,
    export_panel: crate::export_panel::ExportPanel,
    palette: theme::Palette,
    connected: bool,
    loading: String,
    error: String,
    generation: u64,
    id: u64,
    page: usize,
    dataset: usize,
    recording: usize,
    modules_visible: bool,
    right: bool,
    search: String,
    explorer_mode: String,
    inventory: Value,
    record: Value,
    result: Value,
    ranking: Value,
    channel: String,
    other: String,
    filter: String,
    width: i64,
    cutoff: f64,
    high: f64,
    order: i64,
    kind: String,
    zero_phase: bool,
    baseline: String,
    baseline_points: i64,
    gap: i64,
    pre_detrend: bool,
    phase_enabled: bool,
    phases: [i64; 3],
    kernel: String,
    mode: String,
    boundary: String,
    operation: String,
    weight: f64,
    frequency: String,
    analysis_source: String,
    window: String,
    nfft: i64,
    nperseg: i64,
    overlap: f64,
    target: String,
    model: String,
    drift: String,
}

impl Default for LabApp {
    fn default() -> Self {
        Self {
            worker: WorkerLink::default(),
            first_frame: true,
            export_panel: crate::export_panel::ExportPanel::default(),
            palette: theme::Palette::default(),
            connected: false,
            loading: "Starting Python".into(),
            error: String::new(),
            generation: 0,
            id: 0,
            page: 5,
            dataset: 0,
            recording: 0,
            modules_visible: true,
            right: true,
            search: String::new(),
            explorer_mode: "Channel".into(),
            inventory: Value::Null,
            record: Value::Null,
            result: Value::Null,
            ranking: Value::Null,
            channel: String::new(),
            other: String::new(),
            filter: "moving_average".into(),
            width: 5,
            cutoff: 0.003,
            high: 0.006,
            order: 4,
            kind: "lowpass".into(),
            zero_phase: false,
            baseline: "none".into(),
            baseline_points: 5,
            gap: 3,
            pre_detrend: false,
            phase_enabled: false,
            phases: [0; 3],
            kernel: "0.25,0.5,0.25".into(),
            mode: "same".into(),
            boundary: "reflect".into(),
            operation: "+".into(),
            weight: 0.5,
            frequency: "fft".into(),
            analysis_source: "Cleaned".into(),
            window: "hann".into(),
            nfft: 0,
            nperseg: 128,
            overlap: 0.5,
            target: String::new(),
            model: "ridge".into(),
            drift: "additive".into(),
        }
    }
}

impl LabApp {
    fn request(&mut self, op: &str) {
        self.id += 1;
        let request = json!({
            "op": op, "id": self.id, "dataset_generation": self.generation,
            "dataset": DATASETS[self.dataset].0, "recording": self.recording,
            "channel": self.channel, "other_channel": self.other, "filter": self.filter,
            "width": self.width, "cutoff": self.cutoff, "high": self.high, "order": self.order,
            "kind": self.kind, "zero_phase": self.zero_phase, "baseline": self.baseline,
            "baseline_points": self.baseline_points, "gap": self.gap, "pre_detrend": self.pre_detrend,
            "phase_enabled": self.phase_enabled, "preparation_end": self.phases[0],
            "baseline_end": self.phases[1], "exposure_end": self.phases[2],
            "kernel": self.kernel, "mode": self.mode, "boundary": self.boundary,
            "operation": self.operation, "weight": self.weight, "window": self.window,
            "nfft": (self.nfft > 0).then_some(self.nfft), "nperseg": self.nperseg,
            "overlap": self.overlap, "analysis_source": self.analysis_source, "target": self.target, "model": self.model, "drift": self.drift
        });
        if self
            .worker
            .tx
            .as_ref()
            .is_some_and(|tx| tx.send(request).is_ok())
        {
            self.loading = format!("Running {op}");
            self.error.clear();
        }
    }

    fn select_dataset(&mut self, selected: usize) {
        self.dataset = selected;
        self.generation += 1;
        self.recording = 0;
        self.channel.clear();
        self.other.clear();
        self.search.clear();
        self.phase_enabled = false;
        self.record = Value::Null;
        self.inventory = Value::Null;
        self.result = Value::Null;
        self.ranking = Value::Null;
        self.filter = "moving_average".into();
        self.frequency = "fft".into();
        self.request("load");
    }

    fn poll(&mut self) {
        loop {
            let Some(msg) = self.worker.rx.as_ref().and_then(|rx| rx.try_recv().ok()) else {
                break;
            };
            if let Some(error) = msg["fatal"].as_str() {
                self.connected = false;
                self.loading.clear();
                self.error = error.to_owned();
                continue;
            }
            if msg["dataset_generation"].as_u64() != Some(self.generation)
                || msg["id"].as_u64() != Some(self.id)
            {
                continue;
            }
            self.loading.clear();
            if let Some(error) = msg["error"].as_str() {
                self.error = error.to_owned();
                continue;
            }
            let value = msg["data"].clone();
            match msg["op"].as_str() {
                Some("hello") => {
                    self.connected = true;
                    self.select_dataset(self.dataset);
                }
                Some("load") => {
                    self.target = value["targets"][0].as_str().unwrap_or_default().into();
                    self.model = if self.target == "label" {
                        "knn"
                    } else {
                        "ridge"
                    }
                    .into();
                    self.inventory = value;
                    self.request("record");
                }
                Some("record") => {
                    if self.frequency == "stft" && value["hz_verified"].as_bool() != Some(true) {
                        self.frequency = "fft".into();
                    }
                    if (self.filter.starts_with("fir_") || self.filter == "butterworth")
                        && value["hz_verified"].as_bool() != Some(true)
                    {
                        self.filter = "moving_average".into();
                    }
                    self.channel = value["channel"].as_str().unwrap_or_default().into();
                    if self.other.is_empty() {
                        self.other = value["channels"][1]
                            .as_str()
                            .unwrap_or(&self.channel)
                            .into();
                    }
                    self.record = value;
                    if let Some(op) = self.page_op().map(str::to_owned) {
                        if matches!(self.page, 4..=7 | 9) && self.allowed(&op) {
                            self.request(&op);
                        }
                    }
                }
                Some("compare") if self.page == 5 => self.ranking = value["ranking"].clone(),
                op if self.page_op() == op => self.result = value,
                _ => {}
            }
        }
    }

    fn page_op(&self) -> Option<&str> {
        match self.page {
            1 | 2 => Some("record"),
            3 => Some("operations"),
            4 => Some("convolve"),
            5 => Some("filter"),
            6 => Some(&self.frequency),
            7 => Some("features"),
            8 => Some("pca"),
            9 => Some("dataset"),
            10 => Some("drift"),
            11 => Some("model"),
            12 => Some("validate"),
            13 => Some("export"),
            _ => None,
        }
    }

    fn allowed(&self, op: &str) -> bool {
        let regular = !matches!(op, "fft" | "welch" | "stft")
            || self.record.is_null()
            || self.record["spacing"].is_number();
        regular && self.inventory["capabilities"][op].as_bool().unwrap_or(true)
    }

    fn navigate(&mut self, page: usize) {
        self.page = page;
        self.result = Value::Null;
        self.error.clear();
        if self.connected && self.loading.is_empty() && matches!(page, 4..=7 | 9 | 12) {
            if let Some(op) = self
                .page_op()
                .filter(|op| self.allowed(op))
                .map(str::to_owned)
            {
                self.request(&op);
            }
        }
    }

    fn header(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("header")
            .frame(
                egui::Frame::new()
                    .fill(theme::CONSOLE)
                    .inner_margin(egui::Margin::symmetric(15, 9)),
            )
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    crate::icons::draw(ui, 14, 24.);
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("E-Nose Signal Variations")
                                .size(20.)
                                .strong()
                                .color(theme::NAVY),
                        );
                        ui.label(
                            RichText::new("Signal Console")
                                .size(12.)
                                .color(Color32::from_rgb(70, 102, 128)),
                        );
                    });
                    ui.separator();
                    ui.label(RichText::new("Dataset").strong().color(theme::NAVY));
                    let mut dataset = self.dataset;
                    egui::ComboBox::from_id_salt("dataset")
                        .width(142.)
                        .selected_text(DATASETS[self.dataset].1)
                        .show_ui(ui, |ui| {
                            for (i, (_, name)) in DATASETS.iter().enumerate() {
                                ui.selectable_value(&mut dataset, i, *name);
                            }
                        });
                    if dataset != self.dataset && self.connected {
                        self.select_dataset(dataset);
                    }
                    ui.label(RichText::new("Recording").strong().color(theme::NAVY));
                    self.recording_selector(ui);
                    ui.separator();
                    crate::icons::status(ui, self.connected);
                    ui.label(
                        RichText::new(if self.connected {
                            "Backend connected"
                        } else {
                            "Python backend"
                        })
                        .color(if self.connected {
                            theme::AQUA
                        } else {
                            theme::NAVY
                        }),
                    );
                    let before = self.palette;
                    egui::ComboBox::from_id_salt("palette")
                        .width(61.)
                        .selected_text(self.palette.name())
                        .show_ui(ui, |ui| {
                            for palette in theme::Palette::OPTIONS {
                                ui.selectable_value(&mut self.palette, palette, palette.name());
                            }
                        })
                        .response
                        .on_hover_text("Dashboard color theme");
                    if before != self.palette {
                        theme::apply(ctx, self.palette);
                    }
                    if !self.connected
                        && self.loading.is_empty()
                        && ui.button("Reconnect").clicked()
                    {
                        self.worker.start(ctx.clone());
                        self.request("hello");
                    }
                    ui.toggle_value(&mut self.modules_visible, "Modules");
                    ui.toggle_value(&mut self.right, "Inspector");
                });
            });
    }

    fn module_dock(&mut self, ctx: &egui::Context) {
        const LABELS: [&str; 14] = [
            "Overview",
            "Dataset",
            "Quality",
            "Operations",
            "Convolution",
            "Filters",
            "Frequency",
            "Features",
            "PCA",
            "Dataset Details",
            "Drift",
            "Classification",
            "Validation",
            "Export",
        ];
        egui::TopBottomPanel::bottom("module_dock")
            .frame(
                egui::Frame::new()
                    .fill(theme::CONSOLE)
                    .inner_margin(egui::Margin::symmetric(12, 7)),
            )
            .show(ctx, |ui| {
                let mut delta = 0.;
                ui.horizontal(|ui| {
                    if ui.button("‹").on_hover_text("Previous modules").clicked() {
                        delta = 240.;
                    }
                    if ui.button("›").on_hover_text("More modules").clicked() {
                        delta = -240.;
                    }
                    egui::ScrollArea::horizontal()
                        .id_salt("module_strip")
                        .show(ui, |ui| {
                            if delta != 0. {
                                ui.scroll_with_delta(egui::vec2(delta, 0.));
                            }
                            ui.horizontal(|ui| {
                                for (page, label) in LABELS.iter().enumerate() {
                                    let selected = self.page == page;
                                    let fill = if selected {
                                        theme::ACTION
                                    } else {
                                        Color32::from_rgb(245, 251, 255)
                                    };
                                    let border = if selected {
                                        theme::AQUA
                                    } else {
                                        Color32::from_rgb(169, 197, 220)
                                    };
                                    let button = egui::Button::new(
                                        RichText::new(*label).strong().color(theme::NAVY),
                                    )
                                    .fill(fill)
                                    .stroke(egui::Stroke::new(1., border))
                                    .corner_radius(egui::CornerRadius::same(6))
                                    .min_size(egui::vec2(84., 29.));
                                    if ui.add(button).on_hover_text(MODULES[page].1).clicked()
                                        && !selected
                                    {
                                        self.navigate(page);
                                    }
                                }
                            });
                        });
                });
            });
    }

    fn console_metrics(&self, ui: &mut Ui) {
        let spacing = self.record["spacing"].as_f64().map_or_else(
            || "—".into(),
            |n| {
                let unit = self.record["axis_unit"].as_str().unwrap_or_default();
                format!("{n} {unit}")
            },
        );
        let format_metric = |key: &str, precision| {
            self.result["metrics"][key]
                .as_f64()
                .map_or_else(|| "—".into(), |x| format!("{x:.precision$}"))
        };
        let metrics = [
            (
                "Sensor",
                if self.channel.is_empty() {
                    "—".into()
                } else {
                    self.channel.clone()
                },
            ),
            ("Interval", spacing),
            ("RMSE", format_metric("residual_rmse", 4)),
            (
                "Peak shift (samples)",
                format_metric("peak_shift_samples", 0),
            ),
        ];
        egui::Frame::new()
            .fill(Color32::from_rgb(225, 241, 252))
            .stroke(egui::Stroke::new(1., theme::PANEL_EDGE))
            .corner_radius(8.)
            .inner_margin(egui::Margin::symmetric(12, 9))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.columns(4, |columns| {
                    for ((label, value), column) in metrics.iter().zip(columns.iter_mut()) {
                        column.horizontal_wrapped(|ui| {
                            ui.strong(*label);
                            ui.label(value);
                        });
                    }
                });
            });
    }

    fn recording_selector(&mut self, ui: &mut Ui) {
        let records: Vec<&str> = self.inventory["recordings"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let mut idx = self.recording;
        egui::ComboBox::from_id_salt("recording")
            .width(155.)
            .selected_text(records.get(idx).copied().unwrap_or("—"))
            .show_ui(ui, |ui| {
                ui.text_edit_singleline(&mut self.search);
                egui::ScrollArea::vertical()
                    .max_height(260.)
                    .show(ui, |ui| {
                        for (i, name) in records.iter().enumerate() {
                            if name.to_lowercase().contains(&self.search.to_lowercase()) {
                                ui.selectable_value(&mut idx, i, *name);
                            }
                        }
                    });
            });
        if idx != self.recording {
            self.recording = idx;
            self.phase_enabled = false;
            self.channel.clear();
            self.other.clear();
            self.ranking = Value::Null;
            self.result = Value::Null;
            self.request("record");
        }
    }

    fn inspector(&mut self, ui: &mut Ui) {
        egui::Frame::new()
            .fill(Color32::from_rgb(225, 241, 252))
            .corner_radius(6.)
            .inner_margin(10.)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.heading("Inspector");
            });
        let channel_value = self.record["channels"].clone();
        let channels: Vec<&str> = channel_value
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        ui.strong("Sensor");
        if widgets::choices(ui, "channel", &mut self.channel, &channels) {
            self.result = Value::Null;
            self.ranking = Value::Null;
            self.request("record");
        }
        ui.separator();
        match self.page {
            1 => {
                widgets::choices(
                    ui,
                    "display",
                    &mut self.explorer_mode,
                    &["Channel", "Overlay", "Stacked", "Raw table"],
                );
            }
            2 => {
                ui.label("Baseline correction");
                widgets::choices(
                    ui,
                    "baseline",
                    &mut self.baseline,
                    &["none", "difference", "relative", "zscore"],
                );
                ui.add(
                    egui::DragValue::new(&mut self.baseline_points)
                        .range(1..=10_000)
                        .prefix("Baseline points "),
                );
                ui.add(
                    egui::DragValue::new(&mut self.gap)
                        .range(0..=50)
                        .prefix("Max gap "),
                );
                ui.checkbox(&mut self.pre_detrend, "Linear detrend");
                ui.checkbox(&mut self.phase_enabled, "Set phase boundaries");
                if self.phase_enabled {
                    for (bound, phase) in self.phases.iter_mut().zip([
                        "Preparation end ",
                        "Baseline end ",
                        "Exposure end ",
                    ]) {
                        ui.add(egui::DragValue::new(bound).range(0..=100_000).prefix(phase));
                    }
                    ui.small("Enter sample indices in order");
                }
            }
            3 => {
                widgets::choices(
                    ui,
                    "operation",
                    &mut self.operation,
                    &["+", "-", "*", "weighted", "diff"],
                );
                widgets::choices(ui, "other", &mut self.other, &channels);
                if self.operation == "weighted" {
                    ui.add(egui::Slider::new(&mut self.weight, 0.0..=1.0).text("Weight"));
                }
            }
            4 => {
                ui.label("Kernel (comma-separated)");
                ui.text_edit_singleline(&mut self.kernel);
                widgets::choices(ui, "mode", &mut self.mode, &["full", "same", "valid"]);
                widgets::choices(
                    ui,
                    "boundary",
                    &mut self.boundary,
                    &["zero", "reflect", "edge"],
                );
            }
            5 | 13 => {
                let mut filters = vec![
                    "moving_average",
                    "gaussian",
                    "savgol",
                    "detrend",
                    "median",
                    "hampel",
                    "trimmed_mean",
                ];
                if self.allowed("hz_filter") && self.record["hz_verified"].as_bool() == Some(true) {
                    filters.extend(["fir_lowpass", "fir_highpass", "fir_bandpass", "butterworth"]);
                }
                let label = |method: &str| match method {
                    "moving_average" => "Moving average",
                    "gaussian" => "Gaussian",
                    "savgol" => "Savitzky–Golay",
                    "detrend" => "Linear detrend",
                    "median" => "Median",
                    "hampel" => "Hampel",
                    "trimmed_mean" => "Trimmed mean",
                    "fir_lowpass" => "FIR low-pass",
                    "fir_highpass" => "FIR high-pass",
                    "fir_bandpass" => "FIR band-pass",
                    _ => "Butterworth",
                };
                ui.strong("Filter");
                egui::ComboBox::from_id_salt("filter")
                    .width(ui.available_width().max(80.) - 12.)
                    .selected_text(label(&self.filter))
                    .show_ui(ui, |ui| {
                        for method in filters {
                            ui.selectable_value(&mut self.filter, method.to_owned(), label(method));
                        }
                    });
                ui.strong("Window");
                ui.add(
                    egui::DragValue::new(&mut self.width)
                        .range(3..=1001)
                        .speed(2),
                );
                if self.filter == "butterworth" {
                    widgets::choices(
                        ui,
                        "kind",
                        &mut self.kind,
                        &["lowpass", "highpass", "bandpass"],
                    );
                    ui.add(
                        egui::DragValue::new(&mut self.order)
                            .range(1..=20)
                            .prefix("Order "),
                    );
                    ui.checkbox(&mut self.zero_phase, "Offline zero phase");
                }
                if self.filter.starts_with("fir_") || self.filter == "butterworth" {
                    ui.add(
                        egui::DragValue::new(&mut self.cutoff)
                            .speed(0.0001)
                            .prefix("Cutoff Hz "),
                    );
                    if self.filter == "fir_bandpass" || self.kind == "bandpass" {
                        ui.add(
                            egui::DragValue::new(&mut self.high)
                                .speed(0.0001)
                                .prefix("Upper Hz "),
                        );
                    }
                }
            }
            6 => {
                ui.label(format!("Analysis input · {}", self.filter));
                widgets::choices(
                    ui,
                    "analysis_source",
                    &mut self.analysis_source,
                    &["Cleaned", "Filtered"],
                );
                let mut modes = vec!["fft"];
                if self.allowed("welch") {
                    modes.push("welch");
                }
                if self.allowed("stft") && self.record["hz_verified"].as_bool() == Some(true) {
                    modes.push("stft");
                }
                widgets::choices(ui, "frequency", &mut self.frequency, &modes);
                widgets::choices(
                    ui,
                    "window",
                    &mut self.window,
                    &["hann", "hamming", "blackman", "rectangular"],
                );
                if self.frequency == "fft" {
                    ui.add(
                        egui::DragValue::new(&mut self.nfft)
                            .range(0..=262144)
                            .prefix("NFFT "),
                    );
                    ui.small("0 uses the data length");
                } else {
                    ui.add(
                        egui::DragValue::new(&mut self.nperseg)
                            .range(2..=4096)
                            .prefix("Segment "),
                    );
                    ui.add(egui::Slider::new(&mut self.overlap, 0.0..=0.95).text("Overlap"));
                }
            }
            7 => {
                ui.label(format!("Analysis input · {}", self.filter));
                widgets::choices(
                    ui,
                    "feature_source",
                    &mut self.analysis_source,
                    &["Cleaned", "Filtered"],
                );
            }
            10 => {
                widgets::choices(
                    ui,
                    "drift",
                    &mut self.drift,
                    &["ratio", "additive", "affine"],
                );
            }
            11 => {
                let options = self.inventory["targets"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>();
                widgets::choices(ui, "target", &mut self.target, &options);
                let methods: &[&str] = if self.target == "label" {
                    &["lda", "knn"]
                } else {
                    &["ridge"]
                };
                widgets::choices(ui, "model", &mut self.model, methods);
            }
            _ => {}
        }
        if let Some(op) = self.page_op().map(str::to_owned) {
            let enabled = self.connected
                && self.loading.is_empty()
                && self.allowed(&op)
                && (!self.record.is_null() || op == "validate");
            if ui
                .add_enabled(
                    enabled,
                    egui::Button::new(
                        RichText::new(if self.page == 13 {
                            "Export files"
                        } else {
                            "Run analysis"
                        })
                        .color(theme::NAVY)
                        .strong(),
                    )
                    .fill(theme::ACTION)
                    .min_size(egui::vec2(ui.available_width(), 34.)),
                )
                .clicked()
            {
                self.request(&op);
            }
            if !self.allowed(&op) {
                ui.label(if matches!(op.as_str(), "fft" | "welch" | "stft") {
                    "This analysis requires verified, evenly spaced samples."
                } else {
                    "Unavailable for this dataset"
                });
            }
            if self.page == 5
                && ui
                    .add_enabled(enabled, egui::Button::new("Compare filters"))
                    .clicked()
            {
                self.request("compare");
            }
        }
        ui.separator();
        ui.strong("Signal Metrics");
        widgets::table(ui, "inspector_metrics", &self.result["metrics"]);
        ui.small(format!(
            "Sample interval  {}",
            widgets::value_text(&self.record["spacing"])
        ));
    }

    fn overview(&mut self, ui: &mut Ui) {
        ui.label("Sistem Pengolahan Sinyal · Teknik Instrumentasi · Vokasi ITS");
        ui.label("Ahmad Radhy, S.Si., M.Si.");
        ui.add_space(15.);
        egui::Grid::new("overview_cards")
            .num_columns(2)
            .spacing([14., 12.])
            .show(ui, |ui| {
                for (i, (_, title)) in DATASETS.iter().enumerate() {
                    theme::card([self.palette.surface(), theme::MINT, theme::LAVENDER][i % 3])
                        .show(ui, |ui| {
                            ui.set_min_width(172.);
                            if ui.button(format!("{:02}  {title}", i + 1)).clicked()
                                && self.connected
                            {
                                self.select_dataset(i);
                            }
                        });
                    if i % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
        ui.add_space(18.);
        ui.horizontal_wrapped(|ui| {
            for (i, name) in [(1, "Raw"), (2, "Clean"), (5, "Filter"), (6, "Analyze")] {
                if ui.button(name).clicked() {
                    self.navigate(i);
                }
            }
        });
    }

    fn workspace(&mut self, ui: &mut Ui) {
        if self.page != 5 {
            ui.label(
                RichText::new(MODULES[self.page].1)
                    .size(24.)
                    .strong()
                    .color(self.palette.accent()),
            );
            ui.add_space(4.);
        }
        if !self.error.is_empty() {
            ui.colored_label(Color32::from_rgb(153, 32, 40), &self.error);
        }
        if !self.loading.is_empty() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(&self.loading);
            });
        }
        if self.page == 0 {
            self.overview(ui);
            return;
        }
        if self.result.is_null() && self.loading.is_empty() && self.error.is_empty() {
            let hint = match self.page {
                3 => Some("Choose the second channel and operation in Inspector, then select Run analysis."),
                8 => Some("Select Run analysis in Inspector to calculate PCA for the active dataset."),
                10 if self.allowed("drift") => Some("Choose a compensation method in Inspector, then select Run analysis."),
                11 if self.allowed("model") => Some("Choose a target and model in Inspector, then select Run analysis."),
                13 => Some("Choose a filter in Inspector, then select Export files."),
                _ => None,
            };
            if let Some(hint) = hint {
                ui.label(hint);
                if !self.right && ui.button("Show Inspector").clicked() {
                    self.right = true;
                }
            }
        }
        let rec = &self.record;
        let result = &self.result;
        let axis = &rec["axis"];
        let unit = rec["axis_unit"].as_str().unwrap_or("Axis");
        let unit = if unit == "timestamp" {
            "Elapsed timestamp (s)"
        } else {
            unit
        };
        let r = |name, color, x, y| (name, color, widgets::pairs(x, y));
        match self.page {
            1 | 2 => {
                if self.page == 1 && self.explorer_mode == "Raw table" {
                    egui::Grid::new("raw_table").striped(true).show(ui, |ui| {
                        ui.strong(unit);
                        ui.strong(&self.channel);
                        ui.end_row();
                        for point in widgets::pairs(axis, &rec["raw"]).into_iter().take(250) {
                            ui.label(format!("{:.4}", point[0]));
                            ui.label(format!("{:.6}", point[1]));
                            ui.end_row();
                        }
                    });
                } else if self.page == 1
                    && matches!(self.explorer_mode.as_str(), "Overlay" | "Stacked")
                {
                    if let Some(overlay) = rec["overlay"].as_object() {
                        let lines = overlay
                            .iter()
                            .enumerate()
                            .map(|(i, (k, v))| {
                                (
                                    k.as_str(),
                                    [theme::BLUE, theme::FILTER, theme::PURPLE, theme::RESIDUAL]
                                        [i % 4],
                                    widgets::pairs(axis, v),
                                )
                            })
                            .collect::<Vec<_>>();
                        if self.explorer_mode == "Stacked" {
                            for line in lines {
                                widgets::chart(
                                    ui,
                                    line.0,
                                    unit,
                                    std::slice::from_ref(&line),
                                    false,
                                    true,
                                );
                            }
                        } else {
                            widgets::chart(ui, "Multichannel overlay", unit, &lines, false, false);
                        }
                    }
                } else {
                    let markers = rec["phases"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .skip(1)
                        .filter_map(|p| Some((p["phase"].as_str()?, p["axis_start"].as_f64()?)))
                        .collect::<Vec<_>>();
                    widgets::chart_with_markers(
                        ui,
                        "Raw and cleaned signal",
                        unit,
                        &[
                            r("Raw", theme::RAW, axis, &rec["raw"]),
                            r("Cleaned", theme::CLEAN, axis, &rec["cleaned"]),
                        ],
                        (false, false),
                        &markers,
                    );
                }
                ui.small(rec["source"].as_str().unwrap_or_default());
                if let Some(phases) = rec["phases"].as_array() {
                    ui.label("Phases · sample ranges");
                    for phase in phases {
                        ui.label(format!(
                            "{}  {}–{}",
                            widgets::value_text(&phase["phase"]),
                            widgets::value_text(&phase["start"]),
                            widgets::value_text(&phase["end_exclusive"])
                        ));
                    }
                }
                ui.collapsing("Sampling provenance", |ui| {
                    widgets::table(ui, "sampling", &rec["sampling"])
                });
                widgets::table(ui, "audit", &rec["audit"]);
                ui.label(format!(
                    "Repeated rows  {}",
                    widgets::value_text(&rec["n_duplicate_rows"])
                ));
            }
            3 | 4 => {
                widgets::chart(
                    ui,
                    "Operation output",
                    unit,
                    &[
                        r("Input", theme::RAW, axis, &rec["cleaned"]),
                        r(
                            "Output",
                            theme::FILTER,
                            &result["output_axis"],
                            &result["output"],
                        ),
                    ],
                    false,
                    false,
                );
                widgets::table(ui, "output_values", result);
                self.response(ui);
            }
            5 => {
                self.console_metrics(ui);
                let source = if result["axis"].is_array() {
                    result
                } else {
                    rec
                };
                let source_axis = &source["axis"];
                let traces = [
                    r("Raw", theme::RAW, source_axis, &source["raw"]),
                    r("Cleaned", theme::CLEAN, source_axis, &source["cleaned"]),
                    r(
                        "Filtered",
                        theme::FILTER,
                        &result["axis"],
                        &result["filtered"],
                    ),
                ];
                let residual = r(
                    "Cleaned − filtered",
                    theme::RESIDUAL,
                    &result["axis"],
                    &result["residual"],
                );
                widgets::console_charts(ui, unit, &traces, residual);
                self.response(ui);
                if let Some(note) = result["diagnostic"].as_str() {
                    ui.label(note);
                    widgets::chart(
                        ui,
                        "Local deviation",
                        unit,
                        &[r(
                            "|x − y|",
                            theme::RESIDUAL,
                            axis,
                            &result["local_deviation"],
                        )],
                        false,
                        true,
                    );
                }
                if let Some(rows) = self.ranking.as_array() {
                    ui.heading("Adaptive comparison");
                    let data = Value::Array(
                        rows.iter()
                            .map(|row| {
                                json!([
                                    row["method"],
                                    row["score"],
                                    row["roughness_ratio"],
                                    row["peak_amplitude_change_pct"],
                                    row["auc_change_pct"]
                                ])
                            })
                            .collect(),
                    );
                    ui.label("Method · score · roughness ratio · peak change (%) · AUC change (%)");
                    widgets::matrix(ui, "ranking", &data, None);
                }
            }
            6 => {
                let f_unit = result["frequency_unit"].as_str().unwrap_or("Frequency");
                if result["time"].is_array() {
                    spectrogram(ui, result);
                } else {
                    let key = if result["amplitude"].is_array() {
                        "amplitude"
                    } else {
                        "power"
                    };
                    widgets::chart(
                        ui,
                        "Spectrum",
                        f_unit,
                        &[r(key, theme::BLUE, &result["frequency"], &result[key])],
                        false,
                        false,
                    );
                }
                widgets::table(ui, "spectrum_details", result);
            }
            7 => {
                widgets::table(ui, "feature_metadata", result);
                widgets::table(ui, "features", &result["features"]);
            }
            8 => {
                widgets::chart(
                    ui,
                    "PCA scores",
                    "PC1",
                    &[r("PC2", theme::PURPLE, &result["pc1"], &result["pc2"])],
                    true,
                    false,
                );
                widgets::pca_spatial(ui, result);
                let scree = result["variance"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .enumerate()
                    .filter_map(|(i, v)| Some([(i + 1) as f64, v.as_f64()?]))
                    .collect();
                widgets::chart(
                    ui,
                    "Explained variance",
                    "Component",
                    &[("Variance ratio", theme::BLUE, scree)],
                    false,
                    false,
                );
                widgets::matrix(ui, "loadings", &result["loadings"], None);
            }
            9 => {
                widgets::table(ui, "dataset_notes", result);
                if result["gradient"].is_array() {
                    widgets::chart(
                        ui,
                        "Heater response derivative",
                        "Heater voltage (V)",
                        &[r(
                            "dR/dV",
                            theme::FILTER,
                            &result["voltage"],
                            &result["gradient"],
                        )],
                        false,
                        false,
                    );
                }
                if let Some(rows) = result["joined_features"].as_array() {
                    ui.label(format!("Joined feature rows  {}", rows.len()));
                    for row in rows.iter().take(30) {
                        ui.collapsing(
                            format!(
                                "{} / {}",
                                widgets::value_text(&row["sample_id"]),
                                widgets::value_text(&row["label"])
                            ),
                            |ui| widgets::table(ui, "joined", row),
                        );
                    }
                }
            }
            10 => {
                let series = [
                    ("reference", theme::BLUE),
                    ("before", theme::RESIDUAL),
                    ("after", theme::FILTER),
                ]
                .map(|(name, color)| {
                    let points = result[name]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|row| Some([row[0].as_f64()?, row[1].as_f64().unwrap_or(0.)]))
                        .collect();
                    (name, color, points)
                });
                widgets::chart(
                    ui,
                    "Held-out cross-batch drift",
                    "PC1",
                    &series,
                    true,
                    false,
                );
                widgets::table(ui, "drift_metrics", result);
                widgets::matrix(ui, "silhouette", &result["ranking"], None);
            }
            11 => {
                widgets::table(ui, "model_metrics", result);
                if result["confusion"].is_array() {
                    widgets::matrix(
                        ui,
                        "confusion",
                        &result["confusion"],
                        Some(&result["labels"]),
                    );
                } else if result["predicted"].is_array() {
                    widgets::chart(
                        ui,
                        "Grouped predictions",
                        "Observed",
                        &[r(
                            "Predicted",
                            theme::BLUE,
                            &result["observed"],
                            &result["predicted"],
                        )],
                        true,
                        false,
                    );
                }
                if let Some(folds) = result["folds"].as_array() {
                    for (i, fold) in folds.iter().enumerate() {
                        ui.collapsing(format!("Fold {}", i + 1), |ui| {
                            widgets::table(ui, "fold", fold)
                        });
                    }
                }
            }
            12 => {
                widgets::table(ui, "checks", result);
                widgets::table(ui, "convolution_checks", &result["convolution"]);
                if let Some(caps) = result["capabilities"].as_object() {
                    for (dataset, rules) in caps {
                        ui.collapsing(dataset, |ui| widgets::table(ui, "caps", rules));
                    }
                }
            }
            13 => {
                if rec["audit"]["excluded"].as_bool() == Some(true) {
                    ui.label("Kanal ini masih memiliki segmen yang tidak valid. Mengganti jenis filter tidak memperbaiki segmen tersebut.");
                    if ui.button("Periksa di Data Quality").clicked() {
                        self.navigate(2);
                        return;
                    }
                    ui.label("Pilih rekaman atau kanal lain untuk mengekspor hasil filter.");
                }
                self.export_panel.show(ui, result);
            }
            _ => {}
        }
    }

    fn response(&self, ui: &mut Ui) {
        let data = &self.result["response"];
        if data.is_null() {
            return;
        }
        let unit = self.record["frequency_unit"]
            .as_str()
            .unwrap_or("Frequency");
        for (name, key) in [
            ("Magnitude (dB)", "magnitude_db"),
            ("Unwrapped phase (rad)", "phase_rad"),
            ("Group delay (samples)", "group_delay_samples"),
        ] {
            widgets::chart(
                ui,
                name,
                unit,
                &[(
                    name,
                    theme::PURPLE,
                    widgets::pairs(&data["frequency"], &data[key]),
                )],
                false,
                false,
            );
        }
    }
}

fn spectrogram(ui: &mut Ui, data: &Value) {
    ui.strong("STFT spectrogram · dB");
    let Some(rows) = data["power"].as_array() else {
        return;
    };
    let cols = rows.first().and_then(Value::as_array).map_or(0, Vec::len);
    if rows.is_empty() || cols == 0 {
        return;
    }
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 260.), egui::Sense::hover());
    let max = rows
        .iter()
        .flat_map(|row| row.as_array().into_iter().flatten())
        .filter_map(Value::as_f64)
        .fold(f64::NEG_INFINITY, f64::max);
    let stops = [
        [68., 1., 84.],
        [59., 82., 139.],
        [33., 145., 140.],
        [94., 201., 98.],
        [253., 231., 37.],
    ];
    for (i, row) in rows.iter().enumerate() {
        for (j, sample) in row.as_array().into_iter().flatten().enumerate() {
            let v = ((sample.as_f64().unwrap_or(max - 80.) - max + 80.) / 80.).clamp(0., 1.) * 4.;
            let lo = (v as usize).min(3);
            let mix =
                |c| (stops[lo][c] + (v - lo as f64) * (stops[lo + 1][c] - stops[lo][c])) as u8;
            let left = rect.left() + rect.width() * j as f32 / cols as f32;
            let bottom = rect.bottom() - rect.height() * i as f32 / rows.len() as f32;
            let cell = egui::Rect::from_min_max(
                egui::pos2(left, bottom - rect.height() / rows.len() as f32),
                egui::pos2(left + rect.width() / cols as f32, bottom),
            );
            ui.painter()
                .rect_filled(cell, 0., Color32::from_rgb(mix(0), mix(1), mix(2)));
        }
    }
    let last = |k: &str| {
        data[k]
            .as_array()
            .and_then(|a| a.last())
            .and_then(Value::as_f64)
            .unwrap_or(0.)
    };
    ui.label(format!(
        "Time 0–{:.3} s   ·   Frequency 0–{:.5} Hz   ·   {:.1} to {:.1} dB",
        last("time"),
        last("frequency"),
        max - 80.,
        max
    ));
}

impl eframe::App for LabApp {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if self.first_frame {
            self.first_frame = false;
            ctx.request_repaint();
        } else if self.worker.tx.is_none() {
            self.worker.start(ctx.clone());
            self.request("hello");
        }
        self.poll();
        self.header(ctx);
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.small(format!(
                "Rust GUI  ·  Python DSP  ·  {}  ·  {}  ·  {}  ·  {}  ·  {}",
                DATASETS[self.dataset].0,
                self.record["name"].as_str().unwrap_or("—"),
                self.channel,
                self.record["axis_unit"].as_str().unwrap_or("—"),
                if !self.loading.is_empty() {
                    &self.loading
                } else if self.connected {
                    "Ready"
                } else {
                    "Offline"
                }
            ));
        });
        if self.modules_visible {
            self.module_dock(ctx);
        }
        if self.right {
            egui::SidePanel::right("inspector")
                .default_width(255.)
                .min_width(200.)
                .frame(
                    egui::Frame::new()
                        .fill(theme::PANEL)
                        .stroke(egui::Stroke::new(1., theme::PANEL_EDGE))
                        .inner_margin(12.),
                )
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| self.inspector(ui));
                });
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .id_salt(self.page)
                .show(ui, |ui| {
                    egui::Frame::new()
                        .fill(theme::PANEL)
                        .inner_margin(12.)
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            self.workspace(ui);
                        });
                });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restricted_capability_is_reflected() {
        let app = LabApp {
            inventory: json!({"capabilities":{"model": false}}),
            ..LabApp::default()
        };
        assert!(!app.allowed("model"));
    }

    #[test]
    fn every_module_renders_while_worker_is_offline() {
        for page in 0..MODULES.len() {
            let ctx = egui::Context::default();
            theme::configure(&ctx);
            let mut app = LabApp {
                page,
                ..LabApp::default()
            };
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1366., 768.),
                )),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                app.header(ctx);
                app.module_dock(ctx);
                egui::SidePanel::right("test_inspector").show(ctx, |ui| app.inspector(ui));
                egui::CentralPanel::default().show(ctx, |ui| app.workspace(ui));
            });
            assert!(!output.shapes.is_empty(), "page {page}");
        }
    }

    #[test]
    #[ignore = "requires ENOSE_PYTHON and ENOSE_DATASETS"]
    fn real_worker_switches_all_eight_datasets() {
        assert!(std::env::var_os("ENOSE_PYTHON").is_some());
        assert!(std::env::var_os("ENOSE_DATASETS").is_some());
        let mut app = LabApp::default();
        app.worker.start(egui::Context::default());
        fn wait(app: &mut LabApp) {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(150);
            while !app.loading.is_empty() && std::time::Instant::now() < deadline {
                app.poll();
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            assert!(app.loading.is_empty(), "{}", app.loading);
            assert!(app.error.is_empty(), "{}", app.error);
        }
        app.request("hello");
        wait(&mut app);
        assert!(app.connected);
        for (i, (key, _)) in DATASETS.iter().enumerate() {
            app.select_dataset(i);
            wait(&mut app);
            assert!(
                app.inventory["recordings"]
                    .as_array()
                    .is_some_and(|rows| !rows.is_empty()),
                "{key}"
            );
            assert!(app.record["channel"].as_str().is_some(), "{key}");
        }
    }
}
