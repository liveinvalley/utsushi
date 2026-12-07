#![cfg(windows)]

use windows::Wdk::System::SystemServices::RtlGetVersion;
use windows::Win32::System::SystemInformation::OSVERSIONINFOW;
use windows::core::Result;

pub fn run() -> Result<()> {
    println!("OS build: {}", os_build()?);
    // The target this executable was built for, which is also the architecture
    // the process runs as (an x64 build emulated on arm64 is an x64 process).
    println!("Process architecture: {}", std::env::consts::ARCH);
    Ok(())
}

/// `GetVersionExW` depends on the application manifest; `RtlGetVersion` does not.
fn os_build() -> Result<u32> {
    let mut info = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` is a valid, writable structure and its size field is set.
    unsafe { RtlGetVersion(&mut info) }.ok()?;
    Ok(info.dwBuildNumber)
}

#[cfg(test)]
mod tests {
    #[test]
    fn os_build_is_reported() {
        assert!(super::os_build().unwrap() > 0);
    }
}
