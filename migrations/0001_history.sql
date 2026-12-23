CREATE TABLE IF NOT EXISTS history (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    copied_ms INTEGER NOT NULL,
    kind TEXT NOT NULL,
    label TEXT NOT NULL,
    preview TEXT NOT NULL,
    shortened INTEGER NOT NULL,
    bytes INTEGER NOT NULL,
    copy_order INTEGER
);

CREATE TABLE IF NOT EXISTS usage (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    entries INTEGER NOT NULL,
    bytes INTEGER NOT NULL
);

INSERT INTO usage
SELECT 1, count(*), coalesce(sum(bytes), 0)
FROM history
HAVING NOT EXISTS (SELECT 1 FROM usage);

CREATE TRIGGER IF NOT EXISTS count_added AFTER INSERT ON history BEGIN
    UPDATE usage SET entries = entries + 1, bytes = bytes + new.bytes WHERE id = 1;
END;

CREATE TRIGGER IF NOT EXISTS count_removed AFTER DELETE ON history BEGIN
    UPDATE usage SET entries = entries - 1, bytes = bytes - old.bytes WHERE id = 1;
END;

CREATE TABLE IF NOT EXISTS payload (
    id INTEGER PRIMARY KEY REFERENCES history(id) ON DELETE CASCADE,
    body TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS content_key (
    id INTEGER PRIMARY KEY REFERENCES history(id) ON DELETE CASCADE,
    fingerprint INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS content_key_fingerprint ON content_key(fingerprint);
CREATE INDEX IF NOT EXISTS history_copy_order ON history(coalesce(copy_order, id));
