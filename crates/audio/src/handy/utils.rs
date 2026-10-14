// Copied from Handy (https://github.com/cjpais/Handy, MIT, Copyright (c) 2025 CJ Pais).
// Origin, commit and talkloft changes: UPSTREAM.md in this directory.
/// Returns the appropriate CPAL host for the current platform.
/// On Linux, uses ALSA host. On other platforms, uses the default host.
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
