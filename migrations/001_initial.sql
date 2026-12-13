-- migrations/001_initial.sql
-- Schema khởi tạo OJ — chạy 1 lần khi tạo DB.

CREATE TABLE users (
    id            BIGSERIAL PRIMARY KEY,
    username      TEXT UNIQUE NOT NULL,
    email         TEXT UNIQUE NOT NULL,
    password_hash TEXT NOT NULL,
    role          TEXT NOT NULL DEFAULT 'user',
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE problems (
    id              BIGSERIAL PRIMARY KEY,
    slug            TEXT UNIQUE NOT NULL,
    title           TEXT NOT NULL,
    statement       TEXT NOT NULL,
    time_limit_ms   INTEGER NOT NULL,
    memory_limit_kb INTEGER NOT NULL,
    output_limit_kb INTEGER NOT NULL DEFAULT 65536,
    comparator      TEXT NOT NULL DEFAULT 'exact',
    float_abs_eps   DOUBLE PRECISION NOT NULL DEFAULT 1e-6,
    float_rel_eps   DOUBLE PRECISION NOT NULL DEFAULT 1e-6,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE test_cases (
    id              BIGSERIAL PRIMARY KEY,
    problem_id      BIGINT NOT NULL REFERENCES problems(id) ON DELETE CASCADE,
    ordinal         INTEGER NOT NULL,
    input           TEXT NOT NULL,
    expected_output TEXT NOT NULL,
    UNIQUE (problem_id, ordinal)
);

CREATE TABLE submissions (
    id          BIGSERIAL PRIMARY KEY,
    user_id     BIGINT NOT NULL REFERENCES users(id),
    problem_id  BIGINT NOT NULL REFERENCES problems(id),
    language    TEXT NOT NULL,
    source_code TEXT NOT NULL,
    verdict     TEXT,
    score       INTEGER NOT NULL DEFAULT 0,
    time_sec    DOUBLE PRECISION,
    memory_kb   BIGINT,
    message     TEXT,
    judged_at   TIMESTAMPTZ,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_submissions_user    ON submissions(user_id, created_at DESC);
CREATE INDEX idx_submissions_problem ON submissions(problem_id, created_at DESC);
CREATE INDEX idx_submissions_pending ON submissions(created_at) WHERE verdict IS NULL;

-- Seed: 1 user + 1 problem A+B để test
INSERT INTO users (username, email, password_hash, role)
VALUES ('admin', 'admin@local', 'x', 'admin');

INSERT INTO problems (slug, title, statement, time_limit_ms, memory_limit_kb, comparator)
VALUES (
    'a-plus-b',
    'A + B',
    'Cho hai số nguyên a và b. In ra a+b.',
    1000, 262144, 'exact'
);

INSERT INTO test_cases (problem_id, ordinal, input, expected_output) VALUES
    (1, 1, '3 5',    '8'),
    (1, 2, '10 20',  '30'),
    (1, 3, '-1 1',   '0'),
    (1, 4, '0 0',    '0');