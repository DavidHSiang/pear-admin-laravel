CREATE TABLE IF NOT EXISTS admin_admin_log (
    id BIGSERIAL PRIMARY KEY,
    method TEXT,
    uid BIGINT,
    url TEXT,
    "desc" TEXT,
    ip TEXT,
    success BIGINT,
    user_agent TEXT,
    create_time TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);
