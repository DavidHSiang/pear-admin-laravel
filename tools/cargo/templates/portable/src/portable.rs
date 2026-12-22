//! Normalize database rows for the Pear API and the JSON import/export format.
use laravel::db::Row;
use laravel::time::civil::DateTime;
use serde_json::{Map, Value};

pub const fn mysql() -> bool {
    IS_MYSQL
}

pub fn row(row: &Row) -> laravel::Result<Value> {
    let mut fields = Map::new();
    for (index, name) in row.column_names().into_iter().enumerate() {
        let value = if let Ok(number) = row.try_get::<Option<i64>>(index) {
            Value::from(number)
        } else if let Ok(text) = row.try_get::<String>(index) {
            Value::from(text)
        } else {
            let date: DateTime = row.try_get(index)?;
            Value::from(date.strftime("%Y-%m-%d %H:%M:%S").to_string())
        };
        fields.insert(name.to_owned(), value);
    }
    Ok(Value::Object(fields))
}

pub fn http_date(value: &str) -> String {
    value
        .parse::<DateTime>()
        .map(|date| date.strftime("%a, %d %b %Y %H:%M:%S GMT").to_string())
        .unwrap_or_else(|_| value.to_owned())
}
