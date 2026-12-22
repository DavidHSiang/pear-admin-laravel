use crate::http::handlers::pear::render;
use crate::plugins::Hooks;
use crate::plugins::support::{Api, Pagination, Selection, ids, json_body, page, page_bounds, result};
use laravel::db;
use laravel::http::{File, UploadedFile};
use laravel::prelude::*;
use serde_json::{Value, json};
use std::{
    io,
    path::{Path, PathBuf},
};
use tokio::io::AsyncWriteExt;

#[path = "../routes/policy.rs"]
mod policy;

pub const HOOKS: Hooks = Hooks {
    routes: Some(routes),
    policies: policy::ROUTES,
    profile: Some(|_| Box::pin(async { Ok(json!({"can_upload_avatar":true})) })),
    ..Hooks::EMPTY
};

fn routes(r: &mut Router) {
    r.get("/system/user/profile", profile);
    r.put("/system/user/updateAvatar", update_avatar);
    r.get("/system/file/", index);
    r.get("/system/file/table", photos);
    r.get("/system/file/upload", create);
    r.post("/system/file/upload", store);
    r.get("/system/file/delete", remove);
    r.post("/system/file/delete", remove);
    r.get("/system/file/batchRemove", remove_many);
    r.post("/system/file/batchRemove", remove_many);
    r.get("/_uploads/photos/{name}", show);
}

async fn profile(request: Request) -> laravel::Result<Response> {
    render(&request, "system/user/profile.html", json!({})).await
}

async fn update_avatar(request: Request) -> Api {
    let id = crate::http::handlers::pear_auth::user(&request)
        .await?
        .and_then(|user| user["id"].as_i64())
        .or_abort(401)?;
    let form = json_body(&request)?;
    let url = form.pointer("/avatar/src").and_then(Value::as_str).or_abort(400)?;
    let n = db::query!("UPDATE admin_user SET avatar={url},update_at=CURRENT_TIMESTAMP WHERE id={id}")
        .update()
        .await?;
    let found = n > 0
        || (crate::portable::mysql()
            && db::query!("SELECT id FROM admin_user WHERE id={id}")
                .scalar::<i64>()
                .await?
                .is_some());
    Ok(result(found, if found { "修改成功" } else { "出错啦" }))
}

async fn index(req: Request) -> laravel::Result<Response> {
    render(&req, "system/photo/photo.html", json!({})).await
}

async fn create(req: Request) -> laravel::Result<Response> {
    render(&req, "system/photo/photo_add.html", json!({})).await
}

async fn photos(Query(q): Query<Pagination>) -> Api {
    let (limit, offset) = page_bounds(q.page, q.limit);
    page(
        db::query!("SELECT count(*) FROM admin_photo"),
        db::query!(
            "SELECT id,name,href,mime,size,create_time FROM admin_photo
              ORDER BY create_time DESC,id DESC LIMIT {limit} OFFSET {offset}"
        ),
        limit,
    )
    .await
}

#[laravel::input]
#[validate(anyone)] // The shared Pear guard authorizes system:file:add.
struct Upload {
    #[validate(file)]
    file: Option<UploadedFile>,
}

fn image_type(ext: &str) -> Option<&'static str> {
    match ext {
        "gif" => Some("image/gif"),
        "jpg" | "jpeg" | "jpe" => Some("image/jpeg"),
        "png" => Some("image/png"),
        "webp" => Some("image/webp"),
        "bmp" => Some("image/bmp"),
        "svg" => Some("image/svg+xml"),
        _ => None,
    }
}

fn svg_image(bytes: &[u8]) -> bool {
    let Ok(source) = std::str::from_utf8(bytes) else {
        return false;
    };
    let mut svg = false;
    for token in xmlparser::Tokenizer::from(source.trim_start_matches('\u{feff}')) {
        match token {
            Ok(xmlparser::Token::ElementStart { local, .. }) if !svg => {
                if local.as_str() != "svg" {
                    return false;
                }
                svg = true;
            }
            Ok(xmlparser::Token::DtdStart { .. } | xmlparser::Token::EntityDeclaration { .. }) | Err(_) => {
                return false;
            }
            _ => {}
        }
    }
    svg
}

fn photo_name(name: &str) -> Option<(String, String)> {
    let safe: String = name
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("_")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        .collect();
    let (stem, ext) = safe.trim_matches(['.', '_']).rsplit_once('.')?;
    let ext = ext.to_ascii_lowercase();
    if stem.is_empty() || stem.len() > 225 || image_type(&ext).is_none() {
        return None;
    }
    Some((stem.to_owned(), ext))
}

fn upload_dir() -> PathBuf {
    laravel::config().app.storage_path("app/pear-photos")
}

async fn write_photo(dir: &Path, stem: &str, ext: &str, bytes: &[u8]) -> io::Result<(String, PathBuf)> {
    tokio::fs::create_dir_all(dir).await?;
    for i in 0u64.. {
        let name = if i == 0 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem}_{i}.{ext}")
        };
        let path = dir.join(&name);
        match tokio::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)
            .await
        {
            Ok(mut f) => {
                if let Err(error) = f.write_all(bytes).await {
                    drop(f);
                    let _ = tokio::fs::remove_file(&path).await;
                    return Err(error);
                }
                return Ok((name, path));
            }
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    Err(io::Error::other("photo name allocation exhausted"))
}

async fn store(Valid(upload): Valid<Upload>) -> Api {
    let Some(file) = upload.file else {
        return Ok(result(false, "失败"));
    };
    let Some((stem, ext)) = photo_name(file.client_name()) else {
        return Ok(result(false, "图片格式不支持"));
    };
    let bytes = file.bytes().await?;
    let mime = match (ext.as_str(), file.content_type()) {
        ("svg", _) if svg_image(&bytes) => "image/svg+xml",
        (e, Some(detected)) if e != "svg" && image_type(e) == Some(detected) => detected,
        // The profile cropper names its PNG canvas output with a timestamp and a .jpg suffix.
        ("jpg", Some("image/png")) => "image/png",
        _ => return Ok(result(false, "图片格式不支持")),
    };
    let (name, path) = write_photo(&upload_dir(), &stem, &ext, &bytes).await?;
    let href = format!("/_uploads/photos/{name}");
    let size = file.size().to_string();
    if let Err(err) = db::query!(
        "INSERT INTO admin_photo(name,href,mime,size,create_time) VALUES({name},{href},{mime},{size},CURRENT_TIMESTAMP)"
    )
    .insert()
    .await
    {
        tokio::fs::remove_file(&path).await?;
        return Err(err);
    }
    Ok(Json(
        json!({"msg":"上传成功","code":0,"success":true,"data":{"src":href}}),
    ))
}

async fn show(Params(name): Params<String>) -> laravel::Result<Response> {
    let Some((stem, ext)) = photo_name(&name) else {
        return Ok(StatusCode::NOT_FOUND.into_response());
    };
    if format!("{stem}.{ext}") != name {
        return Ok(StatusCode::NOT_FOUND.into_response());
    }
    let mime = db::query!("SELECT mime FROM admin_photo WHERE name={name} LIMIT 1")
        .scalar::<String>()
        .await?;
    let Some(mime) = mime else {
        return Ok(StatusCode::NOT_FOUND.into_response());
    };
    let path = upload_dir().join(name);
    if !tokio::fs::symlink_metadata(&path).await.is_ok_and(|m| m.is_file()) {
        return Ok(StatusCode::NOT_FOUND.into_response());
    }
    let mut file = File::new(path)
        .content_type(mime.trim())
        .with_header("X-Content-Type-Options", "nosniff");
    if ext == "svg" {
        file = file.with_header(
            "Content-Security-Policy",
            "sandbox; default-src 'none'; style-src 'unsafe-inline'",
        );
    }
    Ok(file.into_response())
}

async fn remove(req: Request) -> Api {
    let selection = req.parse::<Selection>()?;
    delete(selection.id.into_iter().collect()).await
}

async fn remove_many(req: Request) -> Api {
    delete(ids(&req)?).await
}

async fn delete(ids: Vec<i64>) -> Api {
    if ids.is_empty() {
        return Ok(result(false, "删除失败"));
    }
    let mut tx = db::begin().await?;
    let names = if crate::portable::mysql() {
        let names = db::query!(tx, "SELECT name FROM admin_photo WHERE id IN ({...ids}) FOR UPDATE")
            .select()
            .await?;
        db::query!(tx, "DELETE FROM admin_photo WHERE id IN ({...ids})")
            .delete()
            .await?;
        names
    } else {
        db::query!(tx, "DELETE FROM admin_photo WHERE id IN ({...ids}) RETURNING name")
            .select()
            .await?
    };
    tx.commit().await?;
    if names.is_empty() {
        return Ok(result(false, "删除失败"));
    }
    for row in names {
        let name: String = row.try_get("name")?;
        if let Some((stem, ext)) = photo_name(&name)
            && name == format!("{stem}.{ext}")
        {
            match tokio::fs::remove_file(upload_dir().join(name)).await {
                Ok(()) => (),
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                Err(e) => return Err(e.into()),
            }
        }
    }
    Ok(result(true, "删除成功"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn photo_names_and_formats() {
        assert_eq!(
            photo_name("Task picture.JPG"),
            Some(("Task_picture".into(), "jpg".into()))
        );
        assert!(photo_name(".svg").is_none());
        assert!(photo_name("index.html").is_none());
    }
}
