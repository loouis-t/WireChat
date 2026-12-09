ALTER TABLE messages ADD COLUMN uid TEXT;
UPDATE messages SET uid = lower(hex(randomblob(16)));
CREATE UNIQUE INDEX messages_by_uid ON messages (peer_key, uid);
