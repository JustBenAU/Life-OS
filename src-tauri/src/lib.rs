use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use futures_util::future::join_all;
use keyring::Entry;
use rand::{rngs::OsRng, RngCore};
use reqwest::Client;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    env,
    sync::{Mutex, MutexGuard},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::TcpListener, time::timeout};
use url::Url;

const KEYRING_SERVICE: &str = "app.lifeos.desktop";

struct AppState {
    db: Mutex<Connection>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Profile {
    name: String,
    initials: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EmailAccount {
    id: String,
    provider: String,
    email: String,
    display_name: String,
    added_at: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EmailMessage {
    id: String,
    account_id: String,
    provider: String,
    account_email: String,
    sender: String,
    sender_email: String,
    subject: String,
    preview: String,
    body: String,
    received_at: String,
    unread: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OAuthClientIds {
    google: String,
    microsoft: String,
}

#[derive(Serialize, Deserialize)]
struct StoredTokens {
    access_token: String,
    refresh_token: String,
    expires_at: u64,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<u64>,
}

#[derive(Deserialize)]
struct GoogleUser {
    email: String,
    name: Option<String>,
}

#[derive(Deserialize)]
struct GoogleMessageList {
    messages: Option<Vec<GoogleMessageRef>>,
}

#[derive(Deserialize)]
struct GoogleMessageRef {
    id: String,
}

#[derive(Deserialize)]
struct GoogleMessageDetail {
    id: String,
    snippet: Option<String>,
    internal_date: Option<String>,
    label_ids: Option<Vec<String>>,
    payload: Option<GooglePayload>,
}

#[derive(Deserialize)]
struct GooglePayload {
    #[serde(rename = "mimeType")]
    mime_type: Option<String>,
    body: Option<GoogleBody>,
    parts: Option<Vec<GooglePayload>>,
    headers: Option<Vec<GoogleHeader>>,
}

#[derive(Deserialize)]
struct GoogleBody {
    data: Option<String>,
}

#[derive(Deserialize)]
struct GoogleHeader {
    name: String,
    value: String,
}

#[derive(Deserialize)]
struct GraphUser {
    #[serde(rename = "displayName")]
    display_name: Option<String>,
    mail: Option<String>,
    #[serde(rename = "userPrincipalName")]
    user_principal_name: Option<String>,
}

#[derive(Deserialize)]
struct GraphMessageList {
    value: Vec<GraphMessage>,
}

#[derive(Deserialize)]
struct GraphMessage {
    id: String,
    subject: Option<String>,
    #[serde(rename = "bodyPreview")]
    body_preview: Option<String>,
    body: Option<GraphBody>,
    #[serde(rename = "receivedDateTime")]
    received_at: Option<String>,
    #[serde(rename = "isRead")]
    is_read: Option<bool>,
    from: Option<GraphFrom>,
}

#[derive(Deserialize)]
struct GraphBody {
    content: Option<String>,
}

#[derive(Deserialize)]
struct GraphFrom {
    #[serde(rename = "emailAddress")]
    email_address: Option<GraphAddress>,
}

#[derive(Deserialize)]
struct GraphAddress {
    name: Option<String>,
    address: Option<String>,
}

fn db_lock(state: &AppState) -> Result<MutexGuard<'_, Connection>, String> {
    state.db.lock().map_err(|_| "The local database is busy.".to_string())
}

fn timestamp_now() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        .to_string()
}

fn read_setting(state: &AppState, name: &str) -> Result<String, String> {
    let db = db_lock(state)?;
    Ok(db
        .query_row("SELECT value FROM settings WHERE key = ?1", [name], |row| row.get(0))
        .unwrap_or_default())
}

fn query_accounts(db: &Connection) -> Result<Vec<EmailAccount>, String> {
    let mut statement = db.prepare("SELECT id, provider, email, display_name, added_at FROM accounts ORDER BY added_at DESC")
        .map_err(|e| e.to_string())?;
    let rows = statement.query_map([], |row| Ok(EmailAccount {
        id: row.get(0)?, provider: row.get(1)?, email: row.get(2)?, display_name: row.get(3)?, added_at: row.get(4)?,
    })).map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

fn write_setting(state: &AppState, name: &str, value: &str) -> Result<(), String> {
    let db = db_lock(state)?;
    db.execute(
        "INSERT INTO settings(key, value) VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![name, value],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

fn token_key(account: &EmailAccount) -> String {
    format!("{}:{}", account.provider, account.email.to_lowercase())
}

fn decode_message_text(value: &str) -> Option<String> {
    use base64::engine::general_purpose::URL_SAFE;
    URL_SAFE_NO_PAD.decode(value).or_else(|_| URL_SAFE.decode(value)).ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
}

fn plain_message_body(payload: &GooglePayload) -> Option<String> {
    if payload.mime_type.as_deref() == Some("text/plain") {
        if let Some(text) = payload.body.as_ref().and_then(|body| body.data.as_deref()).and_then(decode_message_text) {
            if !text.trim().is_empty() { return Some(text); }
        }
    }
    payload.parts.as_ref()?.iter().find_map(plain_message_body)
}

fn save_tokens(account: &EmailAccount, tokens: &StoredTokens) -> Result<(), String> {
    let entry = Entry::new(KEYRING_SERVICE, &token_key(account)).map_err(|e| e.to_string())?;
    let serialized = serde_json::to_string(tokens).map_err(|e| e.to_string())?;
    entry.set_password(&serialized).map_err(|e| e.to_string())
}

fn load_tokens(account: &EmailAccount) -> Result<StoredTokens, String> {
    let entry = Entry::new(KEYRING_SERVICE, &token_key(account)).map_err(|e| e.to_string())?;
    let serialized = entry.get_password().map_err(|e| format!("The saved {} sign-in is unavailable. Reconnect this account. ({e})", account.provider))?;
    serde_json::from_str(&serialized).map_err(|e| e.to_string())
}

fn oauth_endpoints(provider: &str) -> Result<(&'static str, &'static str, &'static str), String> {
    match provider {
        "google" => Ok((
            "https://accounts.google.com/o/oauth2/v2/auth",
            "https://oauth2.googleapis.com/token",
            "openid email profile https://www.googleapis.com/auth/gmail.readonly",
        )),
        "microsoft" => Ok((
            "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
            "https://login.microsoftonline.com/common/oauth2/v2.0/token",
            "openid email profile offline_access User.Read Mail.Read",
        )),
        _ => Err("Choose Google or Microsoft.".to_string()),
    }
}

async fn receive_oauth_code(listener: TcpListener, expected_state: String) -> Result<String, String> {
    let (mut socket, _) = timeout(Duration::from_secs(240), listener.accept())
        .await
        .map_err(|_| "Sign-in timed out. Try connecting again.".to_string())?
        .map_err(|e| e.to_string())?;
    let mut buffer = vec![0_u8; 8192];
    let size = timeout(Duration::from_secs(20), socket.read(&mut buffer))
        .await
        .map_err(|_| "The sign-in response timed out.".to_string())?
        .map_err(|e| e.to_string())?;
    let request = String::from_utf8_lossy(&buffer[..size]);
    let target = request.lines().next().and_then(|line| line.split_whitespace().nth(1))
        .ok_or_else(|| "The sign-in response was not valid.".to_string())?;
    let callback = Url::parse(&format!("http://127.0.0.1{target}")).map_err(|e| e.to_string())?;
    let returned_state = callback.query_pairs().find(|(k, _)| k == "state").map(|(_, v)| v.to_string()).unwrap_or_default();
    let code = callback.query_pairs().find(|(k, _)| k == "code").map(|(_, v)| v.to_string());
    let provider_error = callback.query_pairs().find(|(k, _)| k == "error").map(|(_, v)| v.to_string());
    let message = if returned_state != expected_state {
        "Sign-in could not be verified. Close this page and try again."
    } else if provider_error.is_some() {
        "Sign-in was cancelled. You can return to LIFE OS."
    } else {
        "Sign-in complete. You can return to LIFE OS."
    };
    let body = format!("<!doctype html><html><head><meta charset=\"utf-8\"><title>LIFE OS sign-in</title></head><body style=\"font:16px system-ui;background:#10111a;color:#eee;display:grid;place-items:center;height:90vh\"><main><h2>{message}</h2><p>You may close this browser tab.</p></main></body></html>");
    let response = format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
    let _ = socket.write_all(response.as_bytes()).await;
    if returned_state != expected_state {
        return Err("Sign-in state did not match. Try connecting again.".to_string());
    }
    if let Some(error) = provider_error {
        return Err(format!("The provider cancelled sign-in ({error})."));
    }
    code.ok_or_else(|| "No authorization code was returned.".to_string())
}

async fn exchange_code(
    client: &Client,
    provider: &str,
    token_url: &str,
    client_id: &str,
    redirect_uri: &str,
    code: &str,
    verifier: &str,
) -> Result<TokenResponse, String> {
    let scopes = oauth_endpoints(provider)?.2;
    let response = client.post(token_url).form(&[
        ("client_id", client_id),
        ("code", code),
        ("code_verifier", verifier),
        ("grant_type", "authorization_code"),
        ("redirect_uri", redirect_uri),
        ("scope", scopes),
    ]).send().await.map_err(|e| e.to_string())?;
    let status = response.status();
    if !status.is_success() {
        let detail = response.text().await.unwrap_or_default();
        return Err(format!("Token exchange failed ({status}). {detail}"));
    }
    response.json::<TokenResponse>().await.map_err(|e| e.to_string())
}

#[tauri::command]
fn windows_profile() -> Profile {
    let name = env::var("USERNAME").unwrap_or_else(|_| "Windows user".to_string());
    let initials = name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "U".to_string());
    Profile { name, initials }
}

#[tauri::command]
fn get_oauth_client_ids(state: State<'_, AppState>) -> Result<OAuthClientIds, String> {
    Ok(OAuthClientIds { google: read_setting(&state, "oauth.google.client_id")?, microsoft: read_setting(&state, "oauth.microsoft.client_id")? })
}

#[tauri::command]
fn save_oauth_client_id(provider: String, client_id: String, state: State<'_, AppState>) -> Result<(), String> {
    if !["google", "microsoft"].contains(&provider.as_str()) {
        return Err("Choose Google or Microsoft.".to_string());
    }
    let value = client_id.trim();
    if value.len() > 512 {
        return Err("That client ID is too long.".to_string());
    }
    write_setting(&state, &format!("oauth.{provider}.client_id"), value)
}

#[tauri::command]
fn list_accounts(state: State<'_, AppState>) -> Result<Vec<EmailAccount>, String> {
    let db = db_lock(&state)?;
    query_accounts(&db)
}

#[tauri::command]
async fn connect_account(app: AppHandle, provider: String, state: State<'_, AppState>) -> Result<EmailAccount, String> {
    let (authorize_url, token_url, scopes) = oauth_endpoints(&provider)?;
    let client_id = read_setting(&state, &format!("oauth.{provider}.client_id"))?;
    if client_id.trim().is_empty() {
        return Err(format!("Add your {provider} OAuth client ID in Settings first."));
    }
    let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let callback_host = if provider == "microsoft" { "localhost" } else { "127.0.0.1" };
    let redirect_uri = format!("http://{callback_host}:{port}");
    let mut random = [0_u8; 32];
    OsRng.fill_bytes(&mut random);
    let state_value = URL_SAFE_NO_PAD.encode(random);
    OsRng.fill_bytes(&mut random);
    let verifier = URL_SAFE_NO_PAD.encode(random);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let mut url = Url::parse(authorize_url).map_err(|e| e.to_string())?;
    url.query_pairs_mut()
        .append_pair("client_id", &client_id)
        .append_pair("response_type", "code")
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("response_mode", "query")
        .append_pair("scope", scopes)
        .append_pair("state", &state_value)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256");
    if provider == "google" {
        // Reuse the system browser's active Google session. Don't force a consent
        // or account-picker screen on every connection attempt.
        url.query_pairs_mut().append_pair("access_type", "offline").append_pair("include_granted_scopes", "true");
    }
    app.opener().open_url(url.as_str(), None::<&str>).map_err(|e| e.to_string())?;
    let code = receive_oauth_code(listener, state_value).await?;
    let client = Client::new();
    let response = exchange_code(&client, &provider, token_url, &client_id, &redirect_uri, &code, &verifier).await?;
    let access_token = response.access_token;
    let (email, display_name) = if provider == "google" {
        let user = client.get("https://www.googleapis.com/oauth2/v2/userinfo").bearer_auth(&access_token)
            .send().await.map_err(|e| e.to_string())?.error_for_status().map_err(|e| e.to_string())?
            .json::<GoogleUser>().await.map_err(|e| e.to_string())?;
        (user.email, user.name.unwrap_or_default())
    } else {
        let user = client.get("https://graph.microsoft.com/v1.0/me?$select=displayName,mail,userPrincipalName")
            .bearer_auth(&access_token).send().await.map_err(|e| e.to_string())?
            .error_for_status().map_err(|e| e.to_string())?.json::<GraphUser>().await.map_err(|e| e.to_string())?;
        (user.mail.or(user.user_principal_name).unwrap_or_default(), user.display_name.unwrap_or_default())
    };
    if email.is_empty() { return Err("The provider did not return an email address.".to_string()); }
    let account = EmailAccount { id: format!("{provider}:{}", email.to_lowercase()), provider, email, display_name, added_at: timestamp_now() };
    let refresh_token = response.refresh_token.or_else(|| load_tokens(&account).ok().map(|tokens| tokens.refresh_token))
        .ok_or_else(|| "Sign-in succeeded, but the provider didn't grant background access. Check that offline access is enabled for this OAuth app, then try again.".to_string())?;
    let tokens = StoredTokens {
        access_token,
        refresh_token,
        expires_at: SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() + response.expires_in.unwrap_or(3600),
    };
    save_tokens(&account, &tokens)?;
    let db = db_lock(&state)?;
    db.execute("INSERT INTO accounts(id, provider, email, display_name, added_at) VALUES(?1, ?2, ?3, ?4, ?5) ON CONFLICT(id) DO UPDATE SET display_name=excluded.display_name",
        params![account.id, account.provider, account.email, account.display_name, account.added_at]).map_err(|e| e.to_string())?;
    Ok(account)
}

async fn fresh_access_token(state: &AppState, account: &EmailAccount) -> Result<String, String> {
    let mut tokens = load_tokens(account)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    if tokens.expires_at > now + 90 { return Ok(tokens.access_token); }
    let ( _, token_url, scopes) = oauth_endpoints(&account.provider)?;
    let client_id = read_setting(state, &format!("oauth.{}.client_id", account.provider))?;
    let client = Client::new();
    let response = client.post(token_url).form(&[
        ("client_id", client_id.as_str()),
        ("refresh_token", tokens.refresh_token.as_str()),
        ("grant_type", "refresh_token"),
        ("scope", scopes),
    ]).send().await.map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err("Your provider sign-in expired. Reconnect this account in Connected Accounts.".to_string());
    }
    let refreshed = response.json::<TokenResponse>().await.map_err(|e| e.to_string())?;
    tokens.access_token = refreshed.access_token;
    if let Some(refresh_token) = refreshed.refresh_token { tokens.refresh_token = refresh_token; }
    tokens.expires_at = now + refreshed.expires_in.unwrap_or(3600);
    save_tokens(account, &tokens)?;
    Ok(tokens.access_token)
}

async fn fetch_google_messages(client: &Client, account: &EmailAccount, access_token: &str) -> Result<Vec<EmailMessage>, String> {
    let list = client.get("https://gmail.googleapis.com/gmail/v1/users/me/messages")
        .query(&[("maxResults", "40"), ("q", "in:inbox")]).bearer_auth(access_token)
        .send().await.map_err(|e| e.to_string())?.error_for_status().map_err(|e| e.to_string())?
        .json::<GoogleMessageList>().await.map_err(|e| e.to_string())?;
    let requests = list.messages.unwrap_or_default().into_iter().map(|message| {
        let client = client.clone();
        let token = access_token.to_string();
        async move {
            client.get(format!("https://gmail.googleapis.com/gmail/v1/users/me/messages/{}", message.id))
                .query(&[("format", "full"), ("metadataHeaders", "From"), ("metadataHeaders", "Subject"), ("metadataHeaders", "Date")])
                .bearer_auth(token).send().await.map_err(|e| e.to_string())?
                .error_for_status().map_err(|e| e.to_string())?.json::<GoogleMessageDetail>().await.map_err(|e| e.to_string())
        }
    });
    let responses = join_all(requests).await;
    let mut result = Vec::new();
    for item in responses {
        let detail = item?;
        let header = |name: &str| detail.payload.as_ref().and_then(|p| p.headers.as_ref())
            .and_then(|headers| headers.iter().find(|h| h.name.eq_ignore_ascii_case(name)))
            .map(|h| h.value.clone()).unwrap_or_default();
        let from = header("From");
        let sender_email = from.split('<').nth(1).unwrap_or(&from).trim_end_matches('>').trim().to_string();
        let sender = from.split('<').next().unwrap_or(&from).trim().trim_matches('"').to_string();
        result.push(EmailMessage {
            id: format!("{}:{}", account.id, detail.id), account_id: account.id.clone(), provider: account.provider.clone(),
            account_email: account.email.clone(), sender: if sender.is_empty() { sender_email.clone() } else { sender }, sender_email,
            subject: header("Subject"), preview: detail.snippet.clone().unwrap_or_default(),
            body: detail.payload.as_ref().and_then(plain_message_body).unwrap_or_else(|| detail.snippet.unwrap_or_default()),
            received_at: detail.internal_date.unwrap_or_default(),
            unread: detail.label_ids.unwrap_or_default().iter().any(|label| label == "UNREAD"),
        });
    }
    Ok(result)
}

async fn fetch_microsoft_messages(client: &Client, account: &EmailAccount, access_token: &str) -> Result<Vec<EmailMessage>, String> {
    let list = client.get("https://graph.microsoft.com/v1.0/me/mailFolders/inbox/messages?$top=40&$select=id,subject,body,bodyPreview,receivedDateTime,isRead,from&$orderby=receivedDateTime%20desc")
        .bearer_auth(access_token).header("Prefer", "outlook.body-content-type=\"text\"").send().await.map_err(|e| e.to_string())?.error_for_status().map_err(|e| e.to_string())?
        .json::<GraphMessageList>().await.map_err(|e| e.to_string())?;
    Ok(list.value.into_iter().map(|m| {
        let address = m.from.and_then(|f| f.email_address);
        let sender = address.as_ref().and_then(|a| a.name.clone()).unwrap_or_default();
        let sender_email = address.and_then(|a| a.address).unwrap_or_default();
        EmailMessage {
            id: format!("{}:{}", account.id, m.id), account_id: account.id.clone(), provider: account.provider.clone(), account_email: account.email.clone(),
            sender: if sender.is_empty() { sender_email.clone() } else { sender }, sender_email,
            subject: m.subject.unwrap_or_default(), preview: m.body_preview.clone().unwrap_or_default(), body: m.body.and_then(|b| b.content).or(m.body_preview).unwrap_or_default(),
            received_at: m.received_at.unwrap_or_default(), unread: !m.is_read.unwrap_or(true),
        }
    }).collect())
}

#[tauri::command]
async fn sync_mail(state: State<'_, AppState>) -> Result<Vec<EmailMessage>, String> {
    let accounts = {
        let db = db_lock(&state)?;
        query_accounts(&db)?
    };
    let client = Client::new();
    let mut messages = Vec::new();
    for account in &accounts {
        let access_token = fresh_access_token(&state, account).await?;
        let fetched = if account.provider == "google" {
            fetch_google_messages(&client, account, &access_token).await?
        } else {
            fetch_microsoft_messages(&client, account, &access_token).await?
        };
        messages.extend(fetched);
    }
    let mut db = db_lock(&state)?;
    let tx = db.transaction().map_err(|e| e.to_string())?;
    for message in &messages {
        tx.execute("INSERT INTO messages(id, account_id, provider, account_email, sender, sender_email, subject, preview, body, received_at, unread) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11) ON CONFLICT(id) DO UPDATE SET sender=excluded.sender, sender_email=excluded.sender_email, subject=excluded.subject, preview=excluded.preview, body=excluded.body, received_at=excluded.received_at",
            params![message.id, message.account_id, message.provider, message.account_email, message.sender, message.sender_email, message.subject, message.preview, message.body, message.received_at, message.unread]).map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())?;
    query_messages(&db)
}

fn query_messages(db: &Connection) -> Result<Vec<EmailMessage>, String> {
    let mut statement = db.prepare("SELECT id, account_id, provider, account_email, sender, sender_email, subject, preview, body, received_at, unread FROM messages ORDER BY received_at DESC")
        .map_err(|e| e.to_string())?;
    let rows = statement.query_map([], |row| Ok(EmailMessage {
        id: row.get(0)?, account_id: row.get(1)?, provider: row.get(2)?, account_email: row.get(3)?, sender: row.get(4)?, sender_email: row.get(5)?, subject: row.get(6)?, preview: row.get(7)?, body: row.get(8)?, received_at: row.get(9)?, unread: row.get::<_, i64>(10)? != 0,
    })).map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

#[tauri::command]
fn list_messages(state: State<'_, AppState>) -> Result<Vec<EmailMessage>, String> {
    let db = db_lock(&state)?;
    query_messages(&db)
}

#[tauri::command]
fn mark_message_read(id: String, state: State<'_, AppState>) -> Result<(), String> {
    let db = db_lock(&state)?;
    db.execute("UPDATE messages SET unread=0 WHERE id=?1", [id]).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn disconnect_account(id: String, state: State<'_, AppState>) -> Result<(), String> {
    let account = {
        let db = db_lock(&state)?;
        db.query_row("SELECT id, provider, email, display_name, added_at FROM accounts WHERE id=?1", [&id], |row| Ok(EmailAccount {
            id: row.get(0)?, provider: row.get(1)?, email: row.get(2)?, display_name: row.get(3)?, added_at: row.get(4)?,
        })).map_err(|e| e.to_string())?
    };
    if let Ok(entry) = Entry::new(KEYRING_SERVICE, &token_key(&account)) { let _ = entry.delete_credential(); }
    let db = db_lock(&state)?;
    db.execute("DELETE FROM messages WHERE account_id=?1", [&id]).map_err(|e| e.to_string())?;
    db.execute("DELETE FROM accounts WHERE id=?1", [&id]).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            let db = Connection::open(data_dir.join("life-os.sqlite"))?;
            db.execute_batch(
                "CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 CREATE TABLE IF NOT EXISTS accounts(id TEXT PRIMARY KEY, provider TEXT NOT NULL, email TEXT NOT NULL, display_name TEXT NOT NULL, added_at TEXT NOT NULL);
                 CREATE TABLE IF NOT EXISTS messages(id TEXT PRIMARY KEY, account_id TEXT NOT NULL, provider TEXT NOT NULL, account_email TEXT NOT NULL, sender TEXT NOT NULL, sender_email TEXT NOT NULL, subject TEXT NOT NULL, preview TEXT NOT NULL, body TEXT NOT NULL DEFAULT '', received_at TEXT NOT NULL, unread INTEGER NOT NULL DEFAULT 0);
                 CREATE INDEX IF NOT EXISTS messages_received_at ON messages(received_at DESC);",
            )?;
            if let Err(error) = db.execute("ALTER TABLE messages ADD COLUMN body TEXT NOT NULL DEFAULT ''", []) {
                if !error.to_string().contains("duplicate column name") { return Err(error.into()); }
            }
            app.manage(AppState { db: Mutex::new(db) });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            windows_profile, get_oauth_client_ids, save_oauth_client_id, list_accounts,
            connect_account, sync_mail, list_messages, mark_message_read, disconnect_account
        ])
        .run(tauri::generate_context!())
        .expect("error while running LIFE OS");
}
