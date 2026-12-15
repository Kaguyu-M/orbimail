//! Against real servers (scripts/serveurs-test/lancer.sh). Run with:
//! ORBIMAIL_TEST_HOST=localhost cargo test --test serveurs -- --ignored --test-threads=1
//! Uses the system keyring, and cleans it.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use orbimail_lib::db::Db;
use orbimail_lib::engine::{Action, Engine, Sink};
use orbimail_lib::ical::{Attendee, Contact, Event, Field};
use orbimail_lib::model::*;
use orbimail_lib::{commands, dav, imap, mime, pim, pop3, reader, secrets};
use serde_json::{Value, json};
use tauri::Manager;

#[derive(Default)]
struct Log(Mutex<Vec<String>>);
impl Sink for Log {
    fn emit(&self, _: &str, _: Value) {}
    fn notify(&self, t: &str, b: &str) {
        self.0.lock().unwrap().push(format!("{t}|{b}"));
    }
}

struct Client {
    app: tauri::App<tauri::test::MockRuntime>,
    e: Arc<Engine>,
    log: Arc<Log>,
    acc: Account,
    _dir: tempfile::TempDir,
}

impl Drop for Client {
    fn drop(&mut self) {
        self.e.stop(&self.acc.id);
        let _ = secrets::delete_password(&self.acc.id);
    }
}

fn account(who: &str) -> Account {
    let host = std::env::var("ORBIMAIL_TEST_HOST").expect("ORBIMAIL_TEST_HOST");
    Account {
        id: format!("test-{}", uuid::Uuid::new_v4()),
        kind: "imap".into(),
        label: who.into(),
        name: who.into(),
        email: format!("{who}@test.lan"),
        login: format!("{who}@test.lan"),
        auth: "password".into(),
        in_host: host.clone(),
        in_port: 1143,
        in_security: "none".into(),
        smtp_host: host,
        smtp_port: 1025,
        smtp_security: "none".into(),
        enabled: true,
        save_sent: true,
        offline_days: 90,
        poll_minutes: 60,
        notify: true,
        ..Default::default()
    }
}

fn client(who: &str, prepare: impl FnOnce(&Db)) -> Client {
    let _ = env_logger::Builder::from_default_env().try_init();
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Db::open(dir.path()).unwrap());
    prepare(&db);
    let acc = account(who);
    secrets::set_password(&acc.id, "secret").unwrap();
    db.account_save(&acc).unwrap();
    let log = Arc::new(Log::default());
    let e = Engine::new(db, log.clone());
    e.start().unwrap();
    let app = tauri::test::mock_builder().build(tauri::test::mock_context(tauri::test::noop_assets())).unwrap();
    app.manage(e.clone());
    Client { app, e, log, acc, _dir: dir }
}

impl Client {
    fn s(&self) -> commands::Eng<'_> {
        self.app.state()
    }
    fn find(&self, view: &str, subject: &str) -> Option<MsgRow> {
        self.e.db.list(&ListQuery { view: Some(view.into()), limit: 500, ..Default::default() }).unwrap().rows.into_iter().find(|m| m.subject == subject)
    }
    async fn wait(&self, view: &str, subject: &str) -> MsgRow {
        until(&format!("{} {view} {subject}", self.acc.label), 25, || self.find(view, subject).filter(|m| self.e.db.raw(m.id).unwrap().is_some())).await
    }
    fn draft(&self, to: &str, subject: &str) -> Draft {
        Draft { account_id: self.acc.id.clone(), to: vec![to.into()], subject: subject.into(), html: "<p>Bonjour é</p>".into(), ..Default::default() }
    }
    fn role(&self, r: &str) -> Folder {
        self.e.db.folder_role(&self.acc.id, r).unwrap().unwrap()
    }
}

async fn until<T>(what: &str, secs: u64, mut f: impl FnMut() -> Option<T>) -> T {
    let t = Instant::now();
    loop {
        if let Some(x) = f() {
            return x;
        }
        assert!(t.elapsed() < Duration::from_secs(secs), "timeout: {what}");
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
}

/// What the server holds, seen by a connection of its own.
async fn server(a: &Account, folder: &str) -> Vec<(i64, String, String)> {
    use futures_util::TryStreamExt;
    let mut s = imap::connect(a).await.unwrap();
    let mut v = vec![];
    if s.select(folder).await.unwrap().exists > 0 {
        let l: Vec<_> = s.uid_fetch("1:*", "(UID FLAGS BODY.PEEK[])").await.unwrap().try_collect().await.unwrap();
        for f in &l {
            v.push((i64::from(f.uid.unwrap()), format!("{:?}", f.flags().collect::<Vec<_>>()), mime::summary(f.body().unwrap()).subject));
        }
    }
    let _ = s.logout().await;
    v
}

fn act(kind: &str) -> Action {
    Action { kind: kind.into(), ..Default::default() }
}
fn uniq(s: &str) -> String {
    format!("{s} {}", &uuid::Uuid::new_v4().to_string()[..6])
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn mail_from_end_to_end() {
    let marie = client("marie", |_| {});
    let rule = uniq("Factures");
    let r2 = rule.clone();
    let paul = client("paul", move |db| {
        db.lib_save("rule", &json!({ "id": "r", "name": "R", "enabled": true, "all": true, "conds": [{ "field": "subject", "op": "contains", "value": r2 }], "actions": [{ "kind": "star" }, { "kind": "archive" }] })).unwrap();
    });
    until("inboxes", 20, || (marie.e.db.folder_role(&marie.acc.id, "sent").unwrap().is_some() && paul.e.db.folder_role(&paul.acc.id, "archive").unwrap().is_some()).then_some(())).await;
    // IDLE starts 20 s after the account
    tokio::time::sleep(Duration::from_secs(24)).await;

    // sending: attachment, hidden copy to myself, copy in Sent
    let s = uniq("Devis é");
    let mut d = marie.draft("Paul Né <paul@test.lan>", &s);
    d.bcc = vec!["marie@test.lan".into()];
    d.attachments = vec![DraftFile { name: "été.txt".into(), mime: "text/plain".into(), data: "Ym9uam91cg==".into(), ..Default::default() }];
    let t = Instant::now();
    marie.e.queue(&d, 0).unwrap();
    let got = paul.wait("inbox", &s).await;
    println!("sent to received (IDLE): {:?}", t.elapsed());
    assert!(t.elapsed() < Duration::from_secs(8), "IDLE does not work");
    assert!(got.has_attach && !got.seen);
    let raw = paul.e.raw(got.id).await.unwrap();
    assert!(!String::from_utf8_lossy(&raw).to_lowercase().contains("bcc:"));
    assert_eq!(mime::attachment_data(&raw, 0).unwrap().0.name, "été.txt");
    marie.wait("inbox", &s).await; // the hidden copy arrived
    let sent = until("sent copy confirmed", 20, || marie.find("sent", &s).filter(|m| m.uid > 0)).await;
    assert_eq!(server(&marie.acc, "Sent").await.iter().filter(|m| m.2 == s).count(), 1);
    assert!(paul.log.0.lock().unwrap().iter().any(|n| n.contains(&s)), "no notification");

    // answer: conversation, "answered" mark on the server
    let mut d = commands::draft_from(paul.s(), got.id, "replyall".into()).await.unwrap();
    assert_eq!((d.to.len(), d.cc.len(), d.in_reply_to.as_str()), (1, 0, got.mid.as_str()));
    assert!(d.html.contains("Bonjour é"));
    d.html = format!("<p>D'accord</p>{}", d.html);
    paul.e.queue(&d, 0).unwrap();
    let back = marie.wait("inbox", &format!("Re: {s}")).await;
    assert_eq!(back.thread, sent.thread);
    until("answered", 15, || paul.e.db.msg(got.id).unwrap().answered.then_some(())).await;

    // flags and tag, seen by another client
    let ids = [got.id];
    for k in ["read", "star"] {
        paul.e.act(&ids, &act(k)).await.unwrap();
    }
    paul.e.act(&ids, &Action { tag: 1, ..act("tag") }).await.unwrap();
    tokio::time::sleep(Duration::from_secs(3)).await;
    let f = server(&paul.acc, "INBOX").await.into_iter().find(|m| m.2 == s).unwrap().1;
    for x in ["Seen", "Flagged", "Answered", "$label1"] {
        assert!(f.to_lowercase().contains(&x.to_lowercase()), "{x} in {f}");
    }
    let other = client("paul", |_| {});
    let m = other.wait("inbox", &s).await;
    assert!(m.seen && m.flagged && m.answered && m.tags == [1], "{m:?}");

    // moves, one right after the other, then the trash and the final deletion
    let local = other.e.db.folders(Some(&other.acc.id)).unwrap().len();
    let dossier = uniq("Été & co");
    commands::folder_create(other.s(), other.acc.id.clone(), None, dossier.clone()).await.unwrap();
    let f = other.e.db.folders(Some(&other.acc.id)).unwrap();
    assert_eq!(f.len(), local + 1);
    let f = f.into_iter().find(|f| f.name == dossier).unwrap();
    other.e.act(&[m.id], &Action { folder_id: f.id, ..act("move") }).await.unwrap();
    other.e.act(&[m.id], &act("archive")).await.unwrap();
    until("in Archive on the server", 15, || other.e.db.msg(m.id).ok().filter(|x| x.uid > 0 && x.folder_id == other.role("archive").id)).await;
    assert!(server(&other.acc, "Archive").await.iter().any(|x| x.2 == s));
    assert!(!server(&other.acc, "INBOX").await.iter().any(|x| x.2 == s));
    other.e.act(&[m.id], &act("trash")).await.unwrap();
    until("in the trash", 15, || other.e.db.msg(m.id).ok().filter(|x| x.uid > 0 && x.folder_id == other.role("trash").id)).await;
    other.e.act(&[m.id], &act("trash")).await.unwrap();
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(!server(&other.acc, "Trash").await.iter().any(|x| x.2 == s));
    assert!(other.e.db.msg(m.id).is_err());
    // the first client learns it
    paul.e.wake(&paul.acc.id, None, true);
    until("deletion learnt", 15, || paul.e.db.msg(got.id).is_err().then_some(())).await;
    commands::folder_rename(other.s(), f.id, format!("{dossier} 2")).await.unwrap();
    commands::folder_delete(other.s(), f.id).await.unwrap();
    assert_eq!(other.e.db.folders(Some(&other.acc.id)).unwrap().len(), local);

    // rule on arrival
    marie.e.queue(&marie.draft("paul@test.lan", &rule), 0).unwrap();
    let m = until("rule", 25, || paul.find("archive", &rule).filter(|m| m.uid > 0)).await;
    assert!(m.flagged);

    // mass mail, undo, delayed
    let mut d = marie.draft("Paul Né <paul@test.lan>", &uniq("Pour {{prénom}}"));
    d.to.push("marie@test.lan".into());
    d.mass = true;
    let g = marie.e.queue(&d, 30).unwrap();
    assert_eq!(marie.e.outbox().unwrap().len(), 2);
    assert!(marie.e.unsend(&g).unwrap().unwrap().mass);
    assert!(marie.e.outbox().unwrap().is_empty());
    marie.e.queue(&d, 0).unwrap();
    paul.wait("inbox", &d.subject.replace("{{prénom}}", "Paul")).await;

    // refused recipient: kept as an error, not sent again and again
    marie.e.queue(&marie.draft("marie@test.lan", &uniq("x")), 0).unwrap();

    // draft on the server, taken again elsewhere, sent: it disappears
    let s = uniq("Brouillon");
    let mut d = marie.draft("paul@test.lan", &s);
    d.id = "d1".into();
    d.bcc = vec!["marie@test.lan".into()];
    commands::draft_close(marie.s(), d, true).await.unwrap();
    let m = until("draft on the server", 15, || marie.find("drafts", &s).filter(|m| m.uid > 0)).await;
    let d = commands::draft_from(marie.s(), m.id, "edit".into()).await.unwrap();
    assert_eq!((d.to.len(), d.bcc.len(), d.server_draft), (1, 1, Some(m.id)));
    marie.e.queue(&d, 0).unwrap();
    paul.wait("inbox", &s).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(!server(&marie.acc, "Drafts").await.iter().any(|x| x.2 == s));

    // invitation, answer, cancellation
    let title = uniq("Réunion");
    let cal = dav::cals(&marie.e.db).unwrap()[0].id;
    let start = orbimail_lib::db::now() + 86400;
    let ev = Event { cal_id: cal, title: title.clone(), start, end: start + 3600, attendees: vec![Attendee { name: "Paul".into(), email: "paul@test.lan".into(), ..Default::default() }], ..Default::default() };
    let id = pim::event_save(marie.s(), ev, 0, true).await.unwrap();
    let inv = until("invitation", 25, || paul.e.db.list(&ListQuery { view: Some("inbox".into()), search: format!("subject:\"{title}\""), ..Default::default() }).unwrap().rows.into_iter().find(|m| paul.e.db.raw(m.id).unwrap().is_some())).await;
    assert_eq!(reader::read(&paul.e.db, inv.id, false).await.unwrap().invite.unwrap()["method"], "REQUEST");
    pim::invite_answer(paul.s(), inv.id, "ACCEPTED".into(), dav::cals(&paul.e.db).unwrap()[0].id).await.unwrap();
    assert!(pim::events(paul.s(), start - 10, start + 10).await.unwrap().iter().any(|x| x.title == title));
    let rep = marie.wait("inbox", &format!("Accepté : {title}")).await;
    pim::invite_answer(marie.s(), rep.id, String::new(), 0).await.unwrap();
    assert_eq!(pim::event_get(marie.s(), id).await.unwrap().attendees[0].status, "ACCEPTED");
    pim::event_delete(marie.s(), id, 0, true).await.unwrap();
    let c = until("cancellation", 25, || paul.e.db.list(&ListQuery { view: Some("inbox".into()), search: format!("subject:Annulé subject:\"{title}\""), ..Default::default() }).unwrap().rows.into_iter().find(|m| paul.e.db.raw(m.id).unwrap().is_some())).await;
    pim::invite_answer(paul.s(), c.id, String::new(), 0).await.unwrap();
    assert!(pim::events(paul.s(), start - 10, start + 10).await.unwrap().is_empty());
}

/// A message that arrives after the first synchronisation, before IDLE is listening.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn mail_before_idle() {
    let marie = client("marie", |_| {});
    let paul = client("paul", |_| {});
    let t = Instant::now();
    until("inboxes", 15, || [&marie, &paul].iter().all(|c| c.e.db.folder_role(&c.acc.id, "sent").unwrap().is_some()).then_some(())).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    let s = uniq("Avant la surveillance");
    marie.e.queue(&marie.draft("paul@test.lan", &s), 0).unwrap();
    until("delivered", 10, || marie.e.outbox().unwrap().is_empty().then_some(())).await;
    assert!(t.elapsed() < Duration::from_secs(18), "too late to test anything");
    paul.wait("inbox", &s).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn wrong_password_and_pop3() {
    let mut a = account("marie");
    secrets::set_password(&a.id, "faux").unwrap();
    let r = imap::connect(&a).await.err().map(|e| e.kind());
    let r2 = Engine::check_smtp(&a).await.err();
    println!("{r2:?}");
    let r2 = r2.map(|e| e.kind());
    secrets::set_password(&a.id, "secret").unwrap();
    let ok = Engine::check_smtp(&a).await;
    a.kind = "pop3".into();
    a.in_port = 1110;
    let p = pop3::check(&a).await;
    let _d = tempfile::tempdir().unwrap();
    let store = Db::open(_d.path()).unwrap();
    store.account_save(&a).unwrap();
    let n = pop3::sync(&store, &a).await;
    let again = pop3::sync(&store, &a).await;
    secrets::delete_password(&a.id).unwrap();
    assert_eq!((r, r2), (Some("auth"), Some("auth")));
    ok.unwrap();
    p.unwrap();
    n.unwrap();
    let total = store.folder_role(&a.id, "inbox").unwrap().unwrap().total;
    println!("pop3: {total} messages");
    assert!(total > 0);
    assert!(again.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn calendars_and_contacts() {
    let host = std::env::var("ORBIMAIL_TEST_HOST").unwrap();
    let url = format!("http://{host}:5232/");
    let a = client("marie", |_| {});
    let b = client("marie", |_| {});
    for c in [&a, &b] {
        assert_eq!(pim::dav_discover(c.s(), c.acc.id.clone(), url.clone()).await.unwrap(), 2);
        assert_eq!(pim::dav_discover(c.s(), c.acc.id.clone(), url.clone()).await.unwrap(), 0);
    }
    let cal = |c: &Client, n: &str| dav::cals(&c.e.db).unwrap().into_iter().find(|x| x.name == n).unwrap().id;
    let start = (orbimail_lib::db::now() / 3600 + 24) * 3600;
    let title = uniq("Séance");
    let id = pim::event_save(a.s(), Event { cal_id: cal(&a, "Bureau"), title: title.clone(), start, end: start + 3600, rrule: "FREQ=DAILY;COUNT=5".into(), reminders: vec![10], ..Default::default() }, 0, false).await.unwrap();
    let k = Contact { cal_id: cal(&a, "Clients"), name: "Zoé Né".into(), first: "Zoé".into(), last: "Né".into(), emails: vec![Field { kind: "work".into(), value: "zoe@test.lan".into() }], ..Default::default() };
    let kid = pim::contact_save(a.s(), k).await.unwrap();
    a.e.sync_dav(None).await;
    b.e.sync_dav(None).await;
    let mine = |v: Vec<Event>| v.into_iter().filter(|e| e.title == title).collect::<Vec<_>>();
    let seen = mine(pim::events(b.s(), start - 1, start + 10 * 86400).await.unwrap());
    assert_eq!((seen.len(), seen[0].start, seen[0].reminders.clone()), (5, start, vec![10]));
    let kb = pim::contacts(b.s()).await.unwrap().into_iter().find(|k| k.name == "Zoé Né").unwrap();
    assert_eq!(kb.emails[0].value, "zoe@test.lan");
    // the other client takes one date out, then the first one sees it
    pim::event_delete(b.s(), seen[0].id, start + 86400, false).await.unwrap();
    b.e.sync_dav(None).await;
    a.e.sync_dav(None).await;
    assert_eq!(mine(pim::events(a.s(), start - 1, start + 10 * 86400).await.unwrap()).len(), 4);
    // errors are said, not hidden
    assert!(dav::cals(&a.e.db).unwrap().iter().all(|c| c.error.is_empty()));
    pim::event_delete(a.s(), id, 0, false).await.unwrap();
    pim::contact_delete(a.s(), vec![kid]).await.unwrap();
    a.e.sync_dav(None).await;
    b.e.sync_dav(None).await;
    assert!(mine(pim::events(b.s(), start - 1, start + 10 * 86400).await.unwrap()).is_empty());
    assert!(!pim::contacts(b.s()).await.unwrap().iter().any(|k| k.name == "Zoé Né"));
    // completion and search of a person
    assert!(commands::addr_complete(b.s(), "zoé".into()).await.unwrap().is_empty());
}
