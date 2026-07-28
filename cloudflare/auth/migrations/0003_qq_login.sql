CREATE TABLE social_identities_with_qq (
  provider TEXT NOT NULL CHECK (provider IN ('wechat', 'alipay', 'qq')),
  provider_subject TEXT NOT NULL,
  user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  PRIMARY KEY (provider, provider_subject)
);

INSERT INTO social_identities_with_qq
  (provider, provider_subject, user_id, created_at, updated_at)
SELECT provider, provider_subject, user_id, created_at, updated_at
FROM social_identities;

DROP TABLE social_identities;
ALTER TABLE social_identities_with_qq RENAME TO social_identities;
CREATE INDEX social_identities_user_id ON social_identities(user_id);

CREATE TABLE social_login_requests_with_qq (
  id TEXT PRIMARY KEY,
  provider TEXT NOT NULL CHECK (provider IN ('wechat', 'alipay', 'qq')),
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

INSERT INTO social_login_requests_with_qq
  (id, provider, state_hash, poll_secret_hash, status, user_id, error_message,
   expires_at, created_at, completed_at)
SELECT id, provider, state_hash, poll_secret_hash, status, user_id, error_message,
       expires_at, created_at, completed_at
FROM social_login_requests;

DROP TABLE social_login_requests;
ALTER TABLE social_login_requests_with_qq RENAME TO social_login_requests;
CREATE INDEX social_login_requests_expires_at
  ON social_login_requests(expires_at);
