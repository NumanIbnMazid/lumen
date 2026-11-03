//! App-owned ChatGPT sessions. Authentication is independent of managed Lumen accounts.
pub use super::auth_http::AuthError as Error;
use super::{
    auth_http::{AuthError, OAuthHttp, OfficialHttp, TokenResponse, AUTHORIZE, RESOURCE, SCOPE},
    auth_store::{self, ProcessLock},
};
use crate::credential_store::CredentialStore;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex, OnceLock,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use zeroize::{Zeroize, Zeroizing};

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountStatus {
    pub id: String,
    pub label: String,
    pub signed_in: bool,
    pub plan_enabled: bool,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionStatus {
    pub available: bool,
    pub active_account_id: Option<String>,
    pub accounts: Vec<AccountStatus>,
    pub pending: bool,
    pub error: Option<String>,
    pub notice: Option<String>,
}
#[derive(Serialize, Deserialize)]
struct Tokens {
    access: String,
    refresh: String,
    id: String,
    expires: u64,
    scope: String,
    nonce: String,
}
impl Drop for Tokens {
    fn drop(&mut self) {
        self.access.zeroize();
        self.refresh.zeroize();
        self.id.zeroize();
        self.nonce.zeroize();
    }
}
#[derive(Serialize, Deserialize)]
struct Account {
    id: String,
    label: String,
    client: String,
    subject: String,
    tokens: Option<Tokens>,
}
#[derive(Serialize, Deserialize)]
struct Vault {
    version: u8,
    host: String,
    generation: u64,
    active: Option<String>,
    pending: Option<String>,
    retry_client: Option<String>,
    accounts: Vec<Account>,
}
impl Default for Vault {
    fn default() -> Self {
        Self {
            version: 1,
            host: format!("urn:uuid:{}", uuid::Uuid::new_v4()),
            generation: 0,
            active: None,
            pending: None,
            retry_client: None,
            accounts: vec![],
        }
    }
}
impl Vault {
    fn validate(&self) -> Result<(), AuthError> {
        if self.version != 1
            || !self.host.starts_with("urn:uuid:")
            || uuid::Uuid::parse_str(&self.host[9..]).is_err()
            || self.accounts.len() > 16
            || self.retry_client.as_ref().is_some_and(|client| {
                client.is_empty() || client.len() > 512 || client == "dynamic_agent_client"
            })
        {
            return Err(AuthError::Storage);
        }
        let mut ids = std::collections::HashSet::new();
        for account in &self.accounts {
            if !ids.insert(&account.id)
                || uuid::Uuid::parse_str(&account.id).is_err()
                || account.client.is_empty()
                || account.client == "dynamic_agent_client"
                || account.client.len() > 512
                || account.subject.is_empty()
            {
                return Err(AuthError::Storage);
            }
        }
        if self.active.as_ref().is_some_and(|id| !ids.contains(id)) {
            return Err(AuthError::Storage);
        }
        Ok(())
    }
    fn advance(&mut self) -> Result<(), AuthError> {
        self.generation = self.generation.checked_add(1).ok_or(AuthError::Storage)?;
        Ok(())
    }
}
struct Pending {
    id: String,
    account_id: Option<String>,
    state: String,
    nonce: String,
    verifier: Zeroizing<String>,
    redirect: String,
    generation: u64,
    client: String,
    subject: Option<String>,
    cancel: Arc<AtomicBool>,
}
#[derive(Default)]
struct UiState {
    cancel: Option<Arc<AtomicBool>>,
    pending_id: Option<String>,
    error: Option<String>,
    notice: Option<String>,
}
struct Controller<S, H> {
    store: S,
    http: H,
    lock_path: PathBuf,
    ui: Mutex<UiState>,
    blocked: AtomicBool,
    epoch: AtomicU64,
}
impl<S: CredentialStore, H: OAuthHttp> Controller<S, H> {
    fn load(&self) -> Result<Vault, AuthError> {
        let (mut value, current): (Vault, bool) = auth_store::read(&self.store, &self.lock_path)?;
        value.validate()?;
        if !current {
            for account in &mut value.accounts {
                account.tokens = None;
            }
            value.pending = None;
            self.ui.lock().map_err(|_| AuthError::Storage)?.notice = Some(
                "A credential update was interrupted. Reconnect your saved ChatGPT account before using it.".into(),
            );
        }
        Ok(value)
    }
    fn save(&self, value: &Vault) -> Result<(), AuthError> {
        match auth_store::write(&self.store, value, &self.lock_path) {
            Ok(cleaned) => {
                if !cleaned {
                    self.ui.lock().map_err(|_| AuthError::Storage)?.notice = Some(
                        "The connection was updated, but some older protected credential records could not be removed. Disconnect this app in ChatGPT settings to invalidate those credentials.".into(),
                    );
                }
                Ok(())
            }
            Err(e) => {
                self.blocked.store(true, Ordering::SeqCst);
                Err(e)
            }
        }
    }
    fn status(&self) -> Result<ConnectionStatus, AuthError> {
        let _lock = ProcessLock::acquire(&self.lock_path, &mut || false)?;
        let vault = self.load()?;
        let ui = self.ui.lock().map_err(|_| AuthError::Storage)?;
        Ok(ConnectionStatus {
            available: true,
            active_account_id: vault.active,
            accounts: vault
                .accounts
                .iter()
                .map(|a| AccountStatus {
                    id: a.id.clone(),
                    label: a.label.clone(),
                    signed_in: a.tokens.is_some(),
                    plan_enabled: a.tokens.as_ref().is_some_and(|t| plan_scope(&t.scope)),
                })
                .collect(),
            pending: ui.pending_id.is_some() && ui.pending_id == vault.pending,
            error: ui.error.clone(),
            notice: ui.notice.clone(),
        })
    }
    fn cancel_local(&self) {
        self.epoch.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut ui) = self.ui.lock() {
            if let Some(cancel) = ui.cancel.take() {
                cancel.store(true, Ordering::SeqCst);
            }
            ui.pending_id = None;
            ui.error = None;
        }
    }
    fn cancel(&self) -> Result<ConnectionStatus, AuthError> {
        self.cancel_local();
        let _lock = ProcessLock::acquire(&self.lock_path, &mut || false)?;
        let mut vault = self.load()?;
        vault.pending = None;
        vault.retry_client = None;
        vault.advance()?;
        self.save(&vault)?;
        self.blocked.store(false, Ordering::SeqCst);
        drop(_lock);
        self.status()
    }
    fn begin(
        &self,
        account_id: Option<String>,
        redirect: String,
    ) -> Result<(Pending, String), AuthError> {
        self.cancel_local();
        let _lock = ProcessLock::acquire(&self.lock_path, &mut || false)?;
        let mut vault = self.load()?;
        let account = account_id
            .as_ref()
            .map(|id| {
                vault
                    .accounts
                    .iter()
                    .find(|a| a.id == *id)
                    .ok_or(AuthError::Invalid)
            })
            .transpose()?;
        if account.is_none() && vault.accounts.len() >= 16 {
            return Err(AuthError::Invalid);
        }
        let client = account
            .map(|a| a.client.clone())
            .or_else(|| vault.retry_client.clone())
            .unwrap_or_else(|| "dynamic_agent_client".into());
        let subject = account.map(|a| a.subject.clone());
        let hint = account
            .and_then(|a| a.tokens.as_ref())
            .map(|t| t.id.as_str());
        let state = random_secret();
        let nonce = random_secret();
        let verifier = Zeroizing::new(random_secret());
        let mut url = reqwest::Url::parse(AUTHORIZE).map_err(|_| AuthError::Invalid)?;
        {
            let mut query = url.query_pairs_mut();
            query
                .append_pair("response_type", "code")
                .append_pair("client_id", &client)
                .append_pair("redirect_uri", &redirect)
                .append_pair("scope", SCOPE)
                .append_pair("resource", RESOURCE)
                .append_pair("state", &state)
                .append_pair("nonce", &nonce)
                .append_pair(
                    "code_challenge",
                    &URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes())),
                )
                .append_pair("code_challenge_method", "S256")
                .append_pair("ext_agent_host_id", &vault.host);
            if client == "dynamic_agent_client" {
                query.append_pair("agent_name_hint", "Lumen");
            }
            if let Some(hint) = hint {
                query.append_pair("id_token_hint", hint);
            }
            if account.is_some_and(|a| a.tokens.as_ref().is_some_and(|t| !plan_scope(&t.scope))) {
                query.append_pair("prompt", "consent");
            }
        }
        let id = uuid::Uuid::new_v4().to_string();
        let cancel = Arc::new(AtomicBool::new(false));
        vault.advance()?;
        vault.pending = Some(id.clone());
        self.save(&vault)?;
        self.blocked.store(false, Ordering::SeqCst);
        let mut ui = self.ui.lock().map_err(|_| AuthError::Storage)?;
        ui.cancel = Some(cancel.clone());
        ui.pending_id = Some(id.clone());
        ui.error = None;
        ui.notice = None;
        Ok((
            Pending {
                id,
                account_id,
                state,
                nonce,
                verifier,
                redirect,
                generation: vault.generation,
                client,
                subject,
                cancel,
            },
            url.into(),
        ))
    }
    fn finish(&self, attempt: &Pending, callback: Callback) -> Result<(), AuthError> {
        let aborted = || attempt.cancel.load(Ordering::SeqCst);
        let _lock = ProcessLock::acquire(&self.lock_path, &mut || aborted())?;
        let mut vault = self.load()?;
        if aborted()
            || vault.generation != attempt.generation
            || vault.pending.as_deref() != Some(&attempt.id)
        {
            return Err(AuthError::Cancelled);
        }
        if attempt.account_id.is_none() {
            // Registration is not yet a verified identity. Retain only its issued
            // client ID so an expired code can be retried with fresh PKCE/state.
            vault.retry_client = Some(callback.client.clone());
            self.save(&vault)?;
        }
        let response = self.http.token(&[
            ("grant_type", "authorization_code"),
            ("client_id", &callback.client),
            ("code", &callback.code),
            ("code_verifier", &attempt.verifier),
            ("redirect_uri", &attempt.redirect),
            ("resource", RESOURCE),
        ])?;
        let claims = self.http.identity(
            response.id_token.as_deref().ok_or(AuthError::Invalid)?,
            &callback.client,
            Some(&attempt.nonce),
            &response.access_token,
        )?;
        if attempt
            .subject
            .as_ref()
            .is_some_and(|sub| *sub != claims.sub)
        {
            return Err(AuthError::Invalid);
        }
        let tokens = make_tokens(&response, &attempt.nonce, None)?;
        if aborted() {
            return Err(AuthError::Cancelled);
        }
        let id = attempt
            .account_id
            .clone()
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        if let Some(account) = vault.accounts.iter_mut().find(|a| a.id == id) {
            account.tokens = Some(tokens);
        } else {
            vault.accounts.push(Account {
                id: id.clone(),
                label: format!("ChatGPT connection {}", vault.accounts.len() + 1),
                client: callback.client,
                subject: claims.sub,
                tokens: Some(tokens),
            });
        }
        vault.active = Some(id);
        vault.pending = None;
        vault.retry_client = None;
        vault.advance()?;
        self.save(&vault)?;
        self.blocked.store(false, Ordering::SeqCst);
        Ok(())
    }
    fn finish_ui(&self, id: &str, result: Result<(), AuthError>) {
        if let Ok(mut ui) = self.ui.lock() {
            if ui.pending_id.as_deref() == Some(id) {
                ui.pending_id = None;
                ui.cancel = None;
                ui.error = result
                    .err()
                    .filter(|e| *e != AuthError::Cancelled)
                    .map(|e| e.to_string());
            }
        }
    }
    fn select(&self, id: &str) -> Result<ConnectionStatus, AuthError> {
        self.cancel_local();
        let _lock = ProcessLock::acquire(&self.lock_path, &mut || false)?;
        let mut vault = self.load()?;
        if !vault.accounts.iter().any(|a| a.id == id) {
            return Err(AuthError::Invalid);
        }
        vault.active = Some(id.into());
        vault.pending = None;
        vault.advance()?;
        self.save(&vault)?;
        self.blocked.store(false, Ordering::SeqCst);
        drop(_lock);
        self.status()
    }
    fn disconnect(&self, id: &str) -> Result<ConnectionStatus, AuthError> {
        self.cancel_local();
        self.blocked.store(true, Ordering::SeqCst);
        let _lock = ProcessLock::acquire(&self.lock_path, &mut || false)?;
        let mut vault = self.load()?;
        let account = vault
            .accounts
            .iter_mut()
            .find(|a| a.id == id)
            .ok_or(AuthError::Invalid)?;
        let old = account.tokens.take();
        self.ui.lock().map_err(|_| AuthError::Storage)?.notice = None;
        let client = account.client.clone();
        vault.pending = None;
        vault.advance()?;
        // Local logout commits before any network request. No late refresh can restore this session.
        self.save(&vault)?;
        let mut confirmed = old.is_none();
        if let Some(old) = old {
            for attempt in 0..2 {
                if self.http.revoke(&client, &old.refresh).is_ok() {
                    confirmed = true;
                    break;
                }
                if attempt == 0 {
                    std::thread::sleep(Duration::from_millis(200));
                }
            }
        }
        if !confirmed {
            let mut ui = self.ui.lock().map_err(|_| AuthError::Storage)?;
            let remote = "Signed out locally. OpenAI did not confirm remote revocation. Remove this connection in ChatGPT settings to finish disconnecting it.";
            ui.notice = Some(match ui.notice.take() {
                Some(local) => format!("{local} {remote}"),
                None => remote.into(),
            });
        }
        self.blocked.store(false, Ordering::SeqCst);
        drop(_lock);
        self.status()
    }
    fn token(&self, abort: &mut dyn FnMut() -> bool) -> Result<TokenLease, AuthError> {
        let epoch = self.epoch.load(Ordering::SeqCst);
        if abort() {
            return Err(AuthError::Cancelled);
        }
        if self.blocked.load(Ordering::SeqCst) {
            return Err(AuthError::Storage);
        }
        let _lock = ProcessLock::acquire(&self.lock_path, abort)?;
        let mut vault = self.load()?;
        let id = vault.active.clone().ok_or(AuthError::SignIn)?;
        let index = vault
            .accounts
            .iter()
            .position(|a| a.id == id)
            .ok_or(AuthError::SignIn)?;
        let account = &vault.accounts[index];
        let tokens = account.tokens.as_ref().ok_or(AuthError::SignIn)?;
        if !plan_scope(&tokens.scope) {
            return Err(AuthError::Scope);
        }
        if tokens.expires <= now().saturating_add(60) {
            // The server can rotate before its response reaches us. Persist the
            // intent before POST so a timeout or process death cannot reuse it.
            auth_store::invalidate(&self.lock_path)?;
            let response = match self.http.token(&[
                ("grant_type", "refresh_token"),
                ("client_id", &account.client),
                ("refresh_token", &tokens.refresh),
                ("resource", RESOURCE),
            ]) {
                Ok(response) => response,
                Err(AuthError::SignIn | AuthError::Invalid) => {
                    vault.accounts[index].tokens = None;
                    vault.advance()?;
                    self.save(&vault)?;
                    return Err(AuthError::SignIn);
                }
                // The refresh outcome is uncertain, so the invalidated token set
                // cannot be retried even if transport connectivity recovers.
                Err(AuthError::Network | AuthError::Timeout) => return Err(AuthError::SignIn),
                Err(error) => return Err(error),
            };
            let fresh = (|| {
                if let Some(jwt) = response.id_token.as_deref() {
                    let claims =
                        self.http
                            .identity(jwt, &account.client, None, &response.access_token)?;
                    if claims.sub != account.subject
                        || claims.nonce.as_ref().is_some_and(|n| *n != tokens.nonce)
                    {
                        return Err(AuthError::Invalid);
                    }
                }
                make_tokens(&response, &tokens.nonce, Some(tokens))
            })();
            let fresh = match fresh {
                Ok(fresh) => fresh,
                Err(_) => {
                    // The server may already have rotated the refresh token. Never retry
                    // the old token after an unverifiable successful refresh response.
                    vault.accounts[index].tokens = None;
                    vault.advance()?;
                    self.save(&vault)?;
                    return Err(AuthError::SignIn);
                }
            };
            // Persist rotation even if the caller cancelled while HTTP was in flight.
            vault.accounts[index].tokens = Some(fresh);
            vault.advance()?;
            self.save(&vault)?;
        }
        if abort() || self.epoch.load(Ordering::SeqCst) != epoch {
            return Err(AuthError::Cancelled);
        }
        let tokens = vault.accounts[index]
            .tokens
            .as_ref()
            .ok_or(AuthError::SignIn)?;
        if !plan_scope(&tokens.scope) {
            return Err(AuthError::Scope);
        }
        Ok(TokenLease {
            token: Zeroizing::new(tokens.access.clone()),
            account_id: id,
            epoch,
            revision: auth_store::revision(&self.lock_path)?,
        })
    }
    fn current(&self, lease: &TokenLease) -> bool {
        if self.blocked.load(Ordering::SeqCst) || self.epoch.load(Ordering::SeqCst) != lease.epoch {
            return false;
        }
        auth_store::revision(&self.lock_path).is_ok_and(|revision| revision == lease.revision)
    }
}
fn make_tokens(
    response: &TokenResponse,
    nonce: &str,
    old: Option<&Tokens>,
) -> Result<Tokens, AuthError> {
    response.validate()?;
    let scope = response
        .scope
        .clone()
        .or_else(|| old.map(|t| t.scope.clone()))
        .ok_or(AuthError::Invalid)?;
    if !scope.split_whitespace().any(|s| s == "openid") {
        return Err(AuthError::Invalid);
    }
    let id = response
        .id_token
        .clone()
        .or_else(|| old.map(|t| t.id.clone()))
        .ok_or(AuthError::Invalid)?;
    Ok(Tokens {
        access: response.access_token.clone(),
        refresh: response.refresh_token.clone(),
        id,
        expires: now().saturating_add(response.expires_in),
        scope,
        nonce: nonce.into(),
    })
}
fn plan_scope(scope: &str) -> bool {
    let scopes: Vec<_> = scope.split_whitespace().collect();
    scopes.contains(&"chatgpt.tokens.use.direct") && scopes.contains(&"resource.invoke")
}
pub(super) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}
fn random_secret() -> String {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}
pub struct TokenLease {
    pub token: Zeroizing<String>,
    pub(crate) account_id: String,
    epoch: u64,
    revision: [u8; 16],
}
struct Callback {
    code: Zeroizing<String>,
    client: String,
}
fn callback(target: &str, attempt: &Pending) -> Result<Callback, AuthError> {
    if target.len() > 16384 || !target.starts_with("/auth/callback?") {
        return Err(AuthError::Invalid);
    }
    let url = reqwest::Url::parse(&format!("http://127.0.0.1{target}"))
        .map_err(|_| AuthError::Invalid)?;
    if url.path() != "/auth/callback" || url.fragment().is_some() {
        return Err(AuthError::Invalid);
    }
    let mut params = HashMap::new();
    for (key, value) in url.query_pairs() {
        if params
            .insert(key.into_owned(), value.into_owned())
            .is_some()
        {
            return Err(AuthError::Invalid);
        }
    }
    if params.get("state") != Some(&attempt.state) {
        return Err(AuthError::Invalid);
    }
    if let Some(error) = params.get("error") {
        return Err(match error.as_str() {
            "access_denied" => AuthError::Cancelled,
            "server_error" | "temporarily_unavailable" => AuthError::Network,
            _ => AuthError::SignIn,
        });
    }
    let client = match params.get("client_id") {
        Some(client)
            if !client.is_empty() && client.len() <= 512 && client != "dynamic_agent_client" =>
        {
            client.clone()
        }
        None if attempt.client != "dynamic_agent_client" => attempt.client.clone(),
        _ => return Err(AuthError::Invalid),
    };
    if attempt.client != "dynamic_agent_client" && client != attempt.client {
        return Err(AuthError::Invalid);
    }
    let code = params
        .remove("code")
        .filter(|c| !c.is_empty() && c.len() <= 8192)
        .ok_or(AuthError::Invalid)?;
    Ok(Callback {
        code: Zeroizing::new(code),
        client,
    })
}
fn receive_callback(listener: TcpListener, attempt: &Pending) -> Result<Callback, AuthError> {
    listener
        .set_nonblocking(true)
        .map_err(|_| AuthError::Invalid)?;
    let deadline = Instant::now() + Duration::from_secs(180);
    while Instant::now() < deadline {
        if attempt.cancel.load(Ordering::SeqCst) {
            return Err(AuthError::Cancelled);
        }
        match listener.accept() {
            Ok((mut stream, peer)) => {
                if !peer.ip().is_loopback() {
                    continue;
                }
                // On macOS an accepted socket may inherit nonblocking mode.
                // Timeouts only bound blocking reads; browser headers can arrive in parts.
                stream
                    .set_nonblocking(false)
                    .map_err(|_| AuthError::Invalid)?;
                stream
                    .set_read_timeout(Some(Duration::from_millis(250)))
                    .map_err(|_| AuthError::Invalid)?;
                stream
                    .set_write_timeout(Some(Duration::from_millis(250)))
                    .map_err(|_| AuthError::Invalid)?;
                let request_deadline = Instant::now() + Duration::from_secs(2);
                let mut bytes = Zeroizing::new(Vec::new());
                let mut block = [0u8; 1024];
                while bytes.len() < 16384 && !bytes.windows(4).any(|w| w == b"\r\n\r\n") {
                    if attempt.cancel.load(Ordering::SeqCst) {
                        return Err(AuthError::Cancelled);
                    }
                    if Instant::now() >= deadline || Instant::now() >= request_deadline {
                        break;
                    }
                    match stream.read(&mut block) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => bytes.extend_from_slice(&block[..n]),
                    }
                }
                let complete = bytes.len() <= 16384 && bytes.windows(4).any(|w| w == b"\r\n\r\n");
                let result = complete
                    .then(|| std::str::from_utf8(&bytes).ok())
                    .flatten()
                    .and_then(|s| s.lines().next())
                    .and_then(|line| {
                        let mut parts = line.split_whitespace();
                        if parts.next()? != "GET" {
                            return None;
                        }
                        let target = parts.next()?;
                        if parts.next()? != "HTTP/1.1" || parts.next().is_some() {
                            return None;
                        }
                        Some(callback(target, attempt))
                    })
                    .unwrap_or(Err(AuthError::Invalid));
                let text = if result.is_ok() {
                    "Sign-in received. Return to Lumen to check your connection."
                } else {
                    "This sign-in response was not accepted. Return to Lumen and try again."
                };
                let response = format!("HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nContent-Security-Policy: default-src 'none'\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{text}", text.len());
                let _ = stream.write_all(response.as_bytes());
                // Unrelated local requests cannot consume the legitimate callback.
                if !matches!(result, Err(AuthError::Invalid)) {
                    return result;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(20))
            }
            Err(_) => return Err(AuthError::Invalid),
        }
    }
    Err(AuthError::Timeout)
}
fn personal_only() -> Result<(), AuthError> {
    if crate::cloud::api_client::cloud_platform_configured()
        || crate::cloud::api_client::managed_release_build()
    {
        Err(AuthError::Managed)
    } else {
        Ok(())
    }
}
#[cfg(not(test))]
type PlatformStore = crate::credential_store::NativeStore;
#[cfg(test)]
struct PlatformStore;
#[cfg(test)]
impl CredentialStore for PlatformStore {
    fn get(
        &self,
        _: &str,
        _: &str,
    ) -> Result<Option<Zeroizing<String>>, crate::credential_store::CredentialError> {
        Err(crate::credential_store::CredentialError::Unavailable)
    }
    fn set(
        &self,
        _: &str,
        _: &str,
        _: &str,
    ) -> Result<(), crate::credential_store::CredentialError> {
        Err(crate::credential_store::CredentialError::Unavailable)
    }
    fn delete(&self, _: &str, _: &str) -> Result<(), crate::credential_store::CredentialError> {
        Err(crate::credential_store::CredentialError::Unavailable)
    }
}
fn controller() -> Result<&'static Arc<Controller<PlatformStore, OfficialHttp>>, AuthError> {
    static CONTROLLER: OnceLock<Arc<Controller<PlatformStore, OfficialHttp>>> = OnceLock::new();
    personal_only()?;
    if CONTROLLER.get().is_none() {
        #[cfg(not(test))]
        let base = dirs::data_local_dir().ok_or(AuthError::Storage)?;
        #[cfg(test)]
        let base =
            std::env::temp_dir().join(format!("lumen-chatgpt-test-{}", uuid::Uuid::new_v4()));
        #[cfg(not(test))]
        let store = crate::credential_store::NativeStore;
        #[cfg(test)]
        let store = PlatformStore;
        let _ = CONTROLLER.set(Arc::new(Controller {
            store,
            http: OfficialHttp,
            lock_path: base.join("Lumen").join("chatgpt-plan").join("session.lock"),
            ui: Mutex::default(),
            blocked: AtomicBool::new(false),
            epoch: AtomicU64::new(0),
        }));
    }
    CONTROLLER.get().ok_or(AuthError::Storage)
}
pub fn status() -> Result<ConnectionStatus, AuthError> {
    personal_only()?;
    match controller()?.status() {
        Ok(status) => Ok(status),
        Err(AuthError::Storage) => Ok(ConnectionStatus {
            available: false,
            active_account_id: None,
            accounts: vec![],
            pending: false,
            error: Some(AuthError::Storage.to_string()),
            notice: None,
        }),
        Err(error) => Err(error),
    }
}
pub fn start(account_id: Option<String>) -> Result<ConnectionStatus, AuthError> {
    let controller = controller()?.clone();
    let listener =
        TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).map_err(|_| AuthError::Busy)?;
    let port = listener.local_addr().map_err(|_| AuthError::Busy)?.port();
    let (attempt, url) =
        controller.begin(account_id, format!("http://127.0.0.1:{port}/auth/callback"))?;
    #[cfg(not(test))]
    let opened = open::that(&url).is_ok();
    #[cfg(test)]
    let opened = {
        let _ = url;
        false
    };
    if !opened {
        controller.cancel()?;
        return Err(AuthError::Browser);
    }
    std::thread::spawn(move || {
        let result = receive_callback(listener, &attempt).and_then(|callback| {
            personal_only()?;
            controller.finish(&attempt, callback)
        });
        controller.finish_ui(&attempt.id, result);
    });
    status()
}
pub fn cancel() -> Result<ConnectionStatus, AuthError> {
    controller()?.cancel()
}
pub fn select(account_id: &str) -> Result<ConnectionStatus, AuthError> {
    controller()?.select(account_id)
}
pub fn disconnect(account_id: &str) -> Result<ConnectionStatus, AuthError> {
    controller()?.disconnect(account_id)
}
pub fn access_token(should_abort: &mut dyn FnMut() -> bool) -> Result<TokenLease, AuthError> {
    controller()?.token(should_abort)
}
pub fn is_current(lease: &TokenLease) -> bool {
    controller().is_ok_and(|controller| controller.current(lease))
}

#[cfg(test)]
mod tests {
    use super::super::auth_http::{Claims, ISSUER};
    use super::*;
    use crate::credential_store::CredentialError;
    use std::sync::atomic::AtomicUsize;
    #[derive(Default, Clone)]
    struct MemoryStore {
        values: Arc<Mutex<HashMap<String, Zeroizing<String>>>>,
        fail_writes: Arc<AtomicBool>,
        fail_deletes: Arc<AtomicBool>,
    }
    impl CredentialStore for MemoryStore {
        fn get(&self, _: &str, key: &str) -> Result<Option<Zeroizing<String>>, CredentialError> {
            Ok(self.values.lock().unwrap().get(key).cloned())
        }
        fn set(&self, _: &str, key: &str, value: &str) -> Result<(), CredentialError> {
            if self.fail_writes.load(Ordering::SeqCst) {
                return Err(CredentialError::Locked);
            }
            self.values
                .lock()
                .unwrap()
                .insert(key.into(), Zeroizing::new(value.into()));
            Ok(())
        }
        fn delete(&self, _: &str, key: &str) -> Result<(), CredentialError> {
            if self.fail_deletes.load(Ordering::SeqCst) {
                return Err(CredentialError::Locked);
            }
            self.values.lock().unwrap().remove(key);
            Ok(())
        }
    }
    #[derive(Clone, Default)]
    struct FakeHttp {
        calls: Arc<AtomicUsize>,
        revoke_calls: Arc<AtomicUsize>,
        delay: bool,
        revoke_fail: bool,
        terminal: bool,
        invalid_refresh: bool,
        expired_code_once: bool,
        lost_refresh_response: bool,
        refresh_revision_probe: Arc<Mutex<Option<(PathBuf, [u8; 16])>>>,
    }
    impl OAuthHttp for FakeHttp {
        fn token(&self, form: &[(&str, &str)]) -> Result<TokenResponse, AuthError> {
            let count = self.calls.fetch_add(1, Ordering::SeqCst);
            if self.delay {
                std::thread::sleep(Duration::from_millis(80));
            }
            let refreshing = form
                .iter()
                .any(|(key, value)| *key == "grant_type" && *value == "refresh_token");
            if refreshing {
                if let Some((path, previous)) = &*self.refresh_revision_probe.lock().unwrap() {
                    assert_ne!(
                        auth_store::revision(path).unwrap(),
                        *previous,
                        "refresh POST preceded durable invalidation"
                    );
                }
                if self.lost_refresh_response {
                    return Err(AuthError::Network);
                }
            }
            if !refreshing && self.expired_code_once && count == 0 {
                return Err(AuthError::SignIn);
            }
            if refreshing && self.terminal {
                return Err(AuthError::SignIn);
            }
            Ok(TokenResponse {
                access_token: format!("synthetic-access-{count}"),
                refresh_token: format!("synthetic-refresh-{count}"),
                id_token: if refreshing && self.invalid_refresh {
                    Some("synthetic-invalid-id".into())
                } else if refreshing {
                    None
                } else {
                    Some("synthetic-id".into())
                },
                token_type: "Bearer".into(),
                expires_in: 3600,
                scope: Some(SCOPE.into()),
            })
        }
        fn identity(
            &self,
            jwt: &str,
            client: &str,
            nonce: Option<&str>,
            _: &str,
        ) -> Result<Claims, AuthError> {
            if jwt == "synthetic-invalid-id" {
                return Err(AuthError::Invalid);
            }
            Ok(Claims {
                sub: "same-synthetic-subject".into(),
                iss: ISSUER.into(),
                exp: now() + 3600,
                iat: now(),
                aud: serde_json::json!(client),
                nonce: nonce.map(str::to_owned),
                azp: None,
                at_hash: None,
            })
        }
        fn revoke(&self, _: &str, _: &str) -> Result<(), AuthError> {
            self.revoke_calls.fetch_add(1, Ordering::SeqCst);
            if self.revoke_fail {
                Err(AuthError::Network)
            } else {
                Ok(())
            }
        }
    }
    struct TestController {
        controller: Arc<Controller<MemoryStore, FakeHttp>>,
        directory: PathBuf,
    }
    impl TestController {
        fn new(http: FakeHttp) -> Self {
            let directory = std::env::temp_dir()
                .join(format!("lumen-chatgpt-auth-test-{}", uuid::Uuid::new_v4()));
            let controller = Arc::new(Controller {
                store: MemoryStore::default(),
                http,
                lock_path: directory.join("session.lock"),
                ui: Mutex::default(),
                blocked: AtomicBool::new(false),
                epoch: AtomicU64::new(0),
            });
            Self {
                controller,
                directory,
            }
        }
        fn connect(&self, client: &str) -> String {
            let (pending, _) = self
                .controller
                .begin(None, "http://127.0.0.1:12345/auth/callback".into())
                .unwrap();
            let result = callback(
                &format!(
                    "/auth/callback?code=synthetic-code&state={}&client_id={client}",
                    pending.state
                ),
                &pending,
            )
            .unwrap();
            self.controller.finish(&pending, result).unwrap();
            self.controller.finish_ui(&pending.id, Ok(()));
            self.controller.load().unwrap().active.unwrap()
        }
        fn expire(&self) {
            let _lock = ProcessLock::acquire(&self.controller.lock_path, &mut || false).unwrap();
            let mut vault = self.controller.load().unwrap();
            for a in &mut vault.accounts {
                a.tokens.as_mut().unwrap().expires = 1;
            }
            self.controller.save(&vault).unwrap();
        }
    }
    impl Drop for TestController {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.directory);
        }
    }
    #[test]
    fn registration_pkce_and_callback_validation_are_bound_to_attempt() {
        let fixture = TestController::new(FakeHttp::default());
        let (pending, url) = fixture
            .controller
            .begin(None, "http://127.0.0.1:12345/auth/callback".into())
            .unwrap();
        let url = reqwest::Url::parse(&url).unwrap();
        let query: HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(query["client_id"], "dynamic_agent_client");
        assert_eq!(query["agent_name_hint"], "Lumen");
        assert_ne!(pending.state, pending.nonce);
        assert_ne!(pending.nonce, pending.verifier.as_str());
        assert_eq!(
            query["code_challenge"],
            URL_SAFE_NO_PAD.encode(Sha256::digest(pending.verifier.as_bytes()))
        );
        for target in [
            format!(
                "/auth/callback?state={}&state={}&code=x&client_id=issued",
                pending.state, pending.state
            ),
            "/auth/callback?state=wrong&code=x&client_id=issued".into(),
            format!("/auth/callback?state={}&code=x", pending.state),
            format!(
                "/auth/callback?state={}&code=x&client_id=dynamic_agent_client",
                pending.state
            ),
            format!("/callback?state={}&code=x&client_id=issued", pending.state),
        ] {
            assert!(callback(&target, &pending).is_err());
        }
        assert!(matches!(
            callback(
                &format!("/auth/callback?state={}&error=access_denied", pending.state),
                &pending
            ),
            Err(AuthError::Cancelled)
        ));
        assert!(matches!(
            callback(
                &format!("/auth/callback?state={}&error=server_error", pending.state),
                &pending
            ),
            Err(AuthError::Network)
        ));
        assert!(matches!(
            callback("/auth/callback?state=wrong&error=access_denied", &pending),
            Err(AuthError::Invalid)
        ));
        assert_eq!(fixture.controller.http.calls.load(Ordering::SeqCst), 0);
    }
    #[test]
    fn registrations_remain_distinct_and_returning_identity_cannot_be_replaced() {
        let fixture = TestController::new(FakeHttp::default());
        let first = fixture.connect("issued-one");
        let second = fixture.connect("issued-two");
        assert_ne!(first, second);
        let vault = fixture.controller.load().unwrap();
        assert_eq!(vault.accounts.len(), 2);
        let host = vault.host;
        let (pending, url) = fixture
            .controller
            .begin(
                Some(first.clone()),
                "http://127.0.0.1:54321/auth/callback".into(),
            )
            .unwrap();
        let url = reqwest::Url::parse(&url).unwrap();
        let query: HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(query["client_id"], "issued-one");
        assert_eq!(query["ext_agent_host_id"], host);
        assert!(!query.contains_key("agent_name_hint"));
        assert!(callback(
            &format!(
                "/auth/callback?state={}&code=x&client_id=issued-two",
                pending.state
            ),
            &pending
        )
        .is_err());
        assert!(callback(
            &format!("/auth/callback?state={}&code=x", pending.state),
            &pending
        )
        .is_ok());
        assert_eq!(
            fixture.controller.load().unwrap().active.as_deref(),
            Some(second.as_str())
        );
    }
    #[test]
    fn cancelled_and_replaced_callbacks_never_install_credentials() {
        let fixture = TestController::new(FakeHttp::default());
        let (pending, _) = fixture
            .controller
            .begin(None, "http://127.0.0.1:12345/auth/callback".into())
            .unwrap();
        fixture.controller.cancel().unwrap();
        assert_eq!(
            fixture.controller.finish(
                &pending,
                Callback {
                    code: Zeroizing::new("synthetic".into()),
                    client: "issued".into()
                }
            ),
            Err(AuthError::Cancelled)
        );
        assert!(fixture.controller.load().unwrap().accounts.is_empty());
        assert_eq!(fixture.controller.http.calls.load(Ordering::SeqCst), 0);
    }
    #[test]
    fn account_selection_and_logout_invalidate_leases_and_preserve_registration() {
        let fixture = TestController::new(FakeHttp::default());
        let first = fixture.connect("issued-one");
        let second = fixture.connect("issued-two");
        let lease = fixture.controller.token(&mut || false).unwrap();
        assert!(fixture.controller.current(&lease));
        fixture.controller.select(&first).unwrap();
        assert!(!fixture.controller.current(&lease));
        let lease = fixture.controller.token(&mut || false).unwrap();
        fixture.controller.disconnect(&first).unwrap();
        assert!(!fixture.controller.current(&lease));
        let vault = fixture.controller.load().unwrap();
        assert_eq!(vault.accounts.len(), 2);
        assert_eq!(vault.accounts[0].client, "issued-one");
        assert!(vault.accounts[0].tokens.is_none());
        assert!(vault
            .accounts
            .iter()
            .find(|a| a.id == second)
            .unwrap()
            .tokens
            .is_some());
        let (_, url) = fixture
            .controller
            .begin(Some(first), "http://127.0.0.1:12345/auth/callback".into())
            .unwrap();
        assert!(!url.contains("id_token_hint"));
    }
    #[test]
    fn rotation_is_serialized_between_independent_controllers() {
        let fixture = TestController::new(FakeHttp {
            delay: true,
            ..FakeHttp::default()
        });
        fixture.connect("issued");
        fixture.expire();
        let second = Arc::new(Controller {
            store: fixture.controller.store.clone(),
            http: fixture.controller.http.clone(),
            lock_path: fixture.controller.lock_path.clone(),
            ui: Mutex::default(),
            blocked: AtomicBool::new(false),
            epoch: AtomicU64::new(0),
        });
        let first = fixture.controller.clone();
        let thread = std::thread::spawn(move || first.token(&mut || false).unwrap());
        let other = second.token(&mut || false).unwrap();
        let first = thread.join().unwrap();
        assert_eq!(*first.token, *other.token);
        assert_eq!(fixture.controller.http.calls.load(Ordering::SeqCst), 2);
    }
    #[test]
    fn cancelled_refresh_still_persists_rotated_tokens_before_returning() {
        let fixture = TestController::new(FakeHttp::default());
        fixture.connect("issued");
        fixture.expire();
        let mut calls = 0;
        let result = fixture.controller.token(&mut || {
            calls += 1;
            calls >= 3
        });
        assert!(matches!(result, Err(AuthError::Cancelled)));
        let vault = fixture.controller.load().unwrap();
        assert_eq!(
            vault.accounts[0].tokens.as_ref().unwrap().refresh,
            "synthetic-refresh-1"
        );
        assert!(fixture.controller.token(&mut || false).is_ok());
        assert_eq!(fixture.controller.http.calls.load(Ordering::SeqCst), 2);
    }
    #[test]
    fn failed_rotation_storage_never_returns_new_access_token() {
        let fixture = TestController::new(FakeHttp::default());
        fixture.connect("issued");
        fixture.expire();
        fixture
            .controller
            .store
            .fail_writes
            .store(true, Ordering::SeqCst);
        assert!(matches!(
            fixture.controller.token(&mut || false),
            Err(AuthError::Storage)
        ));
        assert!(matches!(
            fixture.controller.token(&mut || false),
            Err(AuthError::Storage)
        ));
    }
    #[test]
    fn scope_denial_retains_identity_but_prevents_inference() {
        let fixture = TestController::new(FakeHttp::default());
        fixture.connect("issued");
        let mut vault = fixture.controller.load().unwrap();
        vault.accounts[0].tokens.as_mut().unwrap().scope = "openid email".into();
        fixture.controller.save(&vault).unwrap();
        let status = fixture.controller.status().unwrap();
        assert!(status.accounts[0].signed_in);
        assert!(!status.accounts[0].plan_enabled);
        assert!(matches!(
            fixture.controller.token(&mut || false),
            Err(AuthError::Scope)
        ));
    }
    #[test]
    fn remote_revocation_failure_is_honest_and_local_tokens_are_gone() {
        let fixture = TestController::new(FakeHttp {
            revoke_fail: true,
            ..FakeHttp::default()
        });
        let id = fixture.connect("issued");
        let status = fixture.controller.disconnect(&id).unwrap();
        assert!(!status.accounts[0].signed_in);
        assert!(status.notice.unwrap().contains("did not confirm"));
        assert_eq!(
            fixture.controller.http.revoke_calls.load(Ordering::SeqCst),
            2
        );
        assert!(matches!(
            fixture.controller.token(&mut || false),
            Err(AuthError::SignIn)
        ));
    }
    #[test]
    fn cross_process_logout_signal_cancels_without_loading_credentials() {
        let fixture = TestController::new(FakeHttp::default());
        let id = fixture.connect("issued");
        let lease = fixture.controller.token(&mut || false).unwrap();
        let second = Controller {
            store: fixture.controller.store.clone(),
            http: fixture.controller.http.clone(),
            lock_path: fixture.controller.lock_path.clone(),
            ui: Mutex::default(),
            blocked: AtomicBool::new(false),
            epoch: AtomicU64::new(0),
        };
        second.disconnect(&id).unwrap();
        assert!(!fixture.controller.current(&lease));
    }
    fn restarted(fixture: &TestController) -> Controller<MemoryStore, FakeHttp> {
        Controller {
            store: fixture.controller.store.clone(),
            http: fixture.controller.http.clone(),
            lock_path: fixture.controller.lock_path.clone(),
            ui: Mutex::default(),
            blocked: AtomicBool::new(false),
            epoch: AtomicU64::new(0),
        }
    }
    #[test]
    fn failed_logout_cannot_resume_after_restart_and_registration_can_reconnect() {
        let fixture = TestController::new(FakeHttp::default());
        let id = fixture.connect("issued");
        let original_host = fixture.controller.load().unwrap().host;
        let lease = fixture.controller.token(&mut || false).unwrap();
        fixture
            .controller
            .store
            .fail_writes
            .store(true, Ordering::SeqCst);
        assert!(matches!(
            fixture.controller.disconnect(&id),
            Err(AuthError::Storage)
        ));
        assert!(!fixture.controller.current(&lease));
        fixture
            .controller
            .store
            .fail_writes
            .store(false, Ordering::SeqCst);
        let restarted = restarted(&fixture);
        assert!(matches!(
            restarted.token(&mut || false),
            Err(AuthError::SignIn)
        ));
        let status = restarted.status().unwrap();
        assert!(!status.accounts[0].signed_in);
        assert!(status.notice.unwrap().contains("interrupted"));
        let (attempt, url) = restarted
            .begin(Some(id), "http://127.0.0.1:12345/auth/callback".into())
            .unwrap();
        assert_eq!(attempt.client, "issued");
        assert_eq!(restarted.load().unwrap().host, original_host);
        assert!(!url.contains("id_token_hint"));
    }
    #[test]
    fn failed_refresh_write_cannot_retry_old_rotating_token_after_restart() {
        let fixture = TestController::new(FakeHttp::default());
        fixture.connect("issued");
        fixture.expire();
        fixture
            .controller
            .store
            .fail_writes
            .store(true, Ordering::SeqCst);
        assert!(matches!(
            fixture.controller.token(&mut || false),
            Err(AuthError::Storage)
        ));
        fixture
            .controller
            .store
            .fail_writes
            .store(false, Ordering::SeqCst);
        assert!(matches!(
            restarted(&fixture).token(&mut || false),
            Err(AuthError::SignIn)
        ));
        assert_eq!(fixture.controller.http.calls.load(Ordering::SeqCst), 2);
    }
    #[test]
    fn logout_reports_cleanup_failure_without_resuming_stale_tokens() {
        let fixture = TestController::new(FakeHttp::default());
        let id = fixture.connect("issued");
        fixture
            .controller
            .store
            .fail_deletes
            .store(true, Ordering::SeqCst);
        let status = fixture.controller.disconnect(&id).unwrap();
        assert!(!status.accounts[0].signed_in);
        assert!(status.notice.unwrap().contains("could not be removed"));
        assert!(matches!(
            restarted(&fixture).token(&mut || false),
            Err(AuthError::SignIn)
        ));
    }
    #[test]
    fn unverifiable_refresh_response_requires_sign_in_without_refresh_loop() {
        let fixture = TestController::new(FakeHttp {
            invalid_refresh: true,
            ..FakeHttp::default()
        });
        fixture.connect("issued");
        fixture.expire();
        assert!(matches!(
            fixture.controller.token(&mut || false),
            Err(AuthError::SignIn)
        ));
        assert!(matches!(
            restarted(&fixture).token(&mut || false),
            Err(AuthError::SignIn)
        ));
        assert_eq!(fixture.controller.http.calls.load(Ordering::SeqCst), 2);
    }
    #[test]
    fn refresh_advances_generation_and_invalidates_old_leases() {
        let fixture = TestController::new(FakeHttp::default());
        fixture.connect("issued");
        let first = fixture.controller.token(&mut || false).unwrap();
        let generation = fixture.controller.load().unwrap().generation;
        fixture.expire();
        let second = fixture.controller.token(&mut || false).unwrap();
        assert!(fixture.controller.load().unwrap().generation > generation);
        assert!(!fixture.controller.current(&first));
        assert!(fixture.controller.current(&second));
    }
    #[test]
    fn revoked_refresh_clears_session_and_never_retries_it() {
        let fixture = TestController::new(FakeHttp {
            terminal: true,
            ..FakeHttp::default()
        });
        fixture.connect("issued");
        fixture.expire();
        assert!(matches!(
            fixture.controller.token(&mut || false),
            Err(AuthError::SignIn)
        ));
        assert!(matches!(
            restarted(&fixture).token(&mut || false),
            Err(AuthError::SignIn)
        ));
        assert_eq!(fixture.controller.http.calls.load(Ordering::SeqCst), 2);
    }
    #[test]
    fn incomplete_http_request_does_not_consume_valid_callback() {
        use std::net::{Shutdown, TcpStream};
        let fixture = TestController::new(FakeHttp::default());
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let (pending, _) = fixture
            .controller
            .begin(None, format!("http://{address}/auth/callback"))
            .unwrap();
        let target = format!(
            "/auth/callback?code=synthetic-code&state={}&client_id=issued",
            pending.state
        );
        let receiver = std::thread::spawn(move || receive_callback(listener, &pending));
        let mut incomplete = TcpStream::connect(address).unwrap();
        incomplete
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        write!(incomplete, "GET {target} HTTP/1.1\r\n").unwrap();
        incomplete.shutdown(Shutdown::Write).unwrap();
        let mut rejected = String::new();
        incomplete.read_to_string(&mut rejected).unwrap();
        assert!(rejected.contains("not accepted"));
        let mut valid = TcpStream::connect(address).unwrap();
        write!(valid, "GET {target} HTTP/1.1\r\nHost: {address}\r\n\r\n").unwrap();
        assert_eq!(receiver.join().unwrap().unwrap().client, "issued");
        assert_eq!(fixture.controller.http.calls.load(Ordering::SeqCst), 0);
    }
    #[test]
    fn callback_cancellation_interrupts_incomplete_request_reads() {
        use std::net::TcpStream;
        let fixture = TestController::new(FakeHttp::default());
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let (pending, _) = fixture
            .controller
            .begin(None, format!("http://{address}/auth/callback"))
            .unwrap();
        let cancel = pending.cancel.clone();
        let receiver = std::thread::spawn(move || receive_callback(listener, &pending));
        let mut stream = TcpStream::connect(address).unwrap();
        stream.write_all(b"GET /auth/callback?").unwrap();
        cancel.store(true, Ordering::SeqCst);
        assert!(matches!(
            receiver.join().unwrap(),
            Err(AuthError::Cancelled)
        ));
    }
    #[test]
    fn expired_registration_code_retries_issued_client_with_fresh_attempt() {
        let fixture = TestController::new(FakeHttp {
            expired_code_once: true,
            ..FakeHttp::default()
        });
        let (first, _) = fixture
            .controller
            .begin(None, "http://127.0.0.1:12345/auth/callback".into())
            .unwrap();
        assert_eq!(
            fixture.controller.finish(
                &first,
                Callback {
                    code: Zeroizing::new("expired-synthetic-code".into()),
                    client: "issued".into()
                }
            ),
            Err(AuthError::SignIn)
        );
        assert!(fixture.controller.load().unwrap().accounts.is_empty());
        let restarted = restarted(&fixture);
        let (next, url) = restarted
            .begin(None, "http://127.0.0.1:54321/auth/callback".into())
            .unwrap();
        let query: HashMap<_, _> = reqwest::Url::parse(&url)
            .unwrap()
            .query_pairs()
            .into_owned()
            .collect();
        assert_eq!(query["client_id"], "issued");
        assert!(!query.contains_key("agent_name_hint"));
        assert_ne!(first.state, next.state);
        assert_ne!(first.nonce, next.nonce);
        assert_ne!(*first.verifier, *next.verifier);
        let returned = callback(
            &format!(
                "/auth/callback?code=new-synthetic-code&state={}",
                next.state
            ),
            &next,
        )
        .unwrap();
        restarted.finish(&next, returned).unwrap();
        let vault = restarted.load().unwrap();
        assert!(vault.retry_client.is_none());
        assert_eq!(vault.accounts.len(), 1);
        assert_eq!(vault.accounts[0].client, "issued");
    }
    #[test]
    fn lost_refresh_response_never_reuses_old_token_after_restart() {
        let fixture = TestController::new(FakeHttp {
            lost_refresh_response: true,
            ..FakeHttp::default()
        });
        fixture.connect("issued");
        fixture.expire();
        let prior = auth_store::revision(&fixture.controller.lock_path).unwrap();
        *fixture
            .controller
            .http
            .refresh_revision_probe
            .lock()
            .unwrap() = Some((fixture.controller.lock_path.clone(), prior));
        assert!(matches!(
            fixture.controller.token(&mut || false),
            Err(AuthError::SignIn)
        ));
        let restarted = restarted(&fixture);
        assert!(matches!(
            restarted.token(&mut || false),
            Err(AuthError::SignIn)
        ));
        assert_eq!(fixture.controller.http.calls.load(Ordering::SeqCst), 2);
        let vault = restarted.load().unwrap();
        assert_eq!(vault.accounts[0].client, "issued");
        assert!(vault.accounts[0].tokens.is_none());
    }
    #[test]
    fn process_interruption_after_refresh_intent_requires_reconnect() {
        let fixture = TestController::new(FakeHttp::default());
        fixture.connect("issued");
        let lease = fixture.controller.token(&mut || false).unwrap();
        {
            let _lock = ProcessLock::acquire(&fixture.controller.lock_path, &mut || false).unwrap();
            auth_store::invalidate(&fixture.controller.lock_path).unwrap();
            // Simulate exiting after durable intent and before persisting a response.
        }
        assert!(!fixture.controller.current(&lease));
        assert!(matches!(
            restarted(&fixture).token(&mut || false),
            Err(AuthError::SignIn)
        ));
        assert_eq!(fixture.controller.http.calls.load(Ordering::SeqCst), 1);
    }
    #[test]
    fn fragmented_browser_headers_are_received_before_timeout() {
        use std::net::TcpStream;
        let fixture = TestController::new(FakeHttp::default());
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let (pending, _) = fixture
            .controller
            .begin(None, format!("http://{address}/auth/callback"))
            .unwrap();
        let request = format!("GET /auth/callback?code=synthetic-code&state={}&client_id=issued HTTP/1.1\r\nHost: {address}\r\n\r\n", pending.state);
        let cancel = pending.cancel.clone();
        let (sender, received) = std::sync::mpsc::channel();
        let receiver = std::thread::spawn(move || {
            let _ = sender.send(receive_callback(listener, &pending));
        });
        let mut stream = TcpStream::connect(address).unwrap();
        stream
            .set_write_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let split = request.len() / 2;
        stream.write_all(&request.as_bytes()[..split]).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        let sent = stream.write_all(&request.as_bytes()[split..]);
        let result = received.recv_timeout(Duration::from_secs(2));
        cancel.store(true, Ordering::SeqCst);
        receiver.join().unwrap();
        assert!(sent.is_ok());
        assert_eq!(result.unwrap().unwrap().client, "issued");
        assert_eq!(fixture.controller.http.calls.load(Ordering::SeqCst), 0);
    }
}
