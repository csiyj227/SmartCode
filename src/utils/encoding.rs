//! 文件编码检测与转换
//!
//! 检测文件编码（UTF-8, UTF-16LE, UTF-16BE, Latin-1 等），
//! 保持原始行尾（LF/CRLF），支持编码转换。

/// 检测到的编码类型
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    Latin1,
    Ascii,
    Unknown,
}

impl Encoding {
    /// 人类可读名称
    pub fn name(&self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8 with BOM",
            Self::Utf16Le => "UTF-16LE",
            Self::Utf16Be => "UTF-16BE",
            Self::Latin1 => "Latin-1 (ISO 8859-1)",
            Self::Ascii => "ASCII",
            Self::Unknown => "Unknown",
        }
    }

    /// 是否为 Unicode 编码
    pub fn is_unicode(&self) -> bool {
        matches!(
            self,
            Self::Utf8 | Self::Utf8Bom | Self::Utf16Le | Self::Utf16Be
        )
    }
}

/// 行尾类型
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEnding {
    /// Unix/macOS: \n
    Lf,
    /// Windows: \r\n
    Crlf,
    /// 混合
    Mixed,
    /// 无行尾（单行文件）
    None,
}

impl LineEnding {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Lf => "\n",
            Self::Crlf => "\r\n",
            Self::Mixed => "\n",
            Self::None => "",
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::Lf => "LF",
            Self::Crlf => "CRLF",
            Self::Mixed => "Mixed",
            Self::None => "None",
        }
    }
}

/// 文件编码检测结果
#[derive(Debug, Clone)]
pub struct EncodingInfo {
    /// 检测到的编码
    pub encoding: Encoding,
    /// 行尾类型
    pub line_ending: LineEnding,
    /// BOM 字节数（0 表示无 BOM）
    pub bom_size: usize,
    /// 检测置信度 (0.0 - 1.0)
    pub confidence: f64,
}

/// 编码检测器
pub struct EncodingDetector;

impl EncodingDetector {
    /// 从字节数据检测编码
    pub fn detect(data: &[u8]) -> EncodingInfo {
        // 空数据
        if data.is_empty() {
            return EncodingInfo {
                encoding: Encoding::Utf8,
                line_ending: LineEnding::None,
                bom_size: 0,
                confidence: 1.0,
            };
        }

        // 检测 BOM
        if let Some(info) = Self::detect_bom(data) {
            return info;
        }

        // 尝试 UTF-8
        if Self::is_valid_utf8(data) {
            let is_ascii = data.iter().all(|&b| b < 128);
            let line_ending = Self::detect_line_ending(data);
            return EncodingInfo {
                encoding: if is_ascii {
                    Encoding::Ascii
                } else {
                    Encoding::Utf8
                },
                line_ending,
                bom_size: 0,
                confidence: 1.0,
            };
        }

        // 检测 UTF-16（无 BOM）
        if let Some(info) = Self::detect_utf16_no_bom(data) {
            return info;
        }

        // 假定 Latin-1（任何字节序列都是合法的 Latin-1）
        let line_ending = Self::detect_line_ending(data);
        EncodingInfo {
            encoding: Encoding::Latin1,
            line_ending,
            bom_size: 0,
            confidence: 0.5,
        }
    }

    /// 检测 BOM
    fn detect_bom(data: &[u8]) -> Option<EncodingInfo> {
        // UTF-8 BOM: EF BB BF
        if data.len() >= 3 && data[0] == 0xEF && data[1] == 0xBB && data[2] == 0xBF {
            let line_ending = Self::detect_line_ending(&data[3..]);
            return Some(EncodingInfo {
                encoding: Encoding::Utf8Bom,
                line_ending,
                bom_size: 3,
                confidence: 1.0,
            });
        }

        // UTF-16LE BOM: FF FE
        if data.len() >= 2 && data[0] == 0xFF && data[1] == 0xFE {
            return Some(EncodingInfo {
                encoding: Encoding::Utf16Le,
                line_ending: Self::detect_line_ending_utf16le(&data[2..]),
                bom_size: 2,
                confidence: 1.0,
            });
        }

        // UTF-16BE BOM: FE FF
        if data.len() >= 2 && data[0] == 0xFE && data[1] == 0xFF {
            return Some(EncodingInfo {
                encoding: Encoding::Utf16Be,
                line_ending: Self::detect_line_ending_utf16be(&data[2..]),
                bom_size: 2,
                confidence: 1.0,
            });
        }

        None
    }

    /// 检测是否为合法 UTF-8
    fn is_valid_utf8(data: &[u8]) -> bool {
        std::str::from_utf8(data).is_ok()
    }

    /// 尝试检测无 BOM 的 UTF-16
    fn detect_utf16_no_bom(data: &[u8]) -> Option<EncodingInfo> {
        if data.len() < 4 || data.len() % 2 != 0 {
            return None;
        }

        // 统计 null 字节在奇数/偶数位置的数量
        let mut even_nulls = 0usize;
        let mut odd_nulls = 0usize;
        let sample_len = data.len().min(1024);

        for i in (0..sample_len).step_by(2) {
            if data[i] == 0 {
                even_nulls += 1;
            }
            if i + 1 < sample_len && data[i + 1] == 0 {
                odd_nulls += 1;
            }
        }

        let total_pairs = sample_len / 2;
        let even_ratio = even_nulls as f64 / total_pairs as f64;
        let odd_ratio = odd_nulls as f64 / total_pairs as f64;

        // UTF-16BE: ASCII 字符的高字节（偶数位）为 0
        if even_ratio > 0.3 && odd_ratio < 0.1 {
            return Some(EncodingInfo {
                encoding: Encoding::Utf16Be,
                line_ending: Self::detect_line_ending_utf16be(data),
                bom_size: 0,
                confidence: 0.7,
            });
        }

        // UTF-16LE: ASCII 字符的低字节（奇数位）为 0
        if odd_ratio > 0.3 && even_ratio < 0.1 {
            return Some(EncodingInfo {
                encoding: Encoding::Utf16Le,
                line_ending: Self::detect_line_ending_utf16le(data),
                bom_size: 0,
                confidence: 0.7,
            });
        }

        None
    }

    /// 检测行尾类型
    fn detect_line_ending(data: &[u8]) -> LineEnding {
        let mut lf_count = 0usize;
        let mut crlf_count = 0usize;

        let mut i = 0;
        while i < data.len() {
            if data[i] == b'\r' && i + 1 < data.len() && data[i + 1] == b'\n' {
                crlf_count += 1;
                i += 2;
            } else if data[i] == b'\n' {
                lf_count += 1;
                i += 1;
            } else {
                i += 1;
            }
        }

        if crlf_count == 0 && lf_count == 0 {
            LineEnding::None
        } else if crlf_count > 0 && lf_count == 0 {
            LineEnding::Crlf
        } else if lf_count > 0 && crlf_count == 0 {
            LineEnding::Lf
        } else {
            LineEnding::Mixed
        }
    }

    /// UTF-16LE 行尾检测
    fn detect_line_ending_utf16le(data: &[u8]) -> LineEnding {
        let mut lf = 0usize;
        let mut crlf = 0usize;

        let mut i = 0;
        while i + 1 < data.len() {
            let ch = u16::from_le_bytes([data[i], data[i + 1]]);
            if ch == 0x000D && i + 3 < data.len() {
                let next = u16::from_le_bytes([data[i + 2], data[i + 3]]);
                if next == 0x000A {
                    crlf += 1;
                    i += 4;
                    continue;
                }
            }
            if ch == 0x000A {
                lf += 1;
            }
            i += 2;
        }

        if crlf == 0 && lf == 0 {
            LineEnding::None
        } else if crlf > 0 && lf == 0 {
            LineEnding::Crlf
        } else if lf > 0 && crlf == 0 {
            LineEnding::Lf
        } else {
            LineEnding::Mixed
        }
    }

    /// UTF-16BE 行尾检测
    fn detect_line_ending_utf16be(data: &[u8]) -> LineEnding {
        let mut lf = 0usize;
        let mut crlf = 0usize;

        let mut i = 0;
        while i + 1 < data.len() {
            let ch = u16::from_be_bytes([data[i], data[i + 1]]);
            if ch == 0x000D && i + 3 < data.len() {
                let next = u16::from_be_bytes([data[i + 2], data[i + 3]]);
                if next == 0x000A {
                    crlf += 1;
                    i += 4;
                    continue;
                }
            }
            if ch == 0x000A {
                lf += 1;
            }
            i += 2;
        }

        if crlf == 0 && lf == 0 {
            LineEnding::None
        } else if crlf > 0 && lf == 0 {
            LineEnding::Crlf
        } else if lf > 0 && crlf == 0 {
            LineEnding::Lf
        } else {
            LineEnding::Mixed
        }
    }
}

/// UTF-16 解码为 String
pub fn decode_utf16le(data: &[u8]) -> String {
    let pairs: Vec<u16> = data
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16_lossy(&pairs)
}

pub fn decode_utf16be(data: &[u8]) -> String {
    let pairs: Vec<u16> = data
        .chunks_exact(2)
        .map(|c| u16::from_be_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16_lossy(&pairs)
}

/// 将字节数据解码为 String（根据检测到的编码）
pub fn decode_to_string(data: &[u8]) -> (String, EncodingInfo) {
    let info = EncodingDetector::detect(data);
    let content_data = &data[info.bom_size..];

    let text = match info.encoding {
        Encoding::Utf8 | Encoding::Utf8Bom | Encoding::Ascii => {
            String::from_utf8_lossy(content_data).to_string()
        }
        Encoding::Utf16Le => decode_utf16le(content_data),
        Encoding::Utf16Be => decode_utf16be(content_data),
        Encoding::Latin1 => content_data.iter().map(|&b| b as char).collect(),
        Encoding::Unknown => String::from_utf8_lossy(content_data).to_string(),
    };

    (text, info)
}

/// 根据原始编码信息将 String 编码回字节
pub fn encode_from_string(text: &str, info: &EncodingInfo) -> Vec<u8> {
    let mut result = Vec::new();

    // 恢复 BOM
    match info.encoding {
        Encoding::Utf8Bom => {
            result.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
        }
        Encoding::Utf16Le if info.bom_size > 0 => {
            result.extend_from_slice(&[0xFF, 0xFE]);
        }
        Encoding::Utf16Be if info.bom_size > 0 => {
            result.extend_from_slice(&[0xFE, 0xFF]);
        }
        _ => {}
    }

    // 编码内容
    match info.encoding {
        Encoding::Utf8 | Encoding::Utf8Bom | Encoding::Ascii | Encoding::Unknown => {
            result.extend_from_slice(text.as_bytes());
        }
        Encoding::Utf16Le => {
            for ch in text.encode_utf16() {
                result.extend_from_slice(&ch.to_le_bytes());
            }
        }
        Encoding::Utf16Be => {
            for ch in text.encode_utf16() {
                result.extend_from_slice(&ch.to_be_bytes());
            }
        }
        Encoding::Latin1 => {
            for ch in text.chars() {
                result.push(if (ch as u32) < 256 { ch as u8 } else { b'?' });
            }
        }
    }

    result
}

// ──────────────────────────────────────────────────────────────────
// Additional encoding / hashing / conversion helpers
// ──────────────────────────────────────────────────────────────────

/// Detect the encoding of raw bytes, returning a human-readable name.
pub fn detect_encoding(data: &[u8]) -> &'static str {
    EncodingDetector::detect(data).encoding.name()
}

/// Convert arbitrary bytes to a valid UTF-8 string (lossy).
pub fn ensure_utf8(data: &[u8]) -> String {
    String::from_utf8_lossy(data).to_string()
}

/// Check whether the byte slice is valid UTF-8.
pub fn is_utf8(data: &[u8]) -> bool {
    std::str::from_utf8(data).is_ok()
}

/// Base64-encode bytes into a standard base64 string.
pub fn base64_encode(input: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(input)
}

/// Base64-decode a string.
pub fn base64_decode(s: &str) -> anyhow::Result<Vec<u8>> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(s)
        .map_err(|e| anyhow::anyhow!("base64 decode error: {}", e))
}

/// Hex-encode bytes.
pub fn hex_encode(data: &[u8]) -> String {
    data.iter().map(|b| format!("{:02x}", b)).collect()
}

/// Hex-decode a string.
pub fn hex_decode(s: &str) -> anyhow::Result<Vec<u8>> {
    if s.len() % 2 != 0 {
        anyhow::bail!("hex string has odd length");
    }
    (0..s.len())
        .step_by(2)
        .map(|i| {
            u8::from_str_radix(&s[i..i + 2], 16)
                .map_err(|e| anyhow::anyhow!("hex decode error at {}: {}", i, e))
        })
        .collect()
}

/// Compute the SHA-256 hash of data, returned as a hex string.
pub fn hash_sha256(data: &[u8]) -> String {
    use sha2::{Sha256, Digest};
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex_encode(&hasher.finalize())
}

/// 规范化行尾为 LF
pub fn normalize_line_endings(text: &str) -> String {
    text.replace("\r\n", "\n")
}

/// 恢复行尾为指定类型
pub fn restore_line_endings(text: &str, ending: LineEnding) -> String {
    match ending {
        LineEnding::Crlf => {
            // 先规范化为 LF，再转为 CRLF
            let normalized = normalize_line_endings(text);
            normalized.replace('\n', "\r\n")
        }
        _ => normalize_line_endings(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_detect_utf8() {
        let data = b"Hello, world!\nSecond line\n";
        let info = EncodingDetector::detect(data);
        assert_eq!(info.encoding, Encoding::Ascii);
        assert_eq!(info.line_ending, LineEnding::Lf);
        assert_eq!(info.bom_size, 0);
    }

    #[test]
    fn test_detect_utf8_with_multibyte() {
        let data = "你好世界\n第二行\n".as_bytes();
        let info = EncodingDetector::detect(data);
        assert_eq!(info.encoding, Encoding::Utf8);
        assert_eq!(info.line_ending, LineEnding::Lf);
    }

    #[test]
    fn test_detect_utf8_bom() {
        let mut data = vec![0xEF, 0xBB, 0xBF];
        data.extend_from_slice(b"Hello BOM\n");
        let info = EncodingDetector::detect(&data);
        assert_eq!(info.encoding, Encoding::Utf8Bom);
        assert_eq!(info.bom_size, 3);
    }

    #[test]
    fn test_detect_utf16le_bom() {
        let mut data = vec![0xFF, 0xFE]; // BOM
        // "Hi\n" in UTF-16LE
        data.extend_from_slice(&[b'H', 0, b'i', 0, 0x0A, 0]);
        let info = EncodingDetector::detect(&data);
        assert_eq!(info.encoding, Encoding::Utf16Le);
        assert_eq!(info.bom_size, 2);
    }

    #[test]
    fn test_detect_utf16be_bom() {
        let mut data = vec![0xFE, 0xFF]; // BOM
        // "Hi\n" in UTF-16BE
        data.extend_from_slice(&[0, b'H', 0, b'i', 0, 0x0A]);
        let info = EncodingDetector::detect(&data);
        assert_eq!(info.encoding, Encoding::Utf16Be);
        assert_eq!(info.bom_size, 2);
    }

    #[test]
    fn test_detect_crlf() {
        let data = b"Line 1\r\nLine 2\r\n";
        let info = EncodingDetector::detect(data);
        assert_eq!(info.line_ending, LineEnding::Crlf);
    }

    #[test]
    fn test_detect_lf() {
        let data = b"Line 1\nLine 2\n";
        let info = EncodingDetector::detect(data);
        assert_eq!(info.line_ending, LineEnding::Lf);
    }

    #[test]
    fn test_detect_mixed() {
        let data = b"Line 1\r\nLine 2\nLine 3\r\n";
        let info = EncodingDetector::detect(data);
        assert_eq!(info.line_ending, LineEnding::Mixed);
    }

    #[test]
    fn test_detect_no_newline() {
        let data = b"Single line no newline";
        let info = EncodingDetector::detect(data);
        assert_eq!(info.line_ending, LineEnding::None);
    }

    #[test]
    fn test_detect_empty() {
        let info = EncodingDetector::detect(b"");
        assert_eq!(info.encoding, Encoding::Utf8);
        assert_eq!(info.line_ending, LineEnding::None);
    }

    #[test]
    fn test_encoding_name() {
        assert_eq!(Encoding::Utf8.name(), "UTF-8");
        assert_eq!(Encoding::Utf16Le.name(), "UTF-16LE");
        assert_eq!(Encoding::Latin1.name(), "Latin-1 (ISO 8859-1)");
    }

    #[test]
    fn test_encoding_is_unicode() {
        assert!(Encoding::Utf8.is_unicode());
        assert!(Encoding::Utf16Le.is_unicode());
        assert!(!Encoding::Latin1.is_unicode());
        assert!(!Encoding::Unknown.is_unicode());
    }

    #[test]
    fn test_line_ending_as_str() {
        assert_eq!(LineEnding::Lf.as_str(), "\n");
        assert_eq!(LineEnding::Crlf.as_str(), "\r\n");
    }

    #[test]
    fn test_decode_utf16le() {
        // "Hi" in UTF-16LE: H=0x48,0x00 i=0x69,0x00
        let data = [0x48, 0x00, 0x69, 0x00];
        assert_eq!(decode_utf16le(&data), "Hi");
    }

    #[test]
    fn test_decode_utf16be() {
        // "Hi" in UTF-16BE: H=0x00,0x48 i=0x00,0x69
        let data = [0x00, 0x48, 0x00, 0x69];
        assert_eq!(decode_utf16be(&data), "Hi");
    }

    #[test]
    fn test_decode_to_string_utf8() {
        let data = b"Hello world";
        let (text, info) = decode_to_string(data);
        assert_eq!(text, "Hello world");
        assert_eq!(info.encoding, Encoding::Ascii);
    }

    #[test]
    fn test_decode_to_string_utf8_bom() {
        let mut data = vec![0xEF, 0xBB, 0xBF];
        data.extend_from_slice(b"BOM content");
        let (text, info) = decode_to_string(&data);
        assert_eq!(text, "BOM content");
        assert_eq!(info.encoding, Encoding::Utf8Bom);
    }

    #[test]
    fn test_roundtrip_utf8() {
        let original = b"Hello\nWorld\n";
        let (text, info) = decode_to_string(original);
        let encoded = encode_from_string(&text, &info);
        assert_eq!(encoded, original);
    }

    #[test]
    fn test_roundtrip_utf8_bom() {
        let mut original = vec![0xEF, 0xBB, 0xBF];
        original.extend_from_slice(b"BOM text\n");
        let (text, info) = decode_to_string(&original);
        let encoded = encode_from_string(&text, &info);
        assert_eq!(encoded, original);
    }

    #[test]
    fn test_normalize_line_endings() {
        assert_eq!(normalize_line_endings("a\r\nb\r\n"), "a\nb\n");
        assert_eq!(normalize_line_endings("a\nb\n"), "a\nb\n");
    }

    #[test]
    fn test_restore_line_endings_crlf() {
        let text = "a\nb\n";
        assert_eq!(restore_line_endings(text, LineEnding::Crlf), "a\r\nb\r\n");
    }

    #[test]
    fn test_restore_line_endings_lf() {
        let text = "a\r\nb\r\n";
        assert_eq!(restore_line_endings(text, LineEnding::Lf), "a\nb\n");
    }

    // ── New helper function tests ──

    #[test]
    fn test_detect_encoding_fn() {
        assert_eq!(detect_encoding(b"hello"), "ASCII");
        assert_eq!(detect_encoding("日本語".as_bytes()), "UTF-8");
    }

    #[test]
    fn test_ensure_utf8_valid() {
        assert_eq!(ensure_utf8(b"hello"), "hello");
    }

    #[test]
    fn test_ensure_utf8_invalid() {
        let data = &[0xff, 0xfe, 0x41];
        let result = ensure_utf8(data);
        assert!(result.contains('A') || result.contains('\u{FFFD}'));
    }

    #[test]
    fn test_is_utf8() {
        assert!(is_utf8(b"hello world"));
        assert!(is_utf8("こんにちは".as_bytes()));
        assert!(!is_utf8(&[0xff, 0xfe]));
    }

    #[test]
    fn test_base64_roundtrip() {
        let original = b"Hello, base64!";
        let encoded = base64_encode(original);
        let decoded = base64_decode(&encoded).unwrap();
        assert_eq!(decoded, original);
    }

    #[test]
    fn test_base64_decode_invalid() {
        assert!(base64_decode("!!!not-valid-base64!!!").is_err());
    }

    #[test]
    fn test_hex_roundtrip() {
        let original = b"\x00\x01\x0a\xff";
        let encoded = hex_encode(original);
        assert_eq!(encoded, "00010aff");
        let decoded = hex_decode(&encoded).unwrap();
        assert_eq!(decoded, original);
    }

    #[test]
    fn test_hex_decode_odd_length() {
        assert!(hex_decode("abc").is_err());
    }

    #[test]
    fn test_hash_sha256() {
        let hash = hash_sha256(b"hello");
        // Known SHA-256 of "hello"
        assert_eq!(
            hash,
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
    }

    #[test]
    fn test_hash_sha256_empty() {
        let hash = hash_sha256(b"");
        assert_eq!(
            hash,
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }
}
