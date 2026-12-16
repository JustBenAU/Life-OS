import { useEffect, useMemo, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import {
  ArrowLeft, ArrowRight, Check, CheckCircle2, ChevronDown, ChevronRight,
  CircleHelp, Inbox, LoaderCircle, Mail, RefreshCw, Search, Settings, ShieldCheck,
  Sparkles, Unplug, UserRound, X,
} from 'lucide-react';
import type { EmailAccount, EmailMessage, OAuthClientIds, Profile } from './data';

type Page = 'Overview' | 'Unified Inbox' | 'Connected Accounts' | 'Settings';
type Provider = 'google' | 'microsoft';

const blankClientIds: OAuthClientIds = { google: '', microsoft: '' };

function App() {
  const [page, setPage] = useState<Page>('Overview');
  const [profile, setProfile] = useState<Profile>({ name: 'Windows user', initials: 'W' });
  const [accounts, setAccounts] = useState<EmailAccount[]>([]);
  const [messages, setMessages] = useState<EmailMessage[]>([]);
  const [clientIds, setClientIds] = useState<OAuthClientIds>(blankClientIds);
  const [query, setQuery] = useState('');
  const [unreadOnly, setUnreadOnly] = useState(false);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [syncing, setSyncing] = useState(false);
  const [connecting, setConnecting] = useState<Provider | null>(null);
  const [savingProvider, setSavingProvider] = useState<Provider | null>(null);
  const [confirmDisconnect, setConfirmDisconnect] = useState<EmailAccount | null>(null);
  const [toast, setToast] = useState('');
  const [error, setError] = useState('');

  const notify = (message: string) => {
    setToast(message);
    window.setTimeout(() => setToast(''), 3200);
  };

  const loadAccounts = async () => setAccounts(await invoke<EmailAccount[]>('list_accounts'));

  useEffect(() => {
    let alive = true;
    const start = async () => {
      try {
        const [currentProfile, savedIds, connected] = await Promise.all([
          invoke<Profile>('windows_profile'),
          invoke<OAuthClientIds>('get_oauth_client_ids'),
          invoke<EmailAccount[]>('list_accounts'),
        ]);
        if (!alive) return;
        setProfile(currentProfile);
        setClientIds(savedIds);
        setAccounts(connected);
        if (connected.length > 0) {
          try {
            const synced = await invoke<EmailMessage[]>('sync_mail');
            if (alive) setMessages(synced);
          } catch (e) {
            if (alive) setError(String(e));
            const savedMessages = await invoke<EmailMessage[]>('list_messages');
            if (alive) setMessages(savedMessages);
          }
        } else {
          const savedMessages = await invoke<EmailMessage[]>('list_messages');
          if (alive) setMessages(savedMessages);
        }
      } catch (e) {
        if (alive) setError(String(e));
      } finally {
        if (alive) setLoading(false);
      }
    };
    void start();
    return () => { alive = false; };
  }, []);

  const filteredMessages = useMemo(() => messages.filter((message) => {
    const text = `${message.sender} ${message.senderEmail} ${message.subject} ${message.preview} ${message.body} ${message.accountEmail}`.toLowerCase();
    return (!query || text.includes(query.toLowerCase())) && (!unreadOnly || message.unread);
  }).sort((a, b) => toTimestamp(b.receivedAt) - toTimestamp(a.receivedAt)), [messages, query, unreadOnly]);
  const selectedMessage = messages.find((message) => message.id === selectedId) ?? null;
  const unreadCount = messages.filter((message) => message.unread).length;
  const greeting = new Date().getHours() < 12 ? 'Good morning' : new Date().getHours() < 17 ? 'Good afternoon' : 'Good evening';

  const syncInbox = async () => {
    setSyncing(true);
    setError('');
    try {
      const freshMessages = await invoke<EmailMessage[]>('sync_mail');
      setMessages(freshMessages);
      notify(`Inbox synced · ${freshMessages.length} messages`);
    } catch (e) {
      setError(String(e));
    } finally {
      setSyncing(false);
    }
  };

  const connect = async (provider: Provider) => {
    if (!clientIds[provider].trim()) {
      setPage('Settings');
      notify(`Add your ${provider === 'google' ? 'Google' : 'Microsoft'} app client ID first`);
      return;
    }
    setConnecting(provider);
    setError('');
    try {
      const account = await invoke<EmailAccount>('connect_account', { provider });
      setAccounts((current) => [account, ...current.filter((item) => item.id !== account.id)]);
      setPage('Unified Inbox');
      const freshMessages = await invoke<EmailMessage[]>('sync_mail');
      setMessages(freshMessages);
      notify(`Connected ${account.email}`);
    } catch (e) {
      setError(String(e));
    } finally {
      setConnecting(null);
    }
  };

  const saveClientId = async (provider: Provider) => {
    setSavingProvider(provider);
    setError('');
    try {
      await invoke('save_oauth_client_id', { provider, clientId: clientIds[provider] });
      notify(`${provider === 'google' ? 'Google' : 'Microsoft'} client ID saved on this PC`);
    } catch (e) {
      setError(String(e));
    } finally {
      setSavingProvider(null);
    }
  };

  const markRead = async (message: EmailMessage) => {
    setSelectedId(message.id);
    if (!message.unread) return;
    setMessages((current) => current.map((item) => item.id === message.id ? { ...item, unread: false } : item));
    try { await invoke('mark_message_read', { id: message.id }); }
    catch (e) { setError(String(e)); }
  };

  const disconnect = async (account: EmailAccount) => {
    try {
      await invoke('disconnect_account', { id: account.id });
      setAccounts((current) => current.filter((item) => item.id !== account.id));
      setMessages((current) => current.filter((item) => item.accountId !== account.id));
      if (selectedMessage?.accountId === account.id) setSelectedId(null);
      setConfirmDisconnect(null);
      notify(`${account.email} disconnected; local messages and tokens cleared`);
    } catch (e) { setError(String(e)); }
  };

  return <div className="app-shell real-app">
    <aside className="sidebar">
      <button className="brand" onClick={() => { setPage('Overview'); setSelectedId(null); }} aria-label="LIFE OS home">
        <span className="brand-mark"><Sparkles size={19}/></span><span className="brand-word">life<span>os</span></span>
      </button>
      <div className="workspace-pill"><span className="avatar tiny">{profile.initials}</span><span>{profile.name}’s workspace</span></div>
      <div className="nav-caption">YOUR WORKSPACE</div>
      <nav>
        <button className={`nav-item ${page === 'Overview' ? 'active' : ''}`} onClick={() => { setPage('Overview'); setSelectedId(null); }}><UserRound size={17}/><span>Overview</span></button>
        <button className={`nav-item ${page === 'Unified Inbox' ? 'active' : ''}`} onClick={() => { setPage('Unified Inbox'); setSelectedId(null); }}><Inbox size={17}/><span>Inbox</span>{unreadCount > 0 && <span className="nav-count">{unreadCount}</span>}</button>
        <button className={`nav-item ${page === 'Connected Accounts' ? 'active' : ''}`} onClick={() => setPage('Connected Accounts')}><Unplug size={17}/><span>Connected accounts</span><span className="nav-count">{accounts.length}</span></button>
      </nav>
      <div className="sidebar-bottom">
        <button className={`nav-item ${page === 'Settings' ? 'active' : ''}`} onClick={() => setPage('Settings')}><Settings size={17}/><span>Settings</span></button>
        <div className="sidebar-user"><div className="avatar">{profile.initials}</div><div className="user-text"><strong>{profile.name}</strong><span>Windows account</span></div></div>
      </div>
    </aside>

    <main className="main-area">
      <header className="topbar"><div className="crumb"><span>{profile.name}</span><ChevronRight size={14}/><strong>{page}</strong></div><div className="top-actions">
        <div className="search-global"><Search size={15}/><input value={query} onChange={(e) => setQuery(e.target.value)} placeholder="Search your mail..."/></div>
        <button className="icon-button" title="Refresh inbox" onClick={syncInbox} disabled={syncing}><RefreshCw size={16} className={syncing ? 'spin' : ''}/></button>
        <div className="top-divider"/><div className="profile-chip"><div className="avatar tiny">{profile.initials}</div><span>{profile.name}</span><ChevronDown size={13}/></div>
      </div></header>

      <div className="page-content real-page">
        {error && <div className="error-banner"><CircleHelp size={16}/><span>{error}</span><button onClick={() => setError('')} aria-label="Dismiss"><X size={15}/></button></div>}
        {page === 'Overview' && <>
          <div className="welcome-row"><div><div className="eyebrow">YOUR WINDOWS PROFILE</div><h1>{greeting}, {profile.name} <span className="wave">✦</span></h1><p>This workspace is local to your Windows account.</p></div><button className="btn-primary" onClick={() => setPage('Connected Accounts')}><Mail size={15}/> Connect email</button></div>
          {accounts.length === 0 ? <section className="panel first-account-card"><div className="first-account-orb"><Mail size={22}/></div><div><span className="eyebrow">START WITH YOUR INBOX</span><h2>Connect an email account</h2><p>Continue in your default browser. Existing provider sessions are reused when available; first-time access needs approval.</p><div className="provider-actions"><button className="btn-primary" onClick={() => void connect('google')} disabled={connecting !== null}><span className="provider-letter google-letter">G</span>{connecting === 'google' ? 'Waiting for Google…' : 'Continue with Google'}</button><button className="btn-quiet" onClick={() => void connect('microsoft')} disabled={connecting !== null}><span className="provider-letter microsoft-letter">⊞</span>{connecting === 'microsoft' ? 'Waiting for Microsoft…' : 'Continue with Microsoft'}</button></div><button className="text-link setup-link" onClick={() => setPage('Settings')}>Set up OAuth client IDs <ArrowRight size={14}/></button></div></section>
          : <div className="real-overview-grid"><section className="panel mail-overview"><div className="section-title"><div><h2>Recent mail</h2><span>{unreadCount} unread · {messages.length} loaded</span></div><button className="text-link" onClick={() => setPage('Unified Inbox')}>Open inbox <ArrowRight size={14}/></button></div>
            {loading ? <div className="empty-state"><LoaderCircle className="spin" size={22}/><span>Loading inbox…</span></div> : messages.length === 0 ? <EmptyInbox onConnect={() => setPage('Connected Accounts')}/> : messages.slice(0, 6).map((mail) => <button className="overview-mail-row" key={mail.id} onClick={() => { setPage('Unified Inbox'); void markRead(mail); }}><span className={`sender-avatar ${mail.provider === 'google' ? 'violet' : 'blue'}`}>{mail.sender.slice(0,1).toUpperCase()}</span><span><b>{mail.sender || mail.senderEmail}</b><strong>{mail.subject || '(no subject)'}</strong><small>{mail.preview}</small></span><time>{formatDate(mail.receivedAt)}</time>{mail.unread && <i className="unread-dot"/>}</button>)}</section>
            <aside className="panel inbox-status"><span className="stat-icon violet-bg"><Inbox size={18}/></span><div className="inbox-number">{unreadCount}</div><b>Unread messages</b><p>Across {accounts.length} connected {accounts.length === 1 ? 'account' : 'accounts'}.</p><button className="btn-quiet full-btn" onClick={() => setPage('Unified Inbox')}>Go to inbox <ArrowRight size={14}/></button><div className="privacy-note"><ShieldCheck size={14}/> Tokens in Windows Credential Manager. Mail stored locally.</div></aside>
          </div>}
          <div className="local-footer"><ShieldCheck size={14}/> Profile from Windows login <span>·</span> Email access is read-only</div>
        </>}

    {page === 'Unified Inbox' && <>
          <div className="page-heading"><div><div className="eyebrow">YOUR CONNECTED MAILBOXES</div><h1>Inbox</h1><p>{accounts.length} connected · {unreadCount} unread · read-only access</p></div><button className="btn-primary" onClick={() => void syncInbox()} disabled={syncing}><RefreshCw size={14} className={syncing ? 'spin' : ''}/>{syncing ? 'Syncing…' : 'Sync now'}</button></div>
          <div className="inbox-layout real-inbox-layout"><section className="panel inbox-list-panel"><div className="inbox-toolbar"><div className="inbox-filters"><button className={!unreadOnly ? 'selected' : ''} onClick={() => setUnreadOnly(false)}>All mail</button><button className={unreadOnly ? 'selected' : ''} onClick={() => setUnreadOnly(true)}>Unread</button></div><span className="mail-count">{filteredMessages.length} messages</span></div>
            {loading ? <div className="empty-state"><LoaderCircle className="spin" size={22}/><span>Loading inbox…</span></div> : filteredMessages.length === 0 ? <EmptyInbox onConnect={() => setPage('Connected Accounts')}/> : filteredMessages.map((mail) => <button key={mail.id} className={`email-row ${selectedId === mail.id ? 'selected' : ''} ${mail.unread ? 'unread' : ''}`} onClick={() => void markRead(mail)}><span className={`sender-avatar ${mail.provider === 'google' ? 'violet' : 'blue'}`}>{mail.sender.slice(0,1).toUpperCase()}</span><span className="email-row-body"><span className="email-row-top"><strong>{mail.sender || mail.senderEmail}</strong><time>{formatDate(mail.receivedAt)}</time></span><span className="email-subject">{mail.subject || '(no subject)'}</span><span className="email-preview">{mail.preview}</span><span className="email-meta"><span className="category-tag">{mail.provider === 'google' ? 'Gmail' : 'Outlook'}</span><span className="account-source">{mail.accountEmail}</span></span></span>{mail.unread && <i className="unread-dot"/>}</button>)}
          </section><section className="panel email-detail">{selectedMessage ? <><div className="detail-actions"><button className="icon-button small" onClick={() => setSelectedId(null)}><ArrowLeft size={15}/></button><span/><button className="icon-button small" onClick={() => void markRead(selectedMessage)} title="Mark read locally"><Check size={15}/></button></div><div className="detail-label"><span className="category-tag">{selectedMessage.provider === 'google' ? 'Gmail' : 'Outlook'} · {selectedMessage.accountEmail}</span></div><h2>{selectedMessage.subject || '(no subject)'}</h2><div className="detail-sender"><span className={`sender-avatar ${selectedMessage.provider === 'google' ? 'violet' : 'blue'}`}>{selectedMessage.sender.slice(0,1).toUpperCase()}</span><div><b>{selectedMessage.sender || selectedMessage.senderEmail}</b><span>{selectedMessage.senderEmail}</span></div><time>{formatDate(selectedMessage.receivedAt)}</time></div><div className="message-body"><pre className="message-content">{selectedMessage.body || selectedMessage.preview || 'This message has no preview text.'}</pre></div><div className="read-only-note"><ShieldCheck size={15}/><span>Read-only connection. Sending, deleting, and changing provider mail are disabled.</span></div></> : <div className="detail-placeholder"><div className="placeholder-icon"><Mail size={22}/></div><b>Select a message</b><span>Your email is fetched directly from the connected provider and kept in this Windows profile.</span></div>}</section></div>
        </>}

        {page === 'Connected Accounts' && <>
          <div className="page-heading"><div><div className="eyebrow">OAUTH CONNECTIONS</div><h1>Connected accounts</h1><p>Your default browser session is reused when available. No email passwords are entered into LIFE OS.</p></div></div>
          <section className="panel accounts-panel"><div className="section-title"><div><h2>Connected mailboxes</h2><span>{accounts.length} accounts</span></div><button className="icon-button small" onClick={() => void loadAccounts()} title="Refresh account list"><RefreshCw size={14}/></button></div>
            {accounts.length === 0 ? <div className="accounts-empty"><div className="placeholder-icon"><Unplug size={20}/></div><b>No accounts connected</b><span>Connect through Google or Microsoft’s secure sign-in page.</span></div> : accounts.map((account) => <div className="connected-account-row" key={account.id}><span className={`provider-large ${account.provider === 'google' ? 'google' : 'microsoft'}`}>{account.provider === 'google' ? 'G' : '⊞'}</span><div className="account-info"><b>{account.displayName || account.email}</b><span>{account.email}</span></div><div className="account-status"><span><i className="online-dot"/> Connected</span><small>Read mail only · synced locally</small></div><button className="btn-quiet" onClick={() => setConfirmDisconnect(account)}>Disconnect</button></div>)}
          </section>
          <div className="connect-provider-grid"><ProviderCard provider="google" busy={connecting === 'google'} onConnect={() => void connect('google')}/><ProviderCard provider="microsoft" busy={connecting === 'microsoft'} onConnect={() => void connect('microsoft')}/></div>
          <div className="security-line"><ShieldCheck size={15}/> Sign-in uses OAuth with PKCE. Refresh tokens stay in Windows Credential Manager; mailbox data stays in this user’s local app database.</div>
        </>}

        {page === 'Settings' && <>
          <div className="page-heading"><div><div className="eyebrow">LOCAL APP SETTINGS</div><h1>Settings</h1><p>Your profile follows the Windows account that launches LIFE OS.</p></div></div>
          <div className="settings-grid-real"><section className="panel settings-card"><div className="section-title"><div><h2>Windows profile</h2><span>Read from the current Windows session</span></div></div><div className="windows-profile-row"><div className="avatar">{profile.initials}</div><div><b>{profile.name}</b><span>Windows login · local to this PC</span></div></div><div className="privacy-note inline-note"><ShieldCheck size={14}/> LIFE OS doesn’t create another profile or ask for a separate password.</div></section>
            <section className="panel settings-card"><div className="section-title"><div><h2>OAuth app IDs</h2><span>Public client IDs only — never paste a client secret here</span></div></div><div className="client-config"><label htmlFor="googleClientId">Google OAuth client ID</label><input id="googleClientId" value={clientIds.google} onChange={(e) => setClientIds((ids) => ({ ...ids, google: e.target.value }))} placeholder="...apps.googleusercontent.com" autoComplete="off"/><small>Register a Desktop app in Google Cloud and enable the Gmail API.</small><button className="btn-quiet" disabled={savingProvider !== null} onClick={() => void saveClientId('google')}>{savingProvider === 'google' ? 'Saving…' : 'Save Google ID'}</button></div><div className="client-config"><label htmlFor="microsoftClientId">Microsoft application (client) ID</label><input id="microsoftClientId" value={clientIds.microsoft} onChange={(e) => setClientIds((ids) => ({ ...ids, microsoft: e.target.value }))} placeholder="00000000-0000-0000-0000-000000000000" autoComplete="off"/><small>Register a public desktop app in Microsoft Entra with the loopback redirect enabled.</small><button className="btn-quiet" disabled={savingProvider !== null} onClick={() => void saveClientId('microsoft')}>{savingProvider === 'microsoft' ? 'Saving…' : 'Save Microsoft ID'}</button></div></section>
          </div>
          <div className="security-line"><ShieldCheck size={15}/> Client IDs are app identifiers, not passwords. OAuth tokens are stored in Windows Credential Manager.</div>
        </>}
      </div>
    </main>
    {toast && <div className="toast"><CheckCircle2 size={17}/>{toast}</div>}
    {confirmDisconnect && <div className="modal-backdrop" onMouseDown={() => setConfirmDisconnect(null)}><div className="modal" onMouseDown={(event) => event.stopPropagation()}><div className="modal-head"><div><h2>Disconnect {confirmDisconnect.email}?</h2><p>This removes the saved sign-in and its locally stored messages from this Windows profile.</p></div><button className="icon-button" onClick={() => setConfirmDisconnect(null)} aria-label="Close"><X size={18}/></button></div><div className="disconnect-note"><ShieldCheck size={15}/> LIFE OS does not send or delete anything in the mailbox. To revoke the provider’s consent, also remove LIFE OS in your Google or Microsoft account security settings.</div><div className="modal-actions"><button className="btn-quiet" onClick={() => setConfirmDisconnect(null)}>Cancel</button><button className="btn-danger" onClick={() => void disconnect(confirmDisconnect)}>Disconnect account</button></div></div></div>}
  </div>;
}

function EmptyInbox({ onConnect }: { onConnect: () => void }) {
  return <div className="empty-state"><Inbox size={27}/><b>No messages to show</b><span>Connect a mailbox or change your search.</span><button className="text-link" onClick={onConnect}>Manage connected accounts <ArrowRight size={13}/></button></div>;
}

function ProviderCard({ provider, busy, onConnect }: { provider: Provider; busy: boolean; onConnect: () => void }) {
  const google = provider === 'google';
  return <section className="panel provider-card"><span className={`provider-large ${google ? 'google' : 'microsoft'}`}>{google ? 'G' : '⊞'}</span><div><b>{google ? 'Google / Gmail' : 'Microsoft / Outlook'}</b><span>Read-only mail access through provider sign-in</span></div><button className={google ? 'btn-primary' : 'btn-quiet'} onClick={onConnect} disabled={busy}>{busy ? <><LoaderCircle className="spin" size={14}/> Waiting…</> : `Continue with ${google ? 'Google' : 'Microsoft'}`}</button></section>;
}

function formatDate(value: string) {
  const timestamp = toTimestamp(value);
  if (timestamp === 0) return value;
  const date = new Date(timestamp);
  const sameDay = date.toDateString() === new Date().toDateString();
  return sameDay ? date.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' }) : date.toLocaleDateString([], { month: 'short', day: 'numeric' });
}

function toTimestamp(value: string) {
  const date = /^\d+$/.test(value) ? new Date(Number(value)) : new Date(value);
  return Number.isNaN(date.getTime()) ? 0 : date.getTime();
}

export default App;
