//! What the notes routes accept: library names, note paths and content
//! hashes, checked once at the boundary.
//!
//! The rules are those the desktop's Notes sync already keeps
//! (`aura-store-notes`): a path is relative, `/`-separated, with no empty,
//! `.` or `..` segment, no backslash or control character and no drive
//! letter, so no path can name something outside its library on any
//! device.

use std::fmt;

/// The longest library name, in characters.
const NAME_MAX: usize = 120;
/// The longest note path, in characters.
const PATH_MAX: usize = 1024;

/// The SHA-256 of empty contents: an empty note is never sent to Blob.
pub const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

/// A library's name: trimmed, 1 to 120 characters, without `/`, `\` or a
/// control character, and not `.` or `..`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryName(String);

impl LibraryName {
    /// `raw` trimmed, if it is a name.
    ///
    /// # Errors
    /// What is wrong with it.
    pub fn parse(raw: &str) -> Result<Self, &'static str> {
        let name = raw.trim();
        let fine = (1..=NAME_MAX).contains(&name.chars().count())
            && !name
                .chars()
                .any(|c| c == '/' || c == '\\' || c.is_control())
            && name != "."
            && name != "..";
        if fine {
            Ok(Self(name.to_string()))
        } else {
            Err("a library name is 1 to 120 characters, without / \\ or control characters")
        }
    }

    /// The name as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A note's path in its library.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NotePath(String);

impl NotePath {
    /// `raw`, if it is a path a library holds.
    ///
    /// # Errors
    /// What is wrong with it.
    pub fn parse(raw: &str) -> Result<Self, &'static str> {
        let bytes = raw.as_bytes();
        let drive = bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic();
        let fine = !raw.is_empty()
            && raw.chars().count() <= PATH_MAX
            && !raw.chars().any(|c| c == '\\' || c.is_control())
            && !raw.starts_with('/')
            && !drive
            && raw
                .split('/')
                .all(|part| !part.is_empty() && part != "." && part != "..");
        if fine {
            Ok(Self(raw.to_string()))
        } else {
            Err(
                "a path is 1 to 1024 characters, relative, /-separated, with no empty, . or .. \
                 part, no backslash, control character or drive",
            )
        }
    }

    /// The path as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A content hash: a SHA-256 as 64 lowercase hex digits.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Sha256(String);

impl Sha256 {
    /// `raw`, if it is 64 lowercase hex digits.
    ///
    /// # Errors
    /// What is wrong with it.
    pub fn parse(raw: &str) -> Result<Self, &'static str> {
        let fine = raw.len() == 64 && raw.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        if fine {
            Ok(Self(raw.to_string()))
        } else {
            Err("a sha256 is 64 lowercase hex digits")
        }
    }

    /// The SHA-256 of `bytes`.
    #[must_use]
    pub fn of(bytes: &[u8]) -> Self {
        use sha2::Digest;
        Self(hex::encode(sha2::Sha256::digest(bytes)))
    }

    /// The hash as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether it is the hash of empty contents.
    #[must_use]
    pub fn is_empty_contents(&self) -> bool {
        self.0 == EMPTY_SHA256
    }
}

impl fmt::Display for Sha256 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_names_are_trimmed_and_checked() {
        assert_eq!(LibraryName::parse("  Notes ").unwrap().as_str(), "Notes");
        for bad in ["", "  ", ".", "..", "a/b", "a\\b", "a\nb", &"x".repeat(121)] {
            assert!(LibraryName::parse(bad).is_err(), "{bad:?}");
        }
        assert!(
            LibraryName::parse(&"é".repeat(120)).is_ok(),
            "characters, not bytes"
        );
    }

    #[test]
    fn paths_stay_inside_their_library() {
        for good in ["a.md", "folder/b c.md", "x/y/z.txt", ".hidden", "a..b"] {
            assert!(NotePath::parse(good).is_ok(), "{good:?}");
        }
        for bad in [
            "",
            "/a",
            "a//b",
            "a/",
            "./a",
            "a/../b",
            "..",
            "a\\b",
            "C:x",
            "a\u{7f}",
            "a\tb",
            &"x".repeat(1025),
        ] {
            assert!(NotePath::parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn hashes_are_lowercase_hex_of_sha256s_length() {
        assert!(Sha256::of(b"").is_empty_contents());
        assert_eq!(
            Sha256::of(b"abc").as_str(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(Sha256::parse(EMPTY_SHA256).is_ok());
        for bad in ["", "ab", &"A".repeat(64), &"g".repeat(64), &"a".repeat(65)] {
            assert!(Sha256::parse(bad).is_err(), "{bad:?}");
        }
    }
}
