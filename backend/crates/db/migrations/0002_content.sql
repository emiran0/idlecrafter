-- Content mirrored from content/*.toml at startup (docs/ARCHITECTURE.md §8).
CREATE TABLE content_versions (
    version   text PRIMARY KEY,
    loaded_at timestamptz NOT NULL
);

CREATE TABLE content_entries (
    key        text NOT NULL,
    kind       text NOT NULL,
    version    text NOT NULL REFERENCES content_versions (version) ON DELETE CASCADE,
    data       jsonb NOT NULL,
    deprecated boolean NOT NULL DEFAULT false,
    PRIMARY KEY (key, kind, version)
);
