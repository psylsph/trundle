//! Against a pretend Google on this computer: no test goes near the real one.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex as SyncMutex};

use serde_json::{Value, json};

use super::*;
use crate::sha256;
use crate::sync::{Held, Item, back_up, restore, sums};

struct Asked {
    method: String,
    path: String,
    query: HashMap<String, String>,
    bearer: Option<String>,
    body: Vec<u8>,
}

#[derive(Default)]
struct Pretend {
    /// As Google lists them, and what they hold.
    files: Vec<(Value, Vec<u8>)>,
    /// Uploads begun: the file's place in `files`, or what it will be.
    begun: Vec<Result<usize, Value>>,
    /// Answers to give before any proper one, to requests other than for tokens.
    first: VecDeque<(u16, Value)>,
    /// Cut off this many uploads part of the way.
    cut: usize,
    tokens_given: usize,
    page_size: usize,
    scope: String,
    signed_out: bool,
    last_form: HashMap<String, String>,
}

type Shared = Arc<SyncMutex<Pretend>>;
type Answer = (u16, Option<String>, Vec<u8>);

impl Pretend {
    fn answer(&mut self, at: &str, asked: &Asked) -> Option<Answer> {
        let ok = |v: Value| Some((200, None, v.to_string().into_bytes()));
        if asked.path == "/token" {
            self.last_form = Url::parse(&format!(
                "http://x/?{}",
                String::from_utf8_lossy(&asked.body)
            ))
            .unwrap()
            .query_pairs()
            .into_owned()
            .collect();
            if self.signed_out {
                let no = json!({ "error": "invalid_grant" }).to_string();
                return Some((400, None, no.into_bytes()));
            }
            self.tokens_given += 1;
            return ok(json!({ "access_token": format!("t{}", self.tokens_given),
                "expires_in": 3600, "refresh_token": "lasting", "scope": self.scope }));
        }
        if asked.bearer != Some(format!("t{}", self.tokens_given)) {
            return Some((401, None, b"{}".to_vec()));
        }
        if let Some((status, body)) = self.first.pop_front() {
            return Some((status, None, body.to_string().into_bytes()));
        }
        let id = asked.path.rsplit('/').next().unwrap();
        let place = self.files.iter().position(|(f, _)| f["id"] == id);
        match (asked.method.as_str(), asked.path.as_str()) {
            ("GET", "/files") => {
                let from: usize = asked
                    .query
                    .get("pageToken")
                    .map_or(0, |t| t.parse().unwrap());
                let to = (from + self.page_size).min(self.files.len());
                let files: Vec<_> = self.files[from..to].iter().map(|(f, _)| f).collect();
                let next = (to < self.files.len()).then(|| to.to_string());
                ok(json!({ "files": files, "nextPageToken": next }))
            }
            ("GET", _) => Some((200, None, self.files[place?].1.clone())),
            ("POST", "/files") => {
                let about = serde_json::from_slice(&asked.body).unwrap();
                ok(json!({ "id": self.add(about, &[]) }))
            }
            ("POST" | "PATCH", _) => {
                assert_eq!(asked.query["uploadType"], "resumable");
                self.begun.push(match place {
                    Some(i) => Ok(i),
                    None => Err(serde_json::from_slice(&asked.body).unwrap()),
                });
                let to = format!("{at}/session/{}", self.begun.len() - 1);
                Some((200, Some(to), Vec::new()))
            }
            ("PUT", _) => {
                if self.cut > 0 {
                    self.cut -= 1;
                    return None;
                }
                let bytes = &asked.body;
                match self.begun[id.parse::<usize>().unwrap()].clone() {
                    Ok(i) => {
                        self.files[i].0["sha256Checksum"] = sha256(bytes).into();
                        self.files[i].1 = bytes.clone();
                    }
                    Err(about) => {
                        self.add(about, bytes);
                    }
                }
                ok(json!({}))
            }
            _ => Some((404, None, Vec::new())),
        }
    }

    fn add(&mut self, mut about: Value, bytes: &[u8]) -> String {
        let id = format!("f{}", self.files.len());
        about["id"] = id.clone().into();
        if about["mimeType"] != FOLDER {
            about["sha256Checksum"] = sha256(bytes).into();
        }
        about["modifiedTime"] = "2027-01-01T00:00:00.000Z".into();
        self.files.push((about, bytes.to_vec()));
        id
    }
}

async fn read(stream: &mut TcpStream) -> Option<Asked> {
    let mut all = Vec::new();
    let end = loop {
        if let Some(i) = all.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        let mut part = [0; 4096];
        let n = stream.read(&mut part).await.ok().filter(|n| *n > 0)?;
        all.extend_from_slice(&part[..n]);
    };
    let head = String::from_utf8_lossy(&all[..end]).into_owned();
    let header = |name: &str| {
        head.lines().find_map(|l| {
            let (k, v) = l.split_once(": ")?;
            k.eq_ignore_ascii_case(name).then(|| v.to_string())
        })
    };
    let length: usize = header("content-length").map_or(0, |l| l.parse().unwrap());
    let mut body = all[end..].to_vec();
    while body.len() < length {
        let mut part = [0; 4096];
        let n = stream.read(&mut part).await.ok().filter(|n| *n > 0)?;
        body.extend_from_slice(&part[..n]);
    }
    let mut first = head.split(' ');
    let method = first.next()?.to_string();
    let url = Url::parse("http://x").unwrap().join(first.next()?).unwrap();
    Some(Asked {
        method,
        path: url.path().into(),
        query: url.query_pairs().into_owned().collect(),
        bearer: header("authorization").map(|a| a.replace("Bearer ", "")),
        body,
    })
}

async fn google() -> (Endpoints, Shared) {
    let shared: Shared = Arc::new(SyncMutex::new(Pretend {
        page_size: 2,
        scope: format!("openid {SCOPE}"),
        ..Default::default()
    }));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    let endpoints = Endpoints {
        sign_in: format!("{at}/auth"),
        token: format!("{at}/token"),
        files: format!("{at}/files"),
        upload: format!("{at}/upload"),
        pause: Duration::from_millis(1),
    };
    let pretend = shared.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let Some(asked) = read(&mut stream).await else {
                continue;
            };
            let Some((status, to, body)) = pretend.lock().unwrap().answer(&at, &asked) else {
                continue;
            };
            let to = to.map_or(String::new(), |t| format!("Location: {t}\r\n"));
            let length = body.len();
            let head = format!(
                "HTTP/1.1 {status} X\r\n{to}Content-Length: {length}\r\nConnection: close\r\n\r\n"
            );
            let _ = stream.write_all(&[head.as_bytes(), &body].concat()).await;
        }
    });
    (endpoints, shared)
}

fn client() -> Client {
    Client {
        id: "id".into(),
        secret: "not so secret".into(),
    }
}

fn drive(google: Endpoints) -> Drive {
    Drive::new(google, client(), "lasting".into()).unwrap()
}

fn items() -> Vec<Item> {
    let item = |kind, name: &str, text: &str| Item {
        kind,
        name: name.into(),
        held: Held::Bytes(text.into()),
    };
    vec![
        item(Kind::Ride, "1.ride", "one"),
        item(Kind::Ride, "2.ride", "two"),
        item(Kind::Route, "Loop.gpx", "loop"),
        item(Kind::Settings, "settings-a.json", "{}"),
    ]
}

fn no(status: u16, reason: &str) -> (u16, Value) {
    let error = json!({ "errors": [{ "reason": reason }], "message": "words" });
    (status, json!({ "error": error }))
}

#[tokio::test]
async fn files_go_into_folders_and_come_back() {
    let (endpoints, pretend) = google().await;
    let mut all = items();
    let quiet = |_: usize, _: usize| {};
    back_up(&drive(endpoints.clone()), &all, &quiet)
        .await
        .unwrap();
    {
        let files = &pretend.lock().unwrap().files;
        // The root, three folders and the four files.
        assert_eq!(files.len(), 8);
        let named = |name: &str| files.iter().find(|(f, _)| f["name"] == name).unwrap();
        let rides = &named("Rides").0;
        assert_eq!(rides["parents"][0], named("Trundle Backup").0["id"]);
        assert_eq!(named("2.ride").0["parents"][0], rides["id"]);
        assert_eq!(named("2.ride").1, b"two");
    }
    // Another time, as after a restart: only the changed settings go, in place.
    all[3].held = Held::Bytes(b"{1}".to_vec());
    back_up(&drive(endpoints.clone()), &all, &quiet)
        .await
        .unwrap();
    assert_eq!(pretend.lock().unwrap().files.len(), 8);
    let mut got = Vec::new();
    let mut keep = |r: &Remote, bytes: Vec<u8>| {
        got.push((r.name.clone(), String::from_utf8(bytes).unwrap()));
        Ok(())
    };
    let drive = drive(endpoints);
    restore(&drive, &Kind::ALL, sums(&all[..2]), &mut keep, &quiet)
        .await
        .unwrap();
    let want = [("Loop.gpx", "loop"), ("settings-a.json", "{1}")];
    assert_eq!(got, want.map(|(a, b)| (a.to_string(), b.to_string())));
}

#[tokio::test]
async fn trouble_that_passes_is_waited_out() {
    let (endpoints, pretend) = google().await;
    {
        let mut p = pretend.lock().unwrap();
        p.first = [
            no(503, ""),
            no(403, "rateLimitExceeded"),
            no(429, ""),
            // The token ran out early: another is asked for.
            (401, json!({})),
        ]
        .into();
        p.cut = 2;
    }
    let report = back_up(&drive(endpoints), &items(), &|_, _| {})
        .await
        .unwrap();
    assert_eq!((report.rides, report.routes), (2, 1));
    let p = pretend.lock().unwrap();
    assert_eq!((p.files.len(), p.tokens_given), (8, 2));
}

#[tokio::test]
async fn trouble_that_does_not_pass_says_what_it_is() {
    let (endpoints, pretend) = google().await;
    let drive = drive(endpoints.clone());
    pretend.lock().unwrap().first = [no(403, "storageQuotaExceeded")].into();
    assert_eq!(
        drive.add(Kind::Ride, "1.ride", b"1").await,
        Err(BackupError::Full)
    );
    pretend.lock().unwrap().first = [no(400, "badRequest")].into();
    assert_eq!(
        drive.list().await,
        Err(BackupError::Refused("400 words".into()))
    );
    pretend.lock().unwrap().first = (0..TRIES).map(|_| no(500, "")).collect();
    assert_eq!(drive.list().await, Err(BackupError::Offline));
    {
        let mut p = pretend.lock().unwrap();
        p.signed_out = true;
        p.first = [(401, json!({}))].into();
    }
    assert_eq!(drive.list().await, Err(BackupError::SignInAgain));
    let nowhere = Endpoints {
        token: "http://127.0.0.1:1/".into(),
        ..endpoints
    };
    let offline = Drive::new(nowhere, client(), "lasting".into()).unwrap();
    assert_eq!(offline.list().await, Err(BackupError::Offline));
}

/// What the browser does once the rider has answered Google.
fn browser(said: &'static str) -> impl FnOnce(&str) -> Result<(), String> {
    move |page: &str| {
        let asked: HashMap<_, _> = Url::parse(page)
            .unwrap()
            .query_pairs()
            .into_owned()
            .collect();
        assert_eq!(asked["scope"], SCOPE);
        let back = asked["redirect_uri"].replace("http://", "");
        let state = asked["state"].clone();
        tokio::spawn(async move {
            // Opened and never used, as browsers do.
            let _idle = TcpStream::connect(&back).await.unwrap();
            for (path, want) in [
                ("/favicon.ico".to_string(), "404"),
                ("/?state=someone-elses&code=bad".to_string(), "404"),
                (format!("/?state={state}&{said}"), "200"),
            ] {
                let mut s = TcpStream::connect(&back).await.unwrap();
                let ask = format!("GET {path} HTTP/1.1\r\nHost: {back}\r\n\r\n");
                s.write_all(ask.as_bytes()).await.unwrap();
                let mut reply = String::new();
                s.read_to_string(&mut reply).await.unwrap();
                assert!(reply.contains(want), "{path}: {reply}");
            }
        });
        Ok(())
    }
}

#[tokio::test]
async fn signing_in_gives_a_token_that_lasts() {
    let (endpoints, pretend) = google().await;
    let token = sign_in(&endpoints, &client(), browser("code=4%2Fabc")).await;
    assert_eq!(token.unwrap(), "lasting");
    let form = pretend.lock().unwrap().last_form.clone();
    assert_eq!(form["code"], "4/abc");
    assert_eq!(form["client_secret"], "not so secret");
    assert!(form["code_verifier"].len() >= 43);
}

#[tokio::test]
async fn saying_no_to_google_is_understood() {
    let (endpoints, pretend) = google().await;
    let no = sign_in(&endpoints, &client(), browser("error=access_denied")).await;
    assert_eq!(no, Err(BackupError::NotAllowed));
    // Signed in, but the box for Drive left unticked.
    pretend.lock().unwrap().scope = "openid".into();
    let unticked = sign_in(&endpoints, &client(), browser("code=1")).await;
    assert_eq!(unticked, Err(BackupError::NotAllowed));
}
