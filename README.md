# LIFE OS

LIFE OS is a Windows desktop app for connecting a mailbox and managing your day. It uses your Windows account name for the local profile and stores mail data on this PC.

## Download for Windows

Download the latest **LIFE OS Windows Setup** from the [GitHub Releases page](https://github.com/JustBenAU/Life-OS/releases). Run the `.exe` installer. Windows may show an unknown-publisher prompt because releases are currently unsigned. LIFE OS requires the Microsoft Edge WebView2 Runtime, which is present on most supported Windows PCs.

## Connect Gmail or Outlook

The app uses read-only Gmail and Microsoft Graph permissions. Each person needs to configure their own OAuth client ID in Settings before connecting an account. See [DEVELOPMENT.md](DEVELOPMENT.md) for setup steps. Provider approval is required the first time; the app never asks for an email password, and it never sends, deletes, or changes messages remotely.

Google's Gmail read scope is restricted, so broad public access requires Google's verification. Until that is complete, Gmail use is limited by the OAuth project's testing/verification settings.

## Build from source

Windows 10/11, Node.js 20+, pnpm, Rust/Cargo, and Visual C++ Build Tools are required.

```powershell
pnpm install --frozen-lockfile
pnpm tauri dev
```

Build a Windows installer with `pnpm tauri build`. The setup executable is created in `src-tauri/target/release/bundle/nsis/`.

## Updates

To automatically publish commits from a local clone, enable the included post-commit hook once with `git config core.hooksPath .githooks`. Each commit then pushes its branch to GitHub. A GitHub Actions workflow builds the Windows setup `.exe` and refreshes the latest download for pushes to `main`. Push a `v*` tag to create a versioned release.
