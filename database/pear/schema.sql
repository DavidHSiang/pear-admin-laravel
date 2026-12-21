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

CREATE TABLE admin_dict_type (
    id BIGSERIAL PRIMARY KEY,
    type_name TEXT,
    type_code TEXT,
    description TEXT,
    enable BIGINT,
    create_time TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
    update_time TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE admin_dict_data (
    id BIGSERIAL PRIMARY KEY,
    data_label TEXT,
    data_value TEXT,
    type_code TEXT,
    is_default BIGINT,
    enable BIGINT,
    remark TEXT,
    create_time TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
    update_time TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE admin_admin_log (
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

CREATE TABLE admin_mail (
    id BIGSERIAL PRIMARY KEY,
    receiver TEXT,
    subject TEXT,
    content TEXT,
    user_id BIGINT,
    create_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE admin_photo (
    id BIGSERIAL PRIMARY KEY,
    name TEXT NOT NULL,
    href TEXT,
    mime TEXT NOT NULL,
    size TEXT NOT NULL,
    create_time TIMESTAMP DEFAULT CURRENT_TIMESTAMP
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

CREATE TABLE admin_gift (
    id BIGSERIAL PRIMARY KEY,
    key TEXT,
    content TEXT,
    enable BIGINT DEFAULT 0,
    used BIGINT DEFAULT 0,
    create_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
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
