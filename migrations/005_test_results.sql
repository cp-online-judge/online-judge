CREATE TABLE IF NOT EXISTS submission_test_results (
    id BIGSERIAL PRIMARY KEY,
    submission_id BIGINT NOT NULL REFERENCES submissions(id) ON DELETE CASCADE,
    test_index INT NOT NULL,
    verdict TEXT NOT NULL,
    time_sec DOUBLE PRECISION NOT NULL DEFAULT 0,
    memory_kb BIGINT NOT NULL DEFAULT 0,
    score INT NOT NULL DEFAULT 0,
    max_score INT NOT NULL DEFAULT 0,
    message TEXT,
    UNIQUE(submission_id, test_index)
);

CREATE INDEX IF NOT EXISTS idx_submission_test_results_sub_id
    ON submission_test_results(submission_id);
