CREATE TABLE membership_grants (
  id TEXT PRIMARY KEY,
  user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  email TEXT NOT NULL,
  source TEXT NOT NULL CHECK (source IN ('manual_payment', 'owner')),
  payment_reference TEXT NOT NULL,
  note TEXT,
  granted_by TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  UNIQUE (source, payment_reference)
);

CREATE INDEX membership_grants_user_id ON membership_grants(user_id);
CREATE INDEX membership_grants_created_at ON membership_grants(created_at);
