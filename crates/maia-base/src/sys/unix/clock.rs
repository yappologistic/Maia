use std::ffi::CString;
use std::mem::MaybeUninit;

use crate::time::Local;

fn broken_down(seconds: i64) -> Option<libc::tm> {
    let at: libc::time_t = seconds;
    let mut out = MaybeUninit::<libc::tm>::zeroed();
    // SAFETY: both pointers are to live locals of the right type for the length of the call.
    // It returns null, and may leave `out` alone, when the year does not fit.
    let done = unsafe { libc::localtime_r(&raw const at, out.as_mut_ptr()) };
    // SAFETY: `tm` is integers and a pointer that may be null, so all zeros is a valid value,
    // and that or better is what `out` holds.
    (!done.is_null()).then(|| unsafe { out.assume_init() })
}

pub(crate) fn local(seconds: i64) -> Local {
    let Some(tm) = broken_down(seconds) else {
        return Local {
            year: 1970,
            month: 1,
            day: 1,
            hour: 0,
            minute: 0,
            second: 0,
            weekday: 3,
            offset: 0,
        };
    };
    Local {
        year: tm.tm_year.saturating_add(1900),
        month: tm.tm_mon as u32 + 1,
        day: tm.tm_mday as u32,
        hour: tm.tm_hour as u32,
        minute: tm.tm_min as u32,
        second: tm.tm_sec as u32,
        weekday: (tm.tm_wday as u32 + 6) % 7,
        offset: i32::try_from(tm.tm_gmtoff).unwrap_or(0),
    }
}

pub(crate) fn from_local([year, month, day, hour, minute, second]: [i32; 6]) -> Option<i64> {
    // SAFETY: as in `broken_down`, all zeros is a valid `tm`.
    let mut tm: libc::tm = unsafe { MaybeUninit::zeroed().assume_init() };
    tm.tm_year = year.checked_sub(1900)?;
    tm.tm_mon = month.checked_sub(1)?;
    tm.tm_mday = day;
    tm.tm_hour = hour;
    tm.tm_min = minute;
    tm.tm_sec = second;
    tm.tm_isdst = -1;
    // The value for "failed" is also a real moment, one second before 1970. `mktime` fills in
    // the weekday only when it succeeds, which tells the two apart.
    tm.tm_wday = -1;
    // SAFETY: `tm` is a live local, valid as shown above.
    let at = unsafe { libc::mktime(&raw mut tm) };
    (tm.tm_wday != -1).then_some(at)
}

pub(crate) fn format(seconds: i64, pattern: &str) -> String {
    let (Some(tm), Ok(pattern)) = (broken_down(seconds), CString::new(pattern)) else {
        return String::new();
    };
    let mut out = vec![0_u8; 256];
    // SAFETY: the buffer is written up to the length given, which is its own; the pattern ends
    // in a nul; `tm` came from `localtime_r`, so its fields are in range.
    let written = unsafe {
        libc::strftime(
            out.as_mut_ptr().cast(),
            out.len(),
            pattern.as_ptr(),
            &raw const tm,
        )
    };
    out.truncate(written);
    String::from_utf8_lossy(&out).into_owned()
}
