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

/// Why the screen's own profile isn't being used (R6-M1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FallbackReason {
    /// The system named a profile, but it couldn't be read or parsed.
    Unreadable,
    /// The profile was read, but tiles can't be drawn into it (a greyscale
    /// profile, say).
    CantDrawTiles,
}

/// What a read of the screen's profile found.
#[derive(Clone, Debug, PartialEq)]
pub struct DisplayProfileRead {
    /// The profile to draw with: sRGB when there is none, or none usable.
    pub profile: IccProfile,
    /// `None`: the profile is usable, or the system reported none.
    pub fell_back: Option<FallbackReason>,
}

/// Worker only: reads the profile file (Windows) and parses the profile.
/// sRGB when the system reports none, one that can't be read, or one the
/// tiles can't be drawn into (R6-M1: a greyscale profile, say).
pub fn read_display_profile(source: ProfileSource) -> DisplayProfileRead {
    let reported = match source {
        // macOS gives no bytes when the screen has no colour space.
        ProfileSource::Bytes(bytes) if bytes.is_empty() => Reported::Nothing,
        ProfileSource::Bytes(bytes) => Reported::Bytes(bytes),
        ProfileSource::Monitor(monitor) => platform::profile_file(monitor),
    };
    let srgb = |fell_back| DisplayProfileRead {
        profile: IccProfile::srgb(),
        fell_back,
    };
    let bytes = match reported {
        Reported::Nothing => return srgb(None),
        Reported::Unreadable => return srgb(Some(FallbackReason::Unreadable)),
        Reported::Bytes(bytes) => bytes,
    };
    match IccProfile::from_bytes(&bytes) {
        Err(_) => srgb(Some(FallbackReason::Unreadable)),
        Ok(profile) if !can_draw_tiles(&profile) => srgb(Some(FallbackReason::CantDrawTiles)),
        Ok(profile) => DisplayProfileRead {
            profile,
            fell_back: None,
        },
    }
}

/// What the system reported for a screen.
#[derive(Debug)]
enum Reported {
    /// No profile: sRGB is right, and nothing is said.
    Nothing,
    Bytes(Vec<u8>),
    /// A profile was named but its file couldn't be read (Windows only).
    #[cfg_attr(not(windows), allow(dead_code))]
    Unreadable,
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

    use super::{MonitorId, ProfileSource, Reported};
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

    pub fn profile_file(_monitor: MonitorId) -> Reported {
        Reported::Nothing
    }
}

#[cfg(windows)]
mod platform {
    //! The window's monitor, and the colour profile Windows has for it.
    //! With HDR or Automatic Colour Management on, Windows reports no
    //! profile and treats the app as sRGB, so sRGB is then right.

    use super::{MonitorId, ProfileSource, Reported};
    use raw_window_handle::RawWindowHandle;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;
    use windows_sys::Win32::Graphics::Gdi::{
        CreateDCW, DeleteDC, GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO,
        MONITORINFOEXW, MonitorFromWindow,
    };
    use windows_sys::Win32::UI::ColorSystem::GetICMProfileW;

    /// The longest profile path asked for, in UTF-16 units (Windows' own
    /// longest path).
    const MAX_PROFILE_PATH: usize = 32_768;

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
    /// `Nothing` when Windows names none; `Unreadable` when it names one
    /// that can't be read.
    pub fn profile_file(monitor: MonitorId) -> Reported {
        let monitor = monitor.0 as usize as HMONITOR;
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        // SAFETY: `info` is a MONITORINFOEXW whose size is given in cbSize,
        // as GetMonitorInfoW requires for the extended form.
        let found = unsafe { GetMonitorInfoW(monitor, (&raw mut info).cast::<MONITORINFO>()) };
        if found == 0 {
            return Reported::Nothing;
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
            return Reported::Nothing;
        }
        let mut path = vec![0u16; 1024];
        let mut len = path.len() as u32;
        // SAFETY: `path` holds `len` UTF-16 units; `dc` is the DC made above.
        let mut ok = unsafe { GetICMProfileW(dc, &mut len, path.as_mut_ptr()) };
        // On failure for want of room, `len` is the room needed: a profile
        // is named, and is asked for once more with that much.
        let named = ok == 0 && len as usize > path.len();
        if named && len as usize <= MAX_PROFILE_PATH {
            path = vec![0u16; len as usize];
            len = path.len() as u32;
            // SAFETY: as above, with the larger buffer; `dc` is still live.
            ok = unsafe { GetICMProfileW(dc, &mut len, path.as_mut_ptr()) };
        }
        // SAFETY: `dc` was made by CreateDCW and is not used again.
        unsafe { DeleteDC(dc) };
        if ok == 0 {
            return if named {
                Reported::Unreadable
            } else {
                Reported::Nothing
            };
        }
        let end = path.iter().position(|&c| c == 0).unwrap_or(path.len());
        let path = PathBuf::from(OsString::from_wide(&path[..end]));
        std::fs::read(path).map_or(Reported::Unreadable, Reported::Bytes)
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod platform {
    //! Other systems: sRGB is assumed.

    use super::{MonitorId, ProfileSource, Reported};
    use raw_window_handle::RawWindowHandle;

    pub fn current_monitor(_handle: RawWindowHandle) -> Option<MonitorId> {
        None
    }

    pub fn profile_source(_handle: Option<RawWindowHandle>, monitor: MonitorId) -> ProfileSource {
        ProfileSource::Monitor(monitor)
    }

    pub fn profile_file(_monitor: MonitorId) -> Reported {
        Reported::Nothing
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
    /// Why the last read for the window's screen fell back to sRGB. Kept
    /// apart from the profile: a fallback is sRGB too (B8).
    fell_back: Option<FallbackReason>,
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
            fell_back: None,
            monitor: None,
            asked_at: None,
            in_flight: None,
        }
    }

    pub fn profile(&self) -> &IccProfile {
        &self.profile
    }

    /// Why the screen's own profile isn't used; `None` when it is, or when
    /// the system reports none.
    pub fn fell_back(&self) -> Option<FallbackReason> {
        self.fell_back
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
    pub fn on_result(&mut self, monitor: MonitorId, read: DisplayProfileRead) -> bool {
        if self.monitor != Some(monitor) {
            return false;
        }
        if self.in_flight == Some(monitor) {
            self.in_flight = None;
        }
        // Updated on every result, whether or not the profile changed: a
        // usable sRGB has the same hash as the fallback (B8).
        self.fell_back = read.fell_back;
        let profile = read.profile;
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

    /// A read that found `profile` usable.
    fn usable(profile: IccProfile) -> DisplayProfileRead {
        DisplayProfileRead {
            profile,
            fell_back: None,
        }
    }

    fn read_bytes(bytes: &[u8]) -> DisplayProfileRead {
        read_display_profile(ProfileSource::Bytes(bytes.to_vec()))
    }

    #[test]
    fn profile_bytes_are_read_as_a_profile() {
        let p3 = IccProfile::display_p3();
        assert_eq!(read_bytes(p3.bytes()), usable(p3));
    }

    #[test]
    fn bytes_that_are_not_a_profile_give_srgb() {
        assert_eq!(read_bytes(b"not a profile").profile, IccProfile::srgb());
        assert_eq!(read_bytes(&[]).profile, IccProfile::srgb());
    }

    // R6-M1: a profile that reads but can't take the working space's colour
    // is no use for a screen.

    #[test]
    fn a_profile_that_cannot_draw_colour_gives_srgb() {
        for gray in [IccProfile::gray_gamma22(), IccProfile::linear_gray()] {
            let read = read_bytes(gray.bytes());
            assert_eq!(read.profile, IccProfile::srgb(), "{}", gray.description());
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
            let read = read_bytes(rgb.bytes());
            assert_eq!(read, usable(rgb.clone()), "{}", rgb.description());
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
        assert!(!state.on_result(MonitorId(1), usable(IccProfile::srgb())));
        assert_eq!(state.tick(at(start, 900), ONE, true), None);
        assert_eq!(state.tick(at(start, 1_001), ONE, true), ONE);
        assert!(!state.on_result(MonitorId(1), usable(IccProfile::srgb())));
        // Not looked at again while the window is in the background.
        assert_eq!(state.tick(at(start, 3_000), ONE, false), None);
    }

    #[test]
    fn monitor_change_is_read_at_once() {
        let start = Instant::now();
        let mut state = DisplayProfileState::new();
        assert_eq!(state.tick(at(start, 0), ONE, true), ONE);
        assert!(!state.on_result(MonitorId(1), usable(IccProfile::srgb())));
        assert_eq!(state.tick(at(start, 10), TWO, true), TWO);
    }

    #[test]
    fn monitor_change_is_read_even_in_the_background() {
        let start = Instant::now();
        let mut state = DisplayProfileState::new();
        assert_eq!(state.tick(at(start, 0), ONE, true), ONE);
        assert!(!state.on_result(MonitorId(1), usable(IccProfile::srgb())));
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
        assert!(!state.on_result(MonitorId(1), usable(IccProfile::display_p3())));
        assert_eq!(state.profile(), &IccProfile::srgb());
        // The answer for the screen the window is on still counts.
        assert!(state.on_result(MonitorId(2), usable(IccProfile::display_p3())));
        assert_eq!(state.profile(), &IccProfile::display_p3());
    }

    #[test]
    fn changed_profile_reports_true() {
        let start = Instant::now();
        let mut state = DisplayProfileState::new();
        assert_eq!(state.tick(at(start, 0), ONE, true), ONE);
        assert!(state.on_result(MonitorId(1), usable(IccProfile::display_p3())));
        assert_eq!(state.profile(), &IccProfile::display_p3());
    }

    #[test]
    fn no_monitor_asks_for_nothing() {
        let start = Instant::now();
        let mut state = DisplayProfileState::new();
        assert_eq!(state.tick(at(start, 0), None, true), None);
        assert_eq!(state.tick(at(start, 16), ONE, true), ONE);
    }

    // R6-M1's remainder: a fallback is said, not silent.

    #[test]
    fn an_unusable_screen_profile_says_so() {
        let garbage = read_bytes(b"not a profile");
        assert_eq!(garbage.profile, IccProfile::srgb());
        assert_eq!(garbage.fell_back, Some(FallbackReason::Unreadable));
        let gray = read_bytes(IccProfile::gray_gamma22().bytes());
        assert_eq!(gray.profile, IccProfile::srgb());
        assert_eq!(gray.fell_back, Some(FallbackReason::CantDrawTiles));

        // The window keeps it, and the top bar says so.
        let start = Instant::now();
        let mut state = DisplayProfileState::new();
        assert_eq!(state.tick(at(start, 0), ONE, true), ONE);
        state.on_result(MonitorId(1), gray);
        assert_eq!(state.fell_back(), Some(FallbackReason::CantDrawTiles));
        assert_eq!(state.profile(), &IccProfile::srgb());
        assert_eq!(
            crate::notices::SCREEN_PROFILE_FALLBACK_TEXT,
            "Your screen's colour profile can't be used. Showing colours as standard sRGB."
        );
    }

    #[test]
    fn no_reported_profile_says_nothing() {
        // macOS: the screen has no colour space, so no bytes. Elsewhere:
        // the system names no profile file for the monitor.
        for read in [
            read_bytes(&[]),
            read_display_profile(ProfileSource::Monitor(MonitorId(0))),
        ] {
            assert_eq!(read.fell_back, None);
            assert_eq!(read.profile, IccProfile::srgb());
        }
        let start = Instant::now();
        let mut state = DisplayProfileState::new();
        assert_eq!(state.tick(at(start, 0), ONE, true), ONE);
        state.on_result(MonitorId(1), read_bytes(&[]));
        assert_eq!(state.fell_back(), None);
    }

    #[test]
    fn the_badge_clears_when_srgb_itself_is_read() {
        let start = Instant::now();
        let mut state = DisplayProfileState::new();
        assert_eq!(state.tick(at(start, 0), ONE, true), ONE);
        state.on_result(MonitorId(1), read_bytes(b"not a profile"));
        assert_eq!(state.fell_back(), Some(FallbackReason::Unreadable));
        // The screen is set to sRGB itself: the same profile as the
        // fallback, so nothing is drawn again, but the badge goes (B8).
        assert_eq!(state.tick(at(start, 1_001), ONE, true), ONE);
        let srgb = read_bytes(IccProfile::srgb().bytes());
        assert!(!state.on_result(MonitorId(1), srgb));
        assert_eq!(state.fell_back(), None);
    }

    #[test]
    fn a_fallback_for_a_monitor_we_left_is_ignored() {
        let start = Instant::now();
        let mut state = DisplayProfileState::new();
        assert_eq!(state.tick(at(start, 0), ONE, true), ONE);
        assert_eq!(state.tick(at(start, 10), TWO, true), TWO);
        state.on_result(MonitorId(1), read_bytes(b"not a profile"));
        assert_eq!(state.fell_back(), None);
    }
}
