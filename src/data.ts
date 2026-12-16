export type Profile = {
  name: string;
  initials: string;
};

export type EmailAccount = {
  id: string;
  provider: 'google' | 'microsoft';
  email: string;
  displayName: string;
  addedAt: string;
};

export type EmailMessage = {
  id: string;
  accountId: string;
  provider: 'google' | 'microsoft';
  accountEmail: string;
  sender: string;
  senderEmail: string;
  subject: string;
  preview: string;
  body: string;
  receivedAt: string;
  unread: boolean;
};

export type OAuthClientIds = {
  google: string;
  microsoft: string;
};
