//! Binary DXF: decoded into the equivalent ASCII DXF text, so every DXF reader of the program
//! (sketch import, 2D drawings, draft) handles both forms.
//!
//! A binary DXF starts with the 22-byte sentinel `AutoCAD Binary DXF\r\n\x1a\0`, followed by
//! group code / value pairs. Group codes are one byte (R12; 255 escapes to a following 16-bit
//! code) or always two bytes little-endian (R13 and later). The value's type follows from the
//! group code: strings are zero-terminated, reals are 8-byte IEEE doubles, integers 2, 4 or 8
//! bytes, booleans one byte and binary chunks a length byte and that many bytes.

/// The sentinel every binary DXF begins with.
pub const SENTINEL: &[u8] = b"AutoCAD Binary DXF\r\n\x1a\0";

/// Whether the bytes are a binary DXF.
pub fn is_binary(data: &[u8]) -> bool {
    data.starts_with(&SENTINEL[..18])
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Str,
    Real,
    I16,
    I32,
    I64,
    Bool,
    Binary,
}

/// The value type of a group code.
fn kind_of(code: i32) -> Kind {
    match code {
        0..=9 => Kind::Str,
        10..=59 => Kind::Real,
        60..=79 => Kind::I16,
        90..=99 => Kind::I32,
        100..=109 => Kind::Str,
        110..=149 => Kind::Real,
        160..=169 => Kind::I64,
        170..=179 => Kind::I16,
        210..=239 => Kind::Real,
        270..=289 => Kind::I16,
        290..=299 => Kind::Bool,
        300..=309 => Kind::Str,
        310..=319 => Kind::Binary,
        320..=369 => Kind::Str,
        370..=389 => Kind::I16,
        390..=399 => Kind::Str,
        400..=409 => Kind::I16,
        410..=419 => Kind::Str,
        420..=429 => Kind::I32,
        430..=439 => Kind::Str,
        440..=459 => Kind::I32,
        460..=469 => Kind::Real,
        470..=481 => Kind::Str,
        999 => Kind::Str,
        1000..=1003 => Kind::Str,
        1004 => Kind::Binary,
        1005..=1009 => Kind::Str,
        1010..=1059 => Kind::Real,
        1060..=1070 => Kind::I16,
        1071 => Kind::I32,
        _ => Kind::Str,
    }
}

struct Reader<'a> {
    d: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if self.pos + n > self.d.len() {
            return Err(format!("Binäre DXF-Datei endet unerwartet (Byte {}).", self.pos));
        }
        let s = &self.d[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn i16(&mut self) -> Result<i16, String> {
        let b = self.take(2)?;
        Ok(i16::from_le_bytes([b[0], b[1]]))
    }
    fn i32(&mut self) -> Result<i32, String> {
        let b = self.take(4)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn i64(&mut self) -> Result<i64, String> {
        let b = self.take(8)?;
        Ok(i64::from_le_bytes(b.try_into().unwrap()))
    }
    fn f64(&mut self) -> Result<f64, String> {
        let b = self.take(8)?;
        Ok(f64::from_le_bytes(b.try_into().unwrap()))
    }
    fn cstr(&mut self) -> Result<String, String> {
        let start = self.pos;
        while self.pos < self.d.len() && self.d[self.pos] != 0 {
            self.pos += 1;
        }
        if self.pos >= self.d.len() {
            return Err("Binäre DXF-Datei: Zeichenkette ohne Ende.".into());
        }
        let s = &self.d[start..self.pos];
        self.pos += 1;
        // ANSI (Windows-1252) up to R2004, UTF-8 later: take UTF-8 when it is valid
        Ok(match std::str::from_utf8(s) {
            Ok(t) => t.to_string(),
            Err(_) => s.iter().map(|&b| b as char).collect(),
        })
    }
}

/// One decoded group: code and its value as DXF text.
fn read_pair(r: &mut Reader, wide: bool) -> Result<(i32, String), String> {
    let code = if wide {
        r.i16()? as u16 as i32
    } else {
        let c = r.u8()?;
        if c == 255 {
            r.i16()? as u16 as i32
        } else {
            c as i32
        }
    };
    let value = match kind_of(code) {
        Kind::Str => r.cstr()?,
        Kind::Real => fmt_real(r.f64()?),
        Kind::I16 => r.i16()?.to_string(),
        Kind::I32 => r.i32()?.to_string(),
        Kind::I64 => r.i64()?.to_string(),
        Kind::Bool => r.u8()?.to_string(),
        Kind::Binary => {
            let n = r.u8()? as usize;
            r.take(n)?.iter().map(|b| format!("{:02X}", b)).collect()
        }
    };
    Ok((code, value))
}

/// A real as DXF writes it: shortest round-tripping form, always with a decimal point.
fn fmt_real(x: f64) -> String {
    if !x.is_finite() {
        return "0.0".into();
    }
    let s = format!("{}", x);
    if s.contains('.') || s.contains('e') || s.contains('E') {
        s
    } else {
        format!("{}.0", s)
    }
}

/// Whether the group codes after the sentinel are 16-bit (R13+) or 8-bit (R12): the file
/// opens with group 0 "SECTION", whose code is 00 or 00 00.
fn wide_codes(body: &[u8]) -> bool {
    body.len() >= 3 && body[0] == 0 && body[1] == 0 && body[2] != 0
}

/// The ASCII DXF text of a binary DXF.
pub fn to_ascii(data: &[u8]) -> Result<String, String> {
    if !is_binary(data) {
        return Err("Keine binäre DXF-Datei.".into());
    }
    let start = SENTINEL.len().min(data.len());
    let body = &data[start..];
    let wide = wide_codes(body);
    let mut r = Reader { d: body, pos: 0 };
    let mut out = String::with_capacity(body.len() * 2);
    while r.pos < body.len() {
        let (code, value) = read_pair(&mut r, wide)?;
        out.push_str(&format!("{:>3}\n{}\n", code, value));
        if code == 0 && value == "EOF" {
            break;
        }
    }
    Ok(out)
}

/// DXF text from file bytes: binary DXF decoded, ASCII taken as UTF-8 or Windows-1252.
pub fn text_of(data: &[u8]) -> Result<String, String> {
    if is_binary(data) {
        return to_ascii(data);
    }
    Ok(match std::str::from_utf8(data) {
        Ok(s) => s.to_string(),
        Err(_) => data.iter().map(|&b| b as char).collect(),
    })
}

/// Writes ASCII DXF text as binary DXF (R13+ layout, 16-bit group codes); used to test the
/// reader and for programs that want binary output.
pub fn from_ascii(text: &str) -> Result<Vec<u8>, String> {
    let mut out = SENTINEL.to_vec();
    let lines: Vec<&str> = text.lines().collect();
    for pair in lines.chunks(2) {
        if pair.len() < 2 {
            break;
        }
        let code: i32 = pair[0].trim().parse().map_err(|_| format!("Ungültiger Gruppencode „{}“.", pair[0].trim()))?;
        let v = pair[1];
        out.extend_from_slice(&(code as u16).to_le_bytes());
        let num = |s: &str| s.trim().parse::<f64>().map_err(|_| format!("Gruppe {}: „{}“ ist keine Zahl.", code, s.trim()));
        match kind_of(code) {
            Kind::Str => {
                out.extend_from_slice(v.as_bytes());
                out.push(0);
            }
            Kind::Real => out.extend_from_slice(&num(v)?.to_le_bytes()),
            Kind::I16 => out.extend_from_slice(&(num(v)? as i16).to_le_bytes()),
            Kind::I32 => out.extend_from_slice(&(num(v)? as i32).to_le_bytes()),
            Kind::I64 => out.extend_from_slice(&(num(v)? as i64).to_le_bytes()),
            Kind::Bool => out.push(num(v)? as u8),
            Kind::Binary => {
                let hex = v.trim();
                let bytes: Vec<u8> = (0..hex.len() / 2).filter_map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()).collect();
                out.push(bytes.len().min(255) as u8);
                out.extend_from_slice(&bytes[..bytes.len().min(255)]);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "  0\nSECTION\n  2\nENTITIES\n  0\nLINE\n  8\nKontur\n 10\n1.5\n 20\n-2.0\n 30\n0.0\n 11\n10.0\n 21\n4.25\n 31\n0.0\n  0\nCIRCLE\n 10\n3.0\n 20\n4.0\n 40\n2.5\n 62\n1\n  0\nLWPOLYLINE\n 90\n3\n 70\n1\n 10\n0.0\n 20\n0.0\n 10\n5.0\n 20\n0.0\n 10\n5.0\n 20\n5.0\n  0\nENDSEC\n  0\nEOF\n";

    #[test]
    fn round_trips_through_binary() {
        let bin = from_ascii(SAMPLE).unwrap();
        assert!(is_binary(&bin));
        let back = to_ascii(&bin).unwrap();
        let norm = |s: &str| s.lines().map(|l| l.trim().to_string()).collect::<Vec<_>>();
        let (a, b) = (norm(SAMPLE), norm(&back));
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(&b) {
            match (x.parse::<f64>(), y.parse::<f64>()) {
                (Ok(p), Ok(q)) => assert!((p - q).abs() < 1e-12, "{x} vs {y}"),
                _ => assert_eq!(x, y),
            }
        }
    }

    #[test]
    fn sketch_import_reads_binary_dxf() {
        let bin = from_ascii(SAMPLE).unwrap();
        let curves = crate::sketch::import2d::parse_dxf(&text_of(&bin).unwrap()).unwrap();
        assert!(curves.len() >= 3, "{}", curves.len());
    }

    #[test]
    fn reads_r12_one_byte_codes() {
        // R12 layout: 1-byte group codes, 255 escaping larger ones
        let mut d = SENTINEL.to_vec();
        let s = |d: &mut Vec<u8>, code: u8, v: &str| {
            d.push(code);
            d.extend_from_slice(v.as_bytes());
            d.push(0);
        };
        s(&mut d, 0, "SECTION");
        s(&mut d, 2, "ENTITIES");
        s(&mut d, 0, "POINT");
        d.push(10);
        d.extend_from_slice(&2.5f64.to_le_bytes());
        d.push(20);
        d.extend_from_slice(&(-1.0f64).to_le_bytes());
        d.push(255);
        d.extend_from_slice(&999u16.to_le_bytes());
        d.extend_from_slice(b"Kommentar\0");
        s(&mut d, 0, "ENDSEC");
        s(&mut d, 0, "EOF");
        let t = to_ascii(&d).unwrap();
        assert!(t.contains("POINT") && t.contains("2.5") && t.contains("-1.0") && t.contains("Kommentar"), "{t}");
    }

    #[test]
    fn truncated_files_fail_cleanly() {
        let bin = from_ascii(SAMPLE).unwrap();
        assert!(to_ascii(&bin[..bin.len() / 2]).is_err());
        assert!(text_of(b"  0\nEOF\n").unwrap().contains("EOF"));
    }
}
