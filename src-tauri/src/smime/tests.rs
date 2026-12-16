use std::path::Path;
use std::process::Command;
use std::str::FromStr;
use std::time::Duration;

use der::asn1::Ia5String;
use der::pem::LineEnding;
use rsa::pkcs8::EncodePrivateKey;
use x509_cert::builder::{Builder, CertificateBuilder, Profile};
use x509_cert::name::Name;
use x509_cert::serial_number::SerialNumber;
use x509_cert::time::Validity;

use super::*;

struct Authority {
    key: p256::ecdsa::SigningKey,
    cert: Certificate,
}

fn deliver(profile: Profile, serial: u8, name: &str, mail: Option<&str>, key: SubjectPublicKeyInfoOwned, by: &p256::ecdsa::SigningKey) -> Certificate {
    let mut b = CertificateBuilder::new(profile, SerialNumber::from(serial), Validity::from_now(Duration::from_secs(86400)).unwrap(), Name::from_str(name).unwrap(), key, by).unwrap();
    if let Some(m) = mail {
        b.add_extension(&SubjectAltName(vec![GeneralName::Rfc822Name(Ia5String::new(m).unwrap())])).unwrap();
        b.add_extension(&ExtendedKeyUsage(vec![EMAIL_PROTECTION])).unwrap();
    }
    b.build::<p256::ecdsa::DerSignature>().unwrap()
}

fn authority(name: &str, by: Option<&Authority>) -> Authority {
    let key = p256::ecdsa::SigningKey::random(&mut OsRng);
    let spki = SubjectPublicKeyInfoOwned::from_key(*key.verifying_key()).unwrap();
    let cert = match by {
        None => deliver(Profile::Root, 1, name, None, spki, &key),
        Some(a) => deliver(Profile::SubCA { issuer: a.cert.tbs_certificate.subject.clone(), path_len_constraint: Some(0) }, 2, name, None, spki, &a.key),
    };
    Authority { key, cert }
}

fn person(mail: &str, serial: u8, by: &Authority) -> (RsaPrivateKey, Certificate) {
    let k = RsaPrivateKey::new(&mut OsRng, 2048).unwrap();
    let p = Profile::Leaf { issuer: by.cert.tbs_certificate.subject.clone(), enable_key_agreement: false, enable_key_encipherment: true };
    let c = deliver(p, serial, &format!("CN={mail}"), Some(mail), SubjectPublicKeyInfoOwned::from_key(k.to_public_key()).unwrap(), &by.key);
    (k, c)
}

fn read(p7: &[u8]) -> ContentInfo {
    ContentInfo::from_der(&to_der(p7).unwrap()).unwrap()
}

/// The same as [`open`], the key being given instead of taken from the keyring.
fn unlock(p7: &[u8], c: &Certificate, k: &RsaPrivateKey) -> AppResult<Vec<u8>> {
    let own = [Own { fpr: String::new(), cert: c.clone(), chain: vec![] }];
    let key = |_: &str| Ok(Key::Rsa(Box::new(k.clone())));
    let ci = read(p7);
    if ci.content_type == AUTH_ENVELOPED {
        let e: AuthEnveloped = ci.content.decode_as()?;
        return decrypt_auth(&e, &content_key(&e.recipients, &own, &key)?);
    }
    let e: EnvelopedData = ci.content.decode_as()?;
    decrypt(&e.encrypted_content, &content_key(&e.recip_infos, &own, &key)?)
}

#[test]
fn signature_chain_and_encryption() {
    let (_d, db) = crate::db::tests::tmp();
    let root = authority("CN=Racine", None);
    let mid = authority("CN=Intermediaire", Some(&root));
    let (jk, jc) = person("jean@smime.test", 10, &mid);
    let (mk, mc) = person("marie@smime.test", 11, &mid);
    let (roots, text) = ([root.cert.clone()], b"Content-Type: text/plain\r\n\r\nbonjour".as_slice());

    let sig = signature(&Key::Rsa(Box::new(jk)), &jc, std::slice::from_ref(&mid.cert), text).unwrap();
    let s: SignedData = read(&sig).content.decode_as().unwrap();
    let (ok, info) = check_with(&db, &s, text, "Jean@smime.test", &roots);
    assert!(ok, "{info}");
    // learnt from the signature: able to write back
    assert!(has_cert(&db, "jean@smime.test") && !has_cert(&db, "marie@smime.test"));
    assert!(!check_with(&db, &s, b"Content-Type: text/plain\r\n\r\nbonsoir", "jean@smime.test", &roots).0);
    assert!(!check_with(&db, &s, text, "marie@smime.test", &roots).0);
    // unknown authority, or intermediate certificate missing
    assert!(!check_with(&db, &s, text, "jean@smime.test", &[]).0);
    let alone = signature(&Key::Rsa(Box::new(mk.clone())), &mc, &[], text).unwrap();
    let alone: SignedData = read(&alone).content.decode_as().unwrap();
    assert!(!check_with(&db, &alone, text, "marie@smime.test", &roots).0);
    // ...unless the user gave this certificate
    store(&db, &mc, &[], false, true).unwrap();
    assert!(check_with(&db, &alone, text, "marie@smime.test", &[]).0);

    // somebody who is not an authority cannot deliver certificates
    let pk = p256::ecdsa::SigningKey::random(&mut OsRng);
    let leaf = Profile::Leaf { issuer: mid.cert.tbs_certificate.subject.clone(), enable_key_agreement: false, enable_key_encipherment: false };
    let pirate = deliver(leaf, 12, "CN=pirate", Some("pirate@smime.test"), SubjectPublicKeyInfoOwned::from_key(*pk.verifying_key()).unwrap(), &mid.key);
    let (fk, forged) = person("chef@smime.test", 13, &Authority { key: pk, cert: pirate.clone() });
    let s = signature(&Key::Rsa(Box::new(fk)), &forged, &[pirate, mid.cert.clone()], text).unwrap();
    let s: SignedData = read(&s).content.decode_as().unwrap();
    let (ok, info) = check_with(&db, &s, text, "chef@smime.test", &roots);
    assert!(!ok && !has_cert(&db, "chef@smime.test"), "{info}");

    let e = envelope(&[jc, mc.clone()], text).unwrap();
    assert_eq!(unlock(&e, &mc, &mk).unwrap(), text);
    let (xk, xc) = person("autre@smime.test", 14, &mid);
    assert!(unlock(&e, &xc, &xk).is_err());
}

#[test]
fn written_in_ber() {
    // what is DER keeps its bytes
    let d = [0x30, 0x06, 0x02, 0x01, 0x05, 0x04, 0x01, 0xAA];
    assert_eq!(to_der(&d).unwrap(), d);
    // unknown lengths, string in two pieces
    let b = [0x30, 0x80, 0x02, 0x01, 0x05, 0x24, 0x80, 0x04, 0x01, 0xAA, 0x04, 0x02, 0xBB, 0xCC, 0, 0, 0, 0];
    assert_eq!(to_der(&b).unwrap(), [0x30, 0x08, 0x02, 0x01, 0x05, 0x04, 0x03, 0xAA, 0xBB, 0xCC]);
    for bad in [&[][..], &[0x30], &[0x30, 0x80], &[0x30, 0x05, 0x02], &[0x30, 0x85, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF], &[0x30, 0x80].repeat(5000), &[0x1F, 0xFF]] {
        assert!(to_der(bad).is_err());
    }
}

fn openssl() -> Option<&'static str> {
    ["openssl", "C:/Program Files/Git/usr/bin/openssl.exe", "C:/Program Files/Git/mingw64/bin/openssl.exe"].into_iter().find(|p| Command::new(p).arg("version").output().is_ok_and(|o| o.status.success()))
}

fn run(bin: &str, dir: &Path, args: &[&str]) -> Vec<u8> {
    let o = Command::new(bin).current_dir(dir).args(args).output().unwrap();
    assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
    o.stdout
}

/// Both directions with OpenSSL, when it is there.
#[test]
fn with_openssl() {
    let Some(bin) = openssl() else { return };
    let (_d, db) = crate::db::tests::tmp();
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    let put = |n: &str, b: &[u8]| std::fs::write(dir.join(n), b).unwrap();
    let get = |n: &str| std::fs::read(dir.join(n)).unwrap();
    let root = authority("CN=Racine", None);
    let (k, c) = person("jean@smime.test", 10, &root);
    let text = b"Content-Type: text/plain\r\n\r\nbonjour\r\n".as_slice();
    let pem = |c: &Certificate| der::EncodePem::to_pem(c, LineEnding::LF).unwrap();
    put("cle.pem", k.to_pkcs8_pem(LineEnding::LF).unwrap().as_bytes());
    put("jean.pem", pem(&c).as_bytes());
    put("racine.pem", pem(&root.cert).as_bytes());
    put("texte", text);

    // theirs, read here
    let algs: [&[&str]; 4] = [&["-aes256", "-stream"], &["-aes128"], &["-des3"], &["-aes-256-gcm"]];
    for a in algs {
        let cmd = [&["cms", "-encrypt", "-binary", "-in", "texte", "-outform", "DER", "-out", "c.p7m"], a, &["jean.pem"]].concat();
        run(bin, dir, &cmd);
        assert_eq!(unlock(&get("c.p7m"), &c, &k).unwrap(), text, "{a:?}");
    }
    for md in ["sha1", "sha256"] {
        let (o, m) = (format!("rsa_oaep_md:{md}"), format!("rsa_mgf1_md:{md}"));
        run(bin, dir, &["cms", "-encrypt", "-binary", "-aes256", "-in", "texte", "-outform", "DER", "-out", "c.p7m", "-recip", "jean.pem", "-keyopt", "rsa_padding_mode:oaep", "-keyopt", &o, "-keyopt", &m]);
        assert_eq!(unlock(&get("c.p7m"), &c, &k).unwrap(), text, "{md}");
    }
    let sigs: [(&[&str], bool); 6] = [
        (&["-md", "sha256"], true),
        (&["-md", "sha512", "-stream"], true),
        (&["-md", "sha384", "-noattr"], true),
        (&["-md", "sha256", "-keyopt", "rsa_padding_mode:pss"], true),
        (&["-md", "sha256", "-keyid"], true),
        (&["-md", "sha1"], false),
    ];
    for (a, good) in sigs {
        run(bin, dir, &[&["cms", "-sign", "-binary", "-in", "texte", "-nodetach", "-outform", "DER", "-out", "s.p7s", "-signer", "jean.pem", "-inkey", "cle.pem"], a].concat());
        let s: SignedData = read(&get("s.p7s")).content.decode_as().unwrap();
        let (ok, info) = check_with(&db, &s, s.encap_content_info.econtent.as_ref().unwrap().value(), "jean@smime.test", std::slice::from_ref(&root.cert));
        assert_eq!(ok, good, "{a:?}: {info}");
    }
    // whole messages, text beside the signature or inside it
    store(&db, &c, &[], false, true).unwrap();
    for kind in [&[][..], &["-nodetach"], &["-nodetach", "-stream"]] {
        run(bin, dir, &[&["cms", "-sign", "-in", "texte", "-out", "m.eml", "-signer", "jean.pem", "-inkey", "cle.pem", "-from", "jean@smime.test", "-to", "marie@smime.test", "-subject", "s"], kind].concat());
        // OpenSSL writes \r\r\n on Windows
        let eml = String::from_utf8(get("m.eml")).unwrap().replace("\r\r\n", "\r\n");
        let r = crate::reader::open(&db, eml.as_bytes()).unwrap();
        assert!(r.ok && r.smime && r.kind == "signed", "{kind:?}: {}", r.info);
        let m = mail_parser::MessageParser::default().parse(&r.raw).unwrap();
        assert_eq!((m.body_text(0).unwrap().trim(), m.subject()), ("bonjour", Some("s")), "{kind:?}");
        let forged = eml.replace("From: jean@", "From: marie@").into_bytes();
        assert!(!crate::reader::open(&db, &forged).unwrap().ok);
    }

    // ours, read there
    put("n.p7m", &envelope(std::slice::from_ref(&c), text).unwrap());
    assert_eq!(run(bin, dir, &["cms", "-decrypt", "-binary", "-inform", "DER", "-in", "n.p7m", "-recip", "jean.pem", "-inkey", "cle.pem"]), text);
    put("n.p7s", &signature(&Key::Rsa(Box::new(k.clone())), &c, &[], text).unwrap());
    run(bin, dir, &["cms", "-verify", "-binary", "-inform", "DER", "-in", "n.p7s", "-content", "texte", "-CAfile", "racine.pem", "-purpose", "smimesign"]);

    // certificate files, recent and old protections. The phrase by a file: Windows would change the
    // accent on the command line.
    put("phrase", "e\u{e9}".as_bytes());
    for old in [&[][..], &["-certpbe", "PBE-SHA1-3DES", "-keypbe", "PBE-SHA1-3DES", "-macalg", "sha1"][..]] {
        run(bin, dir, &[&["pkcs12", "-export", "-in", "jean.pem", "-inkey", "cle.pem", "-certfile", "racine.pem", "-passout", "file:phrase", "-out", "j.p12"], old].concat());
        let (der, mine, others) = read_p12(&get("j.p12"), "e\u{e9}").unwrap();
        assert!(mine == c && others == [root.cert.clone()] && matches!(Key::read(&der), Ok(Key::Rsa(x)) if *x == k));
        assert!(matches!(read_p12(&get("j.p12"), "faux"), Err(AppError::Auth(_))));
    }
    run(bin, dir, &["crl2pkcs7", "-nocrl", "-certfile", "jean.pem", "-outform", "DER", "-out", "j.p7b"]);
    for f in ["jean.pem", "j.p7b"] {
        db.c().execute("DELETE FROM smime_certs", []).unwrap();
        assert_eq!(import(&db, &get(f), "").unwrap(), 1);
        assert!(has_cert(&db, "jean@smime.test"));
    }
    let l = list(&db).unwrap();
    assert!(!l[0].secret && l[0].issuer == "Racine");
    assert_eq!(import(&db, export(&db, &l[0].fpr).unwrap().as_bytes(), "").unwrap(), 1);
}

/// Whole messages, keys in the system keyring.
#[test]
#[ignore = "writes to the system keyring"]
fn whole_messages() {
    use crate::model::*;
    let Some(bin) = openssl() else { return };
    let (_d, db) = crate::db::tests::tmp();
    let d = tempfile::tempdir().unwrap();
    let root = authority("CN=Racine", None);
    for (i, mail) in ["jean@smime.test", "marie@smime.test"].into_iter().enumerate() {
        let (k, c) = person(mail, 20 + i as u8, &root);
        std::fs::write(d.path().join("cle.pem"), k.to_pkcs8_pem(LineEnding::LF).unwrap().as_bytes()).unwrap();
        std::fs::write(d.path().join("cert.pem"), der::EncodePem::to_pem(&c, LineEnding::LF).unwrap()).unwrap();
        run(bin, d.path(), &["pkcs12", "-export", "-in", "cert.pem", "-inkey", "cle.pem", "-passout", "pass:essai", "-out", "c.p12"]);
        assert_eq!(import(&db, &std::fs::read(d.path().join("c.p12")).unwrap(), "essai").unwrap(), 1);
    }
    let acc = Account { name: "Jean".into(), email: "jean@smime.test".into(), ..Default::default() };
    let file = DraftFile { name: "é.txt".into(), mime: "text/plain".into(), data: B64.encode("piece"), ..Default::default() };
    let to = vec!["marie@smime.test".to_string()];
    for files in [vec![], vec![file]] {
        let d = Draft { to: to.clone(), subject: "s".into(), html: "<p>Très <b>secret</b></p>".into(), attachments: files.clone(), ..Default::default() };
        for (enc, signed) in [(true, false), (true, true), (false, true)] {
            let (raw, _) = crate::mime::build(&d, &acc, false, Some(&|b| wrap(&db, "jean@smime.test", &to, enc, signed, b))).unwrap();
            assert_eq!(String::from_utf8_lossy(&raw).contains("secret"), !enc);
            let r = crate::reader::open(&db, &raw).unwrap();
            assert!(String::from_utf8_lossy(&r.raw).contains("secret"), "{enc} {signed}: {}", r.info);
            assert_eq!(r.ok, signed, "{enc} {signed}: {}", r.info);
            assert_eq!(r.kind, ["", "encrypted", "signed", "both"][usize::from(enc) + 2 * usize::from(signed)]);
            let m = mail_parser::MessageParser::default().parse(&r.raw).unwrap();
            assert_eq!(m.attachments().filter(|a| mail_parser::MimeHeaders::attachment_name(*a) == Some("é.txt")).count(), files.len());
            if !enc {
                let bad = String::from_utf8_lossy(&raw).replace("secret", "secreT").into_bytes();
                assert!(!crate::reader::open(&db, &bad).unwrap().ok);
            }
        }
    }
    for c in list(&db).unwrap() {
        delete(&db, &c.fpr).unwrap();
    }
}
