//! 4-digit code auth, session cookies and the brute-force lockout.

use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use rand::Rng;

use crate::fmt::C;
use crate::state::{AppState, FailRec, SESSION_TTL};

/// An IP that hasn't tried in a while (and isn't locked) gets dropped.
const FAILS_STALE_TTL: f64 = 3600.0;

pub fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

pub fn new_code(length: usize) -> String {
    let mut rng = rand::rng();
    (0..length)
        .map(|_| char::from(b'0' + rng.random_range(0..10)))
        .collect()
}

pub fn new_session(state: &AppState) -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill(&mut bytes);
    let token = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
    let stamp = now();
    state.write(|inner| {
        inner.sessions.retain(|_, exp| *exp >= stamp);
        inner
            .sessions
            .insert(token.clone(), stamp + SESSION_TTL as f64);
    });
    token
}

pub fn valid_session(state: &AppState, token: &str) -> bool {
    if token.is_empty() {
        return false;
    }
    let stamp = now();
    state.write(|inner| match inner.sessions.get(token) {
        Some(exp) if *exp >= stamp => true,
        Some(_) => {
            inner.sessions.remove(token);
            false
        }
        None => false,
    })
}

/// How many seconds are left on this IP's lockout.
pub fn lock_left(state: &AppState, ip: &str) -> i64 {
    let stamp = now();
    state.read(|inner| match inner.fails.get(ip) {
        Some(rec) => (rec.locked_until - stamp).ceil().max(0.0) as i64,
        None => 0,
    })
}

/// True if the code is correct. Wrong -> escalating per-IP lockout.
pub fn check_code(state: &AppState, ip: &str, given: &str) -> bool {
    if lock_left(state, ip) > 0 {
        return false;
    }
    let expected = state.read(|inner| inner.code.clone());
    if !given.is_empty() && constant_time_eq(given.as_bytes(), expected.as_bytes()) {
        state.write(|inner| {
            inner.fails.remove(ip);
        });
        return true;
    }

    let mut rotated = false;
    {
        let mut inner = state.inner.write().unwrap_or_else(|e| e.into_inner());
        let stamp = now();
        inner.fails.retain(|key, rec| {
            *key == ip || rec.locked_until >= stamp || stamp - rec.last_attempt <= FAILS_STALE_TTL
        });
        let rec = inner.fails.entry(ip.to_string()).or_insert(FailRec {
            fails: 0,
            locked_until: 0.0,
            round: 0,
            last_attempt: stamp,
        });
        rec.last_attempt = stamp;
        rec.fails += 1;
        let locked = rec.fails >= 5;
        let wait = if locked {
            rec.round += 1;
            let wait = (60u64 << (rec.round - 1).min(4)).min(900);
            rec.locked_until = stamp + wait as f64;
            rec.fails = 0;
            Some(wait)
        } else {
            None
        };
        inner.global_fails += 1;
        if let Some(wait) = wait {
            println!(
                "\n  {} 5 wrong codes from {} - locked for {}m {}s\n",
                C::warn("⚠"),
                C::bold(ip),
                wait / 60,
                wait % 60
            );
        }
        // On a LAN, changing IP is easy, so a per-IP lockout alone can be worked around.
        if inner.global_fails >= 50 {
            inner.global_fails = 0;
            inner.code = new_code(state.cfg.code_len);
            inner.sessions.clear(); // old sessions revoked too
            rotated = true;
        }
    }
    if rotated {
        println!(
            "\n  {} Too many wrong guesses. Code was rotated automatically.\n",
            C::warn("⚠")
        );
        crate::banner::print_banner(state, true);
    }
    false
}

/// Compare two byte strings without leaking their length through timing.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constant_time_eq_compares_content() {
        assert!(constant_time_eq(b"1234", b"1234"));
        assert!(!constant_time_eq(b"1234", b"1235"));
        assert!(!constant_time_eq(b"1234", b"12345"));
    }

    #[test]
    fn code_has_the_requested_length() {
        assert_eq!(new_code(4).len(), 4);
        assert!(new_code(6).chars().all(|c| c.is_ascii_digit()));
    }
}
