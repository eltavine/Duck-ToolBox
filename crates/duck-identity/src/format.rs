//! Formatting helpers shared by derivation and tests.

/// Lowercase hexadecimal encoding.
pub fn hex_lower(bytes: &[u8]) -> String {
    hex::encode(bytes)
}

/// Uppercase hexadecimal encoding.
pub fn hex_upper(bytes: &[u8]) -> String {
    hex::encode_upper(bytes)
}

/// Maps bytes to decimal digits (`0..=9`) while keeping the requested length.
pub fn digits(bytes: &[u8], length: usize) -> String {
    bytes
        .iter()
        .cycle()
        .take(length)
        .map(|byte| char::from(b'0' + (byte % 10)))
        .collect()
}

/// Maps bytes to uppercase alphanumerics. `I` and `O` are omitted because they
/// are commonly excluded from printed device serials.
pub fn alnum(bytes: &[u8], length: usize) -> String {
    const ALPHABET: &[u8; 34] = b"ABCDEFGHJKLMNPQRSTUVWXYZ0123456789";
    bytes
        .iter()
        .cycle()
        .take(length)
        .map(|byte| char::from(ALPHABET[(*byte as usize) % ALPHABET.len()]))
        .collect()
}

/// Luhn check digit for a numeric payload (the payload excludes the check digit).
pub fn luhn_check_digit(payload: &str) -> u8 {
    let mut sum = 0u32;
    let mut double = true;
    for byte in payload.bytes().rev() {
        let mut digit = u32::from(byte - b'0');
        if double {
            digit *= 2;
            if digit > 9 {
                digit -= 9;
            }
        }
        sum += digit;
        double = !double;
    }
    ((10 - (sum % 10)) % 10) as u8
}

/// Validates a complete number that already includes its Luhn check digit.
pub fn luhn_valid(value: &str) -> bool {
    if value.len() < 2 || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    let (payload, check) = value.split_at(value.len() - 1);
    luhn_check_digit(payload) == check.as_bytes()[0] - b'0'
}

/// Completes a 14-digit IMEI payload with its Luhn check digit.
pub fn imei(tac: &str, serial: &str) -> String {
    let payload = format!("{tac}{serial}");
    let check = luhn_check_digit(&payload);
    format!("{payload}{check}")
}

/// Completes a 19-digit ICCID payload with its Luhn check digit.
pub fn iccid(payload: &str) -> String {
    let check = luhn_check_digit(payload);
    format!("{payload}{check}")
}

/// Colon-separated lowercase MAC address.
pub fn mac(bytes: &[u8; 6]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(":")
}

/// RFC 4122 version 4 UUID from raw entropy.
pub fn uuid_v4(bytes: &[u8; 16]) -> String {
    let mut value = *bytes;
    value[6] = (value[6] & 0x0f) | 0x40;
    value[8] = (value[8] & 0x3f) | 0x80;
    let encoded = hex::encode(value);
    format!(
        "{}-{}-{}-{}-{}",
        &encoded[0..8],
        &encoded[8..12],
        &encoded[12..16],
        &encoded[16..20],
        &encoded[20..32]
    )
}
