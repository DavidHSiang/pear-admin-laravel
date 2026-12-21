CREATE TABLE admin_dept (
    id BIGSERIAL PRIMARY KEY,
    parent_id BIGINT,
    dept_name TEXT,
    sort BIGINT,
    leader TEXT,
    phone TEXT,
    email TEXT,
    status BIGINT,
    remark TEXT,
    address TEXT,
    create_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
    update_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE admin_power (
    id BIGSERIAL PRIMARY KEY,
    name TEXT,
    type TEXT,
    code TEXT,
    url TEXT,
    open_type TEXT,
    parent_id BIGINT,
    icon TEXT,
    sort BIGINT,
    create_time TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
    update_time TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
    enable BIGINT
);

CREATE TABLE admin_role (
    id BIGSERIAL PRIMARY KEY,
    name TEXT,
    code TEXT,
    enable BIGINT,
    remark TEXT,
    details TEXT,
    sort BIGINT,
    create_time TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
    update_time TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE admin_user (
    id BIGSERIAL PRIMARY KEY,
    username TEXT UNIQUE,
    realname TEXT,
    avatar TEXT DEFAULT '/static/system/admin/images/avatar.jpg',
    remark TEXT,
    password_hash TEXT,
    enable BIGINT DEFAULT 0,
    dept_id BIGINT,
    create_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
    update_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE admin_user_role (
    id BIGSERIAL PRIMARY KEY,
    user_id BIGINT NOT NULL REFERENCES admin_user(id) ON DELETE CASCADE,
    role_id BIGINT NOT NULL REFERENCES admin_role(id) ON DELETE CASCADE,
    UNIQUE (user_id, role_id)
);

CREATE TABLE admin_role_power (
    id BIGSERIAL PRIMARY KEY,
    role_id BIGINT NOT NULL REFERENCES admin_role(id) ON DELETE CASCADE,
    power_id BIGINT NOT NULL REFERENCES admin_power(id) ON DELETE CASCADE,
    UNIQUE (role_id, power_id)
);

CREATE TABLE pear_remember_sessions (
    token_hash CHAR(64) PRIMARY KEY,
    user_id BIGINT NOT NULL REFERENCES admin_user(id) ON DELETE CASCADE,
    expires_at TIMESTAMP NOT NULL
);
