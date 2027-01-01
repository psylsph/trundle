//! Google Drive: signing in through the browser, and its files.
//!
//! Sign-in is Google's for desktop apps: the browser comes back to a port on
//! this computer, with PKCE. Trundle asks only for `drive.file`, which shows it the
//! files it made and nothing else in the rider's Drive.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use reqwest::{Method, RequestBuilder, Response, StatusCode, Url};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Mutex, mpsc};
use tokio::task::JoinSet;

use crate::{BackupError, Cloud, Kind, Remote};

const USER_AGENT: &str = concat!("Trundle/", env!("CARGO_PKG_VERSION"));
const SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
const ROOT: &str = "Trundle Backup";
const FOLDER: &str = "application/vnd.google-apps.folder";
/// Goes at one request before giving up.
const TRIES: u32 = 4;
/// How long the rider has to sign in.
const SIGN_IN: Duration = Duration::from_secs(600);
/// A browser sends far less than this.
const LONGEST_REQUEST: usize = 16 * 1024;

/// What Google knows Trundle by. Its "secret" protects nothing in an app
/// anyone can download, but Google insists on it.
#[derive(Clone)]
pub struct Client {
    pub id: String,
    pub secret: String,
}

/// Where Google is; tests put a pretend one here.
#[derive(Clone)]
pub struct Endpoints {
    pub sign_in: String,
    pub token: String,
    pub files: String,
    pub upload: String,
    /// The first wait before trying again; each one after is twice as long.
    pub pause: Duration,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            sign_in: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token: "https://oauth2.googleapis.com/token".into(),
            files: "https://www.googleapis.com/drive/v3/files".into(),
            upload: "https://www.googleapis.com/upload/drive/v3/files".into(),
            pause: Duration::from_secs(1),
        }
    }
}

fn http() -> Result<reqwest::Client, BackupError> {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(300))
        .build()
        .map_err(|e| BackupError::Io(e.to_string()))
}

#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    expires_in: u64,
    refresh_token: Option<String>,
    #[serde(default)]
    scope: String,
}

/// Ask Google for tokens.
async fn tokens(
    http: &reqwest::Client,
    google: &Endpoints,
    client: &Client,
    form: &[(&str, &str)],
) -> Result<Tokens, BackupError> {
    #[derive(Deserialize, Default)]
    struct Problem {
        #[serde(default)]
        error: String,
    }
    let ours = [
        ("client_id", client.id.as_str()),
        ("client_secret", client.secret.as_str()),
    ];
    let form: Vec<_> = ours.iter().chain(form).collect();
    let answer = http.post(&google.token).form(&form).send().await;
    let answer = answer.map_err(|_| BackupError::Offline)?;
    let status = answer.status();
    let body = answer.bytes().await.map_err(|_| BackupError::Offline)?;
    if status.is_success() {
        return serde_json::from_slice(&body)
            .map_err(|_| BackupError::Refused("its answer made no sense".into()));
    }
    let Problem { error } = serde_json::from_slice(&body).unwrap_or_default();
    Err(match error.as_str() {
        "invalid_grant" => BackupError::SignInAgain,
        _ if busy(status) => BackupError::Offline,
        _ => BackupError::Refused(format!("{status} {error}")),
    })
}

fn busy(status: StatusCode) -> bool {
    status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error()
}

/// 256 random bits, as letters a web address can hold.
fn random() -> String {
    URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>())
}

/// Sign in: `open` shows a web address in the browser. Returns the refresh
/// token, which stands for the rider's permission until they take it back.
pub async fn sign_in(
    google: &Endpoints,
    client: &Client,
    open: impl FnOnce(&str) -> Result<(), String>,
) -> Result<String, BackupError> {
    let io = |e: std::io::Error| BackupError::Io(e.to_string());
    let listener = TcpListener::bind("127.0.0.1:0").await.map_err(io)?;
    let back = format!("http://{}", listener.local_addr().map_err(io)?);
    let (state, verifier) = (random(), random());
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier));
    let page = Url::parse_with_params(
        &google.sign_in,
        [
            ("client_id", client.id.as_str()),
            ("redirect_uri", &back),
            ("response_type", "code"),
            ("scope", SCOPE),
            ("state", &state),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            // A token that lasts, each time: Google otherwise gives it once only.
            ("access_type", "offline"),
            ("prompt", "consent"),
        ],
    )
    .map_err(|e| BackupError::Io(e.to_string()))?;
    open(page.as_str()).map_err(BackupError::Io)?;
    let code = tokio::time::timeout(SIGN_IN, answer(listener, state))
        .await
        .map_err(|_| BackupError::TimedOut)??;
    let form = [
        ("grant_type", "authorization_code"),
        ("code", code.as_str()),
        ("code_verifier", &verifier),
        ("redirect_uri", &back),
    ];
    let got = tokens(&http()?, google, client, &form).await?;
    if !got.scope.split(' ').any(|s| s == SCOPE) {
        return Err(BackupError::NotAllowed);
    }
    got.refresh_token
        .ok_or_else(|| BackupError::Refused("it gave no lasting sign-in".into()))
}

/// Wait for the browser to come back with Google's code. Browsers also open
/// connections they never use and ask for icons, so each is heard apart and only the
/// one with our `state` counts.
async fn answer(listener: TcpListener, state: String) -> Result<String, BackupError> {
    let (tell, mut heard) = mpsc::channel(1);
    let mut visitors = JoinSet::new();
    loop {
        tokio::select! {
            Some(said) = heard.recv() => return said,
            Ok((stream, _)) = listener.accept() => {
                visitors.spawn(hear(stream, state.clone(), tell.clone()));
            }
        }
    }
}

async fn hear(
    mut stream: TcpStream,
    state: String,
    tell: mpsc::Sender<Result<String, BackupError>>,
) {
    let mut request = Vec::new();
    while !request.windows(4).any(|w| w == b"\r\n\r\n") {
        let mut part = [0; 2048];
        match stream.read(&mut part).await {
            Ok(n) if n > 0 && request.len() < LONGEST_REQUEST => {
                request.extend_from_slice(&part[..n]);
            }
            _ => return,
        }
    }
    let said = read_answer(&String::from_utf8_lossy(&request), &state);
    let (status, words) = match &said {
        Some(Ok(_)) => ("200 OK", "Thank you. Now go back to Trundle."),
        Some(Err(_)) => (
            "200 OK",
            "Trundle was not given permission. Go back to it to try again.",
        ),
        None => ("404 Not Found", "Nothing here."),
    };
    let page = format!(
        "<!doctype html><html lang=\"en-GB\"><meta charset=\"utf-8\"><title>Trundle</title>\
         <body style=\"font:1.4rem sans-serif;margin:20vh auto;max-width:30rem\"><p>{words}</p></body></html>"
    );
    let reply = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{page}",
        page.len()
    );
    let _ = stream.write_all(reply.as_bytes()).await;
    let _ = stream.shutdown().await;
    if let Some(said) = said {
        let _ = tell.send(said).await;
    }
}

/// Google's answer in what a browser asked for; `None` if it is not one.
fn read_answer(request: &str, state: &str) -> Option<Result<String, BackupError>> {
    let path = request.strip_prefix("GET ")?.split(' ').next()?;
    let url = Url::parse("http://127.0.0.1").ok()?.join(path).ok()?;
    let said: HashMap<_, _> = url.query_pairs().into_owned().collect();
    if said.get("state")? != state {
        return None;
    }
    Some(match said.get("code") {
        Some(code) => Ok(code.clone()),
        None => Err(BackupError::NotAllowed),
    })
}

/// The rider's Drive.
pub struct Drive {
    http: reqwest::Client,
    google: Endpoints,
    client: Client,
    refresh: String,
    /// The token of the moment, and when to get another.
    access: Mutex<Option<(String, Instant)>>,
    /// Ids of our folders, by the tag they carry.
    folders: Mutex<HashMap<String, String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    mime_type: String,
    #[serde(default)]
    sha256_checksum: String,
    #[serde(default)]
    modified_time: String,
    #[serde(default)]
    app_properties: HashMap<String, String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    files: Vec<File>,
    next_page_token: Option<String>,
}

/// Google's reason for saying no, and its words.
fn reason(body: &[u8]) -> (String, String) {
    let json: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
    let error = &json["error"];
    let text = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_string();
    (text(&error["errors"][0]["reason"]), text(&error["message"]))
}

impl Drive {
    pub fn new(google: Endpoints, client: Client, refresh: String) -> Result<Self, BackupError> {
        Ok(Self {
            http: http()?,
            google,
            client,
            refresh,
            access: Mutex::default(),
            folders: Mutex::default(),
        })
    }

    async fn token(&self) -> Result<String, BackupError> {
        let mut access = self.access.lock().await;
        if let Some((token, until)) = &*access
            && Instant::now() < *until
        {
            return Ok(token.clone());
        }
        let form = [
            ("grant_type", "refresh_token"),
            ("refresh_token", self.refresh.as_str()),
        ];
        let got = tokens(&self.http, &self.google, &self.client, &form).await?;
        let lasts = Duration::from_secs(got.expires_in.saturating_sub(60));
        *access = Some((got.access_token.clone(), Instant::now() + lasts));
        Ok(got.access_token)
    }

    /// Ask, and ask again for as long as the trouble may pass.
    async fn send(
        &self,
        tries: u32,
        ask: impl Fn() -> RequestBuilder,
    ) -> Result<Response, BackupError> {
        let mut renewed = false;
        let mut tried = 0;
        loop {
            match self.send_once(&ask).await {
                Err(BackupError::SignInAgain) if !renewed => {
                    renewed = true;
                    *self.access.lock().await = None;
                }
                Err(BackupError::Offline) if tried + 1 < tries => {
                    tokio::time::sleep(self.google.pause * 2u32.pow(tried)).await;
                    tried += 1;
                }
                done => return done,
            }
        }
    }

    async fn send_once(&self, ask: &impl Fn() -> RequestBuilder) -> Result<Response, BackupError> {
        let token = self.token().await?;
        let answer = ask().bearer_auth(token).send().await;
        let answer = answer.map_err(|_| BackupError::Offline)?;
        let status = answer.status();
        if status.is_success() {
            return Ok(answer);
        }
        if status == StatusCode::UNAUTHORIZED {
            return Err(BackupError::SignInAgain);
        }
        let body = answer.bytes().await.unwrap_or_default();
        let (reason, words) = reason(&body);
        Err(match reason.as_str() {
            "storageQuotaExceeded" => BackupError::Full,
            "rateLimitExceeded" | "userRateLimitExceeded" => BackupError::Offline,
            _ if busy(status) => BackupError::Offline,
            _ => BackupError::Refused(format!("{} {words}", status.as_u16())),
        })
    }

    async fn json<T: serde::de::DeserializeOwned>(answer: Response) -> Result<T, BackupError> {
        let body = answer.bytes().await.map_err(|_| BackupError::Offline)?;
        serde_json::from_slice(&body)
            .map_err(|_| BackupError::Refused("its answer made no sense".into()))
    }

    /// One of our folders, made if it is not there.
    async fn folder(&self, tag: &str, name: &str, inside: &str) -> Result<String, BackupError> {
        if let Some(id) = self.folders.lock().await.get(tag) {
            return Ok(id.clone());
        }
        let about = serde_json::json!({
            "name": name,
            "mimeType": FOLDER,
            "parents": [inside],
            "appProperties": { "trundle": tag },
        });
        let ask = || {
            self.http
                .post(&self.google.files)
                .query(&[("fields", "id")])
                .header("Content-Type", "application/json")
                .body(about.to_string())
        };
        let File { id, .. } = Self::json(self.send(TRIES, ask).await?).await?;
        let mut folders = self.folders.lock().await;
        folders.insert(tag.into(), id.clone());
        Ok(id)
    }

    /// Google's way for a file of any size: say what is coming, then send it
    /// to the address given. One cut off is begun afresh.
    async fn upload(
        &self,
        method: Method,
        url: &str,
        about: &serde_json::Value,
        bytes: &[u8],
    ) -> Result<(), BackupError> {
        let mut tried = 0;
        loop {
            let begin = || {
                self.http
                    .request(method.clone(), url)
                    .query(&[("uploadType", "resumable"), ("fields", "id")])
                    .header("Content-Type", "application/json; charset=UTF-8")
                    .body(about.to_string())
            };
            let begun = self.send(TRIES, begin).await?;
            let to = begun.headers().get("Location");
            let to = to
                .and_then(|l| l.to_str().ok())
                .ok_or_else(|| BackupError::Refused("it gave nowhere to send to".into()))?;
            let put = || self.http.put(to).body(bytes.to_vec());
            match self.send(1, put).await {
                Err(BackupError::Offline) if tried + 1 < TRIES => {
                    tokio::time::sleep(self.google.pause * 2u32.pow(tried)).await;
                    tried += 1;
                }
                done => return done.map(|_| ()),
            }
        }
    }
}

#[async_trait]
impl Cloud for Drive {
    async fn list(&self) -> Result<Vec<Remote>, BackupError> {
        let mut found = Vec::new();
        let mut folders = HashMap::new();
        let mut page: Option<String> = None;
        loop {
            let ask = || {
                let ask = self.http.get(&self.google.files).query(&[
                    // All that `drive.file` shows is ours; the rest is told apart by its tag.
                    ("q", "trashed = false"),
                    ("spaces", "drive"),
                    ("pageSize", "1000"),
                    ("orderBy", "createdTime"),
                    (
                        "fields",
                        "nextPageToken, files(id, name, mimeType, sha256Checksum, modifiedTime, appProperties)",
                    ),
                ]);
                match &page {
                    Some(token) => ask.query(&[("pageToken", token)]),
                    None => ask,
                }
            };
            let Page {
                files,
                next_page_token,
            } = Self::json(self.send(TRIES, ask).await?).await?;
            for f in files {
                let Some(tag) = f.app_properties.get("trundle") else {
                    continue;
                };
                if f.mime_type == FOLDER {
                    // The oldest, should two computers ever make one each.
                    folders.entry(tag.clone()).or_insert(f.id);
                } else if let Some(kind) = Kind::ALL.into_iter().find(|k| k.tag() == tag) {
                    found.push(Remote {
                        id: f.id,
                        kind,
                        name: f.name,
                        sha256: f.sha256_checksum,
                        modified: f.modified_time,
                    });
                }
            }
            page = next_page_token;
            if page.is_none() {
                break;
            }
        }
        *self.folders.lock().await = folders;
        Ok(found)
    }

    async fn add(&self, kind: Kind, name: &str, bytes: &[u8]) -> Result<(), BackupError> {
        let root = self.folder("root", ROOT, "root").await?;
        let folder = self.folder(kind.tag(), kind.folder(), &root).await?;
        let about = serde_json::json!({
            "name": name,
            "mimeType": "application/octet-stream",
            "parents": [folder],
            "appProperties": { "trundle": kind.tag() },
        });
        self.upload(Method::POST, &self.google.upload, &about, bytes)
            .await
    }

    async fn replace(&self, id: &str, bytes: &[u8]) -> Result<(), BackupError> {
        let url = format!("{}/{id}", self.google.upload);
        self.upload(Method::PATCH, &url, &serde_json::json!({}), bytes)
            .await
    }

    async fn get(&self, id: &str) -> Result<Vec<u8>, BackupError> {
        let url = format!("{}/{id}", self.google.files);
        let ask = || self.http.get(&url).query(&[("alt", "media")]);
        let answer = self.send(TRIES, ask).await?;
        let body = answer.bytes().await.map_err(|_| BackupError::Offline)?;
        Ok(body.to_vec())
    }
}

#[cfg(test)]
mod tests;
