CREATE TABLE IF NOT EXISTS admin_dict_type (
    id BIGSERIAL PRIMARY KEY,
    type_name TEXT,
    type_code TEXT,
    description TEXT,
    enable BIGINT,
    create_time TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
    update_time TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS admin_dict_data (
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
