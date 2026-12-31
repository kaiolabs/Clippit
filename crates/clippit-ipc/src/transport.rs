use interprocess::local_socket::Name;
use std::io;

pub(crate) fn socket_name(path: &str) -> io::Result<Name<'_>> {
    #[cfg(target_os = "macos")]
    {
        use interprocess::local_socket::{GenericFilePath, ToFsName};
        path.to_fs_name::<GenericFilePath>()
    }
    #[cfg(not(target_os = "macos"))]
    {
        use interprocess::local_socket::{GenericNamespaced, ToNsName};
        path.to_ns_name::<GenericNamespaced>()
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn lock_socket(path: &str) -> io::Result<std::fs::File> {
    use std::fs::{self, OpenOptions};
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt};
    use std::path::Path;

    let path = Path::new(path);
    let parent = path
        .parent()
        .filter(|p| p.is_absolute())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "IPC exige caminho absoluto"))?;
    match fs::DirBuilder::new().mode(0o700).create(parent) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    let meta = fs::symlink_metadata(parent)?;
    let uid = unsafe { libc::geteuid() };
    if !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "a pasta do IPC deve pertencer ao usuário e ter modo 0700",
        ));
    }
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path.with_extension("lock"))?;
    let meta = lock.metadata()?;
    if !meta.is_file() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "lock IPC inseguro",
        ));
    }
    // Serializa reinícios: nunca remover o socket de uma instância ativa.
    if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err(io::Error::last_os_error());
    }
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if !meta.file_type().is_socket() || meta.uid() != uid {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "recusei substituir arquivo que não é socket próprio",
                ));
            }
            match std::os::unix::net::UnixStream::connect(path) {
                Ok(_) => return Err(io::Error::new(io::ErrorKind::AddrInUse, "socket em uso")),
                Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => {}
                Err(e) => return Err(e),
            }
            fs::remove_file(path)?;
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    Ok(lock)
}

#[cfg(test)]
pub(crate) fn test_socket_path(prefix: &str, sequence: usize) -> String {
    #[cfg(target_os = "macos")]
    let base = format!("/tmp/clippit-ipc-tests-{}", std::process::id());
    #[cfg(not(target_os = "macos"))]
    let base = "/tmp".to_string();
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::DirBuilderExt;
        match std::fs::DirBuilder::new().mode(0o700).create(&base) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => panic!("pasta IPC de teste: {e}"),
        }
    }
    format!("{base}/{prefix}-{}-{sequence}.sock", std::process::id())
}
