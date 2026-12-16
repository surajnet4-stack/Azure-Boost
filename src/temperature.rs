//! Optional temperature reading through LibreHardwareMonitor's WMI provider
//! or the Windows ACPI thermal zone. It needs admin rights on most PCs.

use crate::model::TempStatus;

#[derive(Clone, Debug, PartialEq)]
pub struct TemperatureReading {
    pub celsius: Option<f32>,
    pub status: TempStatus,
    pub source: Option<String>,
}

impl TemperatureReading {
    pub fn ok(celsius: f32, source: impl Into<String>) -> Self {
        Self {
            celsius: Some(celsius),
            status: TempStatus::Ok,
            source: Some(source.into()),
        }
    }

    pub fn unavailable() -> Self {
        Self {
            celsius: None,
            status: TempStatus::Unavailable,
            source: None,
        }
    }
}

/// PowerShell script used only when Azure Boost already runs as administrator.
/// It tries LibreHardwareMonitor first, then the Windows thermal zone.
pub const WMI_TEMP_SCRIPT: &str = r#"$ErrorActionPreference='SilentlyContinue'; $v=$null; $src=''; try { $s=Get-CimInstance -Namespace 'root/LibreHardwareMonitor' -ClassName 'Sensor' -Filter "SensorType='Temperature'" | Where-Object { $_.Value -gt 0 -and $_.Name -match 'CPU|Package|Core' } | Sort-Object Value -Descending | Select-Object -First 1; if ($null -ne $s) { $v=[double]$s.Value; $src='LibreHardwareMonitor' } } catch {}; if ($null -eq $v) { try { $z=Get-CimInstance -Namespace 'root/WMI' -ClassName 'MSAcpi_ThermalZoneTemperature' | Where-Object { $_.CurrentTemperature -gt 0 } | Sort-Object CurrentTemperature -Descending | Select-Object -First 1; if ($null -ne $z) { $v=([double]$z.CurrentTemperature/10.0)-273.15; $src='Windows WMI' } } catch {} }; if ($null -ne $v -and $v -gt 0) { Write-Output ("{0}|{1}" -f $src,[math]::Round($v,1)) }"#;

/// Parses one line shaped like `Source|temperature`.
/// Anything outside 0..=125 °C is treated as an invalid sensor value.
pub fn parse_temperature_output(stdout: &str) -> TemperatureReading {
    for line in stdout.lines().rev() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Some((source, value_text)) = line.split_once('|') else {
            continue;
        };
        let Ok(value) = value_text.trim().parse::<f64>() else {
            continue;
        };
        if !value.is_finite() || !(0.0..=125.0).contains(&value) {
            continue;
        }
        let source = source.trim();
        let source = if source.is_empty() {
            "WMI sensor".to_string()
        } else {
            source.to_string()
        };
        return TemperatureReading::ok(value as f32, source);
    }
    TemperatureReading::unavailable()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_libre_hardware_monitor_output() {
        let reading = parse_temperature_output("LibreHardwareMonitor|62.5\r\n");
        assert_eq!(reading.status, TempStatus::Ok);
        assert_eq!(reading.celsius, Some(62.5));
        assert_eq!(reading.source.as_deref(), Some("LibreHardwareMonitor"));
    }

    #[test]
    fn reads_windows_wmi_output() {
        let reading = parse_temperature_output("Windows WMI|45.2\n");
        assert_eq!(reading.status, TempStatus::Ok);
        assert_eq!(reading.celsius, Some(45.2));
        assert_eq!(reading.source.as_deref(), Some("Windows WMI"));
    }

    #[test]
    fn empty_output_means_unavailable() {
        assert_eq!(
            parse_temperature_output(""),
            TemperatureReading::unavailable()
        );
        assert_eq!(
            parse_temperature_output("   \r\n"),
            TemperatureReading::unavailable()
        );
    }

    #[test]
    fn invalid_values_are_ignored() {
        assert_eq!(
            parse_temperature_output("Windows WMI|999"),
            TemperatureReading::unavailable()
        );
        assert_eq!(
            parse_temperature_output("Windows WMI|-5"),
            TemperatureReading::unavailable()
        );
        assert_eq!(
            parse_temperature_output("Windows WMI|not-a-number"),
            TemperatureReading::unavailable()
        );
        assert_eq!(
            parse_temperature_output("no delimiter here"),
            TemperatureReading::unavailable()
        );
    }

    #[test]
    fn uses_the_last_valid_line() {
        let reading = parse_temperature_output("bad|999\nWindows WMI|51.0\nnoise\n");
        assert_eq!(reading.celsius, Some(51.0));
    }

    #[test]
    fn script_has_both_sensor_sources() {
        assert!(WMI_TEMP_SCRIPT.contains("root/LibreHardwareMonitor"));
        assert!(WMI_TEMP_SCRIPT.contains("MSAcpi_ThermalZoneTemperature"));
        assert!(WMI_TEMP_SCRIPT.contains("Windows WMI"));
    }
}
