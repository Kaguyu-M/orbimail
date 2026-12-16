//! S/MIME (RFC 8551): certificates, signature, encryption. Private keys live in the system keyring;
//! the certificates of the correspondents are learnt from their signed messages.

use std::sync::LazyLock;

use aes::cipher::{BlockDecryptMut, KeyIvInit, block_padding::Pkcs7};
use aes_gcm::aead::{Aead, KeyInit, Payload};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use cms::builder::{ContentEncryptionAlgorithm, EnvelopedDataBuilder, KeyEncryptionInfo, KeyTransRecipientInfoBuilder, SignedDataBuilder, SignerInfoBuilder};
use cms::cert::{CertificateChoices, IssuerAndSerialNumber};
use cms::content_info::{CmsVersion, ContentInfo};
use cms::enveloped_data::{EncryptedContentInfo, EnvelopedData, OriginatorInfo, RecipientIdentifier, RecipientInfo, RecipientInfos};
use cms::signed_data::{EncapsulatedContentInfo, SignedData, SignerIdentifier, SignerInfo};
use der::asn1::{ObjectIdentifier as Oid, OctetString, OctetStringRef, SetOfVec};
use der::{Decode, DecodePem, Encode};
use lettre::message::SinglePart;
use lettre::message::header::{ContentDisposition, ContentType};
use rand::rngs::OsRng;
use rsa::pkcs1::DecodeRsaPublicKey;
use rsa::pkcs8::DecodePrivateKey;
use rsa::{Oaep, Pkcs1v15Encrypt, Pkcs1v15Sign, Pss, RsaPrivateKey, RsaPublicKey};
use rusqlite::params;
use serde::Serialize;
use sha2::{Digest, Sha256, Sha384, Sha512};
use x509_cert::Certificate;
use x509_cert::attr::Attribute;
use x509_cert::ext::pkix::name::GeneralName;
use x509_cert::ext::pkix::{BasicConstraints, ExtendedKeyUsage, KeyUsage, SubjectAltName, SubjectKeyIdentifier};
use x509_cert::spki::{AlgorithmIdentifierOwned, SubjectPublicKeyInfoOwned};
use zeroize::Zeroizing;

use crate::db::{Db, now};
use crate::error::{AppError, AppResult};
use crate::secrets;

const ENVELOPED: Oid = Oid::new_unwrap("1.2.840.113549.1.7.3");
const SIGNED: Oid = Oid::new_unwrap("1.2.840.113549.1.7.2");
const AUTH_ENVELOPED: Oid = Oid::new_unwrap("1.2.840.113549.1.9.16.1.23");
const DATA: Oid = Oid::new_unwrap("1.2.840.113549.1.7.1");
const MESSAGE_DIGEST: Oid = Oid::new_unwrap("1.2.840.113549.1.9.4");
const SIGNING_TIME: Oid = Oid::new_unwrap("1.2.840.113549.1.9.5");
const EMAIL: Oid = Oid::new_unwrap("1.2.840.113549.1.9.1");
const COMMON_NAME: Oid = Oid::new_unwrap("2.5.4.3");
const ORGANISATION: Oid = Oid::new_unwrap("2.5.4.10");
const RSA: Oid = Oid::new_unwrap("1.2.840.113549.1.1.1");
const RSA_OAEP: Oid = Oid::new_unwrap("1.2.840.113549.1.1.7");
const RSA_PSS: Oid = Oid::new_unwrap("1.2.840.113549.1.1.10");
const EC: Oid = Oid::new_unwrap("1.2.840.10045.2.1");
const P256: Oid = Oid::new_unwrap("1.2.840.10045.3.1.7");
const P384: Oid = Oid::new_unwrap("1.3.132.0.34");
const SHA256: Oid = Oid::new_unwrap("2.16.840.1.101.3.4.2.1");
const EMAIL_PROTECTION: Oid = Oid::new_unwrap("1.3.6.1.5.5.7.3.4");
const ANY_USAGE: Oid = Oid::new_unwrap("2.5.29.37.0");

#[derive(Debug, Clone, Serialize)]
pub struct CertInfo {
    pub fpr: String,
    /// addresses, separated by a space
    pub email: String,
    pub name: String,
    pub issuer: String,
    /// the private key is here
    pub secret: bool,
    pub ends: i64,
}

fn crypto(e: impl std::fmt::Display) -> AppError {
    AppError::Crypto(e.to_string())
}
fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

// ---- BER

/// Messages are often written in BER (unknown lengths, strings in pieces) while the libraries
/// only read DER. What is already DER keeps its bytes: signatures depend on them.
fn to_der(b: &[u8]) -> AppResult<Vec<u8>> {
    let mut out = vec![];
    element(b, 0, &mut out).ok_or_else(|| AppError::Crypto(tr!("contenu S/MIME illisible", "unreadable S/MIME content")))?;
    Ok(out)
}

fn header(tag: &[u8], n: usize, out: &mut Vec<u8>) {
    out.extend_from_slice(tag);
    if n < 128 {
        out.push(n as u8);
    } else {
        let l = n.to_be_bytes();
        let l = &l[l.iter().take_while(|x| **x == 0).count()..];
        out.push(0x80 | l.len() as u8);
        out.extend_from_slice(l);
    }
}

/// Writes the first element of `b` in DER; gives the number of bytes read.
fn element(b: &[u8], depth: usize, out: &mut Vec<u8>) -> Option<usize> {
    if depth > 40 {
        return None;
    }
    let tag_n = if b.first()? & 0x1F == 0x1F { 2 + b.get(1..)?.iter().take_while(|x| **x & 0x80 != 0).count() } else { 1 };
    let tag = b.get(..tag_n)?;
    let first = usize::from(*b.get(tag_n)?);
    let (start, known) = match first {
        0x80 => (tag_n + 1, None),
        n if n < 0x80 => (tag_n + 1, Some(n)),
        n => {
            let l = b.get(tag_n + 1..tag_n + 1 + (n & 0x7F))?;
            if l.len() > 5 {
                return None;
            }
            (tag_n + 1 + l.len(), Some(l.iter().fold(0usize, |a, x| a << 8 | usize::from(*x))))
        }
    };
    let end = match known {
        Some(n) => Some(start.checked_add(n).filter(|e| *e <= b.len())?),
        None => None,
    };
    if tag[0] & 0x20 == 0 {
        out.extend_from_slice(b.get(..end?)?);
        return end;
    }
    // (tag, whole element in DER, start of its content)
    let mut kids: Vec<(u8, Vec<u8>)> = vec![];
    let mut i = start;
    loop {
        match end {
            Some(e) if i == e => break,
            Some(e) if i > e => return None,
            None if b.get(i..i + 2)? == [0, 0] => break,
            _ => {}
        }
        let mut k = vec![];
        i += element(&b[i..end.unwrap_or(b.len())], depth + 1, &mut k)?;
        kids.push((k[0], k));
    }
    let total = if end.is_some() { i } else { i + 2 };
    let content = |k: &[u8]| -> Option<Vec<u8>> {
        let n = usize::from(*k.get(1)?);
        k.get(if n < 0x80 { 2 } else { 2 + (n & 0x7F) }..).map(<[u8]>::to_vec)
    };
    // string in pieces
    if tag == [0x24] {
        let s: Vec<u8> = kids.iter().map(|k| content(&k.1)).collect::<Option<Vec<_>>>()?.concat();
        header(&[0x04], s.len(), out);
        out.extend(s);
        return Some(total);
    }
    // encrypted content in pieces: { type, algorithm, [0] { strings } }
    if tag == [0x30]
        && kids.len() >= 3
        && (kids[0].0, kids[1].0, kids[2].0) == (0x06, 0x30, 0xA0)
        && let Some(inner) = content(&kids[2].1)
        && inner.first() == Some(&0x04)
    {
        let (mut s, mut rest) = (vec![], &inner[..]);
        while !rest.is_empty() {
            let mut one = vec![];
            let n = element(rest, depth + 1, &mut one)?;
            s.extend(content(&one)?);
            rest = &rest[n..];
        }
        let mut k = vec![];
        header(&[0x80], s.len(), &mut k);
        k.extend(s);
        kids[2] = (0x80, k);
    }
    let body: Vec<u8> = kids.into_iter().flat_map(|k| k.1).collect();
    // untouched: the very same bytes, even when the length was not written the shortest way
    if let Some(e) = end
        && b[start..e] == body
    {
        out.extend_from_slice(&b[..e]);
        return Some(e);
    }
    header(tag, body.len(), out);
    out.extend(body);
    Some(total)
}

// ---- certificates

fn ext<'a, T: Decode<'a> + x509_cert::der::oid::AssociatedOid>(c: &'a Certificate) -> Option<T> {
    c.tbs_certificate.get::<T>().ok().flatten().map(|x| x.1)
}

fn part_of(n: &x509_cert::name::Name, oid: Oid) -> String {
    n.0.iter()
        .flat_map(|r| r.0.iter())
        .find(|a| a.oid == oid)
        .map(|a| String::from_utf8_lossy(a.value.value()).into_owned())
        .unwrap_or_default()
}

fn who(n: &x509_cert::name::Name) -> String {
    [COMMON_NAME, ORGANISATION, EMAIL].iter().map(|o| part_of(n, *o)).find(|s| !s.is_empty()).unwrap_or_else(|| n.to_string())
}

fn emails(c: &Certificate) -> Vec<String> {
    let mut l: Vec<String> = ext::<SubjectAltName>(c)
        .map(|s| s.0.iter().filter_map(|g| if let GeneralName::Rfc822Name(a) = g { Some(a.as_str().to_lowercase()) } else { None }).collect())
        .unwrap_or_default();
    let old = part_of(&c.tbs_certificate.subject, EMAIL).to_lowercase();
    if old.contains('@') && !l.contains(&old) {
        l.push(old);
    }
    l
}

fn ends(c: &Certificate) -> i64 {
    c.tbs_certificate.validity.not_after.to_unix_duration().as_secs() as i64
}
fn starts(c: &Certificate) -> i64 {
    c.tbs_certificate.validity.not_before.to_unix_duration().as_secs() as i64
}

fn fingerprint(der: &[u8]) -> String {
    hex(&Sha256::digest(der))
}

#[derive(Clone, Copy)]
enum Hash {
    S256,
    S384,
    S512,
}

impl Hash {
    fn of(oid: Oid) -> Option<Hash> {
        // the algorithm of the digest, or a signature that names its own. SHA-1 and MD5 are broken.
        Some(match oid.to_string().as_str() {
            "2.16.840.1.101.3.4.2.1" | "1.2.840.113549.1.1.11" | "1.2.840.10045.4.3.2" => Hash::S256,
            "2.16.840.1.101.3.4.2.2" | "1.2.840.113549.1.1.12" | "1.2.840.10045.4.3.3" => Hash::S384,
            "2.16.840.1.101.3.4.2.3" | "1.2.840.113549.1.1.13" | "1.2.840.10045.4.3.4" => Hash::S512,
            _ => return None,
        })
    }
    fn digest(self, m: &[u8]) -> Vec<u8> {
        match self {
            Hash::S256 => Sha256::digest(m).to_vec(),
            Hash::S384 => Sha384::digest(m).to_vec(),
            Hash::S512 => Sha512::digest(m).to_vec(),
        }
    }
}

/// Is `sig` the signature of `msg` by this key? `digest`: used when the algorithm does not say.
fn signed_by(key: &SubjectPublicKeyInfoOwned, alg: &AlgorithmIdentifierOwned, digest: Option<Hash>, msg: &[u8], sig: &[u8]) -> bool {
    let bits = key.subject_public_key.raw_bytes();
    if key.algorithm.oid == EC {
        use p256::ecdsa::signature::hazmat::PrehashVerifier;
        let Some(h) = Hash::of(alg.oid).or(digest) else { return false };
        let d = h.digest(msg);
        let curve = key.algorithm.parameters.as_ref().and_then(|p| p.decode_as::<Oid>().ok());
        return match curve {
            Some(P256) => p256::ecdsa::VerifyingKey::from_sec1_bytes(bits).is_ok_and(|k| p256::ecdsa::Signature::from_der(sig).is_ok_and(|s| k.verify_prehash(&d, &s).is_ok())),
            Some(P384) => p384::ecdsa::VerifyingKey::from_sec1_bytes(bits).is_ok_and(|k| p384::ecdsa::Signature::from_der(sig).is_ok_and(|s| k.verify_prehash(&d, &s).is_ok())),
            _ => false,
        };
    }
    let Ok(k) = RsaPublicKey::from_pkcs1_der(bits) else { return false };
    if alg.oid == RSA_PSS {
        let Some(p) = alg.parameters.as_ref().and_then(|p| p.to_der().ok()) else { return false };
        let Ok(p) = rsa::pkcs1::RsaPssParams::from_der(&p) else { return false };
        let (Some(h), salt) = (Hash::of(p.hash.oid), usize::from(p.salt_len)) else { return false };
        let d = h.digest(msg);
        return match h {
            Hash::S256 => k.verify(Pss::new_with_salt::<Sha256>(salt), &d, sig),
            Hash::S384 => k.verify(Pss::new_with_salt::<Sha384>(salt), &d, sig),
            Hash::S512 => k.verify(Pss::new_with_salt::<Sha512>(salt), &d, sig),
        }
        .is_ok();
    }
    // plain "rsaEncryption": the hash is said elsewhere
    let Some(h) = Hash::of(alg.oid).or(if alg.oid == RSA { digest } else { None }) else { return false };
    let d = h.digest(msg);
    match h {
        Hash::S256 => k.verify(Pkcs1v15Sign::new::<Sha256>(), &d, sig),
        Hash::S384 => k.verify(Pkcs1v15Sign::new::<Sha384>(), &d, sig),
        Hash::S512 => k.verify(Pkcs1v15Sign::new::<Sha512>(), &d, sig),
    }
    .is_ok()
}

/// Authorities trusted by the system.
static ROOTS: LazyLock<Vec<Certificate>> = LazyLock::new(|| rustls_native_certs::load_native_certs().certs.iter().filter_map(|c| Certificate::from_der(c).ok()).collect());

fn issued(c: &Certificate, by: &Certificate) -> bool {
    let Ok(tbs) = c.tbs_certificate.to_der() else { return false };
    c.tbs_certificate.issuer == by.tbs_certificate.subject && signed_by(&by.tbs_certificate.subject_public_key_info, &c.signature_algorithm, None, &tbs, c.signature.raw_bytes())
}

/// May this certificate deliver others, `below` intermediate ones being under it?
fn authority(c: &Certificate, below: usize, root: bool) -> bool {
    const KNOWN: [&str; 4] = ["2.5.29.19", "2.5.29.15", "2.5.29.37", "2.5.29.32"];
    // a critical limit this code does not know must not be ignored
    if c.tbs_certificate.extensions.iter().flatten().any(|e| e.critical && !KNOWN.contains(&e.extn_id.to_string().as_str())) {
        return false;
    }
    let ca = match ext::<BasicConstraints>(c) {
        Some(b) => b.ca && b.path_len_constraint.is_none_or(|n| usize::from(n) >= below),
        None => root, // old roots have no extension
    };
    ca && ext::<KeyUsage>(c).is_none_or(|u| u.key_cert_sign())
}

/// Path from a certificate to an authority of the system. Each certificate is looked at once: the
/// message comes with as many as it wants.
fn trusted(c: &Certificate, others: &[Certificate], roots: &[Certificate], at: i64) -> bool {
    let valid = |c: &Certificate| at >= starts(c) && at <= ends(c);
    let mut left: Vec<&Certificate> = others.iter().take(20).collect();
    let mut level = vec![c];
    for below in 0..6 {
        level.retain(|c| valid(c));
        if level.iter().any(|c| roots.iter().any(|r| valid(r) && authority(r, below, true) && issued(c, r))) {
            return true;
        }
        let (up, rest) = left.into_iter().partition(|o| authority(o, below, false) && level.iter().any(|c| issued(c, o)));
        (level, left) = (up, rest);
    }
    false
}

fn for_mail(c: &Certificate) -> bool {
    ext::<ExtendedKeyUsage>(c).is_none_or(|u| u.0.iter().any(|o| *o == EMAIL_PROTECTION || *o == ANY_USAGE))
}

// ---- store

const COLS: &str = "fpr,email,name,issuer,secret,ends";

pub fn list(db: &Db) -> AppResult<Vec<CertInfo>> {
    let c = db.c();
    let mut st = c.prepare(&format!("SELECT {COLS} FROM smime_certs ORDER BY secret DESC,email"))?;
    let v = st
        .query_map([], |r| Ok(CertInfo { fpr: r.get(0)?, email: r.get(1)?, name: r.get(2)?, issuer: r.get(3)?, secret: r.get(4)?, ends: r.get(5)? }))?
        .collect::<Result<_, _>>()?;
    Ok(v)
}

/// `chosen`: given by the user, hence trusted whoever delivered it.
fn store(db: &Db, c: &Certificate, chain: &[Certificate], secret: bool, chosen: bool) -> AppResult<String> {
    let der = c.to_der()?;
    let fpr = fingerprint(&der);
    let chain: Vec<String> = chain.iter().filter_map(|c| c.to_der().ok()).map(|d| B64.encode(d)).collect();
    db.c().execute(
        "INSERT INTO smime_certs(fpr,email,name,issuer,secret,ends,der,chain,chosen) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)
         ON CONFLICT(fpr) DO UPDATE SET secret=MAX(secret,?5),chosen=MAX(chosen,?9),chain=CASE WHEN ?8='' THEN chain ELSE ?8 END",
        params![fpr, emails(c).join(" "), who(&c.tbs_certificate.subject), who(&c.tbs_certificate.issuer), secret, ends(c), der, chain.join(" "), chosen],
    )?;
    Ok(fpr)
}

struct Own {
    fpr: String,
    cert: Certificate,
    chain: Vec<Certificate>,
}

fn rows(db: &Db, filter: &str, email: &str) -> AppResult<Vec<Own>> {
    let c = db.c();
    let mut st = c.prepare(&format!("SELECT fpr,der,chain FROM smime_certs WHERE {filter} AND (?1='' OR ' '||email||' ' LIKE '% '||?1||' %') ORDER BY ends DESC"))?;
    let v: Vec<(String, Vec<u8>, String)> = st.query_map([email.to_lowercase()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
    Ok(v.into_iter()
        .filter_map(|(fpr, der, chain)| {
            let chain = chain.split(' ').filter_map(|x| Certificate::from_der(&B64.decode(x).ok()?).ok()).collect();
            Some(Own { fpr, cert: Certificate::from_der(&der).ok()?, chain })
        })
        .collect())
}

/// Certificate to write to this address: not expired, and able to receive.
fn for_address(db: &Db, email: &str) -> Option<Certificate> {
    let t = now();
    rows(db, "1", email).ok()?.into_iter().map(|o| o.cert).find(|c| ends(c) > t && ext::<KeyUsage>(c).is_none_or(|u| u.key_encipherment() || u.key_agreement()))
}

pub fn has_cert(db: &Db, email: &str) -> bool {
    for_address(db, email).is_some()
}

enum Key {
    Rsa(Box<RsaPrivateKey>),
    P256(p256::SecretKey),
}

impl Key {
    fn read(der: &[u8]) -> AppResult<Key> {
        if let Ok(k) = RsaPrivateKey::from_pkcs8_der(der) {
            return Ok(Key::Rsa(Box::new(k)));
        }
        p256::SecretKey::from_pkcs8_der(der).map(Key::P256).map_err(|_| AppError::Crypto(tr!("type de clé non pris en charge (RSA ou P-256 attendu)", "unsupported kind of key (RSA or P-256 expected)")))
    }
    fn is_of(&self, c: &Certificate) -> bool {
        let bits = c.tbs_certificate.subject_public_key_info.subject_public_key.raw_bytes();
        match self {
            Key::Rsa(k) => RsaPublicKey::from_pkcs1_der(bits).is_ok_and(|p| p == k.to_public_key()),
            Key::P256(k) => p256::PublicKey::from_sec1_bytes(bits).is_ok_and(|p| p == k.public_key()),
        }
    }
}

fn my_key(fpr: &str) -> AppResult<Key> {
    let v = secrets::get_password(&format!("smime-{fpr}"))?.map(Zeroizing::new);
    let v = v.ok_or_else(|| AppError::Crypto(tr!("clé privée absente du trousseau", "private key missing from the keyring")))?;
    Key::read(&Zeroizing::new(B64.decode(v.as_str()).map_err(crypto)?))
}

/// Imports a .p12 / .pfx file (certificate and private key) or certificates alone (.cer, .crt,
/// .pem, .p7b). Gives the number added.
pub fn import(db: &Db, data: &[u8], pass: &str) -> AppResult<usize> {
    // text form: one or more certificates
    let text = String::from_utf8_lossy(data);
    let mut certs: Vec<Certificate> = vec![];
    let re = regex::Regex::new(r"(?s)-----BEGIN (CERTIFICATE|PKCS7)-----.*?-----END (CERTIFICATE|PKCS7)-----").expect("constant");
    for m in re.find_iter(&text) {
        let body: String = m.as_str().lines().filter(|l| !l.starts_with('-')).map(str::trim).collect();
        if m.as_str().contains("BEGIN PKCS7") {
            certs.extend(in_bag(&B64.decode(body).map_err(crypto)?));
        } else {
            certs.push(Certificate::from_pem(format!("-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n", body.as_bytes().chunks(64).map(String::from_utf8_lossy).collect::<Vec<_>>().join("\n")))?);
        }
    }
    if certs.is_empty() {
        certs.extend(Certificate::from_der(data));
    }
    if certs.is_empty() {
        certs.extend(in_bag(data));
    }
    if !certs.is_empty() {
        let mut n = 0;
        for c in certs.iter().filter(|c| !emails(c).is_empty()) {
            store(db, c, &[], false, true)?;
            n += 1;
        }
        return if n > 0 { Ok(n) } else { Err(AppError::Crypto(tr!("ce certificat ne porte aucune adresse électronique", "this certificate carries no email address"))) };
    }
    let (der, mine, others) = read_p12(data, pass)?;
    if emails(&mine).is_empty() {
        return Err(AppError::Crypto(tr!("ce certificat ne porte aucune adresse électronique", "this certificate carries no email address")));
    }
    let fpr = fingerprint(&mine.to_der()?);
    secrets::set_password(&format!("smime-{fpr}"), &Zeroizing::new(B64.encode(&*der)))?;
    store(db, &mine, &others, true, true)?;
    Ok(1)
}

/// Private key, its certificate and the others of a .p12 file.
fn read_p12(data: &[u8], pass: &str) -> AppResult<(Zeroizing<Vec<u8>>, Certificate, Vec<Certificate>)> {
    let ks = p12_keystore::KeyStore::from_pkcs12(data, pass, p12_keystore::Pkcs12ImportPolicy::Relaxed)
        .map_err(|_| AppError::Auth(tr!("mot de passe refusé, ou fichier qui n'est pas un certificat", "password refused, or file that is not a certificate")))?;
    let (_, chain) = ks.private_key_chain().ok_or_else(|| AppError::Crypto(tr!("aucune clé privée dans ce fichier", "no private key in this file")))?;
    let der = Zeroizing::new(chain.key().as_der().to_vec());
    let key = Key::read(&der)?;
    let mut all: Vec<Certificate> = chain.certs().iter().filter_map(|c| Certificate::from_der(c.as_der()).ok()).collect();
    let i = all.iter().position(|c| key.is_of(c)).ok_or_else(|| AppError::Crypto(tr!("la clé ne correspond à aucun certificat du fichier", "the key matches no certificate of the file")))?;
    let mine = all.remove(i);
    Ok((der, mine, all))
}

/// Certificates carried by a signature or a .p7b file.
fn in_bag(data: &[u8]) -> Vec<Certificate> {
    let go = || -> AppResult<Vec<Certificate>> { Ok(carried(&ContentInfo::from_der(&to_der(data)?)?.content.decode_as::<SignedData>()?)) };
    go().unwrap_or_default()
}

fn carried(s: &SignedData) -> Vec<Certificate> {
    s.certificates.iter().flat_map(|c| c.0.iter()).filter_map(|c| if let CertificateChoices::Certificate(c) = c { Some(c.clone()) } else { None }).collect()
}

/// Certificate without its key, to give to somebody.
pub fn export(db: &Db, fpr: &str) -> AppResult<String> {
    let der: Vec<u8> = db.c().query_row("SELECT der FROM smime_certs WHERE fpr=?", [fpr], |r| r.get(0))?;
    let b = B64.encode(der);
    let l: Vec<_> = b.as_bytes().chunks(64).map(String::from_utf8_lossy).collect();
    Ok(format!("-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n", l.join("\n")))
}

pub fn delete(db: &Db, fpr: &str) -> AppResult<()> {
    db.c().execute("DELETE FROM smime_certs WHERE fpr=?", [fpr])?;
    secrets::delete_password(&format!("smime-{fpr}"))
}

// ---- sending

fn sid(c: &Certificate) -> IssuerAndSerialNumber {
    IssuerAndSerialNumber { issuer: c.tbs_certificate.issuer.clone(), serial_number: c.tbs_certificate.serial_number.clone() }
}

fn p7(mime: &str, name: &str, data: Vec<u8>) -> AppResult<SinglePart> {
    use lettre::message::{Body, header::ContentTransferEncoding as Enc};
    let ct = ContentType::parse(&format!("{mime}; name=\"{name}\"")).map_err(crypto)?;
    let body = Body::new_with_encoding(data, Enc::Base64).map_err(|_| crypto("base64"))?;
    Ok(SinglePart::builder().header(ct).header(ContentDisposition::attachment(name)).body(body))
}

/// Signs then encrypts the body of a message, as asked.
pub fn wrap(db: &Db, me: &str, to: &[String], enc: bool, signed: bool, body: Vec<u8>) -> AppResult<crate::mime::Part> {
    use crate::mime::Part;
    let body = crate::pgp::crlf(&body);
    if !signed {
        return Ok(Part::One(encrypt(db, me, to, &body)?));
    }
    // signed exactly as it will be written, less the line break that belongs to the boundary
    let p = crate::pgp::raw_part(&body);
    let out = p.formatted();
    let sig = sign(db, me, out.strip_suffix(b"\r\n").unwrap_or(&out))?;
    let m = lettre::message::MultiPart::signed("application/pkcs7-signature".into(), "sha-256".into()).singlepart(p).singlepart(sig);
    Ok(if enc { Part::One(encrypt(db, me, to, &m.formatted())?) } else { Part::Many(m) })
}

/// Detached signature of a MIME part, by the owner of this address.
fn sign(db: &Db, me: &str, data: &[u8]) -> AppResult<SinglePart> {
    let t = now();
    let own = rows(db, "secret=1", me)?.into_iter().find(|o| ends(&o.cert) > t).ok_or_else(|| {
        AppError::Crypto(tr!("aucun certificat valable pour {me} (Paramètres → Chiffrement)", "no valid certificate for {me} (Settings → Encryption)"))
    })?;
    p7("application/pkcs7-signature", "smime.p7s", signature(&my_key(&own.fpr)?, &own.cert, &own.chain, data)?)
}

fn signature(key: &Key, cert: &Certificate, chain: &[Certificate], data: &[u8]) -> AppResult<Vec<u8>> {
    let alg = AlgorithmIdentifierOwned { oid: SHA256, parameters: None };
    let content = EncapsulatedContentInfo { econtent_type: DATA, econtent: None };
    let digest = Sha256::digest(data);
    let id = SignerIdentifier::IssuerAndSerialNumber(sid(cert));
    let mut b = SignedDataBuilder::new(&content);
    b.add_digest_algorithm(alg.clone()).map_err(crypto)?;
    for c in std::iter::once(cert).chain(chain) {
        b.add_certificate(CertificateChoices::Certificate(c.clone())).map_err(crypto)?;
    }
    match key {
        Key::Rsa(k) => {
            let k = rsa::pkcs1v15::SigningKey::<Sha256>::new((**k).clone());
            b.add_signer_info::<_, rsa::pkcs1v15::Signature>(SignerInfoBuilder::new(&k, id, alg, &content, Some(&digest)).map_err(crypto)?).map_err(crypto)?;
        }
        Key::P256(k) => {
            let k = p256::ecdsa::SigningKey::from(k);
            b.add_signer_info::<_, p256::ecdsa::DerSignature>(SignerInfoBuilder::new(&k, id, alg, &content, Some(&digest)).map_err(crypto)?).map_err(crypto)?;
        }
    }
    Ok(b.build().map_err(crypto)?.to_der()?)
}

/// Encrypted form of a MIME part, for these addresses and the sender.
fn encrypt(db: &Db, me: &str, to: &[String], data: &[u8]) -> AppResult<SinglePart> {
    let mut certs: Vec<Certificate> = vec![];
    let mut missing = vec![];
    for t in to.iter().map(String::as_str).chain([me]) {
        match for_address(db, t) {
            Some(c) if !certs.contains(&c) => certs.push(c),
            Some(_) => {}
            None => missing.push(t.to_string()),
        }
    }
    if !missing.is_empty() {
        let l = missing.join(", ");
        return Err(AppError::Crypto(tr!("aucun certificat pour : {l}", "no certificate for: {l}")));
    }
    p7("application/pkcs7-mime; smime-type=enveloped-data", "smime.p7m", envelope(&certs, data)?)
}

fn envelope(certs: &[Certificate], data: &[u8]) -> AppResult<Vec<u8>> {
    let mut rngs = vec![OsRng; certs.len()];
    let mut b = EnvelopedDataBuilder::new(None, data, ContentEncryptionAlgorithm::Aes256Cbc, None).map_err(crypto)?;
    for (c, rng) in certs.iter().zip(&mut rngs) {
        let k = RsaPublicKey::from_pkcs1_der(c.tbs_certificate.subject_public_key_info.subject_public_key.raw_bytes()).map_err(|_| {
            let l = emails(c).join(" ");
            AppError::Crypto(tr!("le certificat de {l} n'est pas RSA : chiffrement non pris en charge", "the certificate of {l} is not RSA: encryption not supported"))
        })?;
        b.add_recipient_info(KeyTransRecipientInfoBuilder::new(RecipientIdentifier::IssuerAndSerialNumber(sid(c)), KeyEncryptionInfo::Rsa(k), rng).map_err(crypto)?).map_err(crypto)?;
    }
    let e = b.build_with_rng(&mut OsRng).map_err(crypto)?;
    Ok(ContentInfo { content_type: ENVELOPED, content: der::Any::encode_from(&e)? }.to_der()?)
}

// ---- receiving

/// RFC 5083, sent by recent versions of Outlook.
#[derive(der::Sequence)]
struct AuthEnveloped {
    version: CmsVersion,
    #[asn1(context_specific = "0", tag_mode = "IMPLICIT", constructed = "true", optional = "true")]
    originator: Option<OriginatorInfo>,
    recipients: RecipientInfos,
    content: EncryptedContentInfo,
    #[asn1(context_specific = "1", tag_mode = "IMPLICIT", constructed = "true", optional = "true")]
    attrs: Option<SetOfVec<Attribute>>,
    mac: OctetString,
    #[asn1(context_specific = "2", tag_mode = "IMPLICIT", constructed = "true", optional = "true")]
    unauth: Option<SetOfVec<Attribute>>,
}

#[derive(der::Sequence)]
struct GcmParams {
    nonce: OctetString,
    #[asn1(default = "twelve")]
    tag: u8,
}
fn twelve() -> u8 {
    12
}

/// What a S/MIME part held.
pub enum Inside {
    /// decrypted MIME part
    Clear(Vec<u8>),
    /// MIME part and its signature
    Signed(Vec<u8>, bool, String),
}

/// Opens "application/pkcs7-mime". `from`: address the signer must own.
pub fn open(db: &Db, data: &[u8], from: &str) -> AppResult<Inside> {
    let ci = ContentInfo::from_der(&to_der(data)?)?;
    let own = || rows(db, "secret=1", "");
    match ci.content_type {
        ENVELOPED => {
            let e: EnvelopedData = ci.content.decode_as()?;
            let k = content_key(&e.recip_infos, &own()?, &my_key)?;
            Ok(Inside::Clear(decrypt(&e.encrypted_content, &k)?))
        }
        AUTH_ENVELOPED => {
            let e: AuthEnveloped = ci.content.decode_as()?;
            let k = content_key(&e.recipients, &own()?, &my_key)?;
            Ok(Inside::Clear(decrypt_auth(&e, &k)?))
        }
        SIGNED => {
            let s: SignedData = ci.content.decode_as()?;
            let inner = s.encap_content_info.econtent.as_ref().map(|c| c.value().to_vec()).unwrap_or_default();
            let (ok, info) = check(db, &s, &inner, from);
            Ok(Inside::Signed(inner, ok, info))
        }
        _ => Err(AppError::Crypto(tr!("contenu S/MIME d'un type non pris en charge", "S/MIME content of an unsupported kind"))),
    }
}

fn is_for(id: &RecipientIdentifier, c: &Certificate) -> bool {
    match id {
        RecipientIdentifier::IssuerAndSerialNumber(x) => *x == sid(c),
        RecipientIdentifier::SubjectKeyIdentifier(k) => ext::<SubjectKeyIdentifier>(c).is_some_and(|s| s == *k),
    }
}

fn content_key(to: &RecipientInfos, own: &[Own], key: &dyn Fn(&str) -> AppResult<Key>) -> AppResult<Zeroizing<Vec<u8>>> {
    for r in to.0.iter() {
        let RecipientInfo::Ktri(r) = r else { continue };
        let Some(o) = own.iter().find(|o| is_for(&r.rid, &o.cert)) else { continue };
        let Key::Rsa(k) = key(&o.fpr)? else { continue };
        let c = r.enc_key.as_bytes();
        let key = if r.key_enc_alg.oid == RSA_OAEP {
            // the hash is SHA-1 unless the message says otherwise
            let p = r.key_enc_alg.parameters.as_ref().and_then(|p| p.to_der().ok()).unwrap_or_default();
            match rsa::pkcs1::RsaOaepParams::from_der(&p).ok().and_then(|p| Hash::of(p.hash.oid)) {
                Some(Hash::S256) => k.decrypt_blinded(&mut OsRng, Oaep::new::<Sha256>(), c),
                Some(Hash::S384) => k.decrypt_blinded(&mut OsRng, Oaep::new::<Sha384>(), c),
                Some(Hash::S512) => k.decrypt_blinded(&mut OsRng, Oaep::new::<Sha512>(), c),
                None => k.decrypt_blinded(&mut OsRng, Oaep::new::<sha1::Sha1>(), c),
            }
        } else {
            k.decrypt_blinded(&mut OsRng, Pkcs1v15Encrypt, c)
        };
        return key.map(Zeroizing::new).map_err(crypto);
    }
    Err(AppError::Crypto(tr!("aucun de vos certificats n'ouvre ce message", "none of your certificates opens this message")))
}

fn decrypt(c: &EncryptedContentInfo, key: &[u8]) -> AppResult<Vec<u8>> {
    let damaged = || AppError::Crypto(tr!("message chiffré abîmé", "damaged encrypted message"));
    let data = c.encrypted_content.as_ref().ok_or_else(damaged)?.as_bytes();
    let iv = c.content_enc_alg.parameters.as_ref().and_then(|p| p.decode_as::<OctetStringRef>().ok()).ok_or_else(damaged)?;
    macro_rules! cbc {
        ($c:ty) => {
            cbc::Decryptor::<$c>::new_from_slices(key, iv.as_bytes()).map_err(|_| damaged())?.decrypt_padded_vec_mut::<Pkcs7>(data).map_err(|_| damaged())
        };
    }
    match c.content_enc_alg.oid.to_string().as_str() {
        "2.16.840.1.101.3.4.1.2" => cbc!(aes::Aes128),
        "2.16.840.1.101.3.4.1.22" => cbc!(aes::Aes192),
        "2.16.840.1.101.3.4.1.42" => cbc!(aes::Aes256),
        "1.2.840.113549.3.7" => cbc!(des::TdesEde3),
        o => Err(AppError::Crypto(tr!("chiffrement non pris en charge : {o}", "unsupported encryption: {o}"))),
    }
}

fn decrypt_auth(e: &AuthEnveloped, key: &[u8]) -> AppResult<Vec<u8>> {
    let damaged = || AppError::Crypto(tr!("message chiffré abîmé", "damaged encrypted message"));
    let alg = &e.content.content_enc_alg;
    let p: GcmParams = alg.parameters.as_ref().and_then(|p| p.decode_as().ok()).ok_or_else(damaged)?;
    let aad = e.attrs.as_ref().map(|a| a.to_der()).transpose()?.unwrap_or_default();
    let mut msg = e.content.encrypted_content.as_ref().ok_or_else(damaged)?.as_bytes().to_vec();
    msg.extend_from_slice(e.mac.as_bytes());
    if p.nonce.as_bytes().len() != 12 || usize::from(p.tag) != e.mac.as_bytes().len() {
        return Err(damaged());
    }
    let (n, m) = (aes_gcm::Nonce::from_slice(p.nonce.as_bytes()), Payload { msg: &msg, aad: &aad });
    macro_rules! gcm {
        ($c:ty, $t:ty) => {
            aes_gcm::AesGcm::<$c, aes_gcm::aead::consts::U12, $t>::new_from_slice(key).map_err(|_| damaged())?.decrypt(n, m).map_err(|_| damaged())
        };
    }
    use aes_gcm::aead::consts::{U12, U16};
    match (alg.oid.to_string().as_str(), p.tag) {
        ("2.16.840.1.101.3.4.1.6", 16) => gcm!(aes::Aes128, U16),
        ("2.16.840.1.101.3.4.1.6", 12) => gcm!(aes::Aes128, U12),
        ("2.16.840.1.101.3.4.1.46", 16) => gcm!(aes::Aes256, U16),
        ("2.16.840.1.101.3.4.1.46", 12) => gcm!(aes::Aes256, U12),
        (o, _) => Err(AppError::Crypto(tr!("chiffrement non pris en charge : {o}", "unsupported encryption: {o}"))),
    }
}

/// Checks a detached signature ("multipart/signed"). `data`: the raw signed part.
pub fn verify(db: &Db, sig: &[u8], data: &[u8], from: &str) -> (bool, String) {
    let full = crate::pgp::crlf(data);
    let go = || -> AppResult<(bool, String)> {
        let s: SignedData = ContentInfo::from_der(&to_der(sig)?)?.content.decode_as()?;
        // the line break before the boundary is not part of the signed text, but some add it
        let (ok, info) = check(db, &s, full.strip_suffix(b"\r\n").unwrap_or(&full), from);
        Ok(if ok { (ok, info) } else { Some(check(db, &s, &full, from)).filter(|r| r.0).unwrap_or((ok, info)) })
    };
    go().unwrap_or_else(|e| (false, e.to_string()))
}

fn check(db: &Db, s: &SignedData, data: &[u8], from: &str) -> (bool, String) {
    check_with(db, s, data, from, &ROOTS)
}

fn attr(s: &SignerInfo, oid: Oid) -> Option<&der::Any> {
    s.signed_attrs.as_ref()?.iter().find(|a| a.oid == oid)?.values.iter().next()
}

fn check_with(db: &Db, s: &SignedData, data: &[u8], from: &str, roots: &[Certificate]) -> (bool, String) {
    let bad = |t: String| (false, t);
    let certs = carried(s);
    let Some(si) = s.signer_infos.0.iter().next() else { return bad(tr!("Aucune signature dans ce message", "No signature in this message")) };
    let known = rows(db, "1", "").unwrap_or_default();
    let Some(c) = certs.iter().chain(known.iter().map(|o| &o.cert)).find(|c| match &si.sid {
        SignerIdentifier::IssuerAndSerialNumber(x) => *x == sid(c),
        SignerIdentifier::SubjectKeyIdentifier(k) => ext::<SubjectKeyIdentifier>(c).is_some_and(|s| s == *k),
    }) else {
        return bad(tr!("Signature non vérifiée : certificat de l'expéditeur absent", "Signature not verified: sender's certificate missing"));
    };
    let Some(h) = Hash::of(si.digest_alg.oid) else { return bad(tr!("Signature faite avec une méthode trop faible ou inconnue", "Signature made with a method that is too weak or unknown")) };
    let intact = match &si.signed_attrs {
        // the signature covers the attributes, which hold the digest of the message
        Some(a) => {
            attr(si, MESSAGE_DIGEST).and_then(|v| v.decode_as::<OctetStringRef>().ok()).is_some_and(|d| d.as_bytes() == h.digest(data))
                && a.to_der().is_ok_and(|b| signed_by(&c.tbs_certificate.subject_public_key_info, &si.signature_algorithm, Some(h), &b, si.signature.as_bytes()))
        }
        None => signed_by(&c.tbs_certificate.subject_public_key_info, &si.signature_algorithm, Some(h), data, si.signature.as_bytes()),
    };
    if !intact {
        return bad(tr!("Signature invalide : message modifié après sa signature", "Invalid signature: message changed after it was signed"));
    }
    let l = emails(c);
    let (name, issuer) = (l.first().cloned().unwrap_or_else(|| who(&c.tbs_certificate.subject)), who(&c.tbs_certificate.issuer));
    if !l.contains(&from.to_lowercase()) {
        return bad(tr!("Message signé par {name}, et non par l'expéditeur affiché", "Message signed by {name}, not by the sender shown"));
    }
    // an old message stays valid when its certificate has expired since
    let at = attr(si, SIGNING_TIME).and_then(|v| x509_cert::time::Time::from_der(&v.to_der().ok()?).ok()).map(|t| t.to_unix_duration().as_secs() as i64).unwrap_or_else(now).min(now());
    if at < starts(c) || at > ends(c) {
        return bad(tr!("Signature faite avec un certificat expiré", "Signature made with an expired certificate"));
    }
    let chosen = c.to_der().is_ok_and(|d| db.c().query_row("SELECT chosen FROM smime_certs WHERE fpr=?", [fingerprint(&d)], |r| r.get::<_, bool>(0)).unwrap_or(false));
    if !chosen && !(for_mail(c) && trusted(c, &certs, roots, at)) {
        return bad(tr!("Message intact, mais signé avec un certificat dont l'autorité est inconnue : {issuer}", "Message intact, but signed with a certificate from an unknown authority: {issuer}"));
    }
    // now able to write back encrypted
    if ends(c) > now() {
        let _ = store(db, c, &[], false, false);
    }
    (true, tr!("Signature valide de {name} (certificat délivré par {issuer})", "Valid signature of {name} (certificate issued by {issuer})"))
}

#[cfg(test)]
mod tests;
