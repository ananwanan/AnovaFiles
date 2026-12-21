CREATE TABLE roots (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    path BLOB NOT NULL UNIQUE,
    volume INTEGER NOT NULL,
    object INTEGER NOT NULL,
    generation INTEGER NOT NULL DEFAULT 0,
    next_generation INTEGER NOT NULL DEFAULT 1,
    state TEXT NOT NULL DEFAULT 'pending',
    enabled INTEGER NOT NULL DEFAULT 1,
    files INTEGER NOT NULL DEFAULT 0,
    dirs INTEGER NOT NULL DEFAULT 0,
    synced INTEGER,
    diagnostic TEXT NOT NULL DEFAULT ''
) STRICT;
CREATE TABLE entries (
    id INTEGER PRIMARY KEY,
    root INTEGER NOT NULL,
    scan_id INTEGER NOT NULL,
    parent INTEGER NOT NULL,
    native BLOB NOT NULL,
    folded TEXT NOT NULL,
    extension TEXT,
    volume INTEGER NOT NULL,
    object INTEGER NOT NULL,
    attributes INTEGER NOT NULL,
    bytes INTEGER,
    modified INTEGER NOT NULL,
    created INTEGER NOT NULL,
    UNIQUE (root,scan_id,parent,native)
) STRICT;
CREATE INDEX by_name ON entries(root,scan_id,folded);
CREATE INDEX by_extension ON entries(root,scan_id,extension);
PRAGMA user_version=1;
