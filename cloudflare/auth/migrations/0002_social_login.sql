ALTER TABLE users ADD COLUMN display_name TEXT;

CREATE TABLE social_identities (
  provider TEXT NOT NULL CHECK (provider IN ('wechat', 'alipay')),
  provider_subject TEXT NOT NULL,
  user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  PRIMARY KEY (provider, provider_subject)
);

CREATE TABLE social_login_requests (
  id TEXT PRIMARY KEY,
  provider TEXT NOT NULL CHECK (provider IN ('wechat', 'alipay')),
  state_hash TEXT NOT NULL UNIQUE,
  poll_secret_hash TEXT NOT NULL,
  status TEXT NOT NULL DEFAULT 'pending'
    CHECK (status IN ('pending', 'approved', 'consumed', 'failed', 'expired')),
  user_id TEXT REFERENCES users(id) ON DELETE SET NULL,
  error_message TEXT,
  expires_at INTEGER NOT NULL,
  created_at INTEGER NOT NULL,
  completed_at INTEGER
);

CREATE INDEX social_identities_user_id ON social_identities(user_id);
CREATE INDEX social_login_requests_expires_at ON social_login_requests(expires_at);
