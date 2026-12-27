use anyhow::{ensure, Context, Result};
use std::fs::{self, File, OpenOptions};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};
use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT};

pub(super) fn directory() -> Result<(PathBuf, File)> {
    let base = std::env::var_os("LOCALAPPDATA").context("请设置 LOCALAPPDATA。")?;
    let dir = PathBuf::from(base).join("pear-admin-laravel");
    ensure!(dir.is_absolute(), "LOCALAPPDATA 须为绝对路径。");
    fs::create_dir_all(&dir)?;
    let meta = dir.symlink_metadata()?;
    ensure!(
        meta.is_dir() && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
        "登录目录不能是链接或联接点。"
    );
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(dir.join("market.lock"))?;
    ensure!(
        lock.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
        "登录锁不能是链接。"
    );
    Ok((dir, lock))
}

pub(super) fn open(path: &Path) -> std::io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    if file.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(std::io::Error::other("登录文件不能是链接。"));
    }
    Ok(file)
}

pub(super) fn protect(bytes: &[u8]) -> Result<Vec<u8>> {
    transform(bytes, true).context("Windows 无法保护当前用户的登录凭据。")
}

pub(super) fn unprotect(bytes: &[u8]) -> Result<Vec<u8>> {
    transform(bytes, false).context("当前 Windows 用户无法读取登录凭据，请使用 login --force。")
}

fn transform(bytes: &[u8], encrypt: bool) -> Result<Vec<u8>> {
    ensure!(!bytes.is_empty(), "登录文件为空。");
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len().try_into()?,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let mut out = CRYPT_INTEGER_BLOB::default();
    // DPAPI borrows the input and allocates an output buffer released with LocalFree.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        ensure!(!out.pbData.is_null(), "Windows 返回了空凭据。");
        let result = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Ok(result)
    }
}
