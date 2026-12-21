use crate::daemon::DaemonError;
use std::process::Command;
use tracing;

/// Manages Android Debug Bridge (ADB) device detection, reverse port forwarding, and system property queries.
pub struct AdbTransportManager;

impl AdbTransportManager {
    /// Locates the `adb` binary path on the host system, checking environment variables and default Android SDK locations.
    pub fn find_adb_path() -> String {
        if let Ok(path) = std::env::var("ADB_PATH") {
            return path;
        }

        let home = std::env::var("HOME").unwrap_or_default();
        let default_android_sdk_adb = format!("{}/Android/Sdk/platform-tools/adb", home);

        if std::path::Path::new(&default_android_sdk_adb).exists() {
            return default_android_sdk_adb;
        }

        "adb".to_string()
    }

    /// Lists all connected Android device serial numbers via `adb devices`.
    pub fn list_devices() -> Vec<String> {
        let adb_bin = Self::find_adb_path();
        let output = Command::new(adb_bin).arg("devices").output();

        let mut devices = Vec::new();
        if let Ok(out) = output {
            let stdout = String::from_utf8_lossy(&out.stdout);
            for line in stdout.lines() {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.len() >= 2 && parts[1] == "device" {
                    devices.push(parts[0].to_string());
                }
            }
        }
        devices
    }

    /// Size in pixels of the device's screen, held in landscape as the client shows the stream.
    pub fn screen_size(serial: Option<&str>) -> Result<(u32, u32), DaemonError> {
        let mut command = Command::new(Self::find_adb_path());
        if let Some(s) = serial {
            command.args(["-s", s]);
        }
        let output = command.args(["shell", "wm", "size"]).output()?;
        parse_screen_size(&String::from_utf8_lossy(&output.stdout))
            .ok_or_else(|| DaemonError::other("Couldn't read the device's screen size"))
    }

    /// Configures ADB reverse TCP port forwarding (`adb reverse tcp:local_port tcp:remote_port`) for low-latency USB streaming.
    pub fn setup_port_forwarding(
        device_serial: Option<&str>,
        local_port: u16,
        remote_port: u16,
    ) -> Result<(), DaemonError> {
        let adb_bin = Self::find_adb_path();
        tracing::info!("Using ADB binary: {}", adb_bin);
        tracing::info!(
            "Setting up ADB reverse port forward: tcp:{} -> tcp:{} (device: {:?})",
            local_port,
            remote_port,
            device_serial.unwrap_or("default")
        );

        let mut cmd = Command::new(&adb_bin);
        if let Some(serial) = device_serial {
            cmd.args(["-s", serial]);
        }
        cmd.args([
            "reverse",
            &format!("tcp:{}", remote_port),
            &format!("tcp:{}", local_port),
        ]);

        let reverse_output = cmd.output();

        match reverse_output {
            Ok(out) => {
                if out.status.success() {
                    tracing::info!("SUCCESS: ADB reverse port forward configured");
                    Ok(())
                } else {
                    let err = String::from_utf8_lossy(&out.stderr);
                    tracing::error!("ADB reverse error: {}", err);
                    Err(DaemonError::other(format!("ADB reverse failed: {}", err)))
                }
            }
            Err(e) => {
                tracing::error!("Failed to execute adb binary ({}): {}", adb_bin, e);
                Err(DaemonError::from(e))
            }
        }
    }

    /// Tears down a reverse port forward previously established by `setup_port_forwarding`.
    ///
    /// Failures are logged rather than returned: this runs on teardown paths that must finish
    /// regardless (stopping a stream, reacting to an unplugged device), and a device that is
    /// already gone has no forward left to remove in the first place.
    pub fn remove_port_forwarding(device_serial: Option<&str>, remote_port: u16) {
        let adb_bin = Self::find_adb_path();
        tracing::info!(
            "Removing ADB reverse port forward tcp:{} (device: {:?})",
            remote_port,
            device_serial.unwrap_or("default")
        );

        let mut cmd = Command::new(&adb_bin);
        if let Some(serial) = device_serial {
            cmd.args(["-s", serial]);
        }
        cmd.args(["reverse", "--remove", &format!("tcp:{}", remote_port)]);

        match cmd.output() {
            Ok(out) if out.status.success() => {}
            Ok(out) => tracing::debug!(
                "ADB reverse --remove tcp:{} did not succeed: {}",
                remote_port,
                String::from_utf8_lossy(&out.stderr).trim()
            ),
            Err(e) => tracing::debug!(
                "Failed to execute adb to remove reverse tcp:{}: {}",
                remote_port,
                e
            ),
        }
    }

    /// Queries device metadata (`ro.product.marketname`, `ro.product.model`) and determines display form factor (tablet vs phone).
    pub fn get_device_details(serial: Option<&str>) -> (String, bool) {
        let adb_bin = Self::find_adb_path();

        let query_prop = |prop: &str| -> String {
            let mut cmd = Command::new(&adb_bin);
            if let Some(s) = serial {
                cmd.args(["-s", s]);
            }
            cmd.args(["shell", "getprop", prop]);
            if let Ok(out) = cmd.output() {
                String::from_utf8_lossy(&out.stdout).trim().to_string()
            } else {
                String::new()
            }
        };

        let market_name = query_prop("ro.product.marketname");
        let model = query_prop("ro.product.model");
        let characteristics = query_prop("ro.build.characteristics").to_lowercase();

        let display_name = if !market_name.is_empty() {
            market_name
        } else if !model.is_empty() {
            model
        } else {
            serial.unwrap_or("Android Device").to_string()
        };

        let name_lower = display_name.to_lowercase();

        let is_tablet = if characteristics.contains("tablet")
            || name_lower.contains("pad")
            || name_lower.contains("tab")
        {
            true
        } else if name_lower.contains("phone")
            || name_lower.contains("pixel")
            || name_lower.contains("galaxy s")
        {
            false
        } else {
            // Fallback: check screen aspect ratio via `wm size`
            let mut cmd_size = Command::new(&adb_bin);
            if let Some(s) = serial {
                cmd_size.args(["-s", s]);
            }
            cmd_size.args(["shell", "wm", "size"]);
            if let Ok(out) = cmd_size.output() {
                let size_str = String::from_utf8_lossy(&out.stdout);
                if let Some(dims) = size_str.split(':').nth(1) {
                    let parts: Vec<&str> = dims.trim().split('x').collect();
                    if parts.len() == 2 {
                        let w: f64 = parts[0].parse().unwrap_or(0.0);
                        let h: f64 = parts[1].parse().unwrap_or(0.0);
                        if w > 0.0 && h > 0.0 {
                            let ratio = (w.max(h)) / (w.min(h));
                            // Smartphones typically have tall aspect ratios > 1.8 (e.g. 2.16)
                            return (display_name, ratio < 1.8);
                        }
                    }
                }
            }
            true
        };

        (display_name, is_tablet)
    }
}

/// Reads `wm size`: an "Override size" line wins over the "Physical size" one. The result is
/// landscape, with even sides as H.264 requires.
fn parse_screen_size(output: &str) -> Option<(u32, u32)> {
    let size_after = |label: &str| {
        let line = output.lines().find_map(|l| l.trim().strip_prefix(label))?;
        let (w, h) = line.trim().split_once('x')?;
        Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?))
    };
    let (w, h) = size_after("Override size:").or_else(|| size_after("Physical size:"))?;
    let (long, short) = landscape_even(w, h);
    (short > 0).then_some((long, short))
}

/// A screen size held in landscape, with even sides as H.264 requires.
pub fn landscape_even(w: u32, h: u32) -> (u32, u32) {
    (w.max(h) & !1, w.min(h) & !1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_size_is_landscape_and_prefers_the_override() {
        assert_eq!(
            parse_screen_size("Physical size: 1600x2560\n"),
            Some((2560, 1600))
        );
        assert_eq!(
            parse_screen_size("Physical size: 1600x2560\nOverride size: 1201x1921\n"),
            Some((1920, 1200))
        );
        assert_eq!(parse_screen_size("error: device unauthorized"), None);
    }
}
