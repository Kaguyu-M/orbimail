//! Backup and restore, import (mbox, eml, ics, vcf, csv) and export.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;

use crate::dav;
use crate::db::{Db, now};
use crate::error::{AppError, AppResult};
use crate::ical::{self, Contact, Field};
use crate::migrate::Flags;
use crate::model::*;
use crate::{imap, mime};

/// Whole local store in a zip. The passwords are not in it: they stay in the system keyring.
pub fn backup(db: &Db, to: &Path) -> AppResult<()> {
    let tmp = db.dir.join(format!("copie-{}.db", uuid::Uuid::new_v4()));
    let r = (|| -> AppResult<()> {
        db.c().execute("VACUUM INTO ?", [tmp.to_string_lossy()])?;
        let part = to.with_extension("zip.part");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&part)?);
        let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).large_file(true);
        z.start_file("orbimail.db", opt)?;
        std::io::copy(&mut std::fs::File::open(&tmp)?, &mut z)?;
        z.finish()?.sync_all()?;
        std::fs::rename(&part, to)?;
        Ok(())
    })();
    let _ = std::fs::remove_file(&tmp);
    r
}

/// Prepares a restore: the copy takes the place of the store at the next start
/// (see [`apply_restore`]), never while the store is open.
pub fn prepare_restore(db: &Db, from: &Path, key: Option<&str>) -> AppResult<()> {
    use crate::vault;
    let mut z = zip::ZipArchive::new(std::fs::File::open(from)?)?;
    let mut f = z.by_name("orbimail.db").map_err(|_| AppError::Config(tr!("Ce fichier n'est pas une sauvegarde d'Orbimail.", "This file is not an Orbimail backup.")))?;
    let (part, ready) = (db.dir.join("restauration.part"), db.dir.join("restauration.part2"));
    let r = (|| -> AppResult<()> {
        std::io::copy(&mut f, &mut std::fs::File::create(&part)?)?;
        // an encrypted backup: the current key, or the recovery key of the store it comes from
        let used = match key {
            _ if !vault::is_encrypted(&part) => None,
            Some(k) => Some(vault::typed(k)?),
            None => Some(db.key().filter(|k| vault::connect(&part, Some(k)).is_ok()).ok_or_else(|| AppError::Auth(tr!("cette sauvegarde est chiffrée : donnez sa clé de secours", "this backup is encrypted: give its recovery key")))?),
        };
        let c = vault::connect(&part, used.as_ref())?;
        c.query_row("SELECT count(*) FROM kv", [], |r| r.get::<_, i64>(0)).map_err(|_| AppError::Config(tr!("Sauvegarde illisible.", "Unreadable backup.")))?;
        let mine = db.key();
        // the store stays as protected as it is now, whatever the backup was
        if used == mine {
            drop(c);
            std::fs::rename(&part, &ready)?;
        } else {
            vault::convert(&c, &ready, mine.as_ref())?;
        }
        std::fs::rename(&ready, db.dir.join("restauration.db"))?;
        Ok(())
    })();
    for p in [&part, &ready] {
        let _ = std::fs::remove_file(p);
    }
    r
}

/// At start-up, before the store is opened. The previous store is kept beside.
pub fn apply_restore(dir: &Path) -> std::io::Result<()> {
    let new = dir.join("restauration.db");
    if !new.exists() {
        return Ok(());
    }
    let cur = dir.join("orbimail.db");
    if cur.exists() {
        std::fs::rename(&cur, dir.join("orbimail-avant-restauration.db"))?;
    }
    for s in ["orbimail.db-wal", "orbimail.db-shm"] {
        let _ = std::fs::remove_file(dir.join(s));
    }
    std::fs::rename(new, cur)
}

/// Adds a message file to a folder without touching a server.
pub fn add(db: &Db, f: &Folder, raw: &[u8], flags: Flags) -> AppResult<bool> {
    let mut m = mime::summary(raw);
    if !db.by_mid(&f.account_id, &m.mid)?.iter().all(|x| x.folder_id != f.id) {
        return Ok(false);
    }
    m.uid = db.local_uid(f.id)?;
    (m.seen, m.flagged, m.answered, m.forwarded, m.draft) = (flags.seen, flags.flagged, flags.answered, flags.forwarded, flags.draft);
    if m.date <= 0 {
        m.date = now();
    }
    match db.insert(&f.account_id, f.id, &[m])?.first() {
        Some(id) => {
            imap::store_body(db, *id, raw)?;
            Ok(true)
        }
        None => Ok(false),
    }
}

/// State Mozilla programs write in the message itself; None when it was deleted (it stays in the
/// file until the folder is compacted).
pub fn mozilla(raw: &[u8]) -> Option<Flags> {
    let head = String::from_utf8_lossy(&raw[..raw.len().min(4000)]).into_owned();
    let v = head.lines().find_map(|l| l.strip_prefix("X-Mozilla-Status: ")).and_then(|v| u32::from_str_radix(v.trim(), 16).ok());
    let Some(v) = v else { return Some(Flags { seen: true, ..Default::default() }) };
    let on = |bit: u32| v & bit != 0;
    (!on(8)).then(|| Flags { seen: on(1), answered: on(2), flagged: on(4), forwarded: on(0x1000), draft: false })
}

/// Splits an mbox on its "From " lines; `each` receives every message.
pub fn mbox(r: impl Read, mut each: impl FnMut(&[u8]) -> AppResult<()>) -> AppResult<()> {
    let mut r = BufReader::new(r);
    let mut cur: Vec<u8> = vec![];
    let mut line = vec![];
    let mut blank = true;
    loop {
        line.clear();
        if r.read_until(b'\n', &mut line)? == 0 {
            break;
        }
        if blank && line.starts_with(b"From ") {
            if !cur.is_empty() {
                each(&cur)?;
                cur.clear();
            }
            blank = false;
            continue;
        }
        blank = line == b"\n" || line == b"\r\n";
        // ">From " is a quoted "From " (mboxrd)
        let quoted = line.iter().position(|&b| b != b'>').is_some_and(|i| i > 0 && line[i..].starts_with(b"From "));
        cur.extend_from_slice(if quoted { &line[1..] } else { &line });
    }
    if !cur.is_empty() {
        each(&cur)?;
    }
    Ok(())
}

/// Local account that receives the imported mail.
pub fn local_account(db: &Db) -> AppResult<Account> {
    if let Some(a) = db.accounts()?.into_iter().find(|a| a.kind == "local") {
        return Ok(a);
    }
    let a = Account { id: "local".into(), kind: "local".into(), label: tr!("Dossiers locaux", "Local folders"), color: "#62553b".into(), enabled: true, pos: 900, ..Default::default() };
    db.account_save(&a)?;
    // with its trash from the start: without one, a deletion is final
    crate::pop3::local_folders(db, &a)?;
    Ok(a)
}

/// Imports a file by its extension; gives the number of items added.
pub fn import(db: &Db, path: &Path, folder: Option<i64>, cal: Option<i64>) -> AppResult<usize> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut n = 0;
    match ext.as_str() {
        "ics" | "vcf" | "csv" => {
            let text = String::from_utf8_lossy(&std::fs::read(path)?).trim_start_matches('\u{feff}').to_string();
            let objs = if ext == "csv" { csv_contacts(&text) } else { dav::split_file(&text) };
            let all = dav::cals(db)?;
            for mut o in objs {
                let fits = |c: &&dav::Cal| !c.readonly && c.comps.contains(&o.comp);
                let c = all.iter().filter(fits).find(|c| Some(c.id) == cal).or_else(|| all.iter().filter(fits).find(|c| c.kind.starts_with("local")));
                let Some(c) = c else { continue };
                o.cal_id = c.id;
                // imported twice: replaced, not doubled
                o.id = db.c().query_row("SELECT id FROM objs WHERE cal_id=? AND uid=? AND deleted=0", rusqlite::params![c.id, o.uid], |r| r.get(0)).unwrap_or(0);
                if o.id > 0 {
                    let old = dav::obj(db, o.id)?;
                    (o.href, o.etag) = (old.href, old.etag);
                }
                dav::obj_put(db, &o, c.kind.ends_with("dav"))?;
                n += 1;
            }
        }
        _ => {
            let f = match folder {
                Some(f) => db.folder(f)?,
                None => {
                    let a = local_account(db)?;
                    let name = if ext == "eml" { tr!("Importés", "Imported") } else { stem.replace('/', "-") };
                    db.folder(db.folder_local(&a.id, &name)?)?
                }
            };
            if ext == "eml" {
                n += add(db, &f, &std::fs::read(path)?, Flags { seen: true, ..Default::default() })? as usize;
            } else {
                let mut head = [0u8; 5];
                let got = std::fs::File::open(path)?.read(&mut head)?;
                if &head[..got] != b"From " {
                    return Err(AppError::Config(tr!("Format non reconnu : mbox, eml, ics, vcf ou csv attendu.", "Unknown format: mbox, eml, ics, vcf or csv expected.")));
                }
                mbox(std::fs::File::open(path)?, |raw| {
                    if let Some(flags) = mozilla(raw) {
                        n += add(db, &f, raw, flags)? as usize;
                    }
                    Ok(())
                })?;
            }
        }
    }
    Ok(n)
}

fn csv_rows(s: &str) -> Vec<Vec<String>> {
    let first = s.lines().next().unwrap_or_default();
    let sep = [';', '\t', ','].into_iter().max_by_key(|c| first.matches(*c).count()).unwrap_or(',');
    let (mut rows, mut row, mut cell, mut q) = (vec![], vec![], String::new(), false);
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '"' if q && it.peek() == Some(&'"') => {
                cell.push('"');
                it.next();
            }
            '"' => q = !q,
            c if c == sep && !q => row.push(std::mem::take(&mut cell)),
            '\n' if !q => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            '\r' if !q => {}
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

/// Contacts of Outlook, Google, Thunderbird (column names in French or English).
fn csv_contacts(s: &str) -> Vec<dav::Obj> {
    let rows = csv_rows(s);
    let Some(head) = rows.first().map(|h| h.iter().map(|x| x.trim().to_lowercase()).collect::<Vec<_>>()) else { return vec![] };
    rows[1..]
        .iter()
        .filter_map(|r| {
            let get = |names: &[&str]| head.iter().position(|h| names.contains(&h.as_str())).and_then(|i| r.get(i)).map(|v| v.trim().to_string()).unwrap_or_default();
            let many = |parts: &[&str], not: &[&str]| -> Vec<Field> {
                head.iter()
                    .zip(r)
                    .filter(|(h, v)| !v.trim().is_empty() && parts.iter().any(|p| h.contains(p)) && !not.iter().any(|p| h.contains(p)))
                    .map(|(h, v)| Field {
                        kind: if h.contains("mobile") || h.contains("portable") { "cell" } else if h.contains("home") || h.contains("domicile") { "home" } else if h.contains("business") || h.contains("bureau") || h.contains("work") { "work" } else { "" }.into(),
                        value: v.trim().into(),
                    })
                    .collect()
            };
            let mut k = Contact {
                uid: uuid::Uuid::new_v4().to_string(),
                first: get(&["first name", "prénom", "given name"]),
                last: get(&["last name", "nom", "family name"]),
                name: get(&["name", "display name", "nom à afficher", "nom complet"]),
                org: get(&["company", "société", "organization", "organization name", "organization 1 - name"]),
                job: get(&["job title", "titre", "fonction", "organization title"]),
                note: get(&["notes", "note", "remarques"]),
                emails: many(&["e-mail", "email", "courriel", "adresse de messagerie"], &["type", "label", "name", "nom"]).into_iter().filter(|f| f.value.contains('@')).collect(),
                phones: many(&["phone", "téléphone", "mobile", "tél"], &["type", "label"]),
                ..Default::default()
            };
            if k.name.is_empty() {
                k.name = format!("{} {}", k.first, k.last).trim().to_string();
            }
            if k.name.is_empty() {
                k.name = k.emails.first().map(|e| e.value.clone()).unwrap_or_else(|| k.org.clone());
            }
            (!k.name.is_empty()).then(|| dav::Obj { uid: k.uid.clone(), comp: "VCARD".into(), raw: ical::merge_contact("", &k), ..Default::default() })
        })
        .collect()
}

/// Exports a folder as mbox, a calendar as ics, an address book as vcf.
pub fn export(db: &Db, what: &str, id: i64, to: &Path) -> AppResult<usize> {
    let mut out = std::io::BufWriter::new(std::fs::File::create(to)?);
    let mut n = 0;
    if what == "folder" {
        let ids: Vec<i64> = {
            let c = db.c();
            let mut st = c.prepare("SELECT id FROM messages WHERE folder_id=? ORDER BY date")?;
            st.query_map([id], |r| r.get(0))?.collect::<Result<_, _>>()?
        };
        for i in ids {
            let Some(raw) = db.raw(i)? else { continue };
            writeln!(out, "From - Thu Jan  1 00:00:00 1970")?;
            for l in raw.split_inclusive(|&b| b == b'\n') {
                let at = l.iter().position(|&b| b != b'>').unwrap_or(0);
                if l[at..].starts_with(b"From ") {
                    out.write_all(b">")?;
                }
                out.write_all(l)?;
            }
            out.write_all(b"\n\n")?;
            n += 1;
        }
    } else {
        let mut cal = ical::parse("BEGIN:VCALENDAR\nVERSION:2.0\nPRODID:-//Orbimail//FR\nEND:VCALENDAR").remove(0);
        for comp in ["VEVENT", "VTODO", "VCARD"] {
            for o in dav::objs(db, comp)?.into_iter().filter(|o| o.cal_id == id) {
                if comp == "VCARD" {
                    out.write_all(o.raw.as_bytes())?;
                } else {
                    cal.comps.extend(ical::parse(&o.raw).into_iter().flat_map(|c| c.comps));
                }
                n += 1;
            }
        }
        if !cal.comps.is_empty() {
            out.write_all(ical::write(&cal).as_bytes())?;
        }
    }
    out.flush()?;
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mbox_round_trip_and_backup() {
        let (d, db) = crate::db::tests::tmp();
        let f = d.path().join("Vieux courrier");
        std::fs::write(&f, "From - x\nMessage-ID: <1@a>\nSubject: Un\nX-Mozilla-Status: 0000\n\nBonjour\n>From ici\n\nFrom - y\nMessage-ID: <2@a>\nSubject: Deux\nX-Mozilla-Status: 0001\n\nSalut\n").unwrap();
        assert_eq!(import(&db, &f, None, None).unwrap(), 2);
        assert_eq!(import(&db, &f, None, None).unwrap(), 0);
        let folder = db.folders(Some("local")).unwrap().into_iter().find(|f| f.name == "Vieux courrier").unwrap();
        assert_eq!((folder.total, folder.unread), (2, 1));
        let out = d.path().join("x.mbox");
        assert_eq!(export(&db, "folder", folder.id, &out).unwrap(), 2);
        assert!(std::fs::read_to_string(&out).unwrap().contains("\n>From ici"));
        let z = d.path().join("s.zip");
        backup(&db, &z).unwrap();
        prepare_restore(&db, &z, None).unwrap();
        drop(db);
        apply_restore(d.path()).unwrap();
        assert_eq!(Db::open(d.path()).unwrap().folder(folder.id).unwrap().total, 2);
    }

    #[test]
    fn contacts_from_csv() {
        let v = csv_contacts("Prénom;Nom;Société;Adresse de messagerie;Téléphone (bureau)\nMarie;\"Curie; Sk\";Radium;marie@x.fr;01\n;;;;\n");
        assert_eq!(v.len(), 1);
        let k = ical::contact(&ical::parse(&v[0].raw)[0]);
        assert_eq!((k.last.as_str(), k.emails[0].value.as_str(), k.phones[0].kind.as_str()), ("Curie; Sk", "marie@x.fr", "work"));
    }
}
