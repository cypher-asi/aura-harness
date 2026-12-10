-- Notes: each user's synced note folders ("libraries"), the files in
-- them, and the contents aura-api keeps for them in its private Vercel
-- Blob store (repos/aura-api/README.md, "Notes").
--
-- A library is one synced folder, found by its name. Each file row is a
-- path's latest state: a version bumped by every commit to the path, the
-- SHA-256 of its contents (NULL for a deletion, which stays as a
-- tombstone) and the library's commit number (`seq`) that last wrote it,
-- so a device reads what changed since the last number it saw. Objects
-- are the contents themselves, by hash: their bytes live in Blob, and a
-- row says whether they are stored there yet.
--
-- Notes are one user's, not their org's: every policy binds the user as
-- well as the org, so a shared org never shows one member's notes to
-- another.

CREATE TABLE note_libraries (
    org_id     uuid        NOT NULL REFERENCES orgs (org_id) ON DELETE CASCADE,
    user_id    uuid        NOT NULL,
    library_id uuid        NOT NULL,
    name       text        NOT NULL CHECK (char_length(name) BETWEEN 1 AND 120),
    seq        bigint      NOT NULL DEFAULT 0 CHECK (seq >= 0),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (org_id, user_id, library_id),
    UNIQUE (org_id, user_id, name)
);

CREATE TABLE note_files (
    org_id     uuid        NOT NULL,
    user_id    uuid        NOT NULL,
    library_id uuid        NOT NULL,
    path       text        NOT NULL CHECK (char_length(path) BETWEEN 1 AND 1024),
    version    integer     NOT NULL CHECK (version >= 1),
    sha256     text        CHECK (sha256 ~ '^[0-9a-f]{64}$'),
    size       bigint      NOT NULL CHECK (size >= 0),
    seq        bigint      NOT NULL CHECK (seq >= 1),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (org_id, user_id, library_id, path),
    FOREIGN KEY (org_id, user_id, library_id)
        REFERENCES note_libraries (org_id, user_id, library_id) ON DELETE CASCADE
);

-- The changes feed, and which files still use an object.
CREATE INDEX note_files_feed ON note_files (org_id, user_id, library_id, seq);
CREATE INDEX note_files_by_object ON note_files (org_id, user_id, sha256)
    WHERE sha256 IS NOT NULL;

CREATE TABLE note_objects (
    org_id     uuid        NOT NULL,
    user_id    uuid        NOT NULL,
    sha256     text        NOT NULL CHECK (sha256 ~ '^[0-9a-f]{64}$'),
    size       bigint      NOT NULL CHECK (size >= 0),
    stored     boolean     NOT NULL DEFAULT false,
    touched_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (org_id, user_id, sha256)
);

ALTER TABLE note_libraries ENABLE ROW LEVEL SECURITY;
ALTER TABLE note_libraries FORCE ROW LEVEL SECURITY;
ALTER TABLE note_files ENABLE ROW LEVEL SECURITY;
ALTER TABLE note_files FORCE ROW LEVEL SECURITY;
ALTER TABLE note_objects ENABLE ROW LEVEL SECURITY;
ALTER TABLE note_objects FORCE ROW LEVEL SECURITY;

CREATE POLICY note_libraries_owner ON note_libraries
    USING (org_id = aura_current_org() AND user_id = aura_current_user())
    WITH CHECK (org_id = aura_current_org() AND user_id = aura_current_user());

CREATE POLICY note_files_owner ON note_files
    USING (org_id = aura_current_org() AND user_id = aura_current_user())
    WITH CHECK (org_id = aura_current_org() AND user_id = aura_current_user());

CREATE POLICY note_objects_owner ON note_objects
    USING (org_id = aura_current_org() AND user_id = aura_current_user())
    WITH CHECK (org_id = aura_current_org() AND user_id = aura_current_user());
