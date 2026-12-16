# LIFE OS

## Current state

The desktop app now uses the current Windows login for its profile and has a real, read-only Gmail / Outlook connection path. The sample inbox, sample accounts, invented calendar, demo tasks, and placeholder AI screens have been removed.

Implemented:

- Tauri 2 Windows desktop shell.
- Windows username profile, with no separate LIFE OS sign-in.
- OAuth authorization-code flow with PKCE in the system browser and a short-lived loopback callback.
- Gmail API and Microsoft Graph mailbox sign-in using read-only mail scopes.
- Account metadata and mail stored in the app's local SQLite database.
- Refresh tokens and access tokens stored in Windows Credential Manager through `keyring`.
- Message preview and plain-text body, local unread state, search, sync, account disconnect, and local mail removal on disconnect.
- Mail is never sent, deleted from the provider, or modified remotely.
- Disconnect deletes the local credential and local mail. It does not revoke the provider's consent grant; remove LIFE OS from the provider's account security / connected-app settings to revoke that grant.

OAuth app registration IDs are still per-developer configuration. Add your Google and/or Microsoft **client ID** in LIFE OS → Settings. Do not enter an email password or a client secret.

The connect buttons open the system's default browser and do not force an account picker or repeat Google's consent prompt. If that browser is already signed in to the provider, the existing session can make connection nearly one click. The provider still asks for approval the first time LIFE OS requests mailbox access.

## Configure Google / Gmail

1. In [Google Cloud Console](https://console.cloud.google.com/), create/select a project and enable the Gmail API.
2. Configure the OAuth consent screen. While the app is in testing, add the Google mailbox you will connect as a test user.
3. Create an OAuth client ID with application type **Desktop app**.
4. Copy the client ID into LIFE OS → Settings → Google OAuth client ID.
5. Choose **Connect Google**. Sign in and approve read-only Gmail access in the browser.

The app requests `openid`, `email`, `profile`, and `gmail.readonly`. Google categorizes Gmail read access as a restricted scope; use test mode for your own account until you have completed any verification requirements for wider distribution. See [Gmail scopes](https://developers.google.com/workspace/gmail/api/auth/scopes) and Google's [desktop loopback flow](https://developers.google.com/identity/protocols/oauth2/resources/loopback-migration).

## Configure Microsoft / Outlook

1. In [Microsoft Entra admin center](https://entra.microsoft.com/), create an app registration.
2. Add a **Mobile and desktop applications** platform with the loopback redirect `http://localhost`.
3. Request delegated `User.Read` and `Mail.Read` permissions. The app also requests `openid`, `email`, `profile`, and `offline_access` for sign-in and refresh.
4. Copy the **Application (client) ID** into LIFE OS → Settings → Microsoft application (client) ID.
5. Choose **Connect Microsoft** and finish sign-in in the browser.

The callback uses a random local port. Microsoft treats ports on a `localhost` redirect as interchangeable for native app callbacks; the app listens only on the local machine. See Microsoft's [redirect URI guidance](https://learn.microsoft.com/en-us/entra/identity-platform/reply-url) and [app registration guide](https://learn.microsoft.com/en-us/graph/auth-register-app-v2).

## Run locally

Requirements: Node.js 20+, pnpm, Rust/Cargo, and the Visual C++ build tools on Windows.

```powershell
pnpm install
pnpm tauri dev
```

The frontend can be built separately with `pnpm build`. The app data lives in the Windows user's Tauri app-data folder. Email bodies and account metadata stay in that local database; provider tokens use Windows Credential Manager.

## Architecture

- `src/App.tsx`: the small real-data UI and provider setup flow.
- `src/data.ts`: shared types only; no sample records.
- `src-tauri/src/lib.rs`: Windows profile, OAuth + PKCE, provider API requests, SQLite persistence, secure credential storage, and local mail actions.
- `src-tauri/tauri.conf.json`: Tauri 2 window, build, and security policy.

## Still to build

- Calendar synchronization and approved event creation.
- Local tasks and reminders.
- AI provider configuration, classification, summaries, action extraction, and briefings.
- Provider sync pagination, incremental sync, and robust rate-limit handling.
- Installer packaging, data export, and broader QA across Windows versions.
