//! Explicit, reviewed action transfer. No recap generation or background export.
use crate::credential_store::{self, CredentialStore};
use crate::db::DbHandle;
use reqwest::{blocking::Client, Url};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;
use zeroize::Zeroizing;

pub(crate) const SERVICE: &str = "app.lumen.desktop.towline";
const MAX_RESPONSE: u64 = 256 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("Enter a valid HTTPS origin without a path, query or credentials.")]
    Origin,
    #[error("Review the action fields and try again.")]
    Input,
    #[error("Protected credential storage is unavailable or locked. Unlock it and reconnect.")]
    Credential,
    #[error("Disconnect the current Towline connection before replacing it.")]
    AlreadyConnected,
    #[error("Connect to the original Towline account and destination before retrying.")]
    Connection,
    #[error("Towline could not be reached. Check your connection and try again.")]
    Network,
    #[error("The Towline token is invalid, expired, or lacks tasks:write permission. Reconnect.")]
    Unauthorized,
    #[error("Towline returned an invalid response. Try again.")]
    Response,
    #[error("This action was already reviewed with different fields. Reuse its saved transfer.")]
    Conflict,
    #[error("The linked Towline task no longer exists.")]
    Missing,
    #[error("The local transfer could not be saved. Try again before sending.")]
    Storage,
    #[error("The source meeting is unavailable in this account.")]
    Meeting,
}
impl From<rusqlite::Error> for Error {
    fn from(_: rusqlite::Error) -> Self {
        Self::Storage
    }
}
impl From<serde_json::Error> for Error {
    fn from(_: serde_json::Error) -> Self {
        Self::Storage
    }
}
impl From<credential_store::CredentialError> for Error {
    fn from(_: credential_store::CredentialError) -> Self {
        Self::Credential
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Connection {
    pub origin: String,
    pub app_origin: String,
    pub account_id: String,
    pub account_name: String,
    pub credential_id: String,
    #[serde(default)]
    pub verified: bool,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionView {
    pub origin: String,
    pub app_origin: String,
    pub account_id: String,
    pub account_name: String,
    pub available: bool,
}
impl Connection {
    fn view(&self, available: bool) -> ConnectionView {
        ConnectionView {
            origin: self.origin.clone(),
            app_origin: self.app_origin.clone(),
            account_id: self.account_id.clone(),
            account_name: self.account_name.clone(),
            available,
        }
    }
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ActionInput {
    pub expected_origin: String,
    pub expected_account_id: String,
    pub meeting_id: String,
    pub action_text: String,
    pub occurrence: u32,
    pub title: String,
    pub notes: String,
    pub due: Option<String>,
    pub timestamp_ms: Option<u64>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Transfer {
    pub key: String,
    pub meeting_id: String,
    pub title: String,
    pub notes: String,
    pub due: Option<String>,
    pub source_uri: String,
    pub origin: String,
    pub app_origin: String,
    pub account_id: String,
    pub task_id: Option<String>,
    pub state: TransferState,
    pub checked_at: Option<i64>,
    pub error: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TransferState {
    Pending,
    Open,
    Completed,
    Missing,
    Conflict,
    Unavailable,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub account_id: String,
    pub account_name: String,
    pub scope: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteTask {
    pub id: String,
    pub done: bool,
    pub source_uri: Option<String>,
}

pub trait Transport {
    fn account(&self, origin: &str, token: &str) -> Result<Account, Error>;
    fn create(
        &self,
        connection: &Connection,
        token: &str,
        transfer: &Transfer,
    ) -> Result<RemoteTask, Error>;
    fn task(&self, connection: &Connection, token: &str, id: &str) -> Result<RemoteTask, Error>;
}

pub fn canonical_origin(raw: &str) -> Result<String, Error> {
    if raw.trim() != raw || raw.len() > 2048 || raw.contains(['\\', '\n', '\r', '\t']) {
        return Err(Error::Origin);
    }
    let url = Url::parse(raw).map_err(|_| Error::Origin)?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(Error::Origin);
    }
    Ok(url.origin().ascii_serialization())
}
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b))
}
fn valid_due(due: &str) -> bool {
    let b = due.as_bytes();
    if b.len() != 10
        || b[4] != b'-'
        || b[7] != b'-'
        || b.iter()
            .enumerate()
            .any(|(i, c)| i != 4 && i != 7 && !c.is_ascii_digit())
    {
        return false;
    }
    let year: u32 = due[..4].parse().unwrap_or(0);
    let month: u32 = due[5..7].parse().unwrap_or(0);
    let day: u32 = due[8..].parse().unwrap_or(0);
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => 0,
    };
    year > 0 && day > 0 && day <= days
}
fn reviewed(input: ActionInput, connection: &Connection) -> Result<Transfer, Error> {
    let meeting = uuid::Uuid::parse_str(&input.meeting_id).map_err(|_| Error::Input)?;
    if input.meeting_id.len() != 36
        || input.occurrence > 10_000
        || input.timestamp_ms.is_some_and(|t| t > 604_800_000)
        || input.title.trim().is_empty()
        || input.title.encode_utf16().count() > 1024
        || input.notes.encode_utf16().count() > 65_536
        || input.action_text.len() > 262_144
        || input.due.as_deref().is_some_and(|d| !valid_due(d))
    {
        return Err(Error::Input);
    }
    let action = input
        .action_text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if action.is_empty() {
        return Err(Error::Input);
    }
    let meeting_id = meeting.to_string();
    let mut hash = Sha256::new();
    hash.update(meeting_id.as_bytes());
    hash.update([0]);
    hash.update(action.as_bytes());
    hash.update([0]);
    hash.update(input.occurrence.to_be_bytes());
    let key = format!("action-{:x}", hash.finalize());
    let source_uri = format!(
        "lumen://meeting/{meeting_id}{}",
        input
            .timestamp_ms
            .map(|t| format!("?t={t}"))
            .unwrap_or_default()
    );
    Ok(Transfer {
        key,
        meeting_id,
        title: input.title.trim().to_owned(),
        notes: input.notes,
        due: input.due,
        source_uri,
        origin: connection.origin.clone(),
        app_origin: connection.app_origin.clone(),
        account_id: connection.account_id.clone(),
        task_id: None,
        state: TransferState::Pending,
        checked_at: None,
        error: None,
    })
}
fn verify_account(account: &Account) -> Result<(), Error> {
    if account.scope.as_deref() != Some("tasks:write") {
        return Err(Error::Unauthorized);
    }
    if !valid_id(&account.account_id) || account.account_name.chars().count() > 1024 {
        return Err(Error::Response);
    }
    Ok(())
}
fn token(
    store: &impl CredentialStore,
    connection: &Connection,
) -> Result<Zeroizing<String>, Error> {
    store
        .get(SERVICE, &connection.credential_id)?
        .ok_or(Error::Credential)
}

pub fn connection(
    db: &DbHandle,
    owner: &str,
    store: &impl CredentialStore,
    http: &impl Transport,
) -> Result<Option<ConnectionView>, Error> {
    Ok(db.towline_connection(owner)?.map(|c| {
        let available = c.verified
            && token(store, &c)
                .ok()
                .and_then(|secret| http.account(&c.origin, &secret).ok())
                .is_some_and(|account| {
                    verify_account(&account).is_ok() && account.account_id == c.account_id
                });
        c.view(available)
    }))
}
pub fn connect(
    db: &DbHandle,
    owner: &str,
    store: &impl CredentialStore,
    http: &impl Transport,
    origin: &str,
    app_origin: &str,
    secret: &str,
) -> Result<ConnectionView, Error> {
    let origin = canonical_origin(origin)?;
    let app_origin = canonical_origin(app_origin)?;
    if secret.is_empty() || secret.len() > 4096 || !secret.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(Error::Input);
    }
    if db.towline_connection(owner)?.is_some() {
        return Err(Error::AlreadyConnected);
    }
    let credential_id = uuid::Uuid::new_v4().to_string();
    // Unsupported native platforms fail before creating an unusable setup intent.
    if store.get(SERVICE, &credential_id)?.is_some() {
        return Err(Error::Credential);
    }
    let account = http.account(&origin, secret)?;
    verify_account(&account)?;
    let mut c = Connection {
        origin,
        app_origin,
        account_id: account.account_id,
        account_name: account.account_name,
        credential_id,
        verified: false,
    };
    // Retain a nonsecret intent even if native write/readback fails, so Disconnect
    // can clean up that exact namespace without ever claiming it is connected.
    db.towline_save_connection(owner, &c)?;
    credential_store::set_verified(store, SERVICE, &c.credential_id, secret)?;
    c.verified = true;
    db.towline_verify_connection(owner, &c)?;
    Ok(c.view(true))
}
pub fn disconnect(db: &DbHandle, owner: &str, store: &impl CredentialStore) -> Result<(), Error> {
    if let Some(c) = db.towline_connection(owner)? {
        credential_store::delete_verified(store, SERVICE, &c.credential_id)?;
        db.towline_delete_connection(owner)?;
    }
    Ok(())
}
pub fn send(
    db: &DbHandle,
    owner: &str,
    store: &impl CredentialStore,
    http: &impl Transport,
    input: ActionInput,
) -> Result<Transfer, Error> {
    let c = db
        .towline_connection(owner)?
        .filter(|c| c.verified)
        .ok_or(Error::Connection)?;
    // UI preflight and delivery are separate commands; bind the reviewed destination
    // while the IPC owner lock still prevents connection replacement.
    if c.origin != input.expected_origin || c.account_id != input.expected_account_id {
        return Err(Error::Connection);
    }
    let proposal = reviewed(input, &c)?;
    db.towline_check_meeting(owner, &proposal.meeting_id)?;
    let transfer = db.towline_prepare(owner, proposal)?;
    deliver(db, owner, store, http, &c, transfer, false)
}
pub fn retry(
    db: &DbHandle,
    owner: &str,
    store: &impl CredentialStore,
    http: &impl Transport,
    key: &str,
    (expected_origin, expected_account_id): (&str, &str),
    refresh: bool,
) -> Result<Transfer, Error> {
    if !valid_id(key) {
        return Err(Error::Input);
    }
    let c = db
        .towline_connection(owner)?
        .filter(|c| c.verified)
        .ok_or(Error::Connection)?;
    if c.origin != expected_origin || c.account_id != expected_account_id {
        return Err(Error::Connection);
    }
    let transfer = db
        .towline_get_transfer(owner, &c, key)?
        .ok_or(Error::Connection)?;
    db.towline_check_meeting(owner, &transfer.meeting_id)?;
    deliver(db, owner, store, http, &c, transfer, refresh)
}
fn deliver(
    db: &DbHandle,
    owner: &str,
    store: &impl CredentialStore,
    http: &impl Transport,
    c: &Connection,
    mut row: Transfer,
    refresh: bool,
) -> Result<Transfer, Error> {
    let outcome = (|| {
        let secret = token(store, c)?;
        let account = http.account(&c.origin, &secret)?;
        verify_account(&account)?;
        if account.account_id != c.account_id {
            return Err(Error::Connection);
        }
        if refresh || row.task_id.is_some() {
            http.task(c, &secret, row.task_id.as_deref().ok_or(Error::Input)?)
        } else {
            http.create(c, &secret, &row)
        }
    })();
    row.checked_at = Some(crate::db::now_ms());
    match outcome {
        Ok(task)
            if valid_id(&task.id)
                && task.source_uri.as_deref() == Some(&row.source_uri)
                && row.task_id.as_ref().is_none_or(|id| id == &task.id) =>
        {
            row.task_id = Some(task.id);
            row.state = if task.done {
                TransferState::Completed
            } else {
                TransferState::Open
            };
            row.error = None;
        }
        result => {
            let error = result.err().unwrap_or(Error::Response);
            row.state = match error {
                Error::Missing => TransferState::Missing,
                Error::Conflict => TransferState::Conflict,
                _ => TransferState::Unavailable,
            };
            row.error = Some(error.to_string());
        }
    }
    db.towline_update_transfer(owner, &row)?;
    Ok(row)
}

#[derive(Clone, Copy)]
enum Endpoint {
    Connection,
    Create,
    Task,
}
fn response_status(status: u16, endpoint: Endpoint) -> Result<(), Error> {
    match (status, endpoint) {
        (200 | 201, _) => Ok(()),
        (401 | 403, _) => Err(Error::Unauthorized),
        (404, Endpoint::Task) | (410, Endpoint::Create) => Err(Error::Missing),
        (409, Endpoint::Create) => Err(Error::Conflict),
        _ => Err(Error::Network),
    }
}

pub struct HttpsTransport(Client);
impl HttpsTransport {
    pub fn new() -> Result<Self, Error> {
        Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(std::time::Duration::from_secs(10))
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .map(Self)
            .map_err(|_| Error::Network)
    }
    fn read<T: for<'de> Deserialize<'de>>(
        response: reqwest::blocking::Response,
        endpoint: Endpoint,
    ) -> Result<T, Error> {
        response_status(response.status().as_u16(), endpoint)?;
        if response.content_length().is_some_and(|n| n > MAX_RESPONSE) {
            return Err(Error::Response);
        }
        let mut bytes = Vec::new();
        response
            .take(MAX_RESPONSE + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| Error::Network)?;
        if bytes.len() as u64 > MAX_RESPONSE {
            return Err(Error::Response);
        }
        serde_json::from_slice(&bytes).map_err(|_| Error::Response)
    }
}
impl Transport for HttpsTransport {
    fn account(&self, origin: &str, token: &str) -> Result<Account, Error> {
        let origin = canonical_origin(origin)?;
        Self::read(
            self.0
                .get(format!("{origin}/v1/api/connection"))
                .bearer_auth(token)
                .send()
                .map_err(|_| Error::Network)?,
            Endpoint::Connection,
        )
    }
    fn create(&self, c: &Connection, token: &str, row: &Transfer) -> Result<RemoteTask, Error> {
        let origin = canonical_origin(&c.origin)?;
        Self::read(self.0.post(format!("{origin}/v1/api/tasks")).bearer_auth(token).json(&serde_json::json!({
            "title":row.title,"notes":row.notes,"due":row.due,"projectId":null,
            "externalTransfer":{"namespace":"lumen","key":row.key,"sourceUri":row.source_uri}
        })).send().map_err(|_| Error::Network)?, Endpoint::Create)
    }
    fn task(&self, c: &Connection, token: &str, id: &str) -> Result<RemoteTask, Error> {
        if !valid_id(id) {
            return Err(Error::Response);
        }
        let origin = canonical_origin(&c.origin)?;
        Self::read(
            self.0
                .get(format!("{origin}/v1/api/tasks/{id}"))
                .bearer_auth(token)
                .send()
                .map_err(|_| Error::Network)?,
            Endpoint::Task,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credential_store::{testing::Store, CredentialError};
    use std::{
        cell::{Cell, RefCell},
        collections::HashMap,
    };
    const MEETING: &str = "11111111-1111-4111-8111-111111111111";
    const ORIGIN: &str = "https://towline.example.test";
    struct Fake {
        account: RefCell<String>,
        calls: Cell<usize>,
        account_calls: Cell<usize>,
        task_calls: Cell<usize>,
        fail_after_commit: Cell<bool>,
        done: Cell<bool>,
        missing: Cell<bool>,
        records: RefCell<HashMap<String, String>>,
    }
    impl Default for Fake {
        fn default() -> Self {
            Self {
                account: RefCell::new("account-a".into()),
                calls: Cell::new(0),
                account_calls: Cell::new(0),
                task_calls: Cell::new(0),
                fail_after_commit: Cell::new(false),
                done: Cell::new(false),
                missing: Cell::new(false),
                records: RefCell::new(HashMap::new()),
            }
        }
    }
    impl Transport for Fake {
        fn account(&self, _: &str, _: &str) -> Result<Account, Error> {
            self.account_calls.set(self.account_calls.get() + 1);
            Ok(Account {
                account_id: self.account.borrow().clone(),
                account_name: "Synthetic account".into(),
                scope: Some("tasks:write".into()),
            })
        }
        fn create(&self, _: &Connection, _: &str, row: &Transfer) -> Result<RemoteTask, Error> {
            self.calls.set(self.calls.get() + 1);
            self.records
                .borrow_mut()
                .entry(row.key.clone())
                .or_insert(row.source_uri.clone());
            if self.fail_after_commit.replace(false) {
                return Err(Error::Network);
            }
            Ok(RemoteTask {
                id: "task-1".into(),
                done: self.done.get(),
                source_uri: Some(row.source_uri.clone()),
            })
        }
        fn task(&self, _: &Connection, _: &str, id: &str) -> Result<RemoteTask, Error> {
            self.task_calls.set(self.task_calls.get() + 1);
            if self.missing.get() {
                return Err(Error::Missing);
            }
            Ok(RemoteTask {
                id: id.into(),
                done: self.done.get(),
                source_uri: self.records.borrow().values().next().cloned(),
            })
        }
    }
    fn setup() -> (DbHandle, Store, Fake) {
        let db = DbHandle::open_in_memory().unwrap();
        db.with_test_conn(|c| {
            c.execute(
                "INSERT INTO meeting(id,created_at,user_id) VALUES(?1,0,'owner')",
                [MEETING],
            )
            .unwrap();
        });
        (db, Store::default(), Fake::default())
    }
    fn action() -> ActionInput {
        ActionInput {
            expected_origin: ORIGIN.into(),
            expected_account_id: "account-a".into(),
            meeting_id: MEETING.into(),
            action_text: "Review synthetic notes".into(),
            occurrence: 0,
            title: "Reviewed task".into(),
            notes: "Only reviewed details".into(),
            due: Some("2026-11-05".into()),
            timestamp_ms: Some(1000),
        }
    }
    fn connected(db: &DbHandle, store: &Store, http: &Fake) {
        connect(db, "owner", store, http, ORIGIN, ORIGIN, "synthetic-token").unwrap();
    }

    #[test]
    fn rejects_secret_bearing_or_non_origin_destinations() {
        for url in [
            "http://example.test",
            "https://user:secret@example.test",
            "https://example.test/path",
            "https://example.test?token=secret",
            "https://example.test/#x",
            " https://example.test",
            "https://example.test\\evil",
        ] {
            assert_eq!(canonical_origin(url), Err(Error::Origin));
        }
        assert_eq!(
            canonical_origin("https://EXAMPLE.test:443/").unwrap(),
            "https://example.test"
        );
    }
    #[test]
    fn persists_before_send_and_retries_ambiguous_commit_without_new_identity() {
        let (db, store, http) = setup();
        connected(&db, &store, &http);
        http.fail_after_commit.set(true);
        let first = send(&db, "owner", &store, &http, action()).unwrap();
        assert_eq!(first.state, TransferState::Unavailable);
        let saved = db.towline_transfers("owner", MEETING).unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].key, first.key);
        let second = retry(
            &db,
            "owner",
            &store,
            &http,
            &first.key,
            (&first.origin, &first.account_id),
            false,
        )
        .unwrap();
        assert_eq!(second.state, TransferState::Open);
        assert_eq!(second.key, first.key);
        assert_eq!(http.records.borrow().len(), 1);
        http.done.set(true);
        assert_eq!(
            retry(
                &db,
                "owner",
                &store,
                &http,
                &first.key,
                (&first.origin, &first.account_id),
                true
            )
            .unwrap()
            .state,
            TransferState::Completed
        );
    }
    #[test]
    fn exact_repeat_reuses_receipt_and_changed_review_does_not_overwrite() {
        let (db, store, http) = setup();
        connected(&db, &store, &http);
        let first = send(&db, "owner", &store, &http, action()).unwrap();
        let mut same = action();
        same.action_text = " Review  synthetic\nnotes ".into();
        assert_eq!(
            send(&db, "owner", &store, &http, same).unwrap().key,
            first.key
        );
        let mut changed = action();
        changed.notes = "Changed review".into();
        assert_eq!(
            send(&db, "owner", &store, &http, changed),
            Err(Error::Conflict)
        );
        assert_eq!(http.calls.get(), 1);
        http.missing.set(true);
        assert_eq!(
            retry(
                &db,
                "owner",
                &store,
                &http,
                &first.key,
                (&first.origin, &first.account_id),
                false
            )
            .unwrap()
            .state,
            TransferState::Missing
        );
        assert_eq!(http.calls.get(), 1);
    }
    #[test]
    fn account_and_destination_changes_cannot_retarget_saved_work() {
        let (db, store, http) = setup();
        connected(&db, &store, &http);
        http.fail_after_commit.set(true);
        let first = send(&db, "owner", &store, &http, action()).unwrap();
        *http.account.borrow_mut() = "account-b".into();
        let blocked = retry(
            &db,
            "owner",
            &store,
            &http,
            &first.key,
            (&first.origin, &first.account_id),
            false,
        )
        .unwrap();
        assert_eq!(blocked.state, TransferState::Unavailable);
        assert_eq!(http.calls.get(), 1);
        disconnect(&db, "owner", &store).unwrap();
        connect(
            &db,
            "owner",
            &store,
            &http,
            "https://other.example.test",
            ORIGIN,
            "synthetic-token",
        )
        .unwrap();
        assert_eq!(
            retry(
                &db,
                "owner",
                &store,
                &http,
                &first.key,
                (&first.origin, &first.account_id),
                false
            ),
            Err(Error::Connection)
        );
        assert!(db.towline_transfers("someone-else", MEETING).is_err());
        assert_eq!(db.towline_transfers("owner", MEETING).unwrap().len(), 1);
    }
    #[test]
    fn reviewed_destination_cannot_change_between_ui_check_and_native_send() {
        for (next_origin, next_account) in [
            (ORIGIN, "account-b"),
            ("https://other.example.test", "account-a"),
        ] {
            let (db, store, http) = setup();
            connected(&db, &store, &http);
            let reviewed_for_a = action();
            disconnect(&db, "owner", &store).unwrap();
            *http.account.borrow_mut() = next_account.into();
            connect(
                &db,
                "owner",
                &store,
                &http,
                next_origin,
                next_origin,
                "synthetic-token",
            )
            .unwrap();
            assert_eq!(
                send(&db, "owner", &store, &http, reviewed_for_a),
                Err(Error::Connection)
            );
            assert_eq!(
                http.calls.get(),
                0,
                "a destination change must be rejected before posting"
            );
            assert!(
                db.towline_transfers("owner", MEETING).unwrap().is_empty(),
                "do not queue reviewed content for the changed destination"
            );
        }
    }

    #[test]
    fn saved_receipt_retry_and_refresh_cannot_select_same_key_at_another_destination() {
        let (db, store, http) = setup();
        connected(&db, &store, &http);
        let first = send(&db, "owner", &store, &http, action()).unwrap();
        disconnect(&db, "owner", &store).unwrap();
        *http.account.borrow_mut() = "account-b".into();
        let other_origin = "https://other.example.test";
        connect(
            &db,
            "owner",
            &store,
            &http,
            other_origin,
            other_origin,
            "synthetic-token",
        )
        .unwrap();
        let mut other_action = action();
        other_action.expected_origin = other_origin.into();
        other_action.expected_account_id = "account-b".into();
        other_action.title = "Other destination reviewed task".into();
        let second = send(&db, "owner", &store, &http, other_action).unwrap();
        assert_eq!(first.key, second.key);
        let saved = db.towline_transfers("owner", MEETING).unwrap();
        assert_eq!(saved.len(), 2);
        let posts = http.calls.get();
        http.account_calls.set(0);
        http.task_calls.set(0);
        for refresh in [false, true] {
            assert_eq!(
                retry(
                    &db,
                    "owner",
                    &store,
                    &http,
                    &first.key,
                    (&first.origin, &first.account_id),
                    refresh
                ),
                Err(Error::Connection)
            );
        }
        assert_eq!(http.calls.get(), posts);
        assert_eq!(http.account_calls.get(), 0);
        assert_eq!(http.task_calls.get(), 0);
        assert_eq!(db.towline_transfers("owner", MEETING).unwrap(), saved);
    }

    #[test]
    fn reviewed_destination_fields_are_required_by_the_ipc_contract() {
        let input = serde_json::json!({
            "expectedOrigin": ORIGIN, "expectedAccountId": "account-a",
            "meetingId": MEETING, "actionText": "Synthetic action", "occurrence": 0,
            "title": "Synthetic task", "notes": "", "due": null, "timestampMs": null
        });
        assert!(serde_json::from_value::<ActionInput>(input.clone()).is_ok());
        for field in ["expectedOrigin", "expectedAccountId"] {
            let mut missing = input.clone();
            missing.as_object_mut().unwrap().remove(field);
            assert!(serde_json::from_value::<ActionInput>(missing).is_err());
        }
    }

    #[test]
    fn unavailable_store_never_reports_connected_and_failed_delete_preserves_metadata() {
        let (db, mut store, http) = setup();
        store.write_error = Some(CredentialError::Unavailable);
        assert!(matches!(
            connect(
                &db,
                "owner",
                &store,
                &http,
                ORIGIN,
                ORIGIN,
                "synthetic-token"
            ),
            Err(Error::Credential)
        ));
        assert!(!connection(&db, "owner", &store, &http)
            .unwrap()
            .is_some_and(|c| c.available));
        store.write_error = None;
        // A failed setup retains an identifiable recovery record if it wrote one.
        disconnect(&db, "owner", &store).unwrap();
        connected(&db, &store, &http);
        store.delete_error = Some(CredentialError::Locked);
        assert_eq!(disconnect(&db, "owner", &store), Err(Error::Credential));
        assert!(db.towline_connection("owner").unwrap().is_some());
    }
    #[test]
    fn validates_dates_and_payload_before_any_transfer_is_saved() {
        let (db, store, http) = setup();
        connected(&db, &store, &http);
        for due in ["2026-02-29", "2026-13-01", "2026-11-00", "today"] {
            let mut input = action();
            input.due = Some(due.into());
            assert_eq!(send(&db, "owner", &store, &http, input), Err(Error::Input));
        }
        let mut input = action();
        input.title = "x".repeat(1025);
        assert_eq!(send(&db, "owner", &store, &http, input), Err(Error::Input));
        assert!(db.towline_transfers("owner", MEETING).unwrap().is_empty());
        assert!(valid_due("2028-02-29"));
    }
    #[test]
    fn reconnect_reopens_credential_and_never_stores_token_in_database() {
        let (db, store, http) = setup();
        connected(&db, &store, &http);
        let reopened = store.clone();
        assert!(
            connection(&db, "owner", &reopened, &http)
                .unwrap()
                .unwrap()
                .available
        );
        let c = db.towline_connection("owner").unwrap().unwrap();
        assert!(!serde_json::to_string(&c)
            .unwrap()
            .contains("synthetic-token"));
        let row = send(&db, "owner", &reopened, &http, action()).unwrap();
        assert!(!serde_json::to_string(&row)
            .unwrap()
            .contains("synthetic-token"));
    }
}

#[cfg(test)]
mod persistence_tests {
    use super::*;
    use crate::credential_store::testing::Store;
    const MEETING: &str = "22222222-2222-4222-8222-222222222222";
    struct Observing<'a> {
        db: &'a DbHandle,
        saw_saved: std::cell::Cell<bool>,
    }
    impl Transport for Observing<'_> {
        fn account(&self, _: &str, _: &str) -> Result<Account, Error> {
            Ok(Account {
                account_id: "account".into(),
                account_name: "Synthetic".into(),
                scope: Some("tasks:write".into()),
            })
        }
        fn create(&self, _: &Connection, _: &str, row: &Transfer) -> Result<RemoteTask, Error> {
            let rows = self.db.towline_transfers("owner", MEETING)?;
            self.saw_saved.set(
                rows.iter()
                    .any(|saved| saved.key == row.key && saved.state == TransferState::Pending),
            );
            if !self.saw_saved.get() {
                return Err(Error::Storage);
            }
            Err(Error::Network)
        }
        fn task(&self, _: &Connection, _: &str, _: &str) -> Result<RemoteTask, Error> {
            Err(Error::Missing)
        }
    }
    #[test]
    fn durable_outbox_exists_before_first_network_create() {
        let db = DbHandle::open_in_memory().unwrap();
        db.with_test_conn(|c| {
            c.execute(
                "INSERT INTO meeting(id,created_at,user_id) VALUES(?1,0,'owner')",
                [MEETING],
            )
            .unwrap();
        });
        let http = Observing {
            db: &db,
            saw_saved: std::cell::Cell::new(false),
        };
        let store = Store::default();
        connect(
            &db,
            "owner",
            &store,
            &http,
            "https://api.example.test",
            "https://app.example.test",
            "synthetic",
        )
        .unwrap();
        let input = ActionInput {
            expected_origin: "https://api.example.test".into(),
            expected_account_id: "account".into(),
            meeting_id: MEETING.into(),
            action_text: "Reviewed action".into(),
            occurrence: 0,
            title: "Reviewed task".into(),
            notes: String::new(),
            due: None,
            timestamp_ms: None,
        };
        let row = send(&db, "owner", &store, &http, input).unwrap();
        assert!(
            http.saw_saved.get(),
            "network delivery must not start before the outbox commit"
        );
        assert_eq!(row.state, TransferState::Unavailable);
    }
    #[test]
    fn unverified_native_write_retains_recoverable_intent_without_connected_status() {
        let db = DbHandle::open_in_memory().unwrap();
        let http = Observing {
            db: &db,
            saw_saved: std::cell::Cell::new(false),
        };
        let store = Store {
            wrong_after_write: true,
            ..Default::default()
        };
        assert!(matches!(
            connect(
                &db,
                "owner",
                &store,
                &http,
                "https://api.example.test",
                "https://app.example.test",
                "synthetic"
            ),
            Err(Error::Credential)
        ));
        let view = connection(&db, "owner", &store, &http).unwrap().unwrap();
        assert!(!view.available);
        assert!(!db.towline_connection("owner").unwrap().unwrap().verified);
        assert_eq!(
            send(
                &db,
                "owner",
                &store,
                &http,
                ActionInput {
                    expected_origin: "https://api.example.test".into(),
                    expected_account_id: "account".into(),
                    meeting_id: MEETING.into(),
                    action_text: "Reviewed action".into(),
                    occurrence: 0,
                    title: "Task".into(),
                    notes: String::new(),
                    due: None,
                    timestamp_ms: None
                }
            ),
            Err(Error::Connection)
        );
    }
}

#[cfg(test)]
mod status_tests {
    use super::*;
    #[test]
    fn missing_api_connection_is_unavailable_not_a_deleted_task() {
        assert_eq!(
            response_status(404, Endpoint::Connection),
            Err(Error::Network)
        );
        assert_eq!(response_status(404, Endpoint::Create), Err(Error::Network));
        assert_eq!(response_status(404, Endpoint::Task), Err(Error::Missing));
        assert_eq!(response_status(410, Endpoint::Create), Err(Error::Missing));
        assert_eq!(response_status(409, Endpoint::Create), Err(Error::Conflict));
        assert_eq!(
            response_status(401, Endpoint::Task),
            Err(Error::Unauthorized)
        );
        assert_eq!(
            response_status(302, Endpoint::Connection),
            Err(Error::Network)
        );
    }
}
