/// Alt surec ciktisindan gelen bir satiri metne cevirir.
/// Once UTF-8 denenir; gecersizse Windows'ta konsol (OEM) kod sayfasi, digerlerinde kayipli UTF-8.
/// Satir sonundaki `\r`/`\n` atilir. Okuma hicbir zaman bu yuzden durmaz.
pub fn decode_output_line(bytes: &[u8]) -> String {
    let trimmed = trim_line_end(bytes);
    match std::str::from_utf8(trimmed) {
        Ok(s) => s.to_string(),
        Err(_) => decode_legacy(trimmed),
    }
}

fn trim_line_end(bytes: &[u8]) -> &[u8] {
    let mut end = bytes.len();
    while end > 0 && (bytes[end - 1] == b'\n' || bytes[end - 1] == b'\r') {
        end -= 1;
    }
    &bytes[..end]
}

#[cfg(windows)]
fn decode_legacy(bytes: &[u8]) -> String {
    use windows_sys::Win32::Globalization::{MultiByteToWideChar, CP_OEMCP};

    if bytes.is_empty() || bytes.len() > i32::MAX as usize {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    // SAFETY: tamponlar gecerli, uzunluklar i32 sinirinda; ilk cagri gereken boyutu dondurur.
    unsafe {
        let needed = MultiByteToWideChar(
            CP_OEMCP,
            0,
            bytes.as_ptr(),
            bytes.len() as i32,
            std::ptr::null_mut(),
            0,
        );
        if needed <= 0 {
            return String::from_utf8_lossy(bytes).into_owned();
        }
        let mut wide = vec![0u16; needed as usize];
        let written = MultiByteToWideChar(
            CP_OEMCP,
            0,
            bytes.as_ptr(),
            bytes.len() as i32,
            wide.as_mut_ptr(),
            needed,
        );
        if written <= 0 {
            return String::from_utf8_lossy(bytes).into_owned();
        }
        String::from_utf16_lossy(&wide[..written as usize])
    }
}

#[cfg(not(windows))]
fn decode_legacy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_utf8_and_trims_crlf() {
        assert_eq!(decode_output_line("şğü\r\n".as_bytes()), "şğü");
        assert_eq!(decode_output_line(b"a\n"), "a");
        assert_eq!(decode_output_line(b""), "");
    }

    #[test]
    fn invalid_utf8_never_panics_or_drops_text() {
        let out = decode_output_line(&[b'a', 0xFE, b'c', b'\n']);
        assert!(out.starts_with('a') && out.ends_with('c'), "{out}");
        assert_eq!(out.chars().count(), 3);
    }
}
