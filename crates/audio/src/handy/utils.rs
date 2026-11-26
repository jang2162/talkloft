// Copied from Handy (https://github.com/cjpais/Handy, MIT, Copyright (c) 2025 CJ Pais).
// Origin, commit and talkloft changes: UPSTREAM.md in this directory.
/// Returns the appropriate CPAL host for the current platform.
/// On Linux, uses ALSA host. On other platforms, uses the default host.
// talkloft: `capture` 기능 뒤(UPSTREAM.md 「talkloft 변경」).
#[cfg(feature = "capture")]
pub fn get_cpal_host() -> cpal::Host {
    #[cfg(target_os = "linux")]
    {
        cpal::host_from_id(cpal::HostId::Alsa).unwrap_or_else(|_| cpal::default_host())
    }
    #[cfg(not(target_os = "linux"))]
    {
        cpal::default_host()
    }
}
