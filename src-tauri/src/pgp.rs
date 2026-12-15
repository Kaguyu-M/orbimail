//! OpenPGP: key ring, PGP/MIME encryption and signature. Secret keys are always stored
//! protected by a passphrase, itself kept in the system keyring.

use ::pgp::composed::{
    ArmorOptions, CleartextSignedMessage, Deserializable, KeyType, Message, MessageBuilder, SecretKeyParamsBuilder, SignedPublicKey, SignedSecretKey,
    StandaloneSignature, SubkeyParamsBuilder,
};
use ::pgp::crypto::ecc_curve::ECCCurve;
use ::pgp::crypto::hash::HashAlgorithm;
use ::pgp::crypto::sym::SymmetricKeyAlgorithm;
use ::pgp::packet::{SignatureConfig, SignatureType, Subpacket, SubpacketData};
use ::pgp::types::{KeyDetails, Password, PublicKeyTrait};
use lettre::message::header::ContentType;
use lettre::message::{MultiPart, SinglePart};
use rand::rngs::OsRng;
use rusqlite::params;
use serde::Serialize;

use crate::db::{Db, now};
use crate::error::{AppError, AppResult};
use crate::secrets;

#[derive(Debug, Clone, Serialize)]
pub struct KeyInfo {
    pub fpr: String,
    pub email: String,
    pub uid: String,
    pub secret: bool,
    pub created: i64,
}

fn crypto(e: impl std::fmt::Display) -> AppError {
    AppError::Crypto(e.to_string())
}

fn email_of(uid: &str) -> String {
    uid.rsplit_once('<').map(|(_, r)| r.trim_end_matches('>')).unwrap_or(uid).trim().to_lowercase()
}

pub fn list(db: &Db) -> AppResult<Vec<KeyInfo>> {
    let c = db.c();
    let mut st = c.prepare("SELECT fpr,email,uid,secret,created FROM pgp_keys ORDER BY secret DESC,email")?;
    let v = st
        .query_map([], |r| Ok(KeyInfo { fpr: r.get(0)?, email: r.get(1)?, uid: r.get(2)?, secret: r.get(3)?, created: r.get(4)? }))?
        .collect::<Result<_, _>>()?;
    Ok(v)
}

fn store(db: &Db, fpr: &str, uid: &str, secret: bool, armor: &str, created: i64) -> AppResult<()> {
    db.c().execute(
        "INSERT INTO pgp_keys(fpr,email,uid,secret,armor,created) VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT(fpr) DO UPDATE SET armor=CASE WHEN secret>?4 THEN armor ELSE ?5 END,secret=MAX(secret,?4)",
        params![fpr, email_of(uid), uid, secret, armor, created],
    )?;
    Ok(())
}

fn armors(db: &Db, email: Option<&str>, secret: bool) -> AppResult<Vec<(String, String)>> {
    let c = db.c();
    let mut st = c.prepare("SELECT fpr,armor FROM pgp_keys WHERE (?1 IS NULL OR email=?1) AND secret>=?2 ORDER BY created DESC")?;
    let v = st.query_map(params![email.map(str::to_lowercase), secret], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
    Ok(v)
}

fn public_of(armor: &str) -> AppResult<SignedPublicKey> {
    if armor.contains("PRIVATE KEY BLOCK") {
        Ok(SignedSecretKey::from_string(armor)?.0.signed_public_key())
    } else {
        Ok(SignedPublicKey::from_string(armor)?.0)
    }
}

fn public_keys(db: &Db, email: Option<&str>) -> AppResult<Vec<SignedPublicKey>> {
    Ok(armors(db, email, false)?.iter().filter_map(|(_, a)| public_of(a).ok()).collect())
}

pub fn has_key(db: &Db, email: &str) -> bool {
    armors(db, Some(email), false).is_ok_and(|v| !v.is_empty())
}

pub fn generate(db: &Db, name: &str, email: &str) -> AppResult<()> {
    let pass = uuid::Uuid::new_v4().to_string() + &uuid::Uuid::new_v4().to_string();
    let uid = if name.is_empty() { format!("<{email}>") } else { format!("{name} <{email}>") };
    let sub = SubkeyParamsBuilder::default()
        .key_type(KeyType::ECDH(ECCCurve::Curve25519))
        .can_encrypt(true)
        .passphrase(Some(pass.clone()))
        .build()
        .map_err(crypto)?;
    let key = SecretKeyParamsBuilder::default()
        .key_type(KeyType::Ed25519Legacy)
        .can_certify(true)
        .can_sign(true)
        .primary_user_id(uid.clone())
        .preferred_symmetric_algorithms([SymmetricKeyAlgorithm::AES256, SymmetricKeyAlgorithm::AES128].into_iter().collect())
        .preferred_hash_algorithms([HashAlgorithm::Sha256, HashAlgorithm::Sha512].into_iter().collect())
        .passphrase(Some(pass.clone()))
        .subkey(sub)
        .build()
        .map_err(crypto)?
        .generate(OsRng)?
        .sign(OsRng, &Password::from(pass.as_str()))?;
    let fpr = key.fingerprint().to_string();
    secrets::set_password(&format!("pgp-{fpr}"), &pass)?;
    store(db, &fpr, &uid, true, &key.to_armored_string(ArmorOptions::default())?, now())
}

/// Imports one or more armored keys; `pass` opens the secret ones. Gives the number added.
pub fn import(db: &Db, text: &str, pass: &str) -> AppResult<usize> {
    let re = regex::Regex::new(r"(?s)-----BEGIN PGP (PUBLIC|PRIVATE) KEY BLOCK-----.*?-----END PGP (PUBLIC|PRIVATE) KEY BLOCK-----").expect("constant");
    let mut n = 0;
    for m in re.find_iter(text) {
        if m.as_str().contains("BEGIN PGP PRIVATE") {
            let k = SignedSecretKey::from_string(m.as_str())?.0;
            k.verify()?;
            // the passphrase is tried before it is kept
            sign_detached(&k, pass, b"test").map_err(|_| AppError::Crypto(tr!("phrase de passe de la clé refusée", "passphrase of the key refused")))?;
            let uid = k.details.users.first().map(|u| String::from_utf8_lossy(u.id.id()).into_owned()).unwrap_or_default();
            let fpr = k.fingerprint().to_string();
            secrets::set_password(&format!("pgp-{fpr}"), pass)?;
            store(db, &fpr, &uid, true, m.as_str(), k.primary_key.public_key().created_at().timestamp())?;
        } else {
            let k = SignedPublicKey::from_string(m.as_str())?.0;
            k.verify()?;
            let uid = k.details.users.first().map(|u| String::from_utf8_lossy(u.id.id()).into_owned()).unwrap_or_default();
            store(db, &k.fingerprint().to_string(), &uid, false, m.as_str(), k.primary_key.created_at().timestamp())?;
        }
        n += 1;
    }
    if n == 0 {
        return Err(AppError::Crypto(tr!("aucune clé OpenPGP trouvée", "no OpenPGP key found")));
    }
    Ok(n)
}

pub fn export_public(db: &Db, fpr: &str) -> AppResult<String> {
    let a = armors(db, None, false)?.into_iter().find(|(f, _)| f == fpr).ok_or_else(|| AppError::NotFound(tr!("clé", "key")))?;
    Ok(public_of(&a.1)?.to_armored_string(ArmorOptions::default())?)
}

pub fn delete(db: &Db, fpr: &str) -> AppResult<()> {
    db.c().execute("DELETE FROM pgp_keys WHERE fpr=?", [fpr])?;
    secrets::delete_password(&format!("pgp-{fpr}"))
}

fn my_key(db: &Db, email: &str) -> AppResult<(SignedSecretKey, String)> {
    let (fpr, a) = armors(db, Some(email), true)?
        .into_iter()
        .next()
        .ok_or_else(|| AppError::Crypto(tr!("aucune clé secrète pour {email} (Paramètres → Chiffrement)", "no secret key for {email} (Settings → Encryption)")))?;
    let pass = secrets::get_password(&format!("pgp-{fpr}"))?.unwrap_or_default();
    Ok((SignedSecretKey::from_string(&a)?.0, pass))
}

fn sign_detached(k: &SignedSecretKey, pass: &str, data: &[u8]) -> AppResult<String> {
    let mut c = SignatureConfig::from_key(OsRng, &k.primary_key, SignatureType::Binary)?;
    c.hashed_subpackets = vec![
        Subpacket::regular(SubpacketData::IssuerFingerprint(k.fingerprint()))?,
        Subpacket::regular(SubpacketData::SignatureCreationTime(std::time::SystemTime::now().into()))?,
    ];
    c.unhashed_subpackets = vec![Subpacket::regular(SubpacketData::Issuer(k.key_id()))?];
    let s = c.sign(&k.primary_key, &Password::from(pass), data)?;
    Ok(StandaloneSignature::new(s).to_armored_string(ArmorOptions::default())?)
}

/// Line ends as the standard wants them for a signed part.
fn crlf(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(b.len() + 64);
    for (i, &c) in b.iter().enumerate() {
        if c == b'\n' && (i == 0 || b[i - 1] != b'\r') {
            out.push(b'\r');
        }
        out.push(c);
    }
    out
}

fn part(mime: &str, body: String) -> SinglePart {
    SinglePart::builder().header(ContentType::parse(mime).expect("constant")).body(body)
}

/// Encrypts (for the recipients and the sender) and / or signs a MIME part.
pub fn wrap(db: &Db, me: &str, to: &[String], encrypt: bool, sign: bool, body: Vec<u8>) -> AppResult<MultiPart> {
    if !encrypt {
        let (k, pass) = my_key(db, me)?;
        // the signed bytes must travel unchanged: the signature is made on exactly what lettre
        // writes for this part, less the line break that belongs to the boundary
        let p = raw_part(&crlf(&body));
        let out = p.formatted();
        let sig = sign_detached(&k, &pass, out.strip_suffix(b"\r\n").unwrap_or(&out))?;
        return Ok(MultiPart::signed("application/pgp-signature".into(), "pgp-sha256".into())
            .singlepart(p)
            .singlepart(part("application/pgp-signature; name=\"signature.asc\"", sig)));
    }
    let mut keys = vec![];
    let mut missing = vec![];
    for t in to.iter().map(String::as_str).chain([me]) {
        match public_keys(db, Some(t))?.into_iter().next() {
            Some(k) => keys.push(k),
            None => missing.push(t.to_string()),
        }
    }
    if !missing.is_empty() {
        let l = missing.join(", ");
        return Err(AppError::Crypto(tr!("aucune clé publique pour : {l}", "no public key for: {l}")));
    }
    let mut b = MessageBuilder::from_bytes("", body).seipd_v1(OsRng, SymmetricKeyAlgorithm::AES256);
    for k in &keys {
        // the key meant for encryption is a subkey, nearly always
        match k.public_subkeys.iter().find(|s| s.is_encryption_key()) {
            Some(s) => b.encrypt_to_key(OsRng, &s)?,
            None => b.encrypt_to_key(OsRng, &k.primary_key)?,
        };
    }
    let signer = if sign { Some(my_key(db, me)?) } else { None };
    if let Some((k, pass)) = &signer {
        b.sign(&k.primary_key, Password::from(pass.as_str()), HashAlgorithm::Sha256);
    }
    let armor = b.to_armored_string(OsRng, ArmorOptions::default())?;
    Ok(MultiPart::encrypted("application/pgp-encrypted".into())
        .singlepart(part("application/pgp-encrypted", "Version: 1\r\n".into()))
        .singlepart(part("application/octet-stream; name=\"encrypted.asc\"", armor)))
}

/// Part already formatted (headers + body), put back as a lettre part byte for byte.
fn raw_part(data: &[u8]) -> SinglePart {
    use lettre::message::{Body, header::ContentTransferEncoding};
    let cut = data.windows(4).position(|w| w == b"\r\n\r\n").map(|i| i + 4).unwrap_or(0);
    let (head, body) = data.split_at(cut);
    let head = String::from_utf8_lossy(head).replace("\r\n ", " ").replace("\r\n\t", " ");
    let find = |n: &str| head.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case(n)).map(|(_, v)| v.trim().to_string()));
    let enc = match find("Content-Transfer-Encoding").unwrap_or_default().to_lowercase().as_str() {
        "base64" => ContentTransferEncoding::Base64,
        "quoted-printable" => ContentTransferEncoding::QuotedPrintable,
        "8bit" => ContentTransferEncoding::EightBit,
        _ => ContentTransferEncoding::SevenBit,
    };
    let body = body.strip_suffix(b"\r\n").unwrap_or(body).to_vec();
    SinglePart::builder()
        .header(ContentType::parse(&find("Content-Type").unwrap_or_else(|| "text/plain".into())).unwrap_or(ContentType::TEXT_PLAIN))
        .body(Body::dangerous_pre_encoded(body, enc))
}

pub struct Opened {
    pub data: Vec<u8>,
    pub encrypted: bool,
    pub signed: bool,
    pub ok: bool,
    pub info: String,
}

fn verified(uid: &str) -> String {
    tr!("Signature valide de {uid}", "Valid signature of {uid}")
}
fn unknown() -> String {
    tr!("Signature non vérifiée : clé de l'expéditeur absente ou message modifié", "Signature not verified: sender's key missing or message changed")
}

fn uid_of(k: &SignedPublicKey) -> String {
    k.details.users.first().map(|u| String::from_utf8_lossy(u.id.id()).into_owned()).unwrap_or_else(|| k.fingerprint().to_string())
}

/// Opens an armored message ("BEGIN PGP MESSAGE") with the secret keys of the ring.
pub fn open(db: &Db, armor: &str) -> AppResult<Opened> {
    let mut last = AppError::Crypto(tr!("aucune de vos clés n'ouvre ce message", "none of your keys opens this message"));
    for (fpr, a) in armors(db, None, true)? {
        let pass = secrets::get_password(&format!("pgp-{fpr}"))?.unwrap_or_default();
        let Ok((k, _)) = SignedSecretKey::from_string(&a) else { continue };
        let (m, _) = Message::from_string(armor)?;
        let opened = if m.is_encrypted() { m.decrypt(&Password::from(pass.as_str()), &k) } else { Ok(m) };
        match opened.and_then(|m| if m.is_compressed() { m.decompress() } else { Ok(m) }) {
            Ok(mut m) => {
                let data = m.as_data_vec()?;
                let signed = m.is_signed() || m.is_one_pass_signed();
                let mut who = None;
                if signed {
                    who = public_keys(db, None)?.into_iter().find(|k| m.verify(k).is_ok() || k.public_subkeys.iter().any(|s| m.verify(s).is_ok()));
                }
                let info = match (&who, signed) {
                    (Some(k), _) => verified(&uid_of(k)),
                    (None, true) => unknown(),
                    _ => String::new(),
                };
                return Ok(Opened { data, encrypted: true, signed, ok: who.is_some(), info });
            }
            Err(e) => last = e.into(),
        }
    }
    Err(last)
}

/// Checks a detached signature (multipart/signed). `data`: the raw signed part.
pub fn verify(db: &Db, sig: &str, data: &[u8]) -> (bool, String) {
    let Ok((s, _)) = StandaloneSignature::from_string(sig) else { return (false, unknown()) };
    let full = crlf(data);
    // the line break before the boundary is not part of the signed text
    let cut = full.strip_suffix(b"\r\n").unwrap_or(&full);
    for k in public_keys(db, None).unwrap_or_default() {
        for d in [cut, &full[..]] {
            if s.verify(&k, d).is_ok() || k.public_subkeys.iter().any(|sk| s.verify(sk, d).is_ok()) {
                return (true, verified(&uid_of(&k)));
            }
        }
    }
    (false, unknown())
}

/// Text signed in clear ("BEGIN PGP SIGNED MESSAGE").
pub fn verify_clear(db: &Db, text: &str) -> Option<(String, bool, String)> {
    let (m, _) = CleartextSignedMessage::from_string(text).ok()?;
    let who = public_keys(db, None).unwrap_or_default().into_iter().find(|k| m.verify(k).is_ok());
    Some((m.signed_text(), who.is_some(), who.map(|k| verified(&uid_of(&k))).unwrap_or_else(unknown)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;
    use mail_parser::MessageParser;

    #[test]
    #[ignore = "writes to the system keyring"]
    fn encrypted_and_signed_round_trip() {
        let (_d, db) = crate::db::tests::tmp();
        generate(&db, "Jean", "jean@pgp.test").unwrap();
        generate(&db, "Marie", "marie@pgp.test").unwrap();
        let acc = Account { name: "Jean".into(), email: "jean@pgp.test".into(), ..Default::default() };
        let d = Draft { to: vec!["marie@pgp.test".into()], subject: "s".into(), html: "<p>Très <b>secret</b></p>".into(), ..Default::default() };
        let to = vec!["marie@pgp.test".to_string()];
        for (enc, sign) in [(true, false), (true, true), (false, true)] {
            let (raw, _) = crate::mime::build(&d, &acc, false, Some(&|b| wrap(&db, "jean@pgp.test", &to, enc, sign, b))).unwrap();
            assert_eq!(String::from_utf8_lossy(&raw).contains("secret"), !enc);
            let r = crate::reader::open(&db, &raw).unwrap();
            assert!(String::from_utf8_lossy(&r.raw).contains("secret"), "{enc} {sign}");
            assert_eq!(r.ok, sign, "{enc} {sign}: {}", r.info);
            if !enc {
                // one changed letter and the signature is refused
                let bad = String::from_utf8_lossy(&raw).replace("secret", "secreT").into_bytes();
                assert!(!crate::reader::open(&db, &bad).unwrap().ok);
            }
            assert!(MessageParser::default().parse(&r.raw).is_some());
        }
        for k in list(&db).unwrap() {
            delete(&db, &k.fpr).unwrap();
        }
    }
}
