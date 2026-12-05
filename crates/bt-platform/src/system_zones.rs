//! **A time zone's offset from UTC, from the system's own time-zone data** (0.5.0
//! T-05-ICS-READER).
//!
//! A calendar names the zone of each time it states, and a calendar that follows RFC 5545
//! carries the rules of every zone it names (its `VTIMEZONE` components): the calendar reader
//! converts with those rules first. This is what it asks when a calendar does not carry them —
//! a time with no zone at all (RFC 5545 §3.3.5's *floating* time, "the same hour, minute and
//! second value regardless of which time zone is currently being observed", which the reader
//! takes in the zone of the machine it runs on), or a `TZID` with no `VTIMEZONE` behind it,
//! which some publishers write. The zone data is the system's, with no table of Folio's own and
//! no package (MCN §6.1):
//!
//! - **Windows**: the registry's time zones (`HKLM\…\Time Zones`) through
//!   `EnumDynamicTimeZoneInformation`, named by their key names (`W. Europe Standard Time`), and
//!   the zone the machine is set to through `GetDynamicTimeZoneInformation`; an instant is
//!   converted by `SystemTimeToTzSpecificLocalTimeEx`, which applies the year's own rules. Those
//!   are the only names Windows 10 1809 (Folio's oldest) carries: an IANA name (`Europe/Berlin`)
//!   is not one of them, so on Windows it resolves to nothing.
//! - **macOS**: the TZ database the system carries, through `NSTimeZone` (`timeZoneWithName:`
//!   for an IANA name, `localTimeZone` for the machine's); an instant is converted by
//!   `secondsFromGMTForDate:`.
//! - **Elsewhere**: nothing resolves.
//!
//! A name the system does not know answers `None`, never a zone that guesses.

/// **A zone the system knows**, resolved once and asked many times.
pub struct SystemZone(arm::Zone);

impl SystemZone {
    /// **The zone this machine is set to.** `None` when the system will not say.
    #[must_use]
    pub fn machine_zone() -> Option<Self> {
        arm::machine_default().map(Self)
    }

    /// **The zone the system knows by `name`** — an IANA name on macOS, a registry key name on
    /// Windows, compared without regard to case there. `None` for a name it does not know.
    #[must_use]
    pub fn zone_named(name: &str) -> Option<Self> {
        if name.is_empty() || name.contains('\0') {
            return None;
        }
        arm::by_name(name).map(Self)
    }

    /// **The zone's offset from UTC, in seconds east, at the instant `utc_seconds`** (seconds
    /// since 1970-01-01T00:00:00Z): the standard offset, or the daylight one when the zone's
    /// rules for that year put the instant inside it. `None` for an instant the system cannot
    /// convert (on Windows, outside the years 1601 to 30827).
    #[must_use]
    pub fn utc_offset_at(&self, utc_seconds: i64) -> Option<i32> {
        arm::offset_of_zone(&self.0, utc_seconds)
    }
}

#[cfg(windows)]
mod arm {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{
        DYNAMIC_TIME_ZONE_INFORMATION, EnumDynamicTimeZoneInformation, FileTimeToSystemTime,
        GetDynamicTimeZoneInformation, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTimeEx,
    };

    /// `TIME_ZONE_ID_INVALID`: `GetDynamicTimeZoneInformation`'s failure.
    const ZONE_ID_INVALID: u32 = u32::MAX;
    /// `ERROR_SUCCESS`, `EnumDynamicTimeZoneInformation`'s answer for an entry it filled.
    const FILLED: u32 = 0;
    /// Seconds from 1601-01-01 (a `FILETIME`'s origin) to 1970-01-01.
    const FROM_1601: i64 = 11_644_473_600;
    /// A `FILETIME`'s ticks in a second.
    const TICKS: i64 = 10_000_000;

    pub(super) type Zone = DYNAMIC_TIME_ZONE_INFORMATION;

    pub(super) fn machine_default() -> Option<Zone> {
        let mut zone = Zone::default();
        // SAFETY: `zone` is a live, writable structure of the type the call fills.
        let answer = unsafe { GetDynamicTimeZoneInformation(&raw mut zone) };
        (answer != ZONE_ID_INVALID).then_some(zone)
    }

    pub(super) fn by_name(name: &str) -> Option<Zone> {
        (0u32..)
            .map_while(|index| {
                let mut zone = Zone::default();
                // SAFETY: `zone` is a live, writable structure of the type the call fills; an
                // index past the last entry answers `ERROR_NO_MORE_ITEMS` and fills nothing.
                let answer = unsafe { EnumDynamicTimeZoneInformation(index, &raw mut zone) };
                (answer == FILLED).then_some(zone)
            })
            .find(|zone| {
                let key = &zone.TimeZoneKeyName;
                let length = key.iter().position(|unit| *unit == 0).unwrap_or(key.len());
                String::from_utf16(&key[..length]).is_ok_and(|key| key.eq_ignore_ascii_case(name))
            })
    }

    pub(super) fn offset_of_zone(zone: &Zone, utc_seconds: i64) -> Option<i32> {
        // The calendar arithmetic is the system's own: an instant becomes a `SYSTEMTIME`
        // through a `FILETIME`, and the local one comes back the same way.
        let ticks = u64::try_from(utc_seconds.checked_add(FROM_1601)?.checked_mul(TICKS)?).ok()?;
        let file_time = FILETIME {
            dwLowDateTime: (ticks & 0xFFFF_FFFF) as u32,
            dwHighDateTime: (ticks >> 32) as u32,
        };
        let mut utc = SYSTEMTIME::default();
        // SAFETY: both pointers are live structures of the types the call reads and writes.
        unsafe { FileTimeToSystemTime(&raw const file_time, &raw mut utc) }.ok()?;
        let mut local = SYSTEMTIME::default();
        // SAFETY: the three pointers are live structures of the types the call reads and
        // writes; the zone is one the system filled.
        unsafe {
            SystemTimeToTzSpecificLocalTimeEx(
                Some(std::ptr::from_ref(zone)),
                &raw const utc,
                &raw mut local,
            )
        }
        .ok()?;
        let mut local_file = FILETIME::default();
        // SAFETY: both pointers are live structures of the types the call reads and writes.
        unsafe { SystemTimeToFileTime(&raw const local, &raw mut local_file) }.ok()?;
        let local_ticks =
            (u64::from(local_file.dwHighDateTime) << 32) | u64::from(local_file.dwLowDateTime);
        let local_seconds = i64::try_from(local_ticks).ok()? / TICKS - FROM_1601;
        i32::try_from(local_seconds - utc_seconds).ok()
    }
}

#[cfg(target_os = "macos")]
mod arm {
    use objc2::rc::Retained;
    use objc2_foundation::{NSDate, NSString, NSTimeZone};

    pub(super) type Zone = Retained<NSTimeZone>;

    pub(super) fn machine_default() -> Option<Zone> {
        Some(NSTimeZone::localTimeZone())
    }

    pub(super) fn by_name(name: &str) -> Option<Zone> {
        NSTimeZone::timeZoneWithName(&NSString::from_str(name))
    }

    pub(super) fn offset_of_zone(zone: &Zone, utc_seconds: i64) -> Option<i32> {
        // An `f64` holds every second of the years a calendar names exactly.
        let date = NSDate::dateWithTimeIntervalSince1970(utc_seconds as f64);
        i32::try_from(zone.secondsFromGMTForDate(&date)).ok()
    }
}

#[cfg(all(not(windows), not(target_os = "macos")))]
mod arm {
    pub(super) type Zone = ();

    pub(super) fn machine_default() -> Option<Zone> {
        None
    }

    pub(super) fn by_name(_name: &str) -> Option<Zone> {
        None
    }

    pub(super) fn offset_of_zone(_zone: &Zone, _utc_seconds: i64) -> Option<i32> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::SystemZone;

    /// 2026-01-15T12:00:00Z and 2026-07-15T12:00:00Z.
    const WINTER: i64 = 1_768_478_400;
    const SUMMER: i64 = 1_784_116_800;

    /// The name each system knows Central Europe by.
    #[cfg(windows)]
    const BERLIN: &str = "W. Europe Standard Time";
    #[cfg(target_os = "macos")]
    const BERLIN: &str = "Europe/Berlin";

    /// RED — **a named zone's offset follows its daylight rule**: Central Europe is an hour east
    /// of UTC in January and two in July, on both systems' own data.
    ///
    /// MUTATION: answer the zone's standard bias for every instant, and July says 3600.
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn a_named_zone_moves_its_clock_for_the_summer() {
        let zone = SystemZone::zone_named(BERLIN).expect("the system knows Central Europe");
        assert_eq!(zone.utc_offset_at(WINTER), Some(3600));
        assert_eq!(zone.utc_offset_at(SUMMER), Some(7200));
    }

    /// RED — **a name the system does not know resolves to nothing**, never to a zone that
    /// guesses; the machine's own zone always answers.
    #[test]
    fn an_unknown_name_is_no_zone() {
        assert!(SystemZone::zone_named("Folio/Nowhere").is_none());
        assert!(SystemZone::zone_named("").is_none());
        #[cfg(any(windows, target_os = "macos"))]
        {
            let local = SystemZone::machine_zone().expect("the machine is set to a zone");
            let offset = local.utc_offset_at(WINTER).expect("an instant it converts");
            assert!((-14 * 3600..=14 * 3600).contains(&offset), "{offset}");
        }
    }
}
