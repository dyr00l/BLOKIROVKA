//! Криптография Shadowsocks для своего VPN-ядра.
//!
//! Здесь только то, что нужно legacy-AEAD-методам: MD5 для
//! `EVP_BytesToKey`, HKDF-SHA1 и AEAD из `aws-lc-rs`. Новые методы
//! (`2022-blake3-*`) намеренно не поддерживаются — для них нужен BLAKE3,
//! а серверы с ними и так уходят на sing-box.

use aws_lc_rs::aead::{
    Aad, AES_128_GCM, AES_256_GCM, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey,
};
use aws_lc_rs::hkdf::{self, KeyType, Salt};

/// Максимальный размер полезной части одного AEAD-блока Shadowsocks.
pub const MAX_CHUNK: usize = 0x3FFF;

pub const TAG_LEN: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Aes128Gcm,
    Aes256Gcm,
    Chacha20IetfPoly1305,
}

impl Method {
    pub fn parse(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "aes-128-gcm" => Some(Self::Aes128Gcm),
            "aes-256-gcm" => Some(Self::Aes256Gcm),
            "chacha20-ietf-poly1305" => Some(Self::Chacha20IetfPoly1305),
            _ => None,
        }
    }

    pub fn key_len(self) -> usize {
        match self {
            Self::Aes128Gcm => 16,
            Self::Aes256Gcm | Self::Chacha20IetfPoly1305 => 32,
        }
    }

    fn aead(self) -> &'static aws_lc_rs::aead::Algorithm {
        match self {
            Self::Aes128Gcm => &AES_128_GCM,
            Self::Aes256Gcm => &AES_256_GCM,
            Self::Chacha20IetfPoly1305 => &CHACHA20_POLY1305,
        }
    }
}

/// MD5 (RFC 1321). Нужен только для совместимости с legacy Shadowsocks.
pub fn md5(input: &[u8]) -> [u8; 16] {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76a_a478, 0xe8c7_b756, 0x2420_70db, 0xc1bd_ceee, 0xf57c_0faf, 0x4787_c62a, 0xa830_4613,
        0xfd46_9501, 0x6980_98d8, 0x8b44_f7af, 0xffff_5bb1, 0x895c_d7be, 0x6b90_1122, 0xfd98_7193,
        0xa679_438e, 0x49b4_0821, 0xf61e_2562, 0xc040_b340, 0x265e_5a51, 0xe9b6_c7aa, 0xd62f_105d,
        0x0244_1453, 0xd8a1_e681, 0xe7d3_fbc8, 0x21e1_cde6, 0xc337_07d6, 0xf4d5_0d87, 0x455a_14ed,
        0xa9e3_e905, 0xfcef_a3f8, 0x676f_02d9, 0x8d2a_4c8a, 0xfffa_3942, 0x8771_f681, 0x6d9d_6122,
        0xfde5_380c, 0xa4be_ea44, 0x4bde_cfa9, 0xf6bb_4b60, 0xbebf_bc70, 0x289b_7ec6, 0xeaa1_27fa,
        0xd4ef_3085, 0x0488_1d05, 0xd9d4_d039, 0xe6db_99e5, 0x1fa2_7cf8, 0xc4ac_5665, 0xf429_2244,
        0x432a_ff97, 0xab94_23a7, 0xfc93_a039, 0x655b_59c3, 0x8f0c_cc92, 0xffef_f47d, 0x8584_5dd1,
        0x6fa8_7e4f, 0xfe2c_e6e0, 0xa301_4314, 0x4e08_11a1, 0xf753_7e82, 0xbd3a_f235, 0x2ad7_d2bb,
        0xeb86_d391,
    ];

    let mut msg = input.to_vec();
    let bit_len = (input.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());

    let mut a0: u32 = 0x6745_2301;
    let mut b0: u32 = 0xefcd_ab89;
    let mut c0: u32 = 0x98ba_dcfe;
    let mut d0: u32 = 0x1032_5476;

    for chunk in msg.chunks_exact(64) {
        let mut m = [0u32; 16];
        for (i, word) in m.iter_mut().enumerate() {
            *word = u32::from_le_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let tmp = d;
            d = c;
            c = b;
            b = b.wrapping_add(
                a.wrapping_add(f)
                    .wrapping_add(K[i])
                    .wrapping_add(m[g])
                    .rotate_left(S[i]),
            );
            a = tmp;
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }

    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&a0.to_le_bytes());
    out[4..8].copy_from_slice(&b0.to_le_bytes());
    out[8..12].copy_from_slice(&c0.to_le_bytes());
    out[12..16].copy_from_slice(&d0.to_le_bytes());
    out
}

/// `EVP_BytesToKey` с MD5 — так Shadowsocks получает мастер-ключ из пароля.
pub fn evp_bytes_to_key(password: &[u8], key_len: usize) -> Vec<u8> {
    let mut key = Vec::with_capacity(key_len);
    let mut prev: Vec<u8> = Vec::new();
    while key.len() < key_len {
        let mut input = prev;
        input.extend_from_slice(password);
        prev = md5(&input).to_vec();
        key.extend_from_slice(&prev);
    }
    key.truncate(key_len);
    key
}

struct KeyLen(usize);

impl KeyType for KeyLen {
    fn len(&self) -> usize {
        self.0
    }
}

fn hkdf_sha1(master: &[u8], salt: &[u8], info: &[u8], len: usize) -> anyhow::Result<Vec<u8>> {
    let salt = Salt::new(hkdf::HKDF_SHA1_FOR_LEGACY_USE_ONLY, salt);
    let prk = salt.extract(master);
    let info_parts: [&[u8]; 1] = [info];
    let okm = prk
        .expand(&info_parts, KeyLen(len))
        .map_err(|_| anyhow::anyhow!("HKDF: не удалось растянуть ключ"))?;
    let mut out = vec![0u8; len];
    okm.fill(&mut out)
        .map_err(|_| anyhow::anyhow!("HKDF: не удалось заполнить ключ"))?;
    Ok(out)
}

/// Одно направление AEAD-сессии: свой счётчик nonce, свой подключ.
pub struct Cipher {
    key: LessSafeKey,
    nonce: u64,
}

impl Cipher {
    pub fn new(method: Method, master: &[u8], salt: &[u8]) -> anyhow::Result<Self> {
        let subkey = hkdf_sha1(master, salt, b"ss-subkey", method.key_len())?;
        let unbound = UnboundKey::new(method.aead(), &subkey)
            .map_err(|_| anyhow::anyhow!("Shadowsocks: неверный ключ"))?;
        Ok(Self {
            key: LessSafeKey::new(unbound),
            nonce: 0,
        })
    }

    fn next_nonce(&mut self) -> Nonce {
        let mut bytes = [0u8; 12];
        bytes[..8].copy_from_slice(&self.nonce.to_le_bytes());
        self.nonce = self.nonce.wrapping_add(1);
        Nonce::assume_unique_for_key(bytes)
    }

    pub fn seal(&mut self, plain: &[u8]) -> anyhow::Result<Vec<u8>> {
        let mut buf = plain.to_vec();
        let nonce = self.next_nonce();
        self.key
            .seal_in_place_append_tag(nonce, Aad::empty(), &mut buf)
            .map_err(|_| anyhow::anyhow!("Shadowsocks: ошибка шифрования"))?;
        Ok(buf)
    }

    /// `data` — шифротекст вместе с тегом; возвращает открытый текст.
    pub fn open(&mut self, data: &mut [u8]) -> anyhow::Result<Vec<u8>> {
        if data.len() < TAG_LEN {
            anyhow::bail!("Shadowsocks: короткий блок");
        }
        let nonce = self.next_nonce();
        let plain = self
            .key
            .open_in_place(nonce, Aad::empty(), data)
            .map_err(|_| anyhow::anyhow!("Shadowsocks: блок не прошёл проверку"))?;
        Ok(plain.to_vec())
    }
}

/// Размер блока с тегом для чтения.
pub fn frame_len(payload_len: usize) -> usize {
    payload_len + TAG_LEN
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn md5_known_vectors() {
        assert_eq!(hex(&md5(b"")), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(hex(&md5(b"abc")), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            hex(&md5(b"The quick brown fox jumps over the lazy dog")),
            "9e107d9d372bb6826bd81d3542a419d6"
        );
    }

    #[test]
    fn evp_key_is_deterministic() {
        let a = evp_bytes_to_key(b"secret", 32);
        let b = evp_bytes_to_key(b"secret", 32);
        assert_eq!(a, b);
        assert_eq!(a.len(), 32);
        assert_ne!(a, evp_bytes_to_key(b"other", 32));
    }

    #[test]
    fn aead_roundtrip() {
        let master = evp_bytes_to_key(b"password", 32);
        let salt = [7u8; 32];
        let mut enc = Cipher::new(Method::Aes256Gcm, &master, &salt).unwrap();
        let mut dec = Cipher::new(Method::Aes256Gcm, &master, &salt).unwrap();
        let sealed = enc.seal(b"hello").unwrap();
        let mut buf = sealed.clone();
        assert_eq!(dec.open(&mut buf).unwrap(), b"hello");
    }
}
