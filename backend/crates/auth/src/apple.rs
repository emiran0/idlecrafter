//! Sign in with Apple (D59): checks Apple's identity token and signs our client secret.
//! Pure: the caller fetches Apple's keys and passes the time.

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use ring::rand::SystemRandom;
use ring::signature::{
    ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, RSA_PKCS1_2048_8192_SHA256,
    RsaPublicKeyComponents,
};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::ct_eq;

pub const ISSUER: &str = "https://appleid.apple.com";
/// Identity tokens older than this are refused, so a leaked one is soon useless. It is also how
/// long a new player has to pick a name.
pub const MAX_AGE_SECS: i64 = 10 * 60;
/// Allowed clock difference with Apple.
const SKEW_SECS: i64 = 60;
/// Our client secret only has to survive one request.
const CLIENT_SECRET_TTL_SECS: i64 = 5 * 60;
/// Apple's tokens are around 1 KB.
const MAX_TOKEN_LEN: usize = 8 * 1024;
/// The app sends 32 random bytes in hex or base64.
const NONCE_LEN: std::ops::RangeInclusive<usize> = 32..=128;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AppleError {
    #[error("malformed token")]
    Malformed,
    #[error("unknown signing key")]
    UnknownKey,
    #[error("bad signature")]
    Signature,
    #[error("wrong issuer or audience")]
    WrongParty,
    #[error("expired or not yet valid")]
    Expired,
    #[error("nonce mismatch")]
    Nonce,
}

/// Apple's public keys (`GET /auth/keys`).
#[derive(Debug, Clone, Default)]
pub struct Keys(Vec<Key>);

#[derive(Debug, Clone)]
struct Key {
    id: String,
    n: Vec<u8>,
    e: Vec<u8>,
}

impl Keys {
    pub fn parse(json: &[u8]) -> Result<Self, AppleError> {
        #[derive(Deserialize)]
        struct Set {
            keys: Vec<Jwk>,
        }
        #[derive(Deserialize)]
        struct Jwk {
            kty: String,
            kid: String,
            #[serde(default)]
            n: String,
            #[serde(default)]
            e: String,
        }
        let set: Set = serde_json::from_slice(json).map_err(|_| AppleError::Malformed)?;
        let keys: Vec<Key> = set
            .keys
            .into_iter()
            .filter(|k| k.kty == "RSA")
            .filter_map(|k| {
                Some(Key {
                    id: k.kid,
                    n: URL_SAFE_NO_PAD.decode(k.n).ok()?,
                    e: URL_SAFE_NO_PAD.decode(k.e).ok()?,
                })
            })
            .collect();
        if keys.is_empty() {
            return Err(AppleError::Malformed);
        }
        Ok(Self(keys))
    }

    pub fn contains(&self, id: &str) -> bool {
        self.0.iter().any(|k| k.id == id)
    }
}

/// Who signed in.
#[derive(Clone, PartialEq, Eq)]
pub struct Identity {
    /// Apple's stable id of this person for our team.
    pub subject: String,
    /// Only when Apple says it is verified. May be a private relay address.
    pub verified_email: Option<String>,
    pub nonce_hash: [u8; 32],
    pub expires_at: i64,
}

/// Never print the address or the subject (SECURITY §1).
impl std::fmt::Debug for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Identity(..)")
    }
}

#[derive(Deserialize)]
struct Header {
    alg: String,
    kid: String,
}

#[derive(Deserialize)]
struct Claims {
    iss: String,
    aud: String,
    sub: String,
    exp: i64,
    iat: i64,
    nonce: Option<String>,
    email: Option<String>,
    /// A boolean or the string "true", depending on Apple's mood.
    #[serde(default)]
    email_verified: serde_json::Value,
}

fn part<T: DeserializeOwned>(s: &str) -> Result<T, AppleError> {
    let bytes = URL_SAFE_NO_PAD
        .decode(s)
        .map_err(|_| AppleError::Malformed)?;
    serde_json::from_slice(&bytes).map_err(|_| AppleError::Malformed)
}

/// Splits a token into signed text, header, claims and signature.
fn split(token: &str) -> Result<(&str, &str, &str, &str), AppleError> {
    if token.len() > MAX_TOKEN_LEN {
        return Err(AppleError::Malformed);
    }
    let (signed, signature) = token.rsplit_once('.').ok_or(AppleError::Malformed)?;
    let (header, claims) = signed.split_once('.').ok_or(AppleError::Malformed)?;
    Ok((signed, header, claims, signature))
}

/// The id of the key a token says it was signed with (not trusted, only used to pick a key).
pub fn key_id(token: &str) -> Result<String, AppleError> {
    let (_, header, _, _) = split(token)?;
    part::<Header>(header).map(|h| h.kid)
}

/// Checks signature, issuer, audience, times and nonce. The caller still has to make sure the
/// nonce is used only once.
pub fn verify(
    token: &str,
    keys: &Keys,
    audience: &str,
    nonce: &str,
    now: i64,
) -> Result<Identity, AppleError> {
    let (signed, header, claims, signature) = split(token)?;
    let header: Header = part(header)?;
    // The algorithm is ours to choose, never the token's.
    if header.alg != "RS256" {
        return Err(AppleError::Malformed);
    }
    let key = keys
        .0
        .iter()
        .find(|k| k.id == header.kid)
        .ok_or(AppleError::UnknownKey)?;
    let signature = URL_SAFE_NO_PAD
        .decode(signature)
        .map_err(|_| AppleError::Malformed)?;
    RsaPublicKeyComponents {
        n: &key.n,
        e: &key.e,
    }
    .verify(&RSA_PKCS1_2048_8192_SHA256, signed.as_bytes(), &signature)
    .map_err(|_| AppleError::Signature)?;

    let c: Claims = part(claims)?;
    if c.iss != ISSUER || c.aud != audience || c.sub.is_empty() {
        return Err(AppleError::WrongParty);
    }
    if c.exp <= now || c.iat > now + SKEW_SECS || c.iat < now - MAX_AGE_SECS {
        return Err(AppleError::Expired);
    }
    let nonce_hash: [u8; 32] = Sha256::digest(nonce.as_bytes()).into();
    let claimed = c.nonce.unwrap_or_default();
    if !NONCE_LEN.contains(&nonce.len()) || !ct_eq(claimed.as_bytes(), hex(&nonce_hash).as_bytes())
    {
        return Err(AppleError::Nonce);
    }
    let verified = c.email_verified == json!(true) || c.email_verified == json!("true");
    Ok(Identity {
        subject: c.sub,
        verified_email: c.email.filter(|_| verified),
        nonce_hash,
        expires_at: c.exp,
    })
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// Our Sign in with Apple key: signs the short-lived secret Apple wants from servers.
pub struct ClientKey {
    pair: EcdsaKeyPair,
    rng: SystemRandom,
    client_id: String,
    team_id: String,
    key_id: String,
}

impl std::fmt::Debug for ClientKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ClientKey(..)")
    }
}

impl ClientKey {
    /// `private_key`: the `.p8` file's text, or only its base64 body on one line. Line breaks
    /// may be written as `\n`, as env files do.
    pub fn new(
        private_key: &str,
        client_id: &str,
        team_id: &str,
        key_id: &str,
    ) -> Result<Self, AppleError> {
        let body: String = private_key
            .replace("\\n", "\n")
            .lines()
            .map(str::trim)
            .filter(|l| !l.starts_with("-----"))
            .collect();
        let der = STANDARD.decode(body).map_err(|_| AppleError::Malformed)?;
        let rng = SystemRandom::new();
        let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &der, &rng)
            .map_err(|_| AppleError::Malformed)?;
        Ok(Self {
            pair,
            rng,
            client_id: client_id.to_owned(),
            team_id: team_id.to_owned(),
            key_id: key_id.to_owned(),
        })
    }

    pub fn client_id(&self) -> &str {
        &self.client_id
    }

    /// The signed `client_secret` for one request.
    pub fn client_secret(&self, now: i64) -> Result<String, AppleError> {
        let header = json!({ "alg": "ES256", "kid": self.key_id });
        let claims = json!({
            "iss": self.team_id, "iat": now, "exp": now + CLIENT_SECRET_TTL_SECS,
            "aud": ISSUER, "sub": self.client_id,
        });
        let signed = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(header.to_string()),
            URL_SAFE_NO_PAD.encode(claims.to_string())
        );
        let signature = self
            .pair
            .sign(&self.rng, signed.as_bytes())
            .map_err(|_| AppleError::Signature)?;
        Ok(format!("{signed}.{}", URL_SAFE_NO_PAD.encode(signature)))
    }
}

#[cfg(test)]
mod tests {
    use ring::signature::{
        ECDSA_P256_SHA256_FIXED, KeyPair as _, RSA_PKCS1_SHA256, RsaKeyPair, UnparsedPublicKey,
    };
    use serde_json::Value;

    use super::*;

    const APP: &str = "com.example.app";
    const NONCE: &str = "0123456789abcdef0123456789abcdef";
    const NOW: i64 = 1_800_000_000;

    fn rsa() -> RsaKeyPair {
        RsaKeyPair::from_pkcs8(include_bytes!("../testdata/apple_test_rsa.der")).unwrap()
    }

    fn keys() -> Keys {
        let public = RsaPublicKeyComponents::<Vec<u8>>::from(rsa().public());
        let set = json!({ "keys": [
            { "kty": "EC", "kid": "ignored" },
            { "kty": "RSA", "kid": "k1", "alg": "RS256", "use": "sig",
              "n": URL_SAFE_NO_PAD.encode(public.n), "e": URL_SAFE_NO_PAD.encode(public.e) },
        ]});
        Keys::parse(set.to_string().as_bytes()).unwrap()
    }

    fn sign(header: &Value, claims: &Value) -> String {
        let signed = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(header.to_string()),
            URL_SAFE_NO_PAD.encode(claims.to_string())
        );
        let key = rsa();
        let mut sig = vec![0; key.public().modulus_len()];
        key.sign(
            &RSA_PKCS1_SHA256,
            &SystemRandom::new(),
            signed.as_bytes(),
            &mut sig,
        )
        .unwrap();
        format!("{signed}.{}", URL_SAFE_NO_PAD.encode(sig))
    }

    fn header() -> Value {
        json!({ "alg": "RS256", "kid": "k1" })
    }

    fn claims() -> Value {
        json!({
            "iss": ISSUER, "aud": APP, "sub": "001.abc", "iat": NOW - 5, "exp": NOW + 86_400,
            "nonce": hex(&Sha256::digest(NONCE)), "email": "a@example.com", "email_verified": true,
        })
    }

    fn with(key: &str, value: Value) -> String {
        let mut c = claims();
        c[key] = value;
        sign(&header(), &c)
    }

    fn check(token: &str) -> Result<Identity, AppleError> {
        verify(token, &keys(), APP, NONCE, NOW)
    }

    #[test]
    fn accepts_apples_token() {
        let token = sign(&header(), &claims());
        assert_eq!(key_id(&token).unwrap(), "k1");
        let id = check(&token).unwrap();
        assert_eq!(id.subject, "001.abc");
        assert_eq!(id.verified_email.as_deref(), Some("a@example.com"));
        assert_eq!(format!("{id:?}"), "Identity(..)");
    }

    #[test]
    fn an_email_counts_only_when_verified() {
        let email = |v: Value| check(&with("email_verified", v)).unwrap().verified_email;
        assert!(email(json!("true")).is_some());
        for no in [json!(false), json!("false"), json!(null), json!(1)] {
            assert_eq!(email(no), None);
        }
    }

    #[test]
    fn refuses_other_parties_and_times() {
        let cases = [
            ("iss", json!("https://evil.example"), AppleError::WrongParty),
            ("aud", json!("com.example.other"), AppleError::WrongParty),
            ("sub", json!(""), AppleError::WrongParty),
            ("exp", json!(NOW), AppleError::Expired),
            ("iat", json!(NOW - MAX_AGE_SECS - 1), AppleError::Expired),
            ("iat", json!(NOW + SKEW_SECS + 1), AppleError::Expired),
            ("nonce", json!(NONCE), AppleError::Nonce),
            ("nonce", json!(null), AppleError::Nonce),
            ("aud", json!([APP]), AppleError::Malformed),
        ];
        for (key, value, want) in cases {
            assert_eq!(check(&with(key, value)), Err(want), "{key}");
        }
        let token = with("nonce", json!(hex(&Sha256::digest("short"))));
        assert_eq!(
            verify(&token, &keys(), APP, "short", NOW),
            Err(AppleError::Nonce)
        );
    }

    #[test]
    fn refuses_forged_tokens() {
        let good = sign(&header(), &claims());
        let (signed, sig) = good.rsplit_once('.').unwrap();
        let (head, _) = signed.split_once('.').unwrap();
        let other = URL_SAFE_NO_PAD.encode({
            let mut c = claims();
            c["sub"] = json!("001.victim");
            c.to_string()
        });
        assert_eq!(
            check(&format!("{head}.{other}.{sig}")),
            Err(AppleError::Signature)
        );
        assert_eq!(check(&format!("{signed}.")), Err(AppleError::Signature));
        for alg in ["none", "HS256", "ES256"] {
            let t = sign(&json!({ "alg": alg, "kid": "k1" }), &claims());
            assert_eq!(check(&t), Err(AppleError::Malformed), "{alg}");
        }
        let t = sign(&json!({ "alg": "RS256", "kid": "k2" }), &claims());
        assert_eq!(check(&t), Err(AppleError::UnknownKey));
        for junk in ["", "a", "a.b", "a.b.c", &"x".repeat(MAX_TOKEN_LEN + 1)] {
            assert_eq!(check(junk), Err(AppleError::Malformed));
        }
    }

    #[test]
    fn keys_must_hold_an_rsa_key() {
        for bad in [
            "",
            "{}",
            r#"{"keys":[]}"#,
            r#"{"keys":[{"kty":"EC","kid":"x"}]}"#,
        ] {
            assert!(Keys::parse(bad.as_bytes()).is_err(), "{bad}");
        }
    }

    #[test]
    fn client_secret_is_signed_with_our_key() {
        let rng = SystemRandom::new();
        let der = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let body = STANDARD.encode(&der);
        let (a, b) = body.split_at(64);
        let begin = ["-----BEGIN", "PRIVATE KEY-----"].join(" ");
        let end = ["-----END", "PRIVATE KEY-----"].join(" ");
        for text in [
            body.clone(),
            format!("{begin}\n{a}\n{b}\n{end}\n"),
            format!("{begin}\\n{a}\\n{b}\\n{end}"),
        ] {
            let key = ClientKey::new(&text, APP, "TEAM", "KID").unwrap();
            assert_eq!(format!("{key:?}"), "ClientKey(..)");
            let secret = key.client_secret(NOW).unwrap();
            let (signed, sig) = secret.rsplit_once('.').unwrap();
            UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, key.pair.public_key().as_ref())
                .verify(signed.as_bytes(), &URL_SAFE_NO_PAD.decode(sig).unwrap())
                .unwrap();
            let (head, claims) = signed.split_once('.').unwrap();
            let head: Value = part(head).unwrap();
            assert_eq!(head, json!({ "alg": "ES256", "kid": "KID" }));
            let claims: Value = part(claims).unwrap();
            assert_eq!(claims["iss"], "TEAM");
            assert_eq!(claims["sub"], APP);
            assert_eq!(claims["aud"], ISSUER);
            assert_eq!(claims["exp"], NOW + CLIENT_SECRET_TTL_SECS);
        }
        assert!(ClientKey::new("not a key", APP, "TEAM", "KID").is_err());
    }
}
