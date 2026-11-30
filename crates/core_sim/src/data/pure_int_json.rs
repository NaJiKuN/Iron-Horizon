use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

pub const MAX_JSON_NESTING_DEPTH: u32 = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PureIntJsonValue {
    Null,
    Bool(bool),
    Int(i64),
    Str(String),
    Array(Vec<PureIntJsonValue>),
    Object(BTreeMap<String, PureIntJsonValue>),
}

impl PureIntJsonValue {
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_i32(&self) -> Option<i32> {
        self.as_i64().and_then(|v| i32::try_from(v).ok())
    }

    pub fn as_u32(&self) -> Option<u32> {
        self.as_i64().and_then(|v| u32::try_from(v).ok())
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[PureIntJsonValue]> {
        match self {
            Self::Array(items) => Some(items.as_slice()),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&BTreeMap<String, PureIntJsonValue>> {
        match self {
            Self::Object(map) => Some(map),
            _ => None,
        }
    }

    pub fn get_field(&self, key: &str) -> Option<&PureIntJsonValue> {
        self.as_object()?.get(key)
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PureIntJsonErrorKind {
    UnexpectedEof,
    UnexpectedByte(u8),
    TrailingBytes,
    NestingDepthExceeded,
    ForbiddenFloatToken,
    LeadingZeroInNumber,
    IntegerOverflow,
    MalformedNumber,
    UnterminatedString,
    UnescapedControlChar,
    InvalidEscapeSequence,
    InvalidUnicodeEscape,
    InvalidUtf8Sequence,
    ExpectedColon,
    ExpectedCommaOrEnd,
    DuplicateObjectKey,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PureIntJsonError {
    pub kind: PureIntJsonErrorKind,
    pub byte_offset: u32,
}

struct Parser<'a> {
    bytes: &'a [u8],
    len: u32,
    pos: u32,
}

impl<'a> Parser<'a> {
    fn new(src: &'a str) -> Self {
        let bytes = src.as_bytes();
        let len = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
        Self { bytes, len, pos: 0 }
    }

    fn err(&self, kind: PureIntJsonErrorKind) -> PureIntJsonError {
        PureIntJsonError {
            kind,
            byte_offset: self.pos,
        }
    }

    fn err_at(&self, offset: u32, kind: PureIntJsonErrorKind) -> PureIntJsonError {
        PureIntJsonError {
            kind,
            byte_offset: offset,
        }
    }

    fn peek(&self) -> Option<u8> {
        if self.pos < self.len {
            Some(self.bytes[self.pos as usize])
        } else {
            None
        }
    }

    fn bump(&mut self) -> Option<u8> {
        let b = self.peek()?;
        self.pos += 1;
        Some(b)
    }

    fn skip_ws(&mut self) {
        while let Some(b) = self.peek() {
            if b == b' ' || b == b'\t' || b == b'\n' || b == b'\r' {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn parse_root(&mut self) -> Result<PureIntJsonValue, PureIntJsonError> {
        self.skip_ws();
        let val = self.parse_value(0)?;
        self.skip_ws();
        if self.pos != self.len {
            return Err(self.err(PureIntJsonErrorKind::TrailingBytes));
        }
        Ok(val)
    }

    fn parse_value(&mut self, depth: u32) -> Result<PureIntJsonValue, PureIntJsonError> {
        if depth > MAX_JSON_NESTING_DEPTH {
            return Err(self.err(PureIntJsonErrorKind::NestingDepthExceeded));
        }
        self.skip_ws();
        let b = self
            .peek()
            .ok_or_else(|| self.err(PureIntJsonErrorKind::UnexpectedEof))?;
        match b {
            b'{' => self.parse_object(depth + 1),
            b'[' => self.parse_array(depth + 1),
            b'"' => self.parse_string().map(PureIntJsonValue::Str),
            b't' => self.parse_literal(b"true", PureIntJsonValue::Bool(true)),
            b'f' => self.parse_literal(b"false", PureIntJsonValue::Bool(false)),
            b'n' => self.parse_literal(b"null", PureIntJsonValue::Null),
            b'-' | b'0'..=b'9' => self.parse_integer().map(PureIntJsonValue::Int),
            b'.' => Err(self.err(PureIntJsonErrorKind::ForbiddenFloatToken)),
            _ => Err(self.err(PureIntJsonErrorKind::UnexpectedByte(b))),
        }
    }

    fn parse_literal(
        &mut self,
        expected: &[u8],
        value: PureIntJsonValue,
    ) -> Result<PureIntJsonValue, PureIntJsonError> {
        let expected_len = expected.len() as u32;
        if self.len - self.pos < expected_len {
            return Err(self.err(PureIntJsonErrorKind::UnexpectedEof));
        }
        let mut i: u32 = 0;
        while i < expected_len {
            let actual = self.bytes[(self.pos + i) as usize];
            if actual != expected[i as usize] {
                return Err(self.err_at(self.pos + i, PureIntJsonErrorKind::UnexpectedByte(actual)));
            }
            i += 1;
        }
        self.pos += expected_len;
        Ok(value)
    }

    fn parse_integer(&mut self) -> Result<i64, PureIntJsonError> {
        let start = self.pos;
        let neg = if self.peek() == Some(b'-') {
            self.pos += 1;
            true
        } else {
            false
        };

        let first_digit = match self.peek() {
            Some(b @ b'0'..=b'9') => {
                self.pos += 1;
                b
            }
            Some(b'.' | b'e' | b'E') => {
                return Err(self.err(PureIntJsonErrorKind::ForbiddenFloatToken));
            }
            Some(_) => return Err(self.err_at(start, PureIntJsonErrorKind::MalformedNumber)),
            None => return Err(self.err(PureIntJsonErrorKind::UnexpectedEof)),
        };

        let mut acc: u64 = (first_digit - b'0') as u64;

        if first_digit == b'0' {
            if let Some(next) = self.peek() {
                if next == b'.' || next == b'e' || next == b'E' {
                    return Err(self.err(PureIntJsonErrorKind::ForbiddenFloatToken));
                }
                if next.is_ascii_digit() {
                    return Err(self.err(PureIntJsonErrorKind::LeadingZeroInNumber));
                }
            }
        } else {
            while let Some(next) = self.peek() {
                if next.is_ascii_digit() {
                    self.pos += 1;
                    let digit = (next - b'0') as u64;
                    acc = acc
                        .checked_mul(10)
                        .and_then(|v| v.checked_add(digit))
                        .ok_or_else(|| self.err_at(start, PureIntJsonErrorKind::IntegerOverflow))?;
                } else if next == b'.' || next == b'e' || next == b'E' {
                    return Err(self.err(PureIntJsonErrorKind::ForbiddenFloatToken));
                } else {
                    break;
                }
            }
        }

        // Check for alphabetic characters glued onto number token (e.g. `123abc` or `0x10`)
        if let Some(trailing) = self.peek()
            && (trailing.is_ascii_alphabetic() || trailing == b'_')
        {
            return Err(self.err(PureIntJsonErrorKind::MalformedNumber));
        }

        if neg {
            if acc == 0x8000_0000_0000_0000_u64 {
                Ok(i64::MIN)
            } else if acc < 0x8000_0000_0000_0000_u64 {
                Ok(-(acc as i64))
            } else {
                Err(self.err_at(start, PureIntJsonErrorKind::IntegerOverflow))
            }
        } else if acc <= (i64::MAX as u64) {
            Ok(acc as i64)
        } else {
            Err(self.err_at(start, PureIntJsonErrorKind::IntegerOverflow))
        }
    }

    fn parse_hex4(&mut self) -> Result<u16, PureIntJsonError> {
        let mut val: u16 = 0;
        let mut i: u32 = 0;
        while i < 4 {
            let b = self
                .bump()
                .ok_or_else(|| self.err(PureIntJsonErrorKind::InvalidUnicodeEscape))?;
            let nibble: u16 = match b {
                b'0'..=b'9' => (b - b'0') as u16,
                b'a'..=b'f' => (b - b'a' + 10) as u16,
                b'A'..=b'F' => (b - b'A' + 10) as u16,
                _ => return Err(self.err(PureIntJsonErrorKind::InvalidUnicodeEscape)),
            };
            val = (val << 4) | nibble;
            i += 1;
        }
        Ok(val)
    }

    fn parse_string(&mut self) -> Result<String, PureIntJsonError> {
        let open = self.bump();
        if open != Some(b'"') {
            return Err(self.err(PureIntJsonErrorKind::UnexpectedByte(open.unwrap_or(0))));
        }

        let mut out_bytes: Vec<u8> = Vec::new();
        loop {
            let b = self
                .bump()
                .ok_or_else(|| self.err(PureIntJsonErrorKind::UnterminatedString))?;
            match b {
                b'"' => {
                    return String::from_utf8(out_bytes)
                        .map_err(|_| self.err(PureIntJsonErrorKind::InvalidUtf8Sequence));
                }
                b'\\' => {
                    let esc = self
                        .bump()
                        .ok_or_else(|| self.err(PureIntJsonErrorKind::UnterminatedString))?;
                    match esc {
                        b'"' => out_bytes.push(b'"'),
                        b'\\' => out_bytes.push(b'\\'),
                        b'/' => out_bytes.push(b'/'),
                        b'b' => out_bytes.push(0x08),
                        b'f' => out_bytes.push(0x0C),
                        b'n' => out_bytes.push(b'\n'),
                        b'r' => out_bytes.push(b'\r'),
                        b't' => out_bytes.push(b'\t'),
                        b'u' => {
                            let code1 = self.parse_hex4()?;
                            let scalar: u32 = if (0xD800..=0xDBFF).contains(&code1) {
                                if self.bump() != Some(b'\\') || self.bump() != Some(b'u') {
                                    return Err(
                                        self.err(PureIntJsonErrorKind::InvalidUnicodeEscape)
                                    );
                                }
                                let code2 = self.parse_hex4()?;
                                if !(0xDC00..=0xDFFF).contains(&code2) {
                                    return Err(
                                        self.err(PureIntJsonErrorKind::InvalidUnicodeEscape)
                                    );
                                }
                                0x1_0000
                                    + (((code1 - 0xD800) as u32) << 10)
                                    + ((code2 - 0xDC00) as u32)
                            } else if (0xDC00..=0xDFFF).contains(&code1) {
                                return Err(self.err(PureIntJsonErrorKind::InvalidUnicodeEscape));
                            } else {
                                code1 as u32
                            };
                            let ch = char::from_u32(scalar).ok_or_else(|| {
                                self.err(PureIntJsonErrorKind::InvalidUnicodeEscape)
                            })?;
                            let mut utf8_buf = [0_u8; 4];
                            let encoded = ch.encode_utf8(&mut utf8_buf);
                            out_bytes.extend_from_slice(encoded.as_bytes());
                        }
                        _ => return Err(self.err(PureIntJsonErrorKind::InvalidEscapeSequence)),
                    }
                }
                0x00..=0x1F => {
                    return Err(self.err(PureIntJsonErrorKind::UnescapedControlChar));
                }
                _ => out_bytes.push(b),
            }
        }
    }

    fn parse_array(&mut self, depth: u32) -> Result<PureIntJsonValue, PureIntJsonError> {
        self.pos += 1; // consume '['
        self.skip_ws();
        let mut items = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(PureIntJsonValue::Array(items));
        }

        loop {
            let elem = self.parse_value(depth)?;
            items.push(elem);
            self.skip_ws();
            match self.bump() {
                Some(b',') => {
                    self.skip_ws();
                    if self.peek() == Some(b']') {
                        return Err(self.err(PureIntJsonErrorKind::UnexpectedByte(b']')));
                    }
                }
                Some(b']') => return Ok(PureIntJsonValue::Array(items)),
                Some(_) => return Err(self.err(PureIntJsonErrorKind::ExpectedCommaOrEnd)),
                None => return Err(self.err(PureIntJsonErrorKind::UnexpectedEof)),
            }
        }
    }

    fn parse_object(&mut self, depth: u32) -> Result<PureIntJsonValue, PureIntJsonError> {
        self.pos += 1; // consume '{'
        self.skip_ws();
        let mut map = BTreeMap::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(PureIntJsonValue::Object(map));
        }

        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return match self.peek() {
                    Some(b) => Err(self.err(PureIntJsonErrorKind::UnexpectedByte(b))),
                    None => Err(self.err(PureIntJsonErrorKind::UnexpectedEof)),
                };
            }
            let key_offset = self.pos;
            let key = self.parse_string()?;
            self.skip_ws();
            if self.bump() != Some(b':') {
                return Err(self.err(PureIntJsonErrorKind::ExpectedColon));
            }
            let val = self.parse_value(depth)?;
            if map.insert(key, val).is_some() {
                return Err(self.err_at(key_offset, PureIntJsonErrorKind::DuplicateObjectKey));
            }
            self.skip_ws();
            match self.bump() {
                Some(b',') => {
                    self.skip_ws();
                    if self.peek() == Some(b'}') {
                        return Err(self.err(PureIntJsonErrorKind::UnexpectedByte(b'}')));
                    }
                }
                Some(b'}') => return Ok(PureIntJsonValue::Object(map)),
                Some(_) => return Err(self.err(PureIntJsonErrorKind::ExpectedCommaOrEnd)),
                None => return Err(self.err(PureIntJsonErrorKind::UnexpectedEof)),
            }
        }
    }
}

pub fn parse_pure_int_json(src: &str) -> Result<PureIntJsonValue, PureIntJsonError> {
    let mut parser = Parser::new(src);
    parser.parse_root()
}
