//! Authenticated, content-addressed backups. Never fall back to plaintext on key errors.
use crate::error::{AgentFlightError, Result};
use ring::{
    aead,
    rand::{SecureRandom, SystemRandom},
};
use std::{
    fs,
    path::{Path, PathBuf},
};

const MAGIC: &[u8] = b"AgentFlight-AEAD-v1\0";
const KEY_ENV: &str = "AGENTFLIGHT_BACKUP_KEY_FILE";

pub(crate) fn key_path(data: &Path) -> PathBuf {
    std::env::var_os(KEY_ENV)
        .map(PathBuf::from)
        .unwrap_or_else(|| data.join("backup.key"))
}

fn invalid() -> AgentFlightError {
    AgentFlightError::InvalidInput("Backup key unavailable or backup authentication failed".into())
}

#[cfg(windows)]
fn protect(mut bytes: Vec<u8>, encrypt: bool) -> Result<Vec<u8>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
        },
    };
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len().try_into().map_err(|_| invalid())?,
        pbData: bytes.as_mut_ptr(),
    };
    let mut out = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // DPAPI borrows the input for the call and returns a LocalAlloc buffer on success.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 || out.pbData.is_null() {
            return Err(invalid());
        }
        let result = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Ok(result)
    }
}

#[cfg(not(windows))]
fn protect(bytes: Vec<u8>, _: bool) -> Result<Vec<u8>> {
    Ok(bytes)
}

fn key(data: &Path, create: bool) -> Result<aead::LessSafeKey> {
    let path = key_path(data);
    let external = std::env::var_os(KEY_ENV).is_some();
    if !external && create && !path.try_exists()? {
        let marker = data.join("blobs").join(".key-created");
        if marker.try_exists()? {
            return Err(invalid());
        }
        let mut random = vec![0; 32];
        SystemRandom::new()
            .fill(&mut random)
            .map_err(|_| invalid())?;
        let tmp = data
            .join("blobs")
            .join(format!(".key-{}", uuid::Uuid::new_v4()));
        crate::db::write_private_file(&tmp, &protect(random, true)?)?;
        let install = fs::hard_link(&tmp, &path).or_else(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                return Err(error);
            }
            crate::db::write_private_file(&path, &fs::read(&tmp)?)
        });
        fs::remove_file(tmp)?;
        match install {
            Ok(()) => crate::db::write_private_file(&marker, b"v1")?,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e.into()),
        }
    }
    let bytes = fs::read(path)?;
    let raw = if external {
        bytes
    } else {
        protect(bytes, false)?
    };
    let key = aead::UnboundKey::new(&aead::AES_256_GCM, &raw).map_err(|_| invalid())?;
    Ok(aead::LessSafeKey::new(key))
}

pub(crate) fn seal(data: &Path, hash: &str, bytes: &[u8]) -> Result<Vec<u8>> {
    let mut nonce = [0; 12];
    SystemRandom::new()
        .fill(&mut nonce)
        .map_err(|_| invalid())?;
    let mut body = bytes.to_vec();
    key(data, true)?
        .seal_in_place_append_tag(
            aead::Nonce::assume_unique_for_key(nonce),
            aead::Aad::from(hash.as_bytes()),
            &mut body,
        )
        .map_err(|_| invalid())?;
    Ok([MAGIC, &nonce, &body].concat())
}

pub(crate) fn open(data: &Path, hash: &str, bytes: Vec<u8>) -> Result<Vec<u8>> {
    use sha2::{Digest, Sha256};
    // Old versions stored raw bytes; only accept an exact content-hash match.
    if format!("{:x}", Sha256::digest(&bytes)) == hash {
        return Ok(bytes);
    }
    let payload = bytes.strip_prefix(MAGIC).ok_or_else(invalid)?;
    let (nonce, body) = payload.split_at_checked(12).ok_or_else(invalid)?;
    let mut body = body.to_vec();
    let plaintext = key(data, false)?
        .open_in_place(
            aead::Nonce::try_assume_unique_for_key(nonce).map_err(|_| invalid())?,
            aead::Aad::from(hash.as_bytes()),
            &mut body,
        )
        .map_err(|_| invalid())?;
    Ok(plaintext.to_vec())
}
