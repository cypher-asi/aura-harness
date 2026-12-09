//! Names and hashes as textcat makes them.

use sha2::{Digest, Sha256};

/// The SHA-256 of `bytes`, as lowercase hex.
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// The minute `now_ms` falls in, in UTC, as conflict copies name it:
/// `2026-10-11 1842`.
#[must_use]
pub fn utc_minute(now_ms: u64) -> String {
    let minutes = now_ms / 60_000;
    let (days, minute_of_day) = (minutes / 1440, minutes % 1440);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}{:02}",
        minute_of_day / 60,
        minute_of_day % 60
    )
}

/// The calendar date `days` after 1970-01-01 (Howard Hinnant's
/// `civil_from_days`, for days on or after the epoch).
fn civil_from_days(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    (year, month, day)
}

/// The name of the cloud's copy of `name` in a conflict, from the
/// device called `device` at `minute` (see [`utc_minute`]): `plan
/// (conflict laptop 2026-10-11 1842).md`. `n` above 1 numbers the device
/// part (`laptop 2`) when the first name is taken.
///
/// The device name is cleaned as textcat's `conflict_path` cleans it
/// ([`conflict_device`]). textcat cleans the numbered `laptop 2` as a
/// whole, so a device name of 40 characters loses its number there; here
/// the number is added after, so every `n` names a different file.
#[must_use]
pub fn conflict_name(name: &str, device: &str, minute: &str, n: u32) -> String {
    let device = conflict_device(device);
    let device = if n > 1 {
        format!("{device} {n}")
    } else {
        device
    };
    match name.rfind('.') {
        Some(dot) if dot > 0 => format!(
            "{} (conflict {device} {minute}){}",
            &name[..dot],
            &name[dot..]
        ),
        _ => format!("{name} (conflict {device} {minute})"),
    }
}

/// `device` as conflict copies carry it, as in textcat: control
/// characters and `/ \ : ( )` dropped, at most 40 characters, trimmed,
/// and `device` when nothing is left.
#[must_use]
pub fn conflict_device(device: &str) -> String {
    let kept: String = device
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '/' | '\\' | ':' | '(' | ')'))
        .take(40)
        .collect();
    match kept.trim() {
        "" => "device".to_owned(),
        trimmed => trimmed.to_owned(),
    }
}

/// Whether `id` is a device id textcat's cloud takes: 1 to 64 of
/// `A-Za-z0-9_-`.
#[must_use]
pub fn is_device_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// `name` as a library name the cloud takes: trimmed, 1 to 120
/// characters, no `/`, `\` or control characters, not `.` or `..`.
#[must_use]
pub fn library_name(name: &str) -> Option<String> {
    let name = name.trim();
    let fine = (1..=120).contains(&name.chars().count())
        && !name
            .chars()
            .any(|c| c == '/' || c == '\\' || c.is_control())
        && name != "."
        && name != "..";
    fine.then(|| name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conflict_copies_are_named_as_textcat_names_them() {
        let minute = utc_minute(1_791_744_120_000);
        assert_eq!(minute, "2026-10-11 1842");
        assert_eq!(
            conflict_name("plan.md", "laptop", &minute, 1),
            "plan (conflict laptop 2026-10-11 1842).md"
        );
        assert_eq!(
            conflict_name("plan.md", "my/pc", &minute, 3),
            "plan (conflict mypc 3 2026-10-11 1842).md"
        );
        assert_eq!(
            conflict_name(".env", "a", &minute, 1),
            ".env (conflict a 2026-10-11 1842)"
        );
        assert_eq!(
            conflict_name("README", "", &minute, 1),
            "README (conflict device 2026-10-11 1842)"
        );
        assert_eq!(utc_minute(0), "1970-01-01 0000");
        assert_eq!(utc_minute(951_782_400_000), "2000-02-29 0000");
    }

    #[test]
    fn device_names_are_cleaned_as_textcat_cleans_them() {
        let long = "x".repeat(50);
        for (device, cleaned) in [
            ("laptop", "laptop"),
            ("my/pc", "mypc"),
            (r"C:\box", "Cbox"),
            ("mac (work)", "mac work"),
            ("  spaced  ", "spaced"),
            ("tab\there", "tabhere"),
            ("()/:", "device"),
            ("", "device"),
            (long.as_str(), &long[..40]),
            ("日本語の端末", "日本語の端末"),
        ] {
            assert_eq!(conflict_device(device), cleaned, "{device:?}");
        }
        let minute = "2026-10-11 1842";
        let numbered = conflict_name("a.md", &long, minute, 2);
        assert!(
            numbered.contains(&format!("{} 2 ", &long[..40])),
            "{numbered}"
        );
    }

    #[test]
    fn hashes_ids_and_names_follow_the_contract() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(is_device_id("a1b2c3d4e5f6a1b2c3d4e5f6"));
        assert!(!is_device_id("") && !is_device_id("a b") && !is_device_id(&"a".repeat(65)));
        assert_eq!(library_name("  Notes "), Some("Notes".into()));
        for bad in ["", "..", "a/b", "a\\b", "a\nb", &"x".repeat(121)] {
            assert_eq!(library_name(bad), None, "{bad:?}");
        }
    }
}
