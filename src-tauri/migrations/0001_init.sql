CREATE TABLE peers (
    public_key TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    endpoint TEXT NOT NULL,
    allowed_ip TEXT NOT NULL,
    listen_port INTEGER NOT NULL UNIQUE
);

CREATE TABLE messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    peer_key TEXT NOT NULL REFERENCES peers (public_key) ON DELETE CASCADE,
    outgoing BOOLEAN NOT NULL,
    content TEXT NOT NULL,
    timestamp DATETIME NOT NULL,
    delivered BOOLEAN NOT NULL DEFAULT 0
);

CREATE INDEX messages_by_peer ON messages (peer_key, id);
