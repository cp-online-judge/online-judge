ALTER TABLE submissions
    ADD COLUMN IF NOT EXISTS status TEXT NOT NULL DEFAULT 'queued',
    ADD COLUMN IF NOT EXISTS current_test INT NOT NULL DEFAULT 0;

UPDATE submissions
SET status = 'done'
WHERE verdict IS NOT NULL;
