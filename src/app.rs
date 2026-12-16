use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, vec2, Align, Align2, Color32, FontId, Frame, Label, Layout, Margin, Pos2, RichText,
    Rounding, ScrollArea, Sense, Shape, Stroke, Ui,
};

use crate::cleaner::{self, Candidate, CleanOutcome};
use crate::companion::{self, draw_mascot, Mood};
use crate::model::{SystemMetrics, TempStatus};
use crate::platform;

const BG: Color32 = Color32::from_rgb(10, 16, 30);
const SIDEBAR: Color32 = Color32::from_rgb(8, 13, 25);
const PANEL: Color32 = Color32::from_rgb(17, 26, 46);
const PANEL_ALT: Color32 = Color32::from_rgb(22, 34, 58);
const TRACK: Color32 = Color32::from_rgb(30, 41, 66);
const BORDER: Color32 = Color32::from_rgb(32, 46, 74);
const ACCENT: Color32 = Color32::from_rgb(56, 189, 248);
const ACCENT_SOFT: Color32 = Color32::from_rgb(125, 211, 252);
const ACCENT_DARK: Color32 = Color32::from_rgb(12, 74, 110);
const TEXT: Color32 = Color32::from_rgb(237, 243, 252);
const TEXT_SOFT: Color32 = Color32::from_rgb(203, 213, 231);
const MUTED: Color32 = Color32::from_rgb(139, 155, 181);
const MINT: Color32 = Color32::from_rgb(94, 234, 212);
const AMBER: Color32 = Color32::from_rgb(251, 191, 36);
const RED: Color32 = Color32::from_rgb(248, 113, 113);
const INK: Color32 = Color32::from_rgb(4, 22, 39);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Boost,
    Gauges,
    Fps,
    Settings,
}

impl Tab {
    const ALL: [Tab; 4] = [Tab::Boost, Tab::Gauges, Tab::Fps, Tab::Settings];

    fn label(self) -> &'static str {
        match self {
            Tab::Boost => "Boost",
            Tab::Gauges => "Gauges",
            Tab::Fps => "FPS",
            Tab::Settings => "Settings",
        }
    }
}

pub struct AzureBoostApp {
    tab: Tab,
    metrics: SystemMetrics,
    metrics_rx: Receiver<SystemMetrics>,
    pending: Vec<Candidate>,
    outcome: Option<CleanOutcome>,
    outcome_mood_until: Option<Instant>,
    scan_note: Option<&'static str>,
    tip_turn: usize,
    tip_started: Instant,
    show_tips: bool,
}

impl AzureBoostApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        apply_theme(&cc.egui_ctx);
        Self {
            tab: Tab::Boost,
            metrics: SystemMetrics::default(),
            metrics_rx: platform::spawn_metrics(),
            pending: Vec::new(),
            outcome: None,
            outcome_mood_until: None,
            scan_note: None,
            tip_turn: 0,
            tip_started: Instant::now(),
            show_tips: true,
        }
    }

    fn scan_for_cleanup(&mut self) {
        let processes = platform::snapshot_processes();
        let foreground = platform::foreground_process();
        let candidates = cleaner::select_candidates(
            &processes,
            foreground.as_ref().map(|(pid, _)| *pid),
            platform::current_pid(),
            &platform::windows_dir(),
        );
        if candidates.is_empty() {
            self.pending.clear();
            self.scan_note = Some(if cfg!(windows) {
                "Nothing safe to close right now. I only close apps on my safe list."
            } else {
                "Clean works on Windows only. This preview build has no processes to close."
            });
        } else {
            self.pending = candidates;
            self.scan_note = None;
        }
    }

    fn run_clean(&mut self) {
        let outcome = cleaner::clean_now(&self.pending);
        self.pending.clear();
        self.scan_note = None;
        self.outcome_mood_until = Some(Instant::now() + Duration::from_secs(12));
        self.outcome = Some(outcome);
    }

    fn show_sidebar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            draw_mascot(ui, 46.0, Mood::Calm);
            ui.add_space(2.0);
            ui.vertical(|ui| {
                ui.add_space(5.0);
                ui.label(RichText::new("Azure Boost").size(17.5).strong().color(TEXT));
                ui.label(RichText::new("with Azu").size(12.5).color(MUTED));
            });
        });

        ui.add_space(24.0);
        ui.label(RichText::new("MENU").size(11.0).strong().color(MUTED));
        ui.add_space(4.0);

        for tab in Tab::ALL {
            let selected = self.tab == tab;
            let text = RichText::new(format!("  {}", tab.label()))
                .size(15.0)
                .strong()
                .color(if selected { TEXT } else { TEXT_SOFT });
            let button = egui::Button::new(text)
                .fill(if selected {
                    ACCENT_DARK
                } else {
                    Color32::TRANSPARENT
                })
                .stroke(if selected {
                    Stroke::new(1.0_f32, Color32::from_rgb(14, 116, 144))
                } else {
                    Stroke::NONE
                })
                .rounding(Rounding::same(10.0))
                .min_size(vec2(ui.available_width(), 40.0));
            if ui.add(button).clicked() {
                self.tab = tab;
            }
            ui.add_space(2.0);
        }

        ui.add_space(10.0);
        let (mode_text, mode_color) = if !self.metrics.has_sample {
            ("Reading system...", MUTED)
        } else if self.metrics.has_admin {
            ("Admin mode. Temperatures are on.", MINT)
        } else {
            ("Standard mode. No admin needed.", MUTED)
        };
        ui.add(Label::new(RichText::new(mode_text).size(11.5).color(mode_color)).wrap());

        let spacer = (ui.available_height() - 54.0).max(14.0);
        ui.add_space(spacer);
        ui.separator();
        ui.add_space(4.0);
        ui.label(RichText::new("Made by frz").size(14.0).strong().color(TEXT));
        ui.label(RichText::new("Azure Boost 0.1.0").size(11.5).color(MUTED));
    }

    fn boost_tab(&mut self, ui: &mut Ui) {
        page_header(
            ui,
            "Boost",
            "Free RAM in one click. Only safe apps are touched.",
        );
        self.companion_card(ui);
        ui.add_space(12.0);
        self.clean_card(ui);
        if let Some(outcome) = self.outcome.clone() {
            ui.add_space(12.0);
            last_clean_card(ui, &outcome);
        }
    }

    fn companion_card(&mut self, ui: &mut Ui) {
        let (mut mood, mut line) = companion::status_for(&self.metrics);

        if let Some(until) = self.outcome_mood_until {
            if Instant::now() < until {
                if let Some(outcome) = self.outcome.as_ref() {
                    if outcome.closed.is_empty() {
                        mood = Mood::Calm;
                        line = if outcome.skipped.is_empty() {
                            "Nothing safe to close. Your background is already tidy."
                        } else {
                            "I could not close those apps just now. No harm done."
                        };
                    } else {
                        mood = Mood::Cheer;
                        line = "Nice! I closed a few safe background apps and made some room.";
                    }
                }
            }
        }

        card(ui, |ui| {
            ui.horizontal(|ui| {
                draw_mascot(ui, 92.0, mood);
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.add_space(2.0);
                    ui.label(RichText::new("AZU").size(11.5).strong().color(ACCENT_SOFT));
                    ui.add_space(2.0);
                    ui.add(Label::new(RichText::new(line).size(17.5).strong().color(TEXT)).wrap());
                    if self.show_tips {
                        ui.add_space(7.0);
                        let tip = companion::tip_for(&self.metrics, self.tip_turn);
                        ui.add(Label::new(RichText::new(tip).size(13.0).color(MUTED)).wrap());
                        ui.add_space(5.0);
                        let tip_button = egui::Button::new(
                            RichText::new("Another tip").size(12.5).color(ACCENT_SOFT),
                        )
                        .fill(Color32::TRANSPARENT)
                        .stroke(Stroke::new(1.0_f32, BORDER))
                        .rounding(Rounding::same(8.0))
                        .min_size(vec2(98.0, 26.0));
                        if ui.add(tip_button).clicked() {
                            self.tip_turn = self.tip_turn.wrapping_add(1);
                            self.tip_started = Instant::now();
                        }
                    }
                });
            });
        });
    }

    fn clean_card(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            ui.label(RichText::new("One-click clean").size(19.0).strong().color(TEXT));
            ui.add_space(3.0);
            ui.add(
                Label::new(
                    RichText::new(
                        "I close only known background apps from my safe list. I show you the list before anything closes.",
                    )
                    .size(13.5)
                    .color(MUTED),
                )
                .wrap(),
            );
            ui.add_space(14.0);

            let sampled = self.metrics.has_sample;
            let percent = if sampled { self.metrics.ram_percent() } else { 0.0 };
            let color = if sampled {
                level_color(percent, 70.0, 85.0)
            } else {
                TRACK
            };

            ui.horizontal(|ui| {
                ui.label(RichText::new("RAM NOW").size(11.0).strong().color(MUTED));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if sampled {
                        ui.label(
                            RichText::new(format!("{:.0}%", percent))
                                .size(16.0)
                                .strong()
                                .color(color),
                        );
                    }
                });
            });
            paint_bar(ui, percent / 100.0, color, 10.0);
            ui.add_space(2.0);
            if sampled {
                ui.label(
                    RichText::new(format!(
                        "{:.1} of {:.1} GB used  -  {:.1} GB free",
                        self.metrics.ram_used_mb as f64 / 1024.0,
                        self.metrics.ram_total_mb as f64 / 1024.0,
                        self.metrics.ram_free_mb() as f64 / 1024.0
                    ))
                    .size(12.5)
                    .color(MUTED),
                );
            } else {
                ui.label(RichText::new("One second while I read your memory.").size(12.5).color(MUTED));
            }

            ui.add_space(16.0);
            if self.pending.is_empty() {
                ui.horizontal(|ui| {
                    let clean_button = egui::Button::new(
                        RichText::new("Clean").size(19.0).strong().color(INK),
                    )
                    .fill(ACCENT)
                    .stroke(Stroke::NONE)
                    .rounding(Rounding::same(12.0))
                    .min_size(vec2(180.0, 50.0));
                    if ui.add(clean_button).clicked() {
                        self.scan_for_cleanup();
                    }
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new("Safe first. Nothing closes without your OK.")
                                .size(12.5)
                                .color(MUTED),
                        );
                        if let Some(note) = self.scan_note {
                            ui.add(Label::new(RichText::new(note).size(13.0).color(TEXT_SOFT)).wrap());
                        }
                    });
                });
            } else {
                self.clean_preview(ui);
            }

            ui.add_space(12.0);
            ui.add(
                Label::new(
                    RichText::new(
                        "Never touched: Windows, security, drivers, audio, network, Explorer, Azure Boost, and the game in front.",
                    )
                    .size(12.0)
                    .color(MUTED),
                )
                .wrap(),
            );
        });
    }

    fn clean_preview(&mut self, ui: &mut Ui) {
        let groups = cleaner::group_candidates(&self.pending);
        let total_bytes: u64 = groups.iter().map(|group| group.memory_bytes).sum();

        ui.label(RichText::new("READY TO CLOSE").size(11.0).strong().color(ACCENT_SOFT));
        ui.add_space(3.0);
        for group in &groups {
            ui.horizontal(|ui| {
                ui.label(RichText::new(group.friendly).size(14.0).strong().color(TEXT));
                if group.count() > 1 {
                    ui.label(
                        RichText::new(format!("({} processes)", group.count()))
                            .size(11.5)
                            .color(MUTED),
                    );
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{} MB", bytes_to_mb(group.memory_bytes)))
                            .size(14.0)
                            .strong()
                            .color(ACCENT_SOFT),
                    );
                });
            });
        }
        ui.add_space(4.0);
        ui.separator();
        ui.add_space(4.0);
        ui.label(
            RichText::new(format!(
                "Total about {} MB, from {} {}.",
                bytes_to_mb(total_bytes),
                groups.len(),
                if groups.len() == 1 { "app" } else { "apps" }
            ))
            .size(13.0)
            .color(TEXT_SOFT),
        );

        ui.add_space(10.0);
        let close_label = format!(
            "Close {} {}",
            groups.len(),
            if groups.len() == 1 { "app" } else { "apps" }
        );
        let confirm = egui::Button::new(RichText::new(close_label).size(15.5).strong().color(INK))
            .fill(MINT)
            .stroke(Stroke::NONE)
            .rounding(Rounding::same(10.0))
            .min_size(vec2(150.0, 40.0));
        let cancel = egui::Button::new(RichText::new("Keep them open").size(14.0).color(TEXT_SOFT))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::new(1.0_f32, BORDER))
            .rounding(Rounding::same(10.0))
            .min_size(vec2(136.0, 40.0));

        let mut confirmed = false;
        let mut cancelled = false;
        ui.horizontal(|ui| {
            if ui.add(confirm).clicked() {
                confirmed = true;
            }
            if ui.add(cancel).clicked() {
                cancelled = true;
            }
        });
        ui.add_space(2.0);
        ui.add(
            Label::new(
                RichText::new("Nothing closes until you press the green button. The app in front stays open.")
                    .size(12.0)
                    .color(MUTED),
            )
            .wrap(),
        );

        if confirmed {
            self.run_clean();
        } else if cancelled {
            self.pending.clear();
            self.scan_note = Some("Okay, I left them open.");
        }
    }

    fn gauges_tab(&mut self, ui: &mut Ui) {
        page_header(ui, "Gauges", "A quick look at your laptop, live.");
        let specs = self.gauge_specs();

        ui.columns(2, |columns| {
            gauge_card(&mut columns[0], &specs[0]);
            gauge_card(&mut columns[1], &specs[1]);
            columns[0].add_space(4.0);
            columns[1].add_space(4.0);
            gauge_card(&mut columns[0], &specs[2]);
            gauge_card(&mut columns[1], &specs[3]);
        });

        ui.add_space(6.0);
        ui.add(
            Label::new(
                RichText::new(
                    "Updates every second. RAM and CPU come from Windows system calls. GPU comes from the Windows GPU Engine performance counter. Temperature is optional and may need admin rights.",
                )
                .size(12.0)
                .color(MUTED),
            )
            .wrap(),
        );
    }

    fn gauge_specs(&self) -> [GaugeSpec; 4] {
        let m = &self.metrics;

        let ram = if m.has_sample {
            let pct = m.ram_percent();
            GaugeSpec {
                title: "RAM",
                center: format!("{:.0}%", pct),
                headline: format!(
                    "{:.1} of {:.1} GB used",
                    m.ram_used_mb as f64 / 1024.0,
                    m.ram_total_mb as f64 / 1024.0
                ),
                note: format!("{:.1} GB free for Windows and apps.", m.ram_free_mb() as f64 / 1024.0),
                fraction: Some(pct / 100.0),
                color: level_color(pct, 70.0, 85.0),
            }
        } else {
            GaugeSpec {
                title: "RAM",
                center: "--".to_string(),
                headline: "Reading memory...".to_string(),
                note: "One moment.".to_string(),
                fraction: None,
                color: MUTED,
            }
        };

        let cpu = if m.has_sample {
            let pct = m.cpu_percent.clamp(0.0, 100.0);
            GaugeSpec {
                title: "CPU",
                center: format!("{:.0}%", pct),
                headline: "CPU use".to_string(),
                note: "All cores together, right now.".to_string(),
                fraction: Some(pct / 100.0),
                color: level_color(pct, 70.0, 90.0),
            }
        } else {
            GaugeSpec {
                title: "CPU",
                center: "--".to_string(),
                headline: "Reading CPU...".to_string(),
                note: "One moment.".to_string(),
                fraction: None,
                color: MUTED,
            }
        };

        let gpu = if !m.has_sample {
            GaugeSpec {
                title: "GPU",
                center: "--".to_string(),
                headline: "Reading GPU...".to_string(),
                note: "One moment.".to_string(),
                fraction: None,
                color: MUTED,
            }
        } else if !m.gpu_available {
            GaugeSpec {
                title: "GPU",
                center: "--".to_string(),
                headline: "No GPU counter".to_string(),
                note: "Windows did not give a GPU Engine counter on this PC.".to_string(),
                fraction: None,
                color: MUTED,
            }
        } else {
            let pct = m.gpu_percent.clamp(0.0, 100.0);
            GaugeSpec {
                title: "GPU",
                center: format!("{:.0}%", pct),
                headline: "GPU use".to_string(),
                note: "Busiest graphics engine.".to_string(),
                fraction: Some(pct / 100.0),
                color: level_color(pct, 70.0, 90.0),
            }
        };

        let temp = match (m.has_sample, m.temp_status, m.temperature_c) {
            (true, TempStatus::Ok, Some(temp)) => GaugeSpec {
                title: "TEMP",
                center: format!("{:.0}°", temp),
                headline: "Temperature".to_string(),
                note: match &m.temp_source {
                    Some(source) => format!("via {source}. Optional sensor."),
                    None => "Optional sensor.".to_string(),
                },
                fraction: Some(((temp - 20.0) / 80.0).clamp(0.0, 1.0)),
                color: level_color(temp, 70.0, 85.0),
            },
            (true, TempStatus::NeedsAdmin, _) => GaugeSpec {
                title: "TEMP",
                center: "--".to_string(),
                headline: "Needs admin".to_string(),
                note: "That is okay. Restart Azure Boost as administrator to turn it on.".to_string(),
                fraction: None,
                color: MUTED,
            },
            (true, TempStatus::WarmingUp, _) => GaugeSpec {
                title: "TEMP",
                center: "--".to_string(),
                headline: "Reading sensor...".to_string(),
                note: "This can take a few seconds with admin rights.".to_string(),
                fraction: None,
                color: MUTED,
            },
            (true, TempStatus::Unavailable, _) => GaugeSpec {
                title: "TEMP",
                center: "--".to_string(),
                headline: "Not available".to_string(),
                note: "This PC did not share a temperature sensor. That is okay.".to_string(),
                fraction: None,
                color: MUTED,
            },
            _ => GaugeSpec {
                title: "TEMP",
                center: "--".to_string(),
                headline: "Reading sensor...".to_string(),
                note: "One moment.".to_string(),
                fraction: None,
                color: MUTED,
            },
        };

        [ram, cpu, gpu, temp]
    }

    fn fps_tab(&mut self, ui: &mut Ui) {
        page_header(
            ui,
            "FPS",
            "A light estimate for the game in front. Not a true frame counter.",
        );
        let m = &self.metrics;
        let estimate = m.fps_estimate();
        let hz = m.refresh_hz();

        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(
                        estimate
                            .map(|value| value.to_string())
                            .unwrap_or_else(|| "--".to_string()),
                    )
                    .size(68.0)
                    .strong()
                    .color(if estimate.is_some() { ACCENT } else { MUTED }),
                );
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    ui.add_space(8.0);
                    chip(ui, "ESTIMATE - NOT MEASURED", AMBER);
                    ui.add_space(8.0);
                    let source = match (&m.foreground_name, m.foreground_live) {
                        (Some(name), true) => format!("In front now: {name}"),
                        (Some(name), false) => format!("Last in front: {name}"),
                        (None, _) => "No game seen in front yet".to_string(),
                    };
                    ui.add(Label::new(RichText::new(source).size(17.0).strong().color(TEXT)).wrap());
                    ui.add_space(4.0);
                    let detail = if !m.has_sample {
                        "One moment while I check your GPU.".to_string()
                    } else if !m.gpu_available {
                        "Windows did not give me GPU counters, so I cannot make an estimate on this PC."
                            .to_string()
                    } else if let Some(fps) = estimate {
                        format!(
                            "Estimated {} FPS on a {} Hz screen, from the foreground app's GPU use.",
                            fps, hz
                        )
                    } else if m.foreground_name.is_some() {
                        "I see an app in front, but no 3D GPU work yet.".to_string()
                    } else {
                        "Start your game, then switch back here within 10 seconds. I keep the last estimate for a little while."
                            .to_string()
                    };
                    ui.add(Label::new(RichText::new(detail).size(13.0).color(MUTED)).wrap());
                });
            });

            ui.add_space(14.0);
            paint_bar(
                ui,
                m.fps_fraction(),
                if estimate.is_some() { ACCENT } else { TRACK },
                10.0,
            );
            ui.add_space(3.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("0").size(11.5).color(MUTED));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{} Hz screen refresh", hz))
                            .size(11.5)
                            .color(MUTED),
                    );
                });
            });
        });

        ui.add_space(12.0);
        card(ui, |ui| {
            ui.label(RichText::new("How this works").size(16.0).strong().color(TEXT));
            ui.add_space(4.0);
            let lines = [
                "This is not a true FPS counter. It does not count frames.",
                "It reads the GPU busy share of the app in front, for its busiest graphics engine, from Windows GPU Engine counters.",
                "It multiplies that share by your screen refresh rate. A 30% share on a 60 Hz screen gives an estimate of 18 FPS.",
                "When you switch to Azure Boost, the last reading stays for up to 10 seconds.",
                "For true FPS, use a frame capture tool such as PresentMon, or your game's own counter.",
            ];
            for line in lines {
                ui.add(
                    Label::new(RichText::new(format!("- {line}")).size(13.0).color(TEXT_SOFT))
                        .wrap(),
                );
                ui.add_space(2.0);
            }
        });
    }

    fn settings_tab(&mut self, ui: &mut Ui) {
        page_header(
            ui,
            "Settings & About",
            "A few simple options, and who made this little helper.",
        );

        card(ui, |ui| {
            ui.horizontal(|ui| {
                draw_mascot(ui, 72.0, Mood::Calm);
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    ui.label(RichText::new("Azure Boost 0.1.0").size(20.0).strong().color(TEXT));
                    ui.add_space(2.0);
                    ui.add(
                        Label::new(
                            RichText::new(
                                "A small, light companion for Windows 11. It frees RAM safely and explains your PC stats in plain words.",
                            )
                            .size(13.5)
                            .color(TEXT_SOFT),
                        )
                        .wrap(),
                    );
                    ui.add_space(8.0);
                    ui.label(RichText::new("Made by frz").size(16.0).strong().color(ACCENT_SOFT));
                });
            });
        });

        ui.add_space(12.0);
        card(ui, |ui| {
            ui.label(RichText::new("Companion").size(16.0).strong().color(TEXT));
            ui.add_space(4.0);
            ui.checkbox(
                &mut self.show_tips,
                RichText::new("Show friendly tips from Azu").size(14.0).color(TEXT_SOFT),
            );
            ui.add_space(3.0);
            ui.add(
                Label::new(
                    RichText::new(
                        "Short tips about RAM, FPS and temperature. They change slowly and stay out of your way.",
                    )
                    .size(12.5)
                    .color(MUTED),
                )
                .wrap(),
            );
        });

        ui.add_space(12.0);
        card(ui, |ui| {
            ui.label(RichText::new("Safety").size(16.0).strong().color(TEXT));
            ui.add_space(4.0);
            let lines = [
                "Clean only closes apps on a fixed safe list. It shows the list, with RAM use, before anything closes.",
                "It never closes Windows processes, security, drivers, audio, network, Explorer, Azure Boost, or the app or game in front.",
                "If a game is in front, its launcher is kept open too. Unknown processes are never closed.",
                "The safe list has chat, music and sync apps, game launchers, Wallpaper Engine and a few updaters. Browsers, Office apps and unknown programs are left alone.",
                "No admin rights are needed for Clean.",
            ];
            for line in lines {
                ui.add(
                    Label::new(RichText::new(format!("- {line}")).size(13.0).color(TEXT_SOFT))
                        .wrap(),
                );
                ui.add_space(2.0);
            }
        });

        ui.add_space(12.0);
        card(ui, |ui| {
            ui.label(RichText::new("Stats sources").size(16.0).strong().color(TEXT));
            ui.add_space(4.0);
            let lines = [
                "RAM and CPU: standard Windows system calls.",
                "GPU: the Windows GPU Engine performance counter. The busiest engine type is shown.",
                "Temperature: optional. It needs admin rights. Azure Boost then tries LibreHardwareMonitor's WMI sensor first, then the Windows WMI thermal zone. If neither works, it shows Needs admin or Not available.",
                "FPS: an estimate only, not a frame count. The FPS page explains the math.",
            ];
            for line in lines {
                ui.add(
                    Label::new(RichText::new(format!("- {line}")).size(13.0).color(TEXT_SOFT))
                        .wrap(),
                );
                ui.add_space(2.0);
            }
            ui.add_space(4.0);
            let admin_line = if self.metrics.has_admin {
                "You are running Azure Boost as administrator. Temperature reading is on."
            } else {
                "You are running Azure Boost as a standard user. Clean works fine. Temperature needs admin."
            };
            ui.add(Label::new(RichText::new(admin_line).size(12.5).color(MUTED)).wrap());
        });

        ui.add_space(12.0);
        card(ui, |ui| {
            ui.label(RichText::new("Privacy").size(16.0).strong().color(TEXT));
            ui.add_space(3.0);
            ui.add(
                Label::new(
                    RichText::new("No internet. No account. No telemetry. Everything stays on your PC.")
                        .size(13.0)
                        .color(TEXT_SOFT),
                )
                .wrap(),
            );
        });
    }
}

impl eframe::App for AzureBoostApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok(snapshot) = self.metrics_rx.try_recv() {
            self.metrics = snapshot;
        }

        if self.show_tips && self.tip_started.elapsed() >= Duration::from_secs(14) {
            self.tip_turn = self.tip_turn.wrapping_add(1);
            self.tip_started = Instant::now();
        }
        if let Some(until) = self.outcome_mood_until {
            if Instant::now() >= until {
                self.outcome_mood_until = None;
            }
        }

        egui::SidePanel::left("sidebar")
            .exact_width(214.0)
            .resizable(false)
            .frame(
                Frame::none()
                    .fill(SIDEBAR)
                    .inner_margin(Margin::symmetric(16.0, 20.0)),
            )
            .show(ctx, |ui| self.show_sidebar(ui));

        egui::CentralPanel::default()
            .frame(
                Frame::none()
                    .fill(BG)
                    .inner_margin(Margin {
                        left: 26.0,
                        right: 26.0,
                        top: 22.0,
                        bottom: 18.0,
                    }),
            )
            .show(ctx, |ui| {
                ScrollArea::vertical()
                    .auto_shrink([false; 2])
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        match self.tab {
                            Tab::Boost => self.boost_tab(ui),
                            Tab::Gauges => self.gauges_tab(ui),
                            Tab::Fps => self.fps_tab(ui),
                            Tab::Settings => self.settings_tab(ui),
                        }
                    });
            });

        ctx.request_repaint_after(Duration::from_secs(1));
    }
}

struct GaugeSpec {
    title: &'static str,
    center: String,
    headline: String,
    note: String,
    fraction: Option<f32>,
    color: Color32,
}

fn apply_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = PANEL;
    visuals.extreme_bg_color = SIDEBAR;
    visuals.faint_bg_color = PANEL_ALT;
    visuals.code_bg_color = PANEL_ALT;
    visuals.selection.bg_fill = ACCENT_DARK;
    visuals.selection.stroke = Stroke::new(1.0_f32, TEXT);

    visuals.widgets.noninteractive.bg_fill = PANEL;
    visuals.widgets.noninteractive.weak_bg_fill = PANEL;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);

    visuals.widgets.inactive.bg_fill = PANEL_ALT;
    visuals.widgets.inactive.weak_bg_fill = PANEL_ALT;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_SOFT);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(30, 48, 78);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(30, 48, 78);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);

    visuals.widgets.active.bg_fill = ACCENT_DARK;
    visuals.widgets.active.weak_bg_fill = ACCENT_DARK;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT);

    visuals.widgets.open.bg_fill = PANEL_ALT;
    visuals.widgets.open.weak_bg_fill = PANEL_ALT;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, TEXT);

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = vec2(8.0, 8.0);
    style.spacing.button_padding = vec2(12.0, 6.0);
    style.text_styles.insert(
        egui::TextStyle::Heading,
        FontId::proportional(26.0),
    );
    style
        .text_styles
        .insert(egui::TextStyle::Body, FontId::proportional(15.0));
    style
        .text_styles
        .insert(egui::TextStyle::Button, FontId::proportional(14.0));
    style
        .text_styles
        .insert(egui::TextStyle::Small, FontId::proportional(12.0));
    style
        .text_styles
        .insert(egui::TextStyle::Monospace, FontId::monospace(13.0));
    ctx.set_style(style);
}

fn page_header(ui: &mut Ui, title: &str, subtitle: &str) {
    ui.label(RichText::new(title).size(28.0).strong().color(TEXT));
    ui.add_space(1.0);
    ui.add(Label::new(RichText::new(subtitle).size(14.0).color(MUTED)).wrap());
    ui.add_space(14.0);
}

fn card(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    let outer_width = ui.available_width();
    Frame::none()
        .fill(PANEL)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .rounding(Rounding::same(16.0))
        .inner_margin(Margin::same(18.0))
        .show(ui, |ui| {
            ui.set_min_width((outer_width - 36.0).max(0.0));
            add_contents(ui);
        });
}

fn chip(ui: &mut Ui, text: &str, color: Color32) {
    Frame::none()
        .fill(Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 22))
        .stroke(Stroke::new(1.0_f32, color))
        .rounding(Rounding::same(8.0))
        .inner_margin(Margin::symmetric(8.0, 3.0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.0).strong().color(color));
        });
}

fn last_clean_card(ui: &mut Ui, outcome: &CleanOutcome) {
    card(ui, |ui| {
        ui.label(RichText::new("LAST CLEAN").size(11.0).strong().color(MUTED));
        ui.add_space(3.0);
        ui.add(
            Label::new(
                RichText::new(outcome.closed_headline())
                    .size(17.0)
                    .strong()
                    .color(TEXT),
            )
            .wrap(),
        );
        if !outcome.closed.is_empty() {
            ui.add_space(4.0);
            ui.add(
                Label::new(RichText::new(outcome.freed_headline()).size(14.5).color(MINT)).wrap(),
            );
        }
        if !outcome.skipped.is_empty() {
            ui.add_space(6.0);
            ui.label(RichText::new("Skipped:").size(12.5).strong().color(AMBER));
            for skip in outcome.skipped.iter().take(6) {
                ui.add(
                    Label::new(
                        RichText::new(format!("- {}: {}", skip.friendly, skip.reason))
                            .size(12.5)
                            .color(MUTED),
                    )
                    .wrap(),
                );
            }
            if outcome.skipped.len() > 6 {
                ui.label(
                    RichText::new(format!("... and {} more.", outcome.skipped.len() - 6))
                        .size(12.0)
                        .color(MUTED),
                );
            }
        }
    });
}

fn level_color(value: f32, warn: f32, danger: f32) -> Color32 {
    if value >= danger {
        RED
    } else if value >= warn {
        AMBER
    } else {
        ACCENT
    }
}

fn bytes_to_mb(bytes: u64) -> u64 {
    (bytes as f64 / 1_048_576.0).round() as u64
}

fn paint_bar(ui: &mut Ui, fraction: f32, color: Color32, height: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let painter = ui.painter();
    let rounding = Rounding::same(height * 0.5);
    painter.rect_filled(rect, rounding, TRACK);
    let fraction = fraction.clamp(0.0, 1.0);
    if fraction > 0.0 {
        let mut fill = rect;
        fill.set_width((rect.width() * fraction).max(height * 0.6));
        painter.rect_filled(fill, rounding, color);
    }
}

fn paint_ring(
    ui: &mut Ui,
    diameter: f32,
    fraction: Option<f32>,
    center_text: &str,
    text_size: f32,
    color: Color32,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(diameter, diameter), Sense::hover());
    let painter = ui.painter();
    let center = rect.center();
    let radius = diameter * 0.5 - 6.0;
    let thickness = 8.0_f32;

    painter.circle_stroke(center, radius, Stroke::new(thickness, TRACK));
    if let Some(fraction) = fraction {
        let fraction = fraction.clamp(0.0, 1.0);
        if fraction > 0.002 {
            let start = 135.0_f32.to_radians();
            let sweep = 270.0_f32.to_radians() * fraction;
            let steps = ((sweep / 0.09).ceil() as usize).max(2);
            let points: Vec<Pos2> = (0..=steps)
                .map(|index| {
                    let angle = start + sweep * (index as f32 / steps as f32);
                    center + vec2(angle.cos(), angle.sin()) * radius
                })
                .collect();
            painter.add(Shape::line(points, Stroke::new(thickness, color)));
        }
    }
    painter.text(
        center,
        Align2::CENTER_CENTER,
        center_text,
        FontId::proportional(text_size),
        TEXT,
    );
}

fn gauge_card(ui: &mut Ui, spec: &GaugeSpec) {
    card(ui, |ui| {
        let ring = if ui.available_width() < 250.0 { 84.0 } else { 100.0 };
        let text_size = if spec.center.len() > 3 { 18.0 } else { 24.0 };
        ui.horizontal(|ui| {
            paint_ring(ui, ring, spec.fraction, &spec.center, text_size, spec.color);
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.add_space(6.0);
                ui.label(RichText::new(spec.title).size(11.5).strong().color(MUTED));
                ui.add_space(2.0);
                ui.add(
                    Label::new(RichText::new(&spec.headline).size(16.5).strong().color(TEXT))
                        .wrap(),
                );
                ui.add_space(2.0);
                ui.add(Label::new(RichText::new(&spec.note).size(12.0).color(MUTED)).wrap());
            });
        });
    });
}
