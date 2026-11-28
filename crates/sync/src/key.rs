//! 동기화 키와 그 하위 키, 복구 암호문구로 감싸기(D-71 「종단간 암호화」, sync.md 「키」).

use argon2::{Algorithm, Argon2, Params, Version};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use sha2::Sha256;
use talkloft_sync_proto::WrappedKey;
use unicode_normalization::UnicodeNormalization;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::platform::{RandomSource, RandomUnavailable};
use crate::wire::{aad, decode};

/// 키 길이(바이트). XChaCha20-Poly1305 키, HMAC-SHA256 키, 동기화 키가 모두 32바이트다.
pub const KEY_LEN: usize = 32;

/// 복구 암호문구의 가장 짧은 길이(글자 수, NFC 정규화 뒤). 감싼 키 사본은 서버에 있어 오프라인으로 맞춰 볼 수
/// 있으므로 Argon2id 매개변수와 함께 그 비용을 정한다(sync.md 「복구본」).
pub const MIN_PASSPHRASE_CHARS: usize = 12;

/// 계정의 동기화 키. 첫 기기가 무작위로 만들고 QR(연결 코드)로 다른 기기에 건넨다. OS 보안 저장소에만 둔다.
/// `Debug` 는 판만 낸다.
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct SyncKey {
    #[zeroize(skip)]
    version: u32,
    bytes: [u8; KEY_LEN],
}

impl std::fmt::Debug for SyncKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncKey")
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}

impl SyncKey {
    /// 새 무작위 키(판 1).
    pub fn generate(rng: &mut impl RandomSource) -> Result<Self, RandomUnavailable> {
        let mut key = Self {
            version: 1,
            bytes: [0u8; KEY_LEN],
        };
        rng.fill(&mut key.bytes)?;
        Ok(key)
    }

    /// 키 교체(D-79)의 새 키: 판을 하나 올리고 바이트를 새로 무작위로 만든다. 하위 키 유도(HKDF)에 판이 들지 않아
    /// 판의 구분은 연관 데이터 하나에 기대므로, 판마다 같은 키 바이트를 다시 쓰지 않는다(sync.md 「키 교체」). 무작위가
    /// 옛 바이트와 같게 나오는 일은 없지만, 난수원이 고장 나 같은 값을 내면 키를 만들지 않는다.
    pub fn next(&self, rng: &mut impl RandomSource) -> Result<Self, NextKeyError> {
        let version = self.version.checked_add(1).ok_or(NextKeyError::Exhausted)?;
        let mut key = Self {
            version,
            bytes: [0u8; KEY_LEN],
        };
        rng.fill(&mut key.bytes)?;
        if key.bytes == self.bytes {
            return Err(NextKeyError::SameBytes);
        }
        Ok(key)
    }

    /// 보안 저장소·연결 코드에서 꺼낸 키. 참조로 받아 값 복사본을 스택에 남기지 않는다 — 원본은 부르는 쪽이 지운다.
    pub fn from_bytes(version: u32, bytes: &[u8; KEY_LEN]) -> Self {
        Self {
            version,
            bytes: *bytes,
        }
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    /// 보안 저장소에 넣을 바이트. 로그·설정 DB 에 쓰지 않는다.
    pub fn expose_bytes(&self) -> &[u8; KEY_LEN] {
        &self.bytes
    }

    /// HKDF-SHA256 으로 암호화용·HMAC 용 하위 키를 따로 만든다. 같은 키에서는 늘 같은 하위 키다.
    pub fn derive(&self) -> SubKeys {
        let hk = Hkdf::<Sha256>::new(Some(b"talkloft-sync"), &self.bytes);
        // 하위 키를 지역 변수에 만든 뒤 옮기면 지워지지 않는 사본이 스택에 남는다. 돌려줄 값 안에 바로 쓴다.
        let mut keys = SubKeys {
            version: self.version,
            enc: [0u8; KEY_LEN],
            mac: [0u8; KEY_LEN],
        };
        hk.expand(b"talkloft-sync/v1/envelope-encryption", &mut keys.enc)
            .expect("32 bytes is a valid HKDF-SHA256 length");
        hk.expand(b"talkloft-sync/v1/row-id-hmac", &mut keys.mac)
            .expect("32 bytes is a valid HKDF-SHA256 length");
        keys
    }
}

#[derive(Debug, thiserror::Error)]
pub enum NextKeyError {
    #[error(transparent)]
    Random(#[from] RandomUnavailable),
    /// 난수원이 옛 키와 같은 바이트를 냈다. 판마다 키 바이트를 다시 쓰지 않는다.
    #[error("the random source repeated the old key bytes")]
    SameBytes,
    #[error("key version is at its maximum")]
    Exhausted,
}

/// 한 키 판의 하위 키.
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct SubKeys {
    #[zeroize(skip)]
    pub(crate) version: u32,
    pub(crate) enc: [u8; KEY_LEN],
    pub(crate) mac: [u8; KEY_LEN],
}

impl std::fmt::Debug for SubKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SubKeys")
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}

impl SubKeys {
    pub fn version(&self) -> u32 {
        self.version
    }
}

/// Argon2id 매개변수.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecoveryParams {
    pub memory_kib: u32,
    pub iterations: u32,
    pub parallelism: u32,
}

impl RecoveryParams {
    /// 감쌀 때의 기본값: 64 MiB, 3회, 병렬 1(RFC 9106 의 메모리 제약 권장 64 MiB·3회를 병렬 1로). 저사양
    /// Android 에서 복구에 걸리는 시간은 D-71 「확인할 것」으로 잰다. 연결 흐름에서 한 번만 돈다.
    pub const RECOMMENDED: Self = Self {
        memory_kib: 64 * 1024,
        iterations: 3,
        parallelism: 1,
    };

    /// 열 때 받아들이는 상한. 서버가 준 복구본의 매개변수로 기기를 멈추게 하지 못하게 한다.
    const MAX: Self = Self {
        memory_kib: 1024 * 1024,
        iterations: 64,
        parallelism: 16,
    };
}

#[derive(Debug, thiserror::Error)]
pub enum RecoveryError {
    #[error("recovery passphrase must be at least {MIN_PASSPHRASE_CHARS} characters")]
    PassphraseTooShort,
    /// 암호문구가 틀렸거나 복구본이 다른 계정·키 판의 것이다. 둘을 가려 알리지 않는다.
    #[error("the recovery passphrase does not open this recovery key")]
    WrongPassphrase,
    #[error("unsupported recovery key format: {0}")]
    Unsupported(String),
    #[error(transparent)]
    Random(#[from] RandomUnavailable),
}

/// 동기화 키를 복구 암호문구로 감싼다(기본 매개변수). 암호문구를 바꾸면 이것만 다시 올린다 — 행은 다시
/// 암호화하지 않는다.
pub fn wrap_key(
    key: &SyncKey,
    passphrase: &str,
    account_id: &str,
    rng: &mut impl RandomSource,
) -> Result<WrappedKey, RecoveryError> {
    wrap_key_with(
        key,
        passphrase,
        account_id,
        RecoveryParams::RECOMMENDED,
        rng,
    )
}

/// [`wrap_key`] 를 정한 매개변수로. 시험이 작은 값으로 빨리 돌 때 쓴다.
pub fn wrap_key_with(
    key: &SyncKey,
    passphrase: &str,
    account_id: &str,
    params: RecoveryParams,
    rng: &mut impl RandomSource,
) -> Result<WrappedKey, RecoveryError> {
    let passphrase = normalized(passphrase);
    if passphrase.chars().count() < MIN_PASSPHRASE_CHARS {
        return Err(RecoveryError::PassphraseTooShort);
    }
    let mut salt = [0u8; 16];
    rng.fill(&mut salt)?;
    let mut nonce = [0u8; 24];
    rng.fill(&mut nonce)?;
    let kek = kek(&passphrase, &salt, params)?;
    let cipher = XChaCha20Poly1305::new(kek.as_ref().into());
    let ciphertext = cipher
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: key.expose_bytes(),
                aad: &recovery_aad(account_id, key.version),
            },
        )
        .expect("XChaCha20-Poly1305 encryption of 32 bytes does not fail");
    Ok(WrappedKey {
        format: 1,
        key_version: key.version,
        kdf: "argon2id".to_owned(),
        memory_kib: params.memory_kib,
        iterations: params.iterations,
        parallelism: params.parallelism,
        salt: STANDARD.encode(salt),
        nonce: STANDARD.encode(nonce),
        ciphertext: STANDARD.encode(ciphertext),
    })
}

/// 복구 초대로 받은 감싼 키를 암호문구로 연다.
pub fn unwrap_key(
    wrapped: &WrappedKey,
    passphrase: &str,
    account_id: &str,
) -> Result<SyncKey, RecoveryError> {
    if wrapped.format != 1 || wrapped.kdf != "argon2id" {
        return Err(RecoveryError::Unsupported(format!(
            "format {} kdf {}",
            wrapped.format, wrapped.kdf
        )));
    }
    let params = RecoveryParams {
        memory_kib: wrapped.memory_kib,
        iterations: wrapped.iterations,
        parallelism: wrapped.parallelism,
    };
    let max = RecoveryParams::MAX;
    if params.memory_kib > max.memory_kib
        || params.iterations > max.iterations
        || params.parallelism > max.parallelism
    {
        return Err(RecoveryError::Unsupported(format!("{params:?}")));
    }
    let bad = |_| RecoveryError::Unsupported("malformed base64".to_owned());
    let salt = decode(&wrapped.salt).map_err(bad)?;
    let nonce = decode(&wrapped.nonce).map_err(bad)?;
    let ciphertext = decode(&wrapped.ciphertext).map_err(bad)?;
    if nonce.len() != 24 {
        return Err(RecoveryError::Unsupported("nonce length".to_owned()));
    }
    let kek = kek(&normalized(passphrase), &salt, params)?;
    let cipher = XChaCha20Poly1305::new(kek.as_ref().into());
    let plain = Zeroizing::new(
        cipher
            .decrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: &ciphertext,
                    aad: &recovery_aad(account_id, wrapped.key_version),
                },
            )
            .map_err(|_| RecoveryError::WrongPassphrase)?,
    );
    let bytes: &[u8; KEY_LEN] = plain
        .as_slice()
        .try_into()
        .map_err(|_| RecoveryError::Unsupported("key length".to_owned()))?;
    Ok(SyncKey::from_bytes(wrapped.key_version, bytes))
}

// 같은 암호문구를 macOS·Windows·Android 의 입력기가 다른 정규형(NFC·NFD)으로 넘겨도 같은 키가 나오게 한다.
fn normalized(passphrase: &str) -> Zeroizing<String> {
    Zeroizing::new(passphrase.nfc().collect())
}

fn kek(
    passphrase: &str,
    salt: &[u8],
    params: RecoveryParams,
) -> Result<Zeroizing<[u8; KEY_LEN]>, RecoveryError> {
    let argon_params = Params::new(
        params.memory_kib,
        params.iterations,
        params.parallelism,
        Some(KEY_LEN),
    )
    .map_err(|e| RecoveryError::Unsupported(e.to_string()))?;
    let mut out = Zeroizing::new([0u8; KEY_LEN]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, argon_params)
        .hash_password_into(passphrase.as_bytes(), salt, out.as_mut())
        .map_err(|e| RecoveryError::Unsupported(e.to_string()))?;
    Ok(out)
}

fn recovery_aad(account_id: &str, key_version: u32) -> Vec<u8> {
    aad(&[
        b"talkloft-sync/v1/recovery",
        account_id.as_bytes(),
        &key_version.to_be_bytes(),
    ])
}
