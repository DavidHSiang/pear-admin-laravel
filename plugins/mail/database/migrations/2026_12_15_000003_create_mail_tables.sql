CREATE TABLE IF NOT EXISTS admin_mail (
    id BIGSERIAL PRIMARY KEY,
    receiver TEXT,
    subject TEXT,
    content TEXT,
    user_id BIGINT,
    create_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);
