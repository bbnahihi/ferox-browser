use std::ffi::c_void;

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use pbkdf2::pbkdf2_hmac;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, NCryptCreatePersistedKey, NCryptDecrypt, NCryptDeleteKey,
    NCryptEncrypt, NCryptFinalizeKey, NCryptFreeObject, NCryptOpenKey, NCryptOpenStorageProvider,
    NCryptSetProperty, BCRYPT_OAEP_PADDING_INFO, BCRYPT_RSA_ALGORITHM, BCRYPT_SHA256_ALGORITHM,
    CERT_KEY_SPEC, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB, MS_PLATFORM_CRYPTO_PROVIDER,
    NCRYPT_ALLOW_DECRYPT_FLAG, NCRYPT_FLAGS, NCRYPT_HANDLE, NCRYPT_KEY_HANDLE,
    NCRYPT_KEY_USAGE_PROPERTY, NCRYPT_LENGTH_PROPERTY, NCRYPT_PAD_OAEP_FLAG, NCRYPT_PROV_HANDLE,
    NCRYPT_SILENT_FLAG,
};
use windows_core::HSTRING;
use zeroize::{Zeroize, Zeroizing};

use crate::ipc::VaultStatusInfo;
use crate::security::decrypt_secret_dpapi;
use crate::storage::Storage;

const VAULT_RECORD_VERSION: u32 = 1;
const VAULT_ENTRY_PREFIX_V3: &str = "vault:v3:";
const VAULT_SYNC_PASS_AAD: &[u8] = b"ferox-sync-pass-v3";
const VAULT_PIN_DEK_AAD: &[u8] = b"ferox-vault-dek-pin-v1";
const VAULT_PIN_KDF_ITERS: u32 = 600_000;
const VAULT_PIN_KDF_MIN_ITERS: u32 = 10_000;
const VAULT_PIN_KDF_MAX_ITERS: u32 = 2_000_000;
const FEROX_VAULT_DEK_DPAPI_ENTROPY: &[u8] = b"FeroxBrowser.VaultDEK.DPAPI.v3";
const TPM_KEY_PREFIX: &str = "FeroxBrowser.VaultKEK.v1.";
const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;
const DEK_LEN: usize = 32;

struct ProvGuard(NCRYPT_PROV_HANDLE);

impl Drop for ProvGuard {
    fn drop(&mut self) {
        if self.0 .0 != 0 {
            unsafe {
                let _ = NCryptFreeObject(NCRYPT_HANDLE(self.0 .0));
            }
        }
    }
}

struct KeyGuard(NCRYPT_KEY_HANDLE);

impl Drop for KeyGuard {
    fn drop(&mut self) {
        if self.0 .0 != 0 {
            unsafe {
                let _ = NCryptFreeObject(NCRYPT_HANDLE(self.0 .0));
            }
        }
    }
}

fn random_bytes<const N: usize>() -> Result<[u8; N], String> {
    let mut buf = [0u8; N];
    getrandom::getrandom(&mut buf).map_err(|e| format!("CSPRNG failed: {}", e))?;
    Ok(buf)
}

fn generate_tpm_key_name() -> Result<String, String> {
    let id = random_bytes::<8>()?;
    let mut hex = String::with_capacity(16);
    for b in id {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{:02x}", b);
    }
    Ok(format!("{}{}", TPM_KEY_PREFIX, hex))
}

fn open_tpm_provider() -> Result<ProvGuard, String> {
    let mut prov = NCRYPT_PROV_HANDLE::default();
    unsafe {
        NCryptOpenStorageProvider(&mut prov, MS_PLATFORM_CRYPTO_PROVIDER, 0)
            .map_err(|e| format!("TPM provider unavailable: {:?}", e))?;
    }
    Ok(ProvGuard(prov))
}

fn tpm_create_key(key_name: &str) -> Result<(), String> {
    let prov = open_tpm_provider()?;
    let key_name_w = HSTRING::from(key_name);
    let mut hkey = NCRYPT_KEY_HANDLE::default();
    unsafe {
        NCryptCreatePersistedKey(
            prov.0,
            &mut hkey,
            BCRYPT_RSA_ALGORITHM,
            &key_name_w,
            CERT_KEY_SPEC(0),
            NCRYPT_FLAGS(0),
        )
        .map_err(|e| format!("TPM key creation failed: {:?}", e))?;
    }
    let key = KeyGuard(hkey);
    let key_len: [u8; 4] = 2048u32.to_le_bytes();
    let key_usage: [u8; 4] = NCRYPT_ALLOW_DECRYPT_FLAG.to_le_bytes();
    unsafe {
        NCryptSetProperty(
            NCRYPT_HANDLE(key.0 .0),
            NCRYPT_LENGTH_PROPERTY,
            &key_len,
            NCRYPT_FLAGS(0),
        )
        .map_err(|e| format!("TPM set length failed: {:?}", e))?;
        NCryptSetProperty(
            NCRYPT_HANDLE(key.0 .0),
            NCRYPT_KEY_USAGE_PROPERTY,
            &key_usage,
            NCRYPT_FLAGS(0),
        )
        .map_err(|e| format!("TPM set key usage failed: {:?}", e))?;
        NCryptFinalizeKey(key.0, NCRYPT_SILENT_FLAG)
            .map_err(|e| format!("TPM finalize key failed: {:?}", e))?;
    }
    Ok(())
}

fn tpm_open_key(prov: &ProvGuard, key_name: &str) -> Result<KeyGuard, String> {
    let key_name_w = HSTRING::from(key_name);
    let mut hkey = NCRYPT_KEY_HANDLE::default();
    unsafe {
        NCryptOpenKey(
            prov.0,
            &mut hkey,
            &key_name_w,
            CERT_KEY_SPEC(0),
            NCRYPT_SILENT_FLAG,
        )
        .map_err(|e| format!("TPM open key failed: {:?}", e))?;
    }
    Ok(KeyGuard(hkey))
}

fn tpm_encrypt(key_name: &str, plaintext: &[u8]) -> Result<Vec<u8>, String> {
    let prov = open_tpm_provider()?;
    let key = tpm_open_key(&prov, key_name)?;
    let padding = BCRYPT_OAEP_PADDING_INFO {
        pszAlgId: BCRYPT_SHA256_ALGORITHM,
        pbLabel: std::ptr::null_mut(),
        cbLabel: 0,
    };
    let flags = NCRYPT_FLAGS(NCRYPT_PAD_OAEP_FLAG.0 | NCRYPT_SILENT_FLAG.0);
    let mut out_len: u32 = 0;
    unsafe {
        NCryptEncrypt(
            key.0,
            Some(plaintext),
            Some((&padding as *const BCRYPT_OAEP_PADDING_INFO).cast::<c_void>()),
            None,
            &mut out_len,
            flags,
        )
        .map_err(|e| format!("TPM encrypt sizing failed: {:?}", e))?;
        let mut out = vec![0u8; out_len as usize];
        let mut written: u32 = 0;
        NCryptEncrypt(
            key.0,
            Some(plaintext),
            Some((&padding as *const BCRYPT_OAEP_PADDING_INFO).cast::<c_void>()),
            Some(&mut out),
            &mut written,
            flags,
        )
        .map_err(|e| format!("TPM encrypt failed: {:?}", e))?;
        out.truncate(written as usize);
        Ok(out)
    }
}

fn tpm_decrypt(key_name: &str, ciphertext: &[u8]) -> Result<Zeroizing<Vec<u8>>, String> {
    let prov = open_tpm_provider()?;
    let key = tpm_open_key(&prov, key_name)?;
    let padding = BCRYPT_OAEP_PADDING_INFO {
        pszAlgId: BCRYPT_SHA256_ALGORITHM,
        pbLabel: std::ptr::null_mut(),
        cbLabel: 0,
    };
    let flags = NCRYPT_FLAGS(NCRYPT_PAD_OAEP_FLAG.0 | NCRYPT_SILENT_FLAG.0);
    let mut out_len: u32 = 0;
    unsafe {
        NCryptDecrypt(
            key.0,
            Some(ciphertext),
            Some((&padding as *const BCRYPT_OAEP_PADDING_INFO).cast::<c_void>()),
            None,
            &mut out_len,
            flags,
        )
        .map_err(|e| format!("TPM decrypt sizing failed: {:?}", e))?;
        let mut out = Zeroizing::new(vec![0u8; out_len as usize]);
        let mut written: u32 = 0;
        NCryptDecrypt(
            key.0,
            Some(ciphertext),
            Some((&padding as *const BCRYPT_OAEP_PADDING_INFO).cast::<c_void>()),
            Some(&mut out),
            &mut written,
            flags,
        )
        .map_err(|e| format!("TPM decrypt failed: {:?}", e))?;
        if (written as usize) < out.len() {
            out[written as usize..].zeroize();
        }
        out.truncate(written as usize);
        Ok(out)
    }
}

pub fn tpm_delete_key(key_name: &str) {
    let Ok(prov) = open_tpm_provider() else {
        return;
    };
    let Ok(key) = tpm_open_key(&prov, key_name) else {
        return;
    };
    unsafe {
        if NCryptDeleteKey(key.0, 0).is_ok() {
            // NCryptDeleteKey frees the key handle on success; avoid double-free in Drop.
            std::mem::forget(key);
        }
    }
}

fn dpapi_protect_bytes(plain: &[u8]) -> Result<Vec<u8>, String> {
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: plain.len() as u32,
        pbData: if plain.is_empty() {
            std::ptr::null_mut()
        } else {
            plain.as_ptr() as *mut u8
        },
    };
    let entropy_blob = CRYPT_INTEGER_BLOB {
        cbData: FEROX_VAULT_DEK_DPAPI_ENTROPY.len() as u32,
        pbData: FEROX_VAULT_DEK_DPAPI_ENTROPY.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptProtectData(
            &in_blob,
            None,
            Some(&entropy_blob),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
        .map_err(|e| format!("DPAPI protect failed: {:?}", e))?;
        let encrypted = if out_blob.pbData.is_null() || out_blob.cbData == 0 {
            Vec::new()
        } else {
            std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize).to_vec()
        };
        if !out_blob.pbData.is_null() {
            let _ = LocalFree(Some(HLOCAL(out_blob.pbData as *mut _)));
        }
        Ok(encrypted)
    }
}

fn dpapi_unprotect_bytes(raw: &[u8]) -> Result<Zeroizing<Vec<u8>>, String> {
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: raw.len() as u32,
        pbData: if raw.is_empty() {
            std::ptr::null_mut()
        } else {
            raw.as_ptr() as *mut u8
        },
    };
    let entropy_blob = CRYPT_INTEGER_BLOB {
        cbData: FEROX_VAULT_DEK_DPAPI_ENTROPY.len() as u32,
        pbData: FEROX_VAULT_DEK_DPAPI_ENTROPY.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(
            &in_blob,
            None,
            Some(&entropy_blob),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
        .map_err(|e| format!("DPAPI unprotect failed: {:?}", e))?;
        let plain = if out_blob.pbData.is_null() || out_blob.cbData == 0 {
            Zeroizing::new(Vec::new())
        } else {
            let slice = std::slice::from_raw_parts_mut(out_blob.pbData, out_blob.cbData as usize);
            let copied = Zeroizing::new(slice.to_vec());
            slice.zeroize();
            copied
        };
        if !out_blob.pbData.is_null() {
            let _ = LocalFree(Some(HLOCAL(out_blob.pbData as *mut _)));
        }
        Ok(plain)
    }
}

fn wrap_dek_with_pin(dek: &[u8; DEK_LEN], pin: &str) -> Result<(Vec<u8>, String, u32), String> {
    let salt = random_bytes::<16>()?;
    let nonce = random_bytes::<NONCE_LEN>()?;
    let mut kek = Zeroizing::new([0u8; 32]);
    pbkdf2_hmac::<Sha256>(pin.as_bytes(), &salt, VAULT_PIN_KDF_ITERS, &mut *kek);
    let cipher = Aes256Gcm::new_from_slice(&*kek)
        .map_err(|e| format!("AES-GCM init failed: {}", e))?;
    let ct = cipher
        .encrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: dek.as_ref(),
                aad: VAULT_PIN_DEK_AAD,
            },
        )
        .map_err(|e| format!("DEK PIN wrap failed: {}", e))?;
    let mut blob = Vec::with_capacity(NONCE_LEN + ct.len());
    blob.extend_from_slice(&nonce);
    blob.extend_from_slice(&ct);
    Ok((blob, B64.encode(salt), VAULT_PIN_KDF_ITERS))
}

fn unwrap_dek_with_pin(
    pin_blob: &[u8],
    pin: &str,
    salt_b64: &str,
    iterations: u32,
) -> Result<Zeroizing<[u8; DEK_LEN]>, String> {
    if !(VAULT_PIN_KDF_MIN_ITERS..=VAULT_PIN_KDF_MAX_ITERS).contains(&iterations) {
        return Err("Invalid vault KDF iteration count".to_string());
    }
    if pin_blob.len() < NONCE_LEN + DEK_LEN + TAG_LEN {
        return Err("Invalid wrapped DEK length".to_string());
    }
    let salt = B64
        .decode(salt_b64.trim())
        .map_err(|e| format!("Invalid vault salt base64: {}", e))?;
    let mut kek = Zeroizing::new([0u8; 32]);
    pbkdf2_hmac::<Sha256>(pin.as_bytes(), &salt, iterations, &mut *kek);
    let cipher = Aes256Gcm::new_from_slice(&*kek)
        .map_err(|e| format!("AES-GCM init failed: {}", e))?;
    let (nonce, ct) = pin_blob.split_at(NONCE_LEN);
    let plain = Zeroizing::new(
        cipher
            .decrypt(
                Nonce::from_slice(nonce),
                Payload {
                    msg: ct,
                    aad: VAULT_PIN_DEK_AAD,
                },
            )
            .map_err(|_| "Incorrect vault PIN or corrupted key record".to_string())?,
    );
    if plain.len() != DEK_LEN {
        return Err("Unwrapped DEK has unexpected length".to_string());
    }
    let mut dek = Zeroizing::new([0u8; DEK_LEN]);
    dek.copy_from_slice(&plain);
    Ok(dek)
}

fn try_create_tpm_key() -> Option<String> {
    let name = generate_tpm_key_name().ok()?;
    match tpm_create_key(&name) {
        Ok(()) => Some(name),
        Err(_) => None,
    }
}

fn wrap_dek_record(
    dek: &[u8; DEK_LEN],
    pin: Option<&str>,
    existing_tpm_key: Option<&str>,
) -> Result<(VaultKeyRecord, Option<String>), String> {
    let (tpm_key_name, created_key_name) = if let Some(existing) = existing_tpm_key {
        (Some(existing.to_string()), None)
    } else if let Some(created) = try_create_tpm_key() {
        (Some(created.clone()), Some(created))
    } else {
        (None, None)
    };

    let build_res = (|| -> Result<VaultKeyRecord, String> {
        match (pin, tpm_key_name.as_deref()) {
            (Some(p), Some(tpm_name)) => {
                let (pin_blob, pin_salt, pin_iterations) = wrap_dek_with_pin(dek, p)?;
                match tpm_encrypt(tpm_name, &pin_blob) {
                    Ok(tpm_blob) => {
                        let wrapped = dpapi_protect_bytes(&tpm_blob)?;
                        Ok(VaultKeyRecord {
                            version: VAULT_RECORD_VERSION,
                            protection: VaultProtection::PinTpmDpapi,
                            tpm_key_name: Some(tpm_name.to_string()),
                            pin_salt: Some(pin_salt),
                            pin_iterations: Some(pin_iterations),
                            wrapped_dek: B64.encode(wrapped),
                        })
                    }
                    Err(_) => {
                        // Existing TPM key unavailable on this session/driver; keep PIN + DPAPI.
                        if let Some(ref created) = created_key_name {
                            tpm_delete_key(created);
                        }
                        let wrapped = dpapi_protect_bytes(&pin_blob)?;
                        Ok(VaultKeyRecord {
                            version: VAULT_RECORD_VERSION,
                            protection: VaultProtection::PinDpapi,
                            tpm_key_name: None,
                            pin_salt: Some(pin_salt),
                            pin_iterations: Some(pin_iterations),
                            wrapped_dek: B64.encode(wrapped),
                        })
                    }
                }
            }
            (Some(p), None) => {
                let (pin_blob, pin_salt, pin_iterations) = wrap_dek_with_pin(dek, p)?;
                let wrapped = dpapi_protect_bytes(&pin_blob)?;
                Ok(VaultKeyRecord {
                    version: VAULT_RECORD_VERSION,
                    protection: VaultProtection::PinDpapi,
                    tpm_key_name: None,
                    pin_salt: Some(pin_salt),
                    pin_iterations: Some(pin_iterations),
                    wrapped_dek: B64.encode(wrapped),
                })
            }
            (None, Some(tpm_name)) => match tpm_encrypt(tpm_name, dek.as_ref()) {
                Ok(tpm_blob) => {
                    let wrapped = dpapi_protect_bytes(&tpm_blob)?;
                    Ok(VaultKeyRecord {
                        version: VAULT_RECORD_VERSION,
                        protection: VaultProtection::TpmDpapi,
                        tpm_key_name: Some(tpm_name.to_string()),
                        pin_salt: None,
                        pin_iterations: None,
                        wrapped_dek: B64.encode(wrapped),
                    })
                }
                Err(_) => {
                    if let Some(ref created) = created_key_name {
                        tpm_delete_key(created);
                    }
                    let wrapped = dpapi_protect_bytes(dek.as_ref())?;
                    Ok(VaultKeyRecord {
                        version: VAULT_RECORD_VERSION,
                        protection: VaultProtection::Dpapi,
                        tpm_key_name: None,
                        pin_salt: None,
                        pin_iterations: None,
                        wrapped_dek: B64.encode(wrapped),
                    })
                }
            },
            (None, None) => {
                let wrapped = dpapi_protect_bytes(dek.as_ref())?;
                Ok(VaultKeyRecord {
                    version: VAULT_RECORD_VERSION,
                    protection: VaultProtection::Dpapi,
                    tpm_key_name: None,
                    pin_salt: None,
                    pin_iterations: None,
                    wrapped_dek: B64.encode(wrapped),
                })
            }
        }
    })();

    match build_res {
        Ok(record) => {
            let new_key_kept = created_key_name
                .filter(|k| record.tpm_key_name.as_deref() == Some(k.as_str()));
            Ok((record, new_key_kept))
        }
        Err(e) => {
            if let Some(ref created) = created_key_name {
                tpm_delete_key(created);
            }
            Err(e)
        }
    }
}

fn unwrap_dek_record(
    record: &VaultKeyRecord,
    pin: Option<&str>,
) -> Result<Zeroizing<[u8; DEK_LEN]>, String> {
    if record.version != VAULT_RECORD_VERSION {
        return Err("Unsupported vault key record version".to_string());
    }
    let outer = B64
        .decode(record.wrapped_dek.trim())
        .map_err(|e| format!("Invalid wrapped DEK base64: {}", e))?;
    let after_dpapi = dpapi_unprotect_bytes(&outer)?;
    match record.protection {
        VaultProtection::PinTpmDpapi => {
            let p = pin.ok_or_else(|| "Vault PIN required".to_string())?;
            let tpm_name = record
                .tpm_key_name
                .as_deref()
                .ok_or_else(|| "Missing TPM key name in vault record".to_string())?;
            let salt = record
                .pin_salt
                .as_deref()
                .ok_or_else(|| "Missing PIN salt in vault record".to_string())?;
            let iters = record
                .pin_iterations
                .ok_or_else(|| "Missing PIN iterations in vault record".to_string())?;
            let pin_blob = tpm_decrypt(tpm_name, &after_dpapi)?;
            unwrap_dek_with_pin(&pin_blob, p, salt, iters)
        }
        VaultProtection::PinDpapi => {
            let p = pin.ok_or_else(|| "Vault PIN required".to_string())?;
            let salt = record
                .pin_salt
                .as_deref()
                .ok_or_else(|| "Missing PIN salt in vault record".to_string())?;
            let iters = record
                .pin_iterations
                .ok_or_else(|| "Missing PIN iterations in vault record".to_string())?;
            unwrap_dek_with_pin(&after_dpapi, p, salt, iters)
        }
        VaultProtection::TpmDpapi => {
            let tpm_name = record
                .tpm_key_name
                .as_deref()
                .ok_or_else(|| "Missing TPM key name in vault record".to_string())?;
            let raw_dek = tpm_decrypt(tpm_name, &after_dpapi)?;
            if raw_dek.len() != DEK_LEN {
                return Err("Unwrapped TPM DEK has unexpected length".to_string());
            }
            let mut dek = Zeroizing::new([0u8; DEK_LEN]);
            dek.copy_from_slice(&raw_dek);
            Ok(dek)
        }
        VaultProtection::Dpapi => {
            if after_dpapi.len() != DEK_LEN {
                return Err("Unwrapped DPAPI DEK has unexpected length".to_string());
            }
            let mut dek = Zeroizing::new([0u8; DEK_LEN]);
            dek.copy_from_slice(&after_dpapi);
            Ok(dek)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VaultProtection {
    PinTpmDpapi,
    PinDpapi,
    TpmDpapi,
    Dpapi,
}

impl VaultProtection {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::PinTpmDpapi => "pin_tpm_dpapi",
            Self::PinDpapi => "pin_dpapi",
            Self::TpmDpapi => "tpm_dpapi",
            Self::Dpapi => "dpapi",
        }
    }

    pub fn is_tpm_backed(&self) -> bool {
        matches!(self, Self::PinTpmDpapi | Self::TpmDpapi)
    }

    pub fn requires_pin(&self) -> bool {
        matches!(self, Self::PinTpmDpapi | Self::PinDpapi)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultKeyRecord {
    pub version: u32,
    pub protection: VaultProtection,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tpm_key_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin_salt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin_iterations: Option<u32>,
    pub wrapped_dek: String,
}

pub struct PasswordVault {
    record: Option<VaultKeyRecord>,
    dek: Option<Zeroizing<[u8; DEK_LEN]>>,
    pending_pin_upgrade: bool,
}

impl PasswordVault {
    pub fn init_or_load(storage: &Storage, has_pin: bool) -> Result<Self, String> {
        if let Some(raw) = storage.get_vault_key_record_raw() {
            let record: VaultKeyRecord = serde_json::from_str(&raw)
                .map_err(|e| format!("Failed to parse vault key record: {}", e))?;
            if record.protection.requires_pin() {
                return Ok(Self {
                    record: Some(record),
                    dek: None,
                    pending_pin_upgrade: false,
                });
            }
            let dek = unwrap_dek_record(&record, None)?;
            return Ok(Self {
                record: Some(record),
                dek: Some(dek),
                pending_pin_upgrade: false,
            });
        }

        if has_pin {
            return Ok(Self {
                record: None,
                dek: None,
                pending_pin_upgrade: true,
            });
        }

        let dek = Zeroizing::new(random_bytes::<DEK_LEN>()?);
        let (record, created_tpm_key) = wrap_dek_record(&dek, None, None)?;
        let json = serde_json::to_string(&record)
            .map_err(|e| format!("Failed to serialize vault key record: {}", e))?;
        match storage.set_vault_key_record_if_absent(&json) {
            Ok(true) => Ok(Self {
                record: Some(record),
                dek: Some(dek),
                pending_pin_upgrade: false,
            }),
            Ok(false) => {
                if let Some(ref k) = created_tpm_key {
                    tpm_delete_key(k);
                }
                let winner_raw = storage
                    .get_vault_key_record_raw()
                    .ok_or_else(|| "Vault key record disappeared during init race".to_string())?;
                let winner: VaultKeyRecord = serde_json::from_str(&winner_raw)
                    .map_err(|e| format!("Failed to parse winning vault key record: {}", e))?;
                if winner.protection.requires_pin() {
                    Ok(Self {
                        record: Some(winner),
                        dek: None,
                        pending_pin_upgrade: false,
                    })
                } else {
                    let winner_dek = unwrap_dek_record(&winner, None)?;
                    Ok(Self {
                        record: Some(winner),
                        dek: Some(winner_dek),
                        pending_pin_upgrade: false,
                    })
                }
            }
            Err(e) => {
                if let Some(ref k) = created_tpm_key {
                    tpm_delete_key(k);
                }
                Err(format!("Failed to persist vault key record: {}", e))
            }
        }
    }

    pub fn fallback_locked(has_pin: bool) -> Self {
        Self {
            record: None,
            dek: None,
            pending_pin_upgrade: has_pin,
        }
    }

    pub fn is_unlocked(&self) -> bool {
        self.dek.is_some()
    }

    pub fn requires_pin(&self) -> bool {
        self.pending_pin_upgrade
            || self
                .record
                .as_ref()
                .is_some_and(|r| r.protection.requires_pin())
    }

    pub fn status_info(&self) -> VaultStatusInfo {
        let (protection, tpm_backed, pin_protected) = match &self.record {
            Some(r) => (
                r.protection.as_str().to_string(),
                r.protection.is_tpm_backed(),
                r.protection.requires_pin(),
            ),
            None => (
                if self.pending_pin_upgrade {
                    "pin_dpapi".to_string()
                } else {
                    "dpapi".to_string()
                },
                false,
                self.pending_pin_upgrade,
            ),
        };
        VaultStatusInfo {
            protection,
            tpm_backed,
            pin_protected,
            unlocked: self.is_unlocked(),
        }
    }

    pub fn lock(&mut self) {
        if self.requires_pin() {
            self.dek = None;
        }
    }

    pub fn unlock_with_pin(&mut self, storage: &Storage, pin: &str) -> Result<(), String> {
        if self.pending_pin_upgrade {
            let dek = Zeroizing::new(random_bytes::<DEK_LEN>()?);
            let (record, created_tpm_key) = wrap_dek_record(&dek, Some(pin), None)?;
            let json = serde_json::to_string(&record)
                .map_err(|e| format!("Failed to serialize vault key record: {}", e))?;
            match storage.set_vault_key_record_if_absent(&json) {
                Ok(true) => {
                    self.record = Some(record);
                    self.dek = Some(dek);
                    self.pending_pin_upgrade = false;
                    return Ok(());
                }
                Ok(false) => {
                    if let Some(ref k) = created_tpm_key {
                        tpm_delete_key(k);
                    }
                    let winner_raw = storage
                        .get_vault_key_record_raw()
                        .ok_or_else(|| "Vault key record missing after race".to_string())?;
                    let winner: VaultKeyRecord = serde_json::from_str(&winner_raw)
                        .map_err(|e| format!("Failed to parse winning vault key record: {}", e))?;
                    let winner_dek = unwrap_dek_record(
                        &winner,
                        if winner.protection.requires_pin() {
                            Some(pin)
                        } else {
                            None
                        },
                    )?;
                    self.record = Some(winner);
                    self.dek = Some(winner_dek);
                    self.pending_pin_upgrade = false;
                    return Ok(());
                }
                Err(e) => {
                    if let Some(ref k) = created_tpm_key {
                        tpm_delete_key(k);
                    }
                    return Err(format!("Failed to persist upgraded vault key record: {}", e));
                }
            }
        }

        let record = self
            .record
            .as_ref()
            .ok_or_else(|| "Vault key record not initialized".to_string())?;
        let dek = unwrap_dek_record(
            record,
            if record.protection.requires_pin() {
                Some(pin)
            } else {
                None
            },
        )?;
        self.dek = Some(dek);
        Ok(())
    }

    pub fn prepare_enable_pin(&self, new_pin: &str) -> Result<(VaultKeyRecord, Option<String>), String> {
        let dek = self
            .dek
            .as_ref()
            .ok_or_else(|| "Vault must be unlocked before enabling PIN protection".to_string())?;
        let existing_tpm = self
            .record
            .as_ref()
            .and_then(|r| r.tpm_key_name.as_deref());
        wrap_dek_record(dek, Some(new_pin), existing_tpm)
    }

    pub fn prepare_change_pin(
        &mut self,
        storage: &Storage,
        current_pin: &str,
        new_pin: &str,
    ) -> Result<(VaultKeyRecord, Option<String>), String> {
        if self.dek.is_none() {
            self.unlock_with_pin(storage, current_pin)?;
        }
        let dek = self
            .dek
            .as_ref()
            .ok_or_else(|| "Vault is locked".to_string())?;
        let existing_tpm = self
            .record
            .as_ref()
            .and_then(|r| r.tpm_key_name.as_deref());
        wrap_dek_record(dek, Some(new_pin), existing_tpm)
    }

    pub fn prepare_remove_pin(
        &mut self,
        storage: &Storage,
        current_pin: &str,
    ) -> Result<(VaultKeyRecord, Option<String>), String> {
        if self.dek.is_none() {
            self.unlock_with_pin(storage, current_pin)?;
        }
        let dek = self
            .dek
            .as_ref()
            .ok_or_else(|| "Vault is locked".to_string())?;
        let existing_tpm = self
            .record
            .as_ref()
            .and_then(|r| r.tpm_key_name.as_deref());
        wrap_dek_record(dek, None, existing_tpm)
    }

    pub fn commit_record(&mut self, record: VaultKeyRecord) {
        self.record = Some(record);
        self.pending_pin_upgrade = false;
    }

    fn encrypt_with_aad(&self, aad: &[u8], plaintext: &str) -> Result<String, String> {
        let dek = self
            .dek
            .as_ref()
            .ok_or_else(|| "Password vault is locked".to_string())?;
        let nonce = random_bytes::<NONCE_LEN>()?;
        let cipher = Aes256Gcm::new_from_slice(&**dek)
            .map_err(|e| format!("AES-GCM init failed: {}", e))?;
        let ct = cipher
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: plaintext.as_bytes(),
                    aad,
                },
            )
            .map_err(|e| format!("Vault encrypt failed: {}", e))?;
        let mut out = Vec::with_capacity(NONCE_LEN + ct.len());
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&ct);
        Ok(format!("{}{}", VAULT_ENTRY_PREFIX_V3, B64.encode(out)))
    }

    fn decrypt_v3_with_aad(&self, aad: &[u8], b64: &str) -> Result<String, String> {
        let dek = self
            .dek
            .as_ref()
            .ok_or_else(|| "Password vault is locked".to_string())?;
        let raw = B64
            .decode(b64.trim())
            .map_err(|e| format!("Base64 decode failed: {}", e))?;
        if raw.len() < NONCE_LEN + TAG_LEN {
            return Err("Invalid vault ciphertext length".to_string());
        }
        let (nonce, ct) = raw.split_at(NONCE_LEN);
        let cipher = Aes256Gcm::new_from_slice(&**dek)
            .map_err(|e| format!("AES-GCM init failed: {}", e))?;
        let mut plain = Zeroizing::new(
            cipher
                .decrypt(
                    Nonce::from_slice(nonce),
                    Payload { msg: ct, aad },
                )
                .map_err(|_| "Vault decryption failed or record tampered".to_string())?,
        );
        let bytes = std::mem::take(&mut *plain);
        String::from_utf8(bytes).map_err(|e| format!("UTF-8 decode failed: {}", e))
    }

    pub fn encrypt_password(
        &self,
        origin: &str,
        username: &str,
        plaintext: &str,
    ) -> Result<String, String> {
        let aad = format!("ferox-pw-v3|{}|{}", origin, username);
        self.encrypt_with_aad(aad.as_bytes(), plaintext)
    }

    pub fn decrypt_password(
        &self,
        origin: &str,
        username: &str,
        encoded: &str,
    ) -> Result<String, String> {
        if !self.is_unlocked() {
            return Err("Password vault is locked".to_string());
        }
        if let Some(b64) = encoded.strip_prefix(VAULT_ENTRY_PREFIX_V3) {
            let aad = format!("ferox-pw-v3|{}|{}", origin, username);
            return self.decrypt_v3_with_aad(aad.as_bytes(), b64);
        }
        decrypt_secret_dpapi(encoded)
    }

    pub fn encrypt_sync_passphrase(&self, passphrase: &str) -> Result<String, String> {
        self.encrypt_with_aad(VAULT_SYNC_PASS_AAD, passphrase)
    }

    pub fn decrypt_sync_passphrase(&self, encoded: &str) -> Result<String, String> {
        if !self.is_unlocked() {
            return Err("Password vault is locked".to_string());
        }
        if let Some(b64) = encoded.strip_prefix(VAULT_ENTRY_PREFIX_V3) {
            return self.decrypt_v3_with_aad(VAULT_SYNC_PASS_AAD, b64);
        }
        decrypt_secret_dpapi(encoded)
    }

    pub fn migrate_legacy_records(&self, storage: &Storage) -> usize {
        if !self.is_unlocked() {
            return 0;
        }
        let mut migrated = 0usize;
        for p in storage.list_saved_passwords() {
            if p.password_enc.starts_with(VAULT_ENTRY_PREFIX_V3) {
                continue;
            }
            if let Ok(plain) = decrypt_secret_dpapi(&p.password_enc) {
                if let Ok(enc) = self.encrypt_password(&p.origin, &p.username, &plain) {
                    if storage
                        .update_saved_password_enc_preserving_ts(p.id, &enc)
                        .is_ok()
                    {
                        migrated += 1;
                    }
                }
            }
        }
        if let Some(enc_sync) = storage.get_sync_passphrase_enc() {
            if !enc_sync.starts_with(VAULT_ENTRY_PREFIX_V3) {
                if let Ok(plain) = decrypt_secret_dpapi(&enc_sync) {
                    if let Ok(enc) = self.encrypt_sync_passphrase(&plain) {
                        let _ = storage.set_sync_passphrase_enc(&enc);
                    }
                }
            }
        }
        migrated
    }

    #[cfg(test)]
    pub fn new_in_memory_for_test() -> Self {
        let dek = Zeroizing::new(random_bytes::<DEK_LEN>().unwrap());
        let record = VaultKeyRecord {
            version: VAULT_RECORD_VERSION,
            protection: VaultProtection::Dpapi,
            tpm_key_name: None,
            pin_salt: None,
            pin_iterations: None,
            wrapped_dek: String::new(),
        };
        Self {
            record: Some(record),
            dek: Some(dek),
            pending_pin_upgrade: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security::encrypt_secret_dpapi;

    #[test]
    fn vault_v3_roundtrip_and_aad_swap_rejected() {
        let vault = PasswordVault::new_in_memory_for_test();
        let enc = vault
            .encrypt_password("https://example.com", "alice", "S3cr3t!2026")
            .unwrap();
        assert!(enc.starts_with(VAULT_ENTRY_PREFIX_V3));
        assert_eq!(
            vault
                .decrypt_password("https://example.com", "alice", &enc)
                .unwrap(),
            "S3cr3t!2026"
        );
        // Swapping origin or username must fail GCM AAD authentication
        assert!(vault
            .decrypt_password("https://evil.example", "alice", &enc)
            .is_err());
        assert!(vault
            .decrypt_password("https://example.com", "bob", &enc)
            .is_err());
        // Tampering ciphertext must fail
        let mut raw = B64
            .decode(enc.strip_prefix(VAULT_ENTRY_PREFIX_V3).unwrap())
            .unwrap();
        let last = raw.len() - 1;
        raw[last] ^= 0x55;
        let tampered = format!("{}{}", VAULT_ENTRY_PREFIX_V3, B64.encode(raw));
        assert!(vault
            .decrypt_password("https://example.com", "alice", &tampered)
            .is_err());
    }

    #[test]
    fn vault_sync_passphrase_roundtrip_and_aad_isolation() {
        let vault = PasswordVault::new_in_memory_for_test();
        let enc = vault.encrypt_sync_passphrase("sync-pass-phrase!").unwrap();
        assert!(enc.starts_with(VAULT_ENTRY_PREFIX_V3));
        assert_eq!(
            vault.decrypt_sync_passphrase(&enc).unwrap(),
            "sync-pass-phrase!"
        );
        assert!(vault
            .decrypt_password("https://example.com", "alice", &enc)
            .is_err());
    }

    #[test]
    fn pin_dek_wrap_unwrap_and_wrong_pin_rejected() {
        let dek = Zeroizing::new(random_bytes::<DEK_LEN>().unwrap());
        let (blob, salt, iters) = wrap_dek_with_pin(&dek, "correct-horse-battery").unwrap();
        assert!(blob.len() < 190, "must fit inside RSA-2048 OAEP-SHA256");
        let recovered = unwrap_dek_with_pin(&blob, "correct-horse-battery", &salt, iters).unwrap();
        assert_eq!(&*recovered, &*dek);
        assert!(unwrap_dek_with_pin(&blob, "wrong-pin", &salt, iters).is_err());
        assert!(unwrap_dek_with_pin(&blob, "correct-horse-battery", &salt, 5_000).is_err());
    }

    #[test]
    fn legacy_dpapi_migration_preserves_timestamp() {
        let db = Storage::open_in_memory().unwrap();
        let vault = PasswordVault::new_in_memory_for_test();
        let legacy_pw = encrypt_secret_dpapi("legacy-pass-1").unwrap();
        db.upsert_saved_password_with_timestamp("https://example.com", "alice", &legacy_pw, 1_700_000_123)
            .unwrap();
        let legacy_sync = encrypt_secret_dpapi("legacy-sync-pass").unwrap();
        db.set_sync_passphrase_enc(&legacy_sync).unwrap();

        let count = vault.migrate_legacy_records(&db);
        assert_eq!(count, 1);

        let pws = db.list_saved_passwords_for_origin("https://example.com");
        assert_eq!(pws.len(), 1);
        assert!(pws[0].password_enc.starts_with(VAULT_ENTRY_PREFIX_V3));
        assert_eq!(pws[0].updated_at, 1_700_000_123);
        assert_eq!(
            vault
                .decrypt_password(&pws[0].origin, &pws[0].username, &pws[0].password_enc)
                .unwrap(),
            "legacy-pass-1"
        );
        let migrated_sync = db.get_sync_passphrase_enc().unwrap();
        assert!(migrated_sync.starts_with(VAULT_ENTRY_PREFIX_V3));
        assert_eq!(
            vault.decrypt_sync_passphrase(&migrated_sync).unwrap(),
            "legacy-sync-pass"
        );
    }

    #[test]
    fn vault_live_init_pin_enable_change_remove_and_cleanup() {
        struct KeyCleanup(Vec<String>);
        impl Drop for KeyCleanup {
            fn drop(&mut self) {
                for k in self.0.drain(..) {
                    tpm_delete_key(&k);
                }
            }
        }
        let mut cleanup = KeyCleanup(Vec::new());

        let db = Storage::open_in_memory().unwrap();
        let mut vault = PasswordVault::init_or_load(&db, false).unwrap();
        assert!(vault.is_unlocked());
        if let Some(k) = vault.record.as_ref().and_then(|r| r.tpm_key_name.clone()) {
            cleanup.0.push(k);
        }

        let pw_enc = vault
            .encrypt_password("https://github.com", "user", "ghp_secret_123")
            .unwrap();

        // Enable PIN
        let (pin_rec, created_1) = vault.prepare_enable_pin("2580-pass").unwrap();
        if let Some(k) = created_1 {
            cleanup.0.push(k);
        }
        assert!(pin_rec.protection.requires_pin());
        let json1 = serde_json::to_string(&pin_rec).unwrap();
        db.set_pin_and_vault_atomically(Some("hash1"), &json1)
            .unwrap();
        vault.commit_record(pin_rec);

        // Lock and verify decryption fails while locked
        vault.lock();
        assert!(!vault.is_unlocked());
        assert!(vault
            .decrypt_password("https://github.com", "user", &pw_enc)
            .is_err());

        // Reload from DB -> must start locked
        let mut reloaded = PasswordVault::init_or_load(&db, true).unwrap();
        assert!(!reloaded.is_unlocked());
        assert!(reloaded.unlock_with_pin(&db, "wrong-pin").is_err());
        reloaded.unlock_with_pin(&db, "2580-pass").unwrap();
        assert_eq!(
            reloaded
                .decrypt_password("https://github.com", "user", &pw_enc)
                .unwrap(),
            "ghp_secret_123"
        );

        // Change PIN
        let (changed_rec, created_2) = reloaded
            .prepare_change_pin(&db, "2580-pass", "new-strong-pin-999")
            .unwrap();
        if let Some(k) = created_2 {
            cleanup.0.push(k);
        }
        let json2 = serde_json::to_string(&changed_rec).unwrap();
        db.set_pin_and_vault_atomically(Some("hash2"), &json2)
            .unwrap();
        reloaded.commit_record(changed_rec);
        reloaded.lock();
        assert!(reloaded.unlock_with_pin(&db, "2580-pass").is_err());
        reloaded.unlock_with_pin(&db, "new-strong-pin-999").unwrap();

        // Remove PIN
        let (open_rec, created_3) = reloaded
            .prepare_remove_pin(&db, "new-strong-pin-999")
            .unwrap();
        if let Some(k) = created_3 {
            cleanup.0.push(k);
        }
        assert!(!open_rec.protection.requires_pin());
        let json3 = serde_json::to_string(&open_rec).unwrap();
        db.set_pin_and_vault_atomically(None, &json3).unwrap();
        reloaded.commit_record(open_rec);

        let final_vault = PasswordVault::init_or_load(&db, false).unwrap();
        if let Some(k) = final_vault.record.as_ref().and_then(|r| r.tpm_key_name.clone()) {
            cleanup.0.push(k);
        }
        assert!(final_vault.is_unlocked());
        assert_eq!(
            final_vault
                .decrypt_password("https://github.com", "user", &pw_enc)
                .unwrap(),
            "ghp_secret_123"
        );
    }
}
