//! A completed upload has one private name: `<root>/<workspace>/<random key>`. See ADR 0012.

use std::fs::File;
use std::io::{self, ErrorKind, Read};
use std::path::Path;

use axum::body::{Body, Bytes};
use futures_util::{Stream, StreamExt, stream};
use object_store::{GetOptions, GetResult, ObjectStore, ObjectStoreExt, path::Path as ObjectPath};

use super::Remote;
use crate::log;

/// S3 needs at least 5 MiB for each part but the last. Send only one at a time.
const PART: u64 = 8 * 1024 * 1024;
/// Hand out at most as much as a local download does at once.
const PIECE: usize = 256 * 1024;

fn valid_key(key: &str) -> bool {
    key.len() == 64 && key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Discard the whole provider error, including its source: it can contain a signed address.
fn failure(error: object_store::Error) -> io::Error {
    match error {
        object_store::Error::NotFound { .. } => ErrorKind::NotFound,
        object_store::Error::PermissionDenied { .. } | object_store::Error::Unauthenticated { .. } => {
            ErrorKind::PermissionDenied
        }
        _ => ErrorKind::Other,
    }
    .into()
}

impl Remote {
    fn workspace_path(&self, workspace: i64) -> io::Result<ObjectPath> {
        if workspace <= 0 {
            return Err(ErrorKind::InvalidInput.into());
        }
        Ok(self.root.clone().join(workspace.to_string()))
    }

    fn object_path(&self, workspace: i64, key: &str) -> io::Result<ObjectPath> {
        if !valid_key(key) {
            return Err(ErrorKind::InvalidInput.into());
        }
        Ok(self.workspace_path(workspace)?.join(key))
    }

    /// A shared upload must still have its bytes. A transient failure is not proof of absence.
    pub(crate) async fn exists(&self, workspace: i64, key: &str, size: u64) -> io::Result<bool> {
        let path = self.object_path(workspace, key)?;
        match self.client.head(&path).await {
            Ok(meta) if meta.size == size => Ok(true),
            Ok(_) => Err(ErrorKind::InvalidData.into()),
            Err(object_store::Error::NotFound { .. }) => Ok(false),
            Err(e) => Err(failure(e)),
        }
    }

    pub(crate) async fn put(&self, workspace: i64, key: &str, staged: &Path) -> io::Result<()> {
        let path = self.object_path(workspace, key)?;
        let staged = staged.to_owned();
        let (mut file, mut left) = log::on_a_thread(move || {
            let file = File::open(staged)?;
            let size = file.metadata()?.len();
            Ok::<_, io::Error>((file, size))
        })
        .await??;
        if left <= PART {
            let (_, bytes) = read_part(file, left).await?;
            self.client.put(&path, bytes.into()).await.map_err(failure)?;
            return Ok(());
        }

        let mut upload = self.client.put_multipart(&path).await.map_err(failure)?;
        let result = async {
            while left > 0 {
                let (next, bytes) = read_part(file, left).await?;
                file = next;
                left -= bytes.len() as u64;
                upload.put_part(bytes.into()).await.map_err(failure)?;
            }
            upload.complete().await.map_err(failure)?;
            Ok(())
        }
        .await;
        if result.is_err() {
            let _ = upload.abort().await;
        }
        result
    }

    pub(crate) async fn read(&self, workspace: i64, key: &str, start: u64, count: u64) -> io::Result<Body> {
        let path = self.object_path(workspace, key)?;
        let end = start.checked_add(count).ok_or(ErrorKind::InvalidInput)?;
        if count == 0 {
            // HTTP has no empty range. Still check that the object and the offset exist.
            let meta = self.client.head(&path).await.map_err(failure)?;
            if start > meta.size {
                return Err(ErrorKind::UnexpectedEof.into());
            }
            return Ok(Body::empty());
        }
        let options = GetOptions::new().with_range(Some(start..end));
        let result = self.client.get_opts(&path, options).await.map_err(failure)?;
        // Both stores may shorten a range that runs past the end.
        if result.range != (start..end) {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        Ok(exact_body(result, count))
    }

    pub(crate) async fn remove(&self, workspace: i64, key: &str) -> io::Result<()> {
        let path = self.object_path(workspace, key)?;
        match self.client.delete(&path).await {
            Ok(()) | Err(object_store::Error::NotFound { .. }) => Ok(()),
            Err(error) => Err(failure(error)),
        }
    }

    pub(crate) fn list(&self, workspace: i64) -> impl Stream<Item = io::Result<(String, u64, i64)>> + Send + '_ {
        let folder = match self.workspace_path(workspace) {
            Ok(folder) => folder,
            Err(error) => return stream::iter([Err(error)]).left_stream(),
        };
        let prefix = format!("{folder}/");
        self.client
            .list(Some(&folder))
            .filter_map(move |entry| {
                let item = entry.map_err(failure).map(|meta| {
                    let key = meta.location.as_ref().strip_prefix(&prefix)?;
                    valid_key(key).then(|| (key.to_owned(), meta.size, meta.last_modified.timestamp_millis()))
                });
                std::future::ready(item.transpose())
            })
            .right_stream()
    }
}

async fn read_part(mut file: File, left: u64) -> io::Result<(File, Vec<u8>)> {
    log::on_a_thread(move || {
        let mut bytes = vec![0; left.min(PART) as usize];
        file.read_exact(&mut bytes)?;
        Ok((file, bytes))
    })
    .await?
}

/// Check the stream as well as the headers. No extra bytes can reach the reader.
fn exact_body(result: GetResult, count: u64) -> Body {
    let state = (result.into_stream(), Bytes::new(), count);
    Body::from_stream(stream::try_unfold(state, |(mut input, mut pending, mut left)| async move {
        while pending.is_empty() {
            let Some(next) = input.next().await else {
                return if left == 0 { Ok(None) } else { Err(io::Error::from(ErrorKind::UnexpectedEof)) };
            };
            pending = next.map_err(failure)?;
            left = left.checked_sub(pending.len() as u64).ok_or(ErrorKind::InvalidData)?;
        }
        let piece = pending.split_to(pending.len().min(PIECE));
        Ok(Some((piece, (input, pending, left))))
    }))
}

#[cfg(test)]
mod tests {
    use std::io::{Seek, SeekFrom, Write};
    use std::sync::Arc;

    use axum::body::to_bytes;
    use futures_util::TryStreamExt;
    use object_store::memory::InMemory;
    use tempfile::NamedTempFile;

    use super::*;

    const KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn remote() -> Remote {
        Remote { client: Arc::new(InMemory::new()), root: ObjectPath::from("instance/files") }
    }

    #[tokio::test]
    async fn put_and_read_across_the_last_part() {
        let remote = remote();
        let mut staged = NamedTempFile::new().unwrap();
        staged.seek(SeekFrom::Start(PART - 2)).unwrap();
        staged.write_all(b"abcd").unwrap();
        remote.put(7, KEY, staged.path()).await.unwrap();

        let part = remote.read(7, KEY, PART - 1, 2).await.unwrap();
        assert_eq!(to_bytes(part, 2).await.unwrap(), "bc");
        let mut whole = remote.read(7, KEY, 0, PART + 2).await.unwrap().into_data_stream();
        let mut size = 0;
        while let Some(piece) = whole.try_next().await.unwrap() {
            assert!(piece.len() <= PIECE);
            size += piece.len() as u64;
        }
        assert_eq!(size, PART + 2);
    }

    #[tokio::test]
    async fn read_requires_an_exact_range_even_when_empty() {
        let remote = remote();
        let mut staged = NamedTempFile::new().unwrap();
        remote.put(7, KEY, staged.path()).await.unwrap();
        assert!(to_bytes(remote.read(7, KEY, 0, 0).await.unwrap(), 0).await.unwrap().is_empty());
        staged.write_all(b"abcd").unwrap();
        remote.put(8, KEY, staged.path()).await.unwrap();
        assert!(to_bytes(remote.read(8, KEY, 4, 0).await.unwrap(), 0).await.unwrap().is_empty());
        for (start, count) in [(5, 0), (3, 2), (4, 1), (u64::MAX, 1)] {
            assert!(remote.read(8, KEY, start, count).await.is_err());
        }
        let missing = remote.read(9, KEY, 0, 0).await.unwrap_err();
        assert_eq!(missing.kind(), ErrorKind::NotFound);
        assert!(missing.get_ref().is_none());

        let path = remote.object_path(8, KEY).unwrap();
        for count in [3, 5] {
            let body = exact_body(remote.client.get(&path).await.unwrap(), count);
            assert!(to_bytes(body, 8).await.is_err());
        }
    }

    #[tokio::test]
    async fn list_and_remove_only_direct_children_of_this_workspace() {
        let remote = remote();
        let other = [
            format!("another/files/7/{KEY}"),
            format!("instance/files/70/{KEY}"),
            format!("instance/files/7/subfolder/{KEY}"),
            format!("instance/files/7/{KEY}/note"),
            format!("instance/files/7/{}", KEY.to_uppercase()),
            "instance/files/7/note".to_owned(),
        ]
        .map(ObjectPath::from);
        let ours = ObjectPath::from(format!("instance/files/7/{KEY}"));
        for path in other.iter().chain([&ours]) {
            remote.client.put(path, "data".into()).await.unwrap();
        }
        let modified = remote.client.head(&ours).await.unwrap().last_modified.timestamp_millis();
        let listed = remote.list(7).try_collect::<Vec<_>>().await.unwrap();
        assert_eq!(listed, [(KEY.to_owned(), 4, modified)]);
        remote.remove(7, KEY).await.unwrap();
        remote.remove(7, KEY).await.unwrap();
        assert!(remote.list(7).next().await.is_none());
        for path in other {
            remote.client.head(&path).await.unwrap();
        }
    }

    #[tokio::test]
    async fn reject_bad_names_before_accessing_storage() {
        let remote = remote();
        for workspace in [0, -1] {
            assert!(remote.list(workspace).try_next().await.is_err());
            assert!(remote.remove(workspace, KEY).await.is_err());
        }
        for key in [
            "".to_owned(),
            KEY[..63].to_owned(),
            format!("{KEY}0"),
            KEY.to_uppercase(),
            "g".repeat(64),
            format!("../{}", &KEY[3..]),
        ] {
            let error = remote.put(7, &key, Path::new("")).await.unwrap_err();
            assert_eq!(error.kind(), ErrorKind::InvalidInput);
            assert!(remote.read(7, &key, 0, 1).await.is_err());
            assert!(remote.remove(7, &key).await.is_err());
        }
    }
}
