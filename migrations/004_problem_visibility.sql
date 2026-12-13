-- Add public/private visibility and optional ownership for problems.
ALTER TABLE problems
    ADD COLUMN IF NOT EXISTS visibility TEXT NOT NULL DEFAULT 'public',
    ADD COLUMN IF NOT EXISTS owner_id BIGINT REFERENCES users(id) ON DELETE SET NULL;

DO $$ BEGIN
    ALTER TABLE problems
        ADD CONSTRAINT problems_visibility_check
        CHECK (visibility IN ('public', 'private'));
EXCEPTION
    WHEN duplicate_object THEN NULL;
END $$;

CREATE INDEX IF NOT EXISTS idx_problems_visibility ON problems(visibility);
CREATE INDEX IF NOT EXISTS idx_problems_owner
    ON problems(owner_id) WHERE owner_id IS NOT NULL;

ALTER TABLE users DROP CONSTRAINT IF EXISTS users_role_check;
ALTER TABLE users ADD CONSTRAINT users_role_check
    CHECK (role IN ('user', 'author', 'admin'));
