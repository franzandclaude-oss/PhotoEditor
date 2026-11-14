//! The colour profile of the screen the window is on (plan, Task 13c).

use pe_color::{Ch, FromWorking, IccProfile};
use raw_window_handle::HasWindowHandle;
use std::time::{Duration, Instant};

/// Which monitor the window is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MonitorId(pub u64);

/// Where the profile's bytes come from. `Bytes` is used on macOS, where
/// they must be fetched on the main thread.
#[derive(Clone, Debug, PartialEq)]
pub enum ProfileSource {
    Monitor(MonitorId),
    Bytes(Vec<u8>),
}

/// Worker only: reads the profile file (Windows) and parses the profile.
/// sRGB when the system reports none, one that can't be read, or one the
/// tiles can't be drawn into (R6-M1: a greyscale profile, say).
pub fn read_display_profile(source: ProfileSource) -> IccProfile {
    let bytes = match source {
        ProfileSource::Bytes(bytes) => Some(bytes),
        ProfileSource::Monitor(monitor) => platform::profile_file(monitor),
    };
    bytes
        .and_then(|bytes| IccProfile::from_bytes(&bytes).ok())
        .filter(can_draw_tiles)
        .unwrap_or_else(IccProfile::srgb)
}

/// Whether both conversions the renderer makes to the screen, from grey
/// and from colour working data, can be built for `profile`.
fn can_draw_tiles(profile: &IccProfile) -> bool {
    [Ch::Gray, Ch::Rgb]
        .into_iter()
        .all(|working| FromWorking::new(profile, working, Ch::Rgb).is_ok())
}

/// Which monitor the window is on. UI thread; an in-memory query, no file
/// access. `None` when the system won't say (yet).
pub fn current_monitor(frame: &eframe::Frame) -> Option<MonitorId> {
    let handle = frame.window_handle().ok()?;
    platform::current_monitor(handle.as_raw())
}

/// What the worker should read for `monitor`. UI thread. On macOS the
/// profile's bytes are fetched here (an in-memory copy, not a file read),
/// because the system must be asked on the main thread.
pub fn profile_source(frame: &eframe::Frame, monitor: MonitorId) -> ProfileSource {
    let handle = frame.window_handle().ok();
    platform::profile_source(handle.map(|h| h.as_raw()), monitor)
}

#[cfg(target_os = "macos")]
mod platform {
    //! The window's screen and its colour space, from AppKit.

    use super::{MonitorId, ProfileSource};
    use objc2::rc::Retained;
    use objc2_app_kit::{NSScreen, NSView};
    use objc2_foundation::{NSNumber, ns_string};
    use raw_window_handle::RawWindowHandle;

    fn screen(handle: RawWindowHandle) -> Option<Retained<NSScreen>> {
        let RawWindowHandle::AppKit(handle) = handle else {
            return None;
        };
        // SAFETY: the handle comes from the live window eframe is drawing
        // (eframe's `Frame`, borrowed for this frame), and its `ns_view` is
        // that window's NSView. We are on the main thread, in `App::ui`.
        let view = unsafe { Retained::retain(handle.ns_view.as_ptr().cast::<NSView>()) }?;
        // Before the window is shown it may have no screen yet.
        view.window()?.screen()
    }

    pub fn current_monitor(handle: RawWindowHandle) -> Option<MonitorId> {
        let screen = screen(handle)?;
        let number = screen
            .deviceDescription()
            .objectForKey(ns_string!("NSScreenNumber"))?
            .downcast::<NSNumber>()
            .ok()?;
        Some(MonitorId(u64::from(number.unsignedIntValue())))
    }

    pub fn profile_source(handle: Option<RawWindowHandle>, monitor: MonitorId) -> ProfileSource {
        let bytes = handle
            .and_then(screen)
            .and_then(|screen| screen.colorSpace())
            .and_then(|space| space.ICCProfileData())
            .map(|data| data.to_vec())
            .unwrap_or_default();
        // Nothing to read here: the monitor only names what was asked for.
        let _ = monitor;
        ProfileSource::Bytes(bytes)
    }

    pub fn profile_file(_monitor: MonitorId) -> Option<Vec<u8>> {
        None
    }
}

#[cfg(windows)]
mod platform {
    //! The window's monitor, and the colour profile Windows has for it.
    //! With HDR or Automatic Colour Management on, Windows reports no
    //! profile and treats the app as sRGB, so sRGB is then right.

    use super::{MonitorId, ProfileSource};
    use raw_window_handle::RawWindowHandle;
    use windows_sys::Win32::Graphics::Gdi::{
        CreateDCW, DeleteDC, GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO,
        MONITORINFOEXW, MonitorFromWindow,
    };
    use windows_sys::Win32::UI::ColorSystem::GetICMProfileW;

    pub fn current_monitor(handle: RawWindowHandle) -> Option<MonitorId> {
        let RawWindowHandle::Win32(handle) = handle else {
            return None;
        };
        // SAFETY: an in-memory query on the live window's handle.
        let monitor =
            unsafe { MonitorFromWindow(handle.hwnd.get() as _, MONITOR_DEFAULTTONEAREST) };
        (!monitor.is_null()).then_some(MonitorId(monitor as usize as u64))
    }

    pub fn profile_source(_handle: Option<RawWindowHandle>, monitor: MonitorId) -> ProfileSource {
        ProfileSource::Monitor(monitor)
    }

    /// The bytes of the profile file Windows has for `monitor`'s display.
    pub fn profile_file(monitor: MonitorId) -> Option<Vec<u8>> {
        let monitor = monitor.0 as usize as HMONITOR;
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        // SAFETY: `info` is a MONITORINFOEXW whose size is given in cbSize,
        // as GetMonitorInfoW requires for the extended form.
        let found = unsafe { GetMonitorInfoW(monitor, (&raw mut info).cast::<MONITORINFO>()) };
        if found == 0 {
            return None;
        }
        // SAFETY: szDevice is a NUL-terminated device name filled in above.
        let dc = unsafe {
            CreateDCW(
                info.szDevice.as_ptr(),
                info.szDevice.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
            )
        };
        if dc.is_null() {
            return None;
        }
        let mut path = [0u16; 1024];
        let mut len = path.len() as u32;
        // SAFETY: `path` holds `len` UTF-16 units; `dc` is the DC made above.
        let ok = unsafe { GetICMProfileW(dc, &mut len, path.as_mut_ptr()) };
        // SAFETY: `dc` was made by CreateDCW and is not used again.
        unsafe { DeleteDC(dc) };
        if ok == 0 {
            return None;
        }
        let end = path.iter().position(|&c| c == 0).unwrap_or(path.len());
        let path = String::from_utf16(&path[..end]).ok()?;
        std::fs::read(path).ok()
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod platform {
    //! Other systems: sRGB is assumed.

    use super::{MonitorId, ProfileSource};
    use raw_window_handle::RawWindowHandle;

    pub fn current_monitor(_handle: RawWindowHandle) -> Option<MonitorId> {
        None
    }

    pub fn profile_source(_handle: Option<RawWindowHandle>, monitor: MonitorId) -> ProfileSource {
        ProfileSource::Monitor(monitor)
    }

    pub fn profile_file(_monitor: MonitorId) -> Option<Vec<u8>> {
        None
    }
}

/// How often the profile of the screen the window is on is read again, in
/// case it was changed in the system's settings.
pub const RECHECK: Duration = Duration::from_secs(1);

/// The UI's view of the display profile. Never blocks: [`profile`] returns
/// what was last read, and reading is left to the worker.
///
/// [`profile`]: DisplayProfileState::profile
#[derive(Debug)]
pub struct DisplayProfileState {
    profile: IccProfile,
    /// The monitor the window was last seen on.
    monitor: Option<MonitorId>,
    /// When a read was last asked for.
    asked_at: Option<Instant>,
    /// The monitor a read is under way for.
    in_flight: Option<MonitorId>,
}

impl Default for DisplayProfileState {
    fn default() -> Self {
        Self::new()
    }
}

impl DisplayProfileState {
    /// Starts as sRGB, until the first read comes back.
    pub fn new() -> Self {
        DisplayProfileState {
            profile: IccProfile::srgb(),
            monitor: None,
            asked_at: None,
            in_flight: None,
        }
    }

    pub fn profile(&self) -> &IccProfile {
        &self.profile
    }

    /// Call every frame. Returns a monitor to read when one is due: the
    /// window is on a different monitor, or a second has passed while the
    /// window is focused and no read is already under way.
    pub fn tick(
        &mut self,
        now: Instant,
        monitor: Option<MonitorId>,
        focused: bool,
    ) -> Option<MonitorId> {
        let monitor = monitor?;
        let moved = self.monitor != Some(monitor);
        let due = focused
            && self.in_flight.is_none()
            && self
                .asked_at
                .is_none_or(|asked| now.saturating_duration_since(asked) >= RECHECK);
        if !(moved || due) {
            return None;
        }
        self.monitor = Some(monitor);
        self.asked_at = Some(now);
        self.in_flight = Some(monitor);
        Some(monitor)
    }

    /// A finished read. Returns true when the profile really changed. A
    /// read for a monitor the window has since left is ignored.
    pub fn on_result(&mut self, monitor: MonitorId, profile: IccProfile) -> bool {
        if self.monitor != Some(monitor) {
            return false;
        }
        if self.in_flight == Some(monitor) {
            self.in_flight = None;
        }
        if profile.hash() == self.profile.hash() {
            return false;
        }
        self.profile = profile;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: Option<MonitorId> = Some(MonitorId(1));
    const TWO: Option<MonitorId> = Some(MonitorId(2));

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn profile_bytes_are_read_as_a_profile() {
        let p3 = IccProfile::display_p3();
        let read = read_display_profile(ProfileSource::Bytes(p3.bytes().to_vec()));
        assert_eq!(read, p3);
    }

    #[test]
    fn bytes_that_are_not_a_profile_give_srgb() {
        let read = read_display_profile(ProfileSource::Bytes(b"not a profile".to_vec()));
        assert_eq!(read, IccProfile::srgb());
        assert_eq!(
            read_display_profile(ProfileSource::Bytes(Vec::new())),
            IccProfile::srgb()
        );
    }

    // R6-M1: a profile that reads but can't take the working space's colour
    // is no use for a screen.

    #[test]
    fn a_profile_that_cannot_draw_colour_gives_srgb() {
        for gray in [IccProfile::gray_gamma22(), IccProfile::linear_gray()] {
            let read = read_display_profile(ProfileSource::Bytes(gray.bytes().to_vec()));
            assert_eq!(read, IccProfile::srgb(), "{}", gray.description());
        }
    }

    #[test]
    fn colour_profiles_are_kept_as_they_are() {
        for rgb in [
            IccProfile::srgb(),
            IccProfile::adobe_rgb(),
            IccProfile::prophoto(),
            IccProfile::display_p3(),
        ] {
            let read = read_display_profile(ProfileSource::Bytes(rgb.bytes().to_vec()));
            assert_eq!(read, rgb, "{}", rgb.description());
        }
    }

    #[test]
    fn display_profile_is_polled_off_thread_once_a_second() {
        let start = Instant::now();
        let mut state = DisplayProfileState::new();
        assert_eq!(state.tick(at(start, 0), ONE, true), ONE);
        // A read is in flight.
        assert_eq!(state.tick(at(start, 16), ONE, true), None);
        assert_eq!(state.tick(at(start, 500), ONE, true), None);
        assert!(!state.on_result(MonitorId(1), IccProfile::srgb()));
        assert_eq!(state.tick(at(start, 900), ONE, true), None);
        assert_eq!(state.tick(at(start, 1_001), ONE, true), ONE);
        assert!(!state.on_result(MonitorId(1), IccProfile::srgb()));
        // Not looked at again while the window is in the background.
        assert_eq!(state.tick(at(start, 3_000), ONE, false), None);
    }

    #[test]
    fn monitor_change_is_read_at_once() {
        let start = Instant::now();
        let mut state = DisplayProfileState::new();
        assert_eq!(state.tick(at(start, 0), ONE, true), ONE);
        assert!(!state.on_result(MonitorId(1), IccProfile::srgb()));
        assert_eq!(state.tick(at(start, 10), TWO, true), TWO);
    }

    #[test]
    fn monitor_change_is_read_even_in_the_background() {
        let start = Instant::now();
        let mut state = DisplayProfileState::new();
        assert_eq!(state.tick(at(start, 0), ONE, true), ONE);
        assert!(!state.on_result(MonitorId(1), IccProfile::srgb()));
        assert_eq!(state.tick(at(start, 10), TWO, false), TWO);
    }

    #[test]
    fn result_for_a_monitor_we_left_is_ignored() {
        let start = Instant::now();
        let mut state = DisplayProfileState::new();
        assert_eq!(state.tick(at(start, 0), ONE, true), ONE);
        // The window moves before the answer comes back; the new screen is
        // asked about at once.
        assert_eq!(state.tick(at(start, 10), TWO, true), TWO);
        assert!(!state.on_result(MonitorId(1), IccProfile::display_p3()));
        assert_eq!(state.profile(), &IccProfile::srgb());
        // The answer for the screen the window is on still counts.
        assert!(state.on_result(MonitorId(2), IccProfile::display_p3()));
        assert_eq!(state.profile(), &IccProfile::display_p3());
    }

    #[test]
    fn changed_profile_reports_true() {
        let start = Instant::now();
        let mut state = DisplayProfileState::new();
        assert_eq!(state.tick(at(start, 0), ONE, true), ONE);
        assert!(state.on_result(MonitorId(1), IccProfile::display_p3()));
        assert_eq!(state.profile(), &IccProfile::display_p3());
    }

    #[test]
    fn no_monitor_asks_for_nothing() {
        let start = Instant::now();
        let mut state = DisplayProfileState::new();
        assert_eq!(state.tick(at(start, 0), None, true), None);
        assert_eq!(state.tick(at(start, 16), ONE, true), ONE);
    }
}
