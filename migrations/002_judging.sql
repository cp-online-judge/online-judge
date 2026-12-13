-- migrations/002_judging.sql
-- Track worker đang chấm submission nào, tránh claim trùng.

ALTER TABLE submissions ADD COLUMN IF NOT EXISTS judging_at TIMESTAMPTZ;

-- Index cho queue: worker query submissions WHERE verdict IS NULL
CREATE INDEX IF NOT EXISTS idx_submissions_judge_queue
    ON submissions(id)
    WHERE verdict IS NULL;