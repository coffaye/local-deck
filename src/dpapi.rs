use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};

const ENTROPY: &[u8] = b"LocalDeck.credential.v1";

pub fn protect(plaintext: &str) -> Result<String, String> {
    if plaintext.is_empty() {
        return Ok(String::new());
    }
    let encrypted = transform(plaintext.as_bytes(), true)?;
    Ok(STANDARD.encode(encrypted))
}

pub fn unprotect(protected_b64: &str) -> Result<String, String> {
    if protected_b64.is_empty() {
        return Ok(String::new());
    }
    let raw = STANDARD
        .decode(protected_b64.trim())
        .map_err(|e| format!("DPAPI base64 decode failed: {e}"))?;
    let decrypted = transform(&raw, false)?;
    String::from_utf8(decrypted).map_err(|e| format!("DPAPI UTF-8 decode failed: {e}"))
}

fn transform(input: &[u8], protect_mode: bool) -> Result<Vec<u8>, String> {
    let mut in_buf = input.to_vec();
    let mut entropy_buf = ENTROPY.to_vec();

    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: in_buf.len() as u32,
        pbData: in_buf.as_mut_ptr(),
    };
    let entropy_blob = CRYPT_INTEGER_BLOB {
        cbData: entropy_buf.len() as u32,
        pbData: entropy_buf.as_mut_ptr(),
    };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();

    let desc_w: Vec<u16> = "LocalDeck\0".encode_utf16().collect();

    let result = unsafe {
        if protect_mode {
            CryptProtectData(
                &in_blob,
                PCWSTR(desc_w.as_ptr()),
                Some(&entropy_blob),
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        } else {
            CryptUnprotectData(
                &in_blob,
                None,
                Some(&entropy_blob),
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        }
    };

    if let Err(e) = result {
        return Err(format!("DPAPI failed: {e}"));
    }

    let bytes = unsafe {
        if out_blob.pbData.is_null() || out_blob.cbData == 0 {
            Vec::new()
        } else {
            let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
            let vec = slice.to_vec();
            let _ = LocalFree(HLOCAL(out_blob.pbData as _));
            vec
        }
    };

    Ok(bytes)
}
