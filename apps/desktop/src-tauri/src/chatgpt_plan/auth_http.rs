//! Official OSS OAuth wire protocol. Endpoints cannot be configured by a model or UI.
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use jsonwebtoken::{decode, decode_header, jwk::JwkSet, Algorithm, DecodingKey, Validation};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{io::Read, time::Duration};
use zeroize::{Zeroize, Zeroizing};

pub(super) const ISSUER: &str = "https://auth.openai.com";
pub(super) const AUTHORIZE: &str = "https://auth.openai.com/api/accounts/authorize";
const TOKEN: &str = "https://auth.openai.com/api/accounts/oauth/token";
const JWKS: &str = "https://auth.openai.com/.well-known/jwks.json";
const DISCOVERY: &str = "https://auth.openai.com/.well-known/openid-configuration";
pub(super) const RESOURCE: &str = "https://api.openai.com/v1";
pub(super) const SCOPE: &str =
    "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
const LIMIT: usize = 128 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AuthError {
    #[error("CHATGPT_PLAN_MANAGED: ChatGPT sign-in is available only in a personal workspace.")]
    Managed,
    #[error("CHATGPT_PLAN_STORAGE: Protected credential storage is unavailable or locked. Unlock your system credential store and try again.")]
    Storage,
    #[error("CHATGPT_PLAN_INVALID: ChatGPT sign-in could not be verified. Start sign-in again.")]
    Invalid,
    #[error("CHATGPT_PLAN_TRANSPORT: ChatGPT could not be reached. Check your connection and try again.")]
    Network,
    #[error("CHATGPT_PLAN_CANCELLED: ChatGPT sign-in was cancelled or replaced. Start again when ready.")]
    Cancelled,
    #[error("CHATGPT_PLAN_TIMEOUT: ChatGPT sign-in timed out. Start sign-in again.")]
    Timeout,
    #[error("CHATGPT_PLAN_AUTH: Sign in to this ChatGPT account again before using it.")]
    SignIn,
    #[error(
        "CHATGPT_PLAN_CONSENT: Enable ChatGPT plan usage for this connection before using it."
    )]
    Scope,
    #[error(
        "CHATGPT_PLAN_BUSY: Another Lumen window is updating this connection. Try again shortly."
    )]
    Busy,
    #[error("CHATGPT_PLAN_BROWSER: The system browser could not be opened. Check your default browser and try again.")]
    Browser,
}
impl From<crate::credential_store::CredentialError> for AuthError {
    fn from(_: crate::credential_store::CredentialError) -> Self {
        Self::Storage
    }
}

#[derive(Deserialize, Serialize)]
pub(super) struct TokenResponse {
    pub access_token: String,
    pub refresh_token: String,
    #[serde(default)]
    pub id_token: Option<String>,
    pub token_type: String,
    pub expires_in: u64,
    #[serde(default)]
    pub scope: Option<String>,
}
impl Drop for TokenResponse {
    fn drop(&mut self) {
        self.access_token.zeroize();
        self.refresh_token.zeroize();
        if let Some(id) = &mut self.id_token {
            id.zeroize();
        }
    }
}
impl TokenResponse {
    pub fn validate(&self) -> Result<(), AuthError> {
        if !self.token_type.eq_ignore_ascii_case("bearer")
            || self.access_token.is_empty()
            || self.refresh_token.is_empty()
            || self.access_token.len() > 32768
            || self.refresh_token.len() > 32768
            || self.expires_in == 0
            || self.expires_in > 86400
        {
            return Err(AuthError::Invalid);
        }
        Ok(())
    }
}
#[derive(Clone, Deserialize)]
pub(super) struct Claims {
    pub sub: String,
    pub iss: String,
    pub exp: u64,
    pub iat: u64,
    pub aud: serde_json::Value,
    #[serde(default)]
    pub nonce: Option<String>,
    #[serde(default)]
    pub azp: Option<String>,
    #[serde(default)]
    pub at_hash: Option<String>,
}

pub(super) trait OAuthHttp: Send + Sync {
    fn token(&self, form: &[(&str, &str)]) -> Result<TokenResponse, AuthError>;
    fn identity(
        &self,
        jwt: &str,
        client: &str,
        nonce: Option<&str>,
        access: &str,
    ) -> Result<Claims, AuthError>;
    fn revoke(&self, client: &str, refresh: &str) -> Result<(), AuthError>;
}
pub(super) struct OfficialHttp;
fn client() -> Result<Client, AuthError> {
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|_| AuthError::Network)
}
fn body(response: reqwest::blocking::Response) -> Result<Zeroizing<Vec<u8>>, AuthError> {
    let mut bytes = Zeroizing::new(Vec::new());
    response
        .take((LIMIT + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| AuthError::Network)?;
    if bytes.len() > LIMIT {
        return Err(AuthError::Invalid);
    }
    Ok(bytes)
}
fn get_json(url: &str) -> Result<serde_json::Value, AuthError> {
    let response = client()?.get(url).send().map_err(|_| AuthError::Network)?;
    if !response.status().is_success() {
        return Err(AuthError::Network);
    }
    serde_json::from_slice(&body(response)?).map_err(|_| AuthError::Invalid)
}
fn terminal_refresh_error(value: &str) -> bool {
    matches!(
        value,
        "invalid_grant"
            | "invalid_refresh_token"
            | "token_expired"
            | "refresh_token_expired"
            | "refresh_token_invalidated"
            | "refresh_token_reused"
    )
}
impl OAuthHttp for OfficialHttp {
    fn token(&self, form: &[(&str, &str)]) -> Result<TokenResponse, AuthError> {
        let response = client()?
            .post(TOKEN)
            .form(form)
            .send()
            .map_err(|_| AuthError::Network)?;
        let status = response.status();
        let bytes = body(response)?;
        if status.as_u16() != 200 {
            let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or_default();
            return Err(
                if terminal_refresh_error(value["error"].as_str().unwrap_or("")) {
                    AuthError::SignIn
                } else if status.is_server_error() || status.as_u16() == 429 {
                    AuthError::Network
                } else {
                    AuthError::Invalid
                },
            );
        }
        let result: TokenResponse =
            serde_json::from_slice(&bytes).map_err(|_| AuthError::Invalid)?;
        result.validate()?;
        Ok(result)
    }
    fn identity(
        &self,
        jwt: &str,
        client: &str,
        nonce: Option<&str>,
        access: &str,
    ) -> Result<Claims, AuthError> {
        let keys: JwkSet =
            serde_json::from_value(get_json(JWKS)?).map_err(|_| AuthError::Invalid)?;
        verify_identity(jwt, &keys, client, nonce, access, super::auth::now())
    }
    fn revoke(&self, client_id: &str, refresh: &str) -> Result<(), AuthError> {
        let metadata = get_json(DISCOVERY)?;
        if metadata["issuer"].as_str() != Some(ISSUER) {
            return Err(AuthError::Invalid);
        }
        let endpoint = metadata["revocation_endpoint"]
            .as_str()
            .ok_or(AuthError::Invalid)?;
        trusted_auth_endpoint(endpoint)?;
        let response = client()?
            .post(endpoint)
            .form(&[
                ("client_id", client_id),
                ("token", refresh),
                ("token_type_hint", "refresh_token"),
            ])
            .send()
            .map_err(|_| AuthError::Network)?;
        if response.status().as_u16() == 200 {
            Ok(())
        } else {
            Err(AuthError::Network)
        }
    }
}
fn trusted_auth_endpoint(value: &str) -> Result<(), AuthError> {
    let url = reqwest::Url::parse(value).map_err(|_| AuthError::Invalid)?;
    if url.scheme() != "https"
        || url.host_str() != Some("auth.openai.com")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.path().starts_with('/')
    {
        return Err(AuthError::Invalid);
    }
    Ok(())
}
pub(super) fn verify_identity(
    jwt: &str,
    keys: &JwkSet,
    client: &str,
    nonce: Option<&str>,
    access: &str,
    now: u64,
) -> Result<Claims, AuthError> {
    if jwt.len() > 32768 || client.is_empty() || client == "dynamic_agent_client" {
        return Err(AuthError::Invalid);
    }
    let header = decode_header(jwt).map_err(|_| AuthError::Invalid)?;
    if header.alg != Algorithm::RS256 || header.crit.is_some() {
        return Err(AuthError::Invalid);
    }
    let kid = header.kid.as_deref().ok_or(AuthError::Invalid)?;
    let matching: Vec<_> = keys
        .keys
        .iter()
        .filter(|key| key.common.key_id.as_deref() == Some(kid))
        .collect();
    if matching.len() != 1 {
        return Err(AuthError::Invalid);
    }
    let metadata = serde_json::to_value(matching[0]).map_err(|_| AuthError::Invalid)?;
    if metadata["alg"].as_str().is_some_and(|alg| alg != "RS256")
        || metadata["use"].as_str().is_some_and(|usage| usage != "sig")
        || metadata["key_ops"]
            .as_array()
            .is_some_and(|ops| !ops.iter().any(|op| op == "verify"))
    {
        return Err(AuthError::Invalid);
    }
    let key = DecodingKey::from_jwk(matching[0]).map_err(|_| AuthError::Invalid)?;
    let mut validation = Validation::new(Algorithm::RS256);
    validation.set_audience(&[client]);
    validation.set_issuer(&[ISSUER]);
    validation.set_required_spec_claims(&["exp", "iat", "iss", "aud", "sub"]);
    validation.leeway = 5;
    validation.validate_nbf = true;
    let claims = decode::<Claims>(jwt, &key, &validation)
        .map_err(|_| AuthError::Invalid)?
        .claims;
    if claims.sub.is_empty()
        || claims.sub.len() > 512
        || claims.iss != ISSUER
        || claims.exp.saturating_add(5) < now
        || claims.iat > now.saturating_add(5)
        || (claims.aud.as_array().is_some_and(|aud| aud.len() > 1)
            && claims.azp.as_deref() != Some(client))
        || claims.azp.as_ref().is_some_and(|azp| azp != client)
        || nonce.is_some_and(|expected| claims.nonce.as_deref() != Some(expected))
    {
        return Err(AuthError::Invalid);
    }
    if let Some(hash) = &claims.at_hash {
        let digest = Sha256::digest(access.as_bytes());
        if *hash != URL_SAFE_NO_PAD.encode(&digest[..16]) {
            return Err(AuthError::Invalid);
        }
    }
    Ok(claims)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn metadata_cannot_redirect_credentials() {
        for value in [
            "http://auth.openai.com/revoke",
            "https://auth.openai.com.evil.test/revoke",
            "https://user@auth.openai.com/revoke",
            "https://auth.openai.com:444/revoke",
            "https://auth.openai.com/revoke?token=x",
        ] {
            assert_eq!(trusted_auth_endpoint(value), Err(AuthError::Invalid));
        }
        assert!(trusted_auth_endpoint("https://auth.openai.com/api/accounts/oauth/revoke").is_ok());
    }
    #[test]
    fn terminal_errors_are_narrow() {
        assert!(terminal_refresh_error("refresh_token_reused"));
        assert!(!terminal_refresh_error("server_error"));
        assert!(!terminal_refresh_error("invalid_client"));
    }
}

#[cfg(test)]
mod jwt_tests {
    use super::*;
    use aws_lc_rs::{
        rsa::{KeyPair, KeySize},
        signature::KeyPair as _,
    };
    use serde_json::{json, Value};
    fn fixture() -> (KeyPair, JwkSet, Value) {
        let key = KeyPair::generate(KeySize::Rsa2048).unwrap();
        let public = key.public_key();
        let keys = serde_json::from_value(
            json!({"keys":[{"kty":"RSA","kid":"ephemeral-test", "alg":"RS256","use":"sig",
            "n":URL_SAFE_NO_PAD.encode(public.modulus().big_endian_without_leading_zero()),
            "e":URL_SAFE_NO_PAD.encode(public.exponent().big_endian_without_leading_zero())}]}),
        )
        .unwrap();
        let claims = json!({"iss":ISSUER,"sub":"synthetic-subject","aud":"synthetic-client", "iat":super::super::auth::now(),
            "exp":super::super::auth::now()+3600,"nonce":"synthetic-nonce"});
        (key, keys, claims)
    }
    fn signed(key: &KeyPair, claims: &Value) -> String {
        signed_header(
            key,
            claims,
            &json!({"alg":"RS256","kid":"ephemeral-test","typ":"JWT"}),
        )
    }
    fn signed_header(key: &KeyPair, claims: &Value, header: &Value) -> String {
        let header = URL_SAFE_NO_PAD.encode(serde_json::to_vec(header).unwrap());
        let input = format!(
            "{header}.{}",
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(claims).unwrap())
        );
        let mut signature = vec![0; key.public_modulus_len()];
        key.sign(
            &aws_lc_rs::signature::RSA_PKCS1_SHA256,
            &aws_lc_rs::rand::SystemRandom::new(),
            input.as_bytes(),
            &mut signature,
        )
        .unwrap();
        format!("{input}.{}", URL_SAFE_NO_PAD.encode(signature))
    }
    #[test]
    fn signed_identity_binds_issuer_audience_nonce_expiry_and_subject() {
        let (key, keys, valid) = fixture();
        let verify = |value: &Value| {
            verify_identity(
                &signed(&key, value),
                &keys,
                "synthetic-client",
                Some("synthetic-nonce"),
                "synthetic-access",
                super::super::auth::now(),
            )
        };
        assert!(verify(&valid).is_ok());
        for (field, value) in [
            ("iss", json!("https://evil.invalid")),
            ("aud", json!("other-client")),
            ("nonce", json!("other-nonce")),
            ("sub", json!("")),
            ("exp", json!(1)),
            ("iat", json!(super::super::auth::now() + 1000)),
        ] {
            let mut invalid = valid.clone();
            invalid[field] = value;
            assert!(verify(&invalid).is_err(), "accepted invalid {field}");
        }
        let mut missing = valid.clone();
        missing.as_object_mut().unwrap().remove("iat");
        assert!(verify(&missing).is_err());
    }
    #[test]
    fn unknown_duplicate_key_and_tampered_signature_fail_closed() {
        let (key, mut keys, claims) = fixture();
        let token = signed(&key, &claims);
        let mut corrupted = token.clone().into_bytes();
        let last = corrupted.len() - 8;
        corrupted[last] = if corrupted[last] == b'A' { b'B' } else { b'A' };
        assert!(verify_identity(
            std::str::from_utf8(&corrupted).unwrap(),
            &keys,
            "synthetic-client",
            Some("synthetic-nonce"),
            "synthetic-access",
            super::super::auth::now()
        )
        .is_err());
        keys.keys.push(keys.keys[0].clone());
        assert!(verify_identity(
            &token,
            &keys,
            "synthetic-client",
            Some("synthetic-nonce"),
            "synthetic-access",
            super::super::auth::now()
        )
        .is_err());
        keys.keys.clear();
        assert!(verify_identity(
            &token,
            &keys,
            "synthetic-client",
            Some("synthetic-nonce"),
            "synthetic-access",
            super::super::auth::now()
        )
        .is_err());
    }
    #[test]
    fn multiple_audiences_require_authorized_party_and_access_hash_matches() {
        let (key, keys, mut claims) = fixture();
        claims["aud"] = json!(["synthetic-client", "another-client"]);
        let verify = |value: &Value| {
            verify_identity(
                &signed(&key, value),
                &keys,
                "synthetic-client",
                Some("synthetic-nonce"),
                "synthetic-access",
                super::super::auth::now(),
            )
        };
        assert!(verify(&claims).is_err());
        claims["azp"] = json!("synthetic-client");
        assert!(verify(&claims).is_ok());
        claims["at_hash"] = json!("wrong");
        assert!(verify(&claims).is_err());
        claims["at_hash"] =
            json!(URL_SAFE_NO_PAD.encode(&Sha256::digest(b"synthetic-access")[..16]));
        assert!(verify(&claims).is_ok());
    }
    #[test]
    fn unsupported_algorithm_and_critical_headers_are_rejected() {
        let (key, keys, claims) = fixture();
        for header in [
            json!({"alg":"HS256","kid":"ephemeral-test"}),
            json!({"alg":"RS256","kid":"ephemeral-test","crit":["custom"],"custom":true}),
        ] {
            assert!(verify_identity(
                &signed_header(&key, &claims, &header),
                &keys,
                "synthetic-client",
                Some("synthetic-nonce"),
                "synthetic-access",
                super::super::auth::now()
            )
            .is_err());
        }
    }
}
