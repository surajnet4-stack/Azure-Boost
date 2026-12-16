//! Azu, the small azure companion: moods, short messages, tips and its face.

use eframe::egui::{pos2, vec2, Color32, Pos2, Sense, Shape, Stroke, Ui};

use crate::model::{SystemMetrics, TempStatus};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    Calm,
    Cheer,
    Worried,
}

pub const TIPS: &[&str] = &[
    "RAM tip: Leave about 2 GB free for Windows. Close apps you are not using.",
    "Clean tip: Clean only closes apps from a short safe list. It always shows you the list first.",
    "FPS tip: The FPS number here is an estimate from graphics use. It does not count real frames.",
    "Heat tip: Keep the fan vents clear. A book under the back edge can help air get in.",
    "Game tip: Close Discord, Spotify and extra launchers before a game starts. That gives the game more room.",
    "Temp tip: If temperature says Needs admin, restart Azure Boost as administrator.",
    "Battery tip: A cooler laptop usually runs a little faster and lasts a little longer.",
    "Startup tip: Many apps add themselves to startup. Turn off the ones you do not need in Task Manager.",
    "Browser tip: Too many open tabs use RAM. Close the tabs you are done with.",
    "Companion tip: Small steps are fine. Clean, check the gauges, then play.",
];

const TEMP_ADMIN_TIP: &str =
    "Temp tip: I cannot read temperature without admin rights. Restart Azure Boost as administrator to turn it on.";

/// Returns a mood and a short status line for the companion bubble.
pub fn status_for(metrics: &SystemMetrics) -> (Mood, &'static str) {
    if !metrics.has_sample {
        return (Mood::Calm, "Hi, I am Azu. Give me a second to look at your PC.");
    }

    let ram = metrics.ram_percent();
    if ram >= 85.0 {
        return (
            Mood::Worried,
            "RAM is almost full. Let's close a few safe background apps.",
        );
    }
    if let Some(temp) = metrics.temperature_c {
        if temp >= 85.0 {
            return (
                Mood::Worried,
                "It is warm in here. Clear the fan vents and close a heavy app.",
            );
        }
    }
    if ram >= 70.0 {
        return (
            Mood::Calm,
            "RAM is getting a little full. A quick clean could help.",
        );
    }
    if metrics.temp_status == TempStatus::NeedsAdmin {
        return (
            Mood::Calm,
            "Plenty of room. I can see RAM, CPU and GPU. Temperature needs admin rights.",
        );
    }
    if ram < 55.0 {
        return (Mood::Calm, "Plenty of room. Your laptop looks calm right now.");
    }
    (Mood::Calm, "All good. I am keeping an eye on things for you.")
}

/// Picks a tip. Tips rotate slowly. If temperature needs admin rights, a
/// reminder shows up every fourth turn so it is not repeated too often.
pub fn tip_for(metrics: &SystemMetrics, turn: usize) -> &'static str {
    if metrics.temp_status == TempStatus::NeedsAdmin && turn % 4 == 3 {
        return TEMP_ADMIN_TIP;
    }
    TIPS[turn % TIPS.len()]
}

/// Draws Azu's face. It is only a few circles and lines, so it stays light.
pub fn draw_mascot(ui: &mut Ui, size: f32, mood: Mood) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let painter = ui.painter_at(rect);
    let center = rect.center() + vec2(0.0, size * 0.02);
    let radius = size * 0.35;

    let body_deep = Color32::from_rgb(14, 165, 233);
    let body_light = Color32::from_rgb(56, 189, 248);
    let highlight = Color32::from_rgba_unmultiplied(186, 230, 253, 80);
    let eye_white = Color32::from_rgb(248, 250, 252);
    let ink = Color32::from_rgb(8, 20, 38);
    let cheek = Color32::from_rgba_unmultiplied(255, 255, 255, 48);

    // Soft halo and body.
    painter.circle_filled(
        center + vec2(0.0, size * 0.045),
        radius * 1.14,
        Color32::from_rgba_unmultiplied(56, 189, 248, 22),
    );
    painter.circle_filled(center + vec2(0.0, size * 0.055), radius * 1.08, body_deep);
    painter.circle_filled(center, radius, body_light);
    painter.circle_filled(
        center + vec2(-radius * 0.34, -radius * 0.38),
        radius * 0.42,
        highlight,
    );

    let eye_y = center.y - size * 0.045;
    let eye_dx = size * 0.132;
    let eye_r = size * 0.087;

    for side in [-1.0_f32, 1.0] {
        let eye = pos2(center.x + side * eye_dx, eye_y);
        match mood {
            Mood::Cheer => {
                // Happy closed eyes: two short upward arcs.
                let points: Vec<Pos2> = (0..=8)
                    .map(|i| {
                        let t = i as f32 / 8.0;
                        pos2(
                            eye.x - eye_r * 0.95 + eye_r * 1.9 * t,
                            eye.y + eye_r * 0.25 - (t * (1.0 - t)) * 4.0 * eye_r * 0.62,
                        )
                    })
                    .collect();
                painter.add(Shape::line(points, Stroke::new(size * 0.052, ink)));
            }
            Mood::Worried => {
                painter.circle_filled(eye, eye_r * 0.86, eye_white);
                painter.circle_filled(eye + vec2(0.0, -eye_r * 0.08), eye_r * 0.42, ink);
                // Raised inner eyebrows.
                let inner = pos2(eye.x - side * eye_r * 0.95, eye.y - eye_r * 1.45);
                let outer = pos2(eye.x + side * eye_r * 0.95, eye.y - eye_r * 1.92);
                painter.line_segment([inner, outer], Stroke::new(size * 0.038, ink));
            }
            Mood::Calm => {
                painter.circle_filled(eye, eye_r, eye_white);
                painter.circle_filled(
                    eye + vec2(size * 0.018, size * 0.014),
                    eye_r * 0.48,
                    ink,
                );
                painter.circle_filled(eye + vec2(size * 0.002, -size * 0.002), eye_r * 0.15, eye_white);
            }
        }
    }

    // Cheeks.
    for side in [-1.0_f32, 1.0] {
        painter.circle_filled(
            pos2(center.x + side * size * 0.235, center.y + size * 0.075),
            size * 0.034,
            cheek,
        );
    }

    // Mouth.
    let mouth_y = center.y + size * 0.112;
    let mouth_width = match mood {
        Mood::Cheer => size * 0.185,
        Mood::Calm => size * 0.14,
        Mood::Worried => size * 0.125,
    };
    let depth = match mood {
        Mood::Cheer => size * 0.075,
        Mood::Calm => size * 0.038,
        Mood::Worried => size * 0.03,
    };
    let points: Vec<Pos2> = (0..=12)
        .map(|i| {
            let t = i as f32 / 12.0;
            let x = center.x - mouth_width * 0.5 + mouth_width * t;
            let curve = (std::f32::consts::PI * t).sin() * depth;
            let y = match mood {
                Mood::Worried => mouth_y - curve,
                _ => mouth_y + curve,
            };
            pos2(x, y)
        })
        .collect();
    let mouth_width_px = match mood {
        Mood::Cheer => size * 0.058,
        _ => size * 0.045,
    };
    painter.add(Shape::line(points, Stroke::new(mouth_width_px, ink)));

    // A tiny sparkle beside Azu's head.
    let spark = center + vec2(radius * 1.08, -radius * 0.95);
    let spark_r = size * 0.032;
    painter.circle_filled(spark, spark_r, Color32::from_rgb(125, 211, 252));
    painter.circle_filled(spark + vec2(spark_r * 2.1, spark_r * 0.7), spark_r * 0.5, Color32::from_rgb(56, 189, 248));
    painter.circle_filled(spark + vec2(-spark_r * 1.8, spark_r * 1.2), spark_r * 0.38, Color32::from_rgb(56, 189, 248));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SystemMetrics;

    fn metrics(ram_used_mb: u64, temp: Option<f32>, temp_status: TempStatus) -> SystemMetrics {
        SystemMetrics {
            ram_used_mb,
            ram_total_mb: 8192,
            temperature_c: temp,
            temp_status,
            has_sample: true,
            ..Default::default()
        }
    }

    #[test]
    fn tips_are_short_and_have_content() {
        assert!(TIPS.len() >= 8);
        for tip in TIPS {
            assert!(!tip.trim().is_empty());
            assert!(tip.len() < 120, "tip is too long: {tip}");
        }
        assert!(TIPS.iter().any(|tip| tip.contains("RAM")));
        assert!(TIPS.iter().any(|tip| tip.contains("FPS")));
        assert!(TIPS.iter().any(|tip| tip.to_lowercase().contains("heat") || tip.to_lowercase().contains("temp")));
    }

    #[test]
    fn high_ram_makes_azu_worried() {
        let (mood, line) = status_for(&metrics(7200, None, TempStatus::WarmingUp));
        assert_eq!(mood, Mood::Worried);
        assert!(line.contains("RAM"));
    }

    #[test]
    fn high_temperature_makes_azu_worried() {
        let (mood, line) = status_for(&metrics(3000, Some(90.0), TempStatus::Ok));
        assert_eq!(mood, Mood::Worried);
        assert!(line.to_lowercase().contains("warm"));
    }

    #[test]
    fn needs_admin_is_explained_without_alarm() {
        let (mood, line) = status_for(&metrics(3000, None, TempStatus::NeedsAdmin));
        assert_eq!(mood, Mood::Calm);
        assert!(line.contains("admin"));
    }

    #[test]
    fn calm_when_ram_is_free() {
        let (mood, _) = status_for(&metrics(2500, Some(55.0), TempStatus::Ok));
        assert_eq!(mood, Mood::Calm);
    }

    #[test]
    fn tips_rotate_and_remind_about_admin() {
        let normal = metrics(2500, Some(55.0), TempStatus::Ok);
        assert_eq!(tip_for(&normal, 0), TIPS[0]);
        assert_eq!(tip_for(&normal, TIPS.len()), TIPS[0]);

        let no_admin = metrics(2500, None, TempStatus::NeedsAdmin);
        assert_eq!(tip_for(&no_admin, 3), TEMP_ADMIN_TIP);
        assert!(tip_for(&no_admin, 3).contains("admin"));
        assert_eq!(tip_for(&no_admin, 0), TIPS[0]);
    }
}
