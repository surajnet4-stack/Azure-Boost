//! Pure helpers for the Windows "GPU Engine" performance counter.
//!
//! Windows reports one instance per process and engine type, for example:
//! `pid_4242_luid_0x00000000_0x0000C0F9_phys_0_eng_0_engtype_3D`.

use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpuReading {
    /// Busiest engine across the whole system, in percent.
    pub total_percent: f32,
    /// Busiest engine for the selected foreground process, in percent.
    pub foreground_percent: f32,
}

/// Returns `(pid, engine_type)` for a GPU Engine counter instance name.
pub fn parse_instance_name(name: &str) -> Option<(u32, String)> {
    let lower = name.trim().to_ascii_lowercase();
    let rest = lower.strip_prefix("pid_")?;
    let pid_text = rest.split('_').next()?;
    let pid: u32 = pid_text.parse().ok()?;
    let (_, engine) = lower.split_once("_engtype_")?;
    let engine = engine.trim().trim_matches('_');
    if engine.is_empty() {
        return None;
    }
    Some((pid, engine.to_string()))
}

/// Combines GPU Engine samples into one system value and one foreground value.
///
/// Values for the same engine type are added together, then the busiest engine
/// type is used, so different engine types do not double count.
pub fn summarize_gpu(instances: &[(String, f32)], foreground_pid: Option<u32>) -> GpuReading {
    let mut total_by_engine: HashMap<String, f32> = HashMap::new();
    let mut foreground_by_engine: HashMap<String, f32> = HashMap::new();

    for (name, value) in instances {
        if !value.is_finite() {
            continue;
        }
        let Some((pid, engine)) = parse_instance_name(name) else {
            continue;
        };
        let value = value.clamp(0.0, 100.0);
        *total_by_engine.entry(engine.clone()).or_insert(0.0) += value;
        if Some(pid) == foreground_pid {
            *foreground_by_engine.entry(engine).or_insert(0.0) += value;
        }
    }

    let total = total_by_engine
        .values()
        .copied()
        .fold(0.0_f32, f32::max)
        .clamp(0.0, 100.0);
    let foreground = foreground_by_engine
        .values()
        .copied()
        .fold(0.0_f32, f32::max)
        .clamp(0.0, 100.0);

    GpuReading {
        total_percent: total,
        foreground_percent: foreground,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INSTANCE_3D: &str = "pid_4242_luid_0x00000000_0x0000C0F9_phys_0_eng_0_engtype_3D";
    const INSTANCE_COPY: &str = "pid_4242_luid_0x00000000_0x0000C0F9_phys_0_eng_1_engtype_Copy";
    const INSTANCE_OTHER: &str = "pid_777_luid_0x00000000_0x0000C0F9_phys_0_eng_0_engtype_3D";

    #[test]
    fn parses_a_typical_instance_name() {
        assert_eq!(
            parse_instance_name(INSTANCE_3D),
            Some((4242, "3d".to_string()))
        );
        assert_eq!(
            parse_instance_name(INSTANCE_COPY),
            Some((4242, "copy".to_string()))
        );
    }

    #[test]
    fn rejects_bad_instance_names() {
        assert_eq!(parse_instance_name(""), None);
        assert_eq!(parse_instance_name("pid_x_engtype_3D"), None);
        assert_eq!(parse_instance_name("pid_12_engtype_"), None);
        assert_eq!(parse_instance_name("something_else"), None);
    }

    #[test]
    fn uses_the_busiest_engine_not_the_sum_of_all_engines() {
        let samples = vec![
            (INSTANCE_3D.to_string(), 40.0),
            (INSTANCE_COPY.to_string(), 10.0),
            (INSTANCE_OTHER.to_string(), 25.0),
        ];
        let reading = summarize_gpu(&samples, Some(4242));
        // 3D: 40 + 25 = 65. Copy: 10. Busiest is 65.
        assert!((reading.total_percent - 65.0).abs() < 0.01);
        assert!((reading.foreground_percent - 40.0).abs() < 0.01);
    }

    #[test]
    fn adds_instances_of_the_same_engine_and_caps_at_100() {
        let samples = vec![
            (INSTANCE_3D.to_string(), 70.0),
            (INSTANCE_OTHER.to_string(), 60.0),
            (INSTANCE_COPY.to_string(), 5.0),
        ];
        let reading = summarize_gpu(&samples, None);
        assert!((reading.total_percent - 100.0).abs() < 0.01);
        assert_eq!(reading.foreground_percent, 0.0);
    }

    #[test]
    fn ignores_non_finite_values() {
        let samples = vec![
            (INSTANCE_3D.to_string(), f32::NAN),
            (INSTANCE_COPY.to_string(), 12.0),
        ];
        let reading = summarize_gpu(&samples, Some(4242));
        assert!((reading.total_percent - 12.0).abs() < 0.01);
        assert!((reading.foreground_percent - 12.0).abs() < 0.01);
    }
}
