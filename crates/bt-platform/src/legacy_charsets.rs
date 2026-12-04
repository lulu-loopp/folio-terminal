//! **Text in a legacy Chinese charset, decoded by the system** (0.5.0 T-05-MAIL-CLIENTS).
//!
//! Mail still arrives labelled `GBK`, `GB2312` or `GB18030`, and the workspace carries no
//! table for those charsets: a table of twenty thousand rows is a package (`encoding_rs`)
//! or a file nobody here wrote, and 0.5.0 adds no package (MCN §6.1). Both systems Folio
//! ships on already decode them, so the decoding is theirs: `MultiByteToWideChar` with
//! code page 54936 (GB18030) on Windows, `NSString` with
//! `kCFStringEncodingGB_18030_2000` on macOS. GB18030 is a superset of GBK, which is a
//! superset of GB2312, so one decoder reads all three labels.
//!
//! The decoding is **strict**: bytes that are not GB18030 answer `None`, never a string
//! with the system's substitutes in it, so the caller decides how to show text it could
//! not read (the mail model falls back to a lossy UTF-8 reading and says so). A platform
//! with neither decoder answers `None` for every input.

/// **`bytes` read as GB18030** (and so as GBK and GB2312), or `None` when they are not
/// that charset or this system cannot decode it.
#[must_use]
pub fn decode_gbk(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() {
        return Some(String::new());
    }
    arm::decode_gb18030(bytes)
}

#[cfg(windows)]
mod arm {
    use windows::Win32::Globalization::{MB_ERR_INVALID_CHARS, MultiByteToWideChar};

    /// GB18030's code page.
    const GB18030: u32 = 54_936;

    pub(super) fn decode_gb18030(bytes: &[u8]) -> Option<String> {
        // The API counts in `i32`; a longer input is not one a mail part this size carries.
        i32::try_from(bytes.len()).ok()?;
        // SAFETY: `bytes` is a live slice whose length the binding passes; with no output
        // buffer the call only measures, writing nothing.
        let needed = unsafe { MultiByteToWideChar(GB18030, MB_ERR_INVALID_CHARS, bytes, None) };
        let needed = usize::try_from(needed).ok().filter(|count| *count > 0)?;
        let mut wide = vec![0u16; needed];
        // SAFETY: `wide` is a live, writable buffer of exactly the length the measuring
        // call asked for, and the binding passes that length with it.
        let written =
            unsafe { MultiByteToWideChar(GB18030, MB_ERR_INVALID_CHARS, bytes, Some(&mut wide)) };
        let written = usize::try_from(written).ok().filter(|count| *count > 0)?;
        String::from_utf16(&wide[..written.min(wide.len())]).ok()
    }
}

#[cfg(target_os = "macos")]
mod arm {
    use std::ffi::c_void;
    use std::ptr::NonNull;

    use objc2::AllocAnyThread;
    use objc2_foundation::NSString;

    /// `CFStringConvertEncodingToNSStringEncoding(kCFStringEncodingGB_18030_2000)`: the
    /// CoreFoundation encoding `0x0632` with the bit that marks a CF encoding as an
    /// `NSStringEncoding`.
    const GB18030: usize = 0x8000_0632;

    pub(super) fn decode_gb18030(bytes: &[u8]) -> Option<String> {
        let start = NonNull::new(bytes.as_ptr().cast_mut().cast::<c_void>())?;
        // SAFETY: `start` points at `bytes.len()` live bytes, which `initWithBytes:` copies
        // before it returns; the method only reads them. A `nil` answer is bytes the
        // encoding refuses.
        let decoded = unsafe {
            NSString::initWithBytes_length_encoding(NSString::alloc(), start, bytes.len(), GB18030)
        }?;
        Some(decoded.to_string())
    }
}

#[cfg(all(not(windows), not(target_os = "macos")))]
mod arm {
    pub(super) fn decode_gb18030(_bytes: &[u8]) -> Option<String> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::decode_gbk;

    /// RED — **GBK bytes read as the characters they are** (`中文` is `D6 D0 CE C4`), ASCII
    /// passes through, and nothing at all is the empty string.
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn gbk_bytes_read_as_their_characters() {
        assert_eq!(
            decode_gbk(&[0xD6, 0xD0, 0xCE, 0xC4]).as_deref(),
            Some("中文")
        );
        assert_eq!(
            decode_gbk(b"Re: \xD3\xCA\xBC\xFE").as_deref(),
            Some("Re: 邮件")
        );
        assert_eq!(decode_gbk(b"").as_deref(), Some(""));
    }

    /// RED — **bytes that are not GB18030 are refused**, never decoded with the system's
    /// substitute characters in them: a lead byte with no trail.
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn bytes_that_are_not_gbk_are_refused() {
        assert_eq!(decode_gbk(&[0xD6]), None);
        assert_eq!(decode_gbk(&[0x41, 0xFF, 0x42]), None);
    }

    /// Off Windows and macOS there is no decoder: every input but the empty one is refused.
    #[cfg(all(not(windows), not(target_os = "macos")))]
    #[test]
    fn a_platform_without_a_decoder_refuses() {
        assert_eq!(decode_gbk(&[0xD6, 0xD0]), None);
    }
}
