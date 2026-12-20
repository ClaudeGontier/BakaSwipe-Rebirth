//! Aléatoire sans dépendance. Android et Linux ont tous deux `/dev/urandom` (noyau Linux).

use std::io::Read;

/// Octets cryptographiquement sûrs (PKCE, state OAuth).
pub fn secure_bytes(n: usize) -> std::io::Result<Vec<u8>> {
    let mut buf = vec![0u8; n];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut buf)?;
    Ok(buf)
}

/// Chaîne aléatoire sûre sur l'alphabet « unreserved » de la RFC 7636 (rejet => pas de biais).
pub fn secure_string(len: usize) -> std::io::Result<String> {
    const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~";
    let mut out = String::with_capacity(len);
    while out.len() < len {
        for b in secure_bytes(len * 2)? {
            // 66 caractères : on garde les octets < 198 (= 3 × 66)
            if b < 198 && out.len() < len {
                out.push(CHARS[(b % 66) as usize] as char);
            }
        }
    }
    Ok(out)
}

/// PRNG xorshift64* : pour le tirage du deck uniquement (pas de crypto).
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn seeded(seed: u64) -> Rng {
        Rng(seed.max(1))
    }

    pub fn from_entropy() -> Rng {
        let seed = secure_bytes(8)
            .ok()
            .and_then(|b| b.try_into().ok())
            .map(u64::from_le_bytes)
            .unwrap_or_else(|| {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos() as u64)
                    .unwrap_or(0x9E37_79B9_7F4A_7C15)
            });
        Rng::seeded(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Entier dans `[lo, hi)`. `hi <= lo` => `lo`.
    pub fn range(&mut self, lo: i64, hi: i64) -> i64 {
        if hi <= lo {
            return lo;
        }
        lo + (self.next_u64() % (hi - lo) as u64) as i64
    }

    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        if items.is_empty() { None } else { items.get(self.range(0, items.len() as i64) as usize) }
    }

    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.range(0, i as i64 + 1) as usize;
            items.swap(i, j);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chaine_sure() {
        let s = secure_string(96).unwrap();
        assert_eq!(s.len(), 96);
        assert!(s.bytes().all(|c| c.is_ascii_alphanumeric() || b"-._~".contains(&c)));
        assert_ne!(s, secure_string(96).unwrap());
    }

    #[test]
    fn bornes_et_melange() {
        let mut r = Rng::seeded(42);
        for _ in 0..1000 {
            let v = r.range(3, 7);
            assert!((3..7).contains(&v));
        }
        assert_eq!(r.range(5, 5), 5);
        let mut v: Vec<i32> = (0..50).collect();
        r.shuffle(&mut v);
        let mut sorted = v.clone();
        sorted.sort();
        assert_eq!(sorted, (0..50).collect::<Vec<_>>());
        assert_ne!(v, sorted);
    }
}
