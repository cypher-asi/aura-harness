//! The hub retains resumable objects but publishes no partial manifest. A
//! sender retry rehashes the bytes already on disk, including the prefix of
//! an interrupted last write. A destination retry trusts no cached receipt:
//! even an already complete file goes through Finish on the current node.

use super::{Asset, Error, Reply, Request, Transfer, Workspace};
use aura_exec_tools::assets::{decode, encode, PART};
use sha2::{Digest, Sha256};
use std::io::SeekFrom;
use std::path::PathBuf;
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

pub(super) async fn upload(source: &impl Workspace, path: PathBuf, file: &Asset) -> Transfer<()> {
    let mut object = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
        .await?;
    if object.metadata().await?.len() > file.size {
        object.set_len(0).await?;
    }
    let mut offset = object.seek(SeekFrom::End(0)).await?;
    while offset < file.size {
        let Reply::Part { data } = source
            .call(Request::Read {
                path: file.path.clone(),
                offset,
            })
            .await?
        else {
            return Err(Error::Mismatch(file.path.clone()));
        };
        let bytes = decode(&data)?;
        offset += bytes.len() as u64;
        if offset > file.size {
            return Err(Error::Mismatch(file.path.clone()));
        }
        object.write_all(&bytes).await?;
    }
    object.flush().await?;
    object.sync_all().await?;
    let valid = tokio::task::spawn_blocking({
        let mut reader = object.into_std().await;
        let expected = file.clone();
        move || verify(&mut reader, &expected)
    })
    .await
    .map_err(|_| Error::Rejected("asset verification interrupted"))??;
    if !valid {
        return Err(Error::Mismatch(file.path.clone()));
    }
    Ok(())
}

fn verify(reader: &mut std::fs::File, file: &Asset) -> std::io::Result<bool> {
    use std::io::Seek;
    reader.rewind()?;
    let mut hash = Sha256::new();
    let size = std::io::copy(reader, &mut hash)?;
    if size != file.size || hex::encode(hash.finalize()) != file.sha256 {
        // Bad prefix or changing source. A retry must fetch this object anew.
        reader.set_len(0)?;
        return Ok(false);
    }
    Ok(true)
}

pub(super) async fn download(
    target: &impl Workspace,
    path: PathBuf,
    file: &Asset,
) -> Transfer<Asset> {
    let mut input = File::open(path).await?;
    if input.metadata().await?.len() != file.size {
        return Err(Error::Mismatch(file.path.clone()));
    }
    let Reply::Offset { mut offset } = target.call(Request::Begin { file: file.clone() }).await?
    else {
        return Err(Error::Mismatch(file.path.clone()));
    };
    if offset > file.size {
        return Err(Error::Mismatch(file.path.clone()));
    }
    input.seek(SeekFrom::Start(offset)).await?;
    let mut buffer = vec![0; PART];
    while offset < file.size {
        let count = input.read(&mut buffer).await?;
        if count == 0 || count as u64 > file.size - offset {
            return Err(Error::Mismatch(file.path.clone()));
        }
        let request = Request::Append {
            file: file.clone(),
            offset,
            data: encode(&buffer[..count]),
        };
        offset += count as u64;
        match target.call(request).await? {
            Reply::Offset { offset: next } if next == offset => (),
            _ => return Err(Error::Mismatch(file.path.clone())),
        }
    }
    match target.call(Request::Finish { file: file.clone() }).await? {
        Reply::Identity { file: actual } if actual == *file => Ok(actual),
        _ => Err(Error::Mismatch(file.path.clone())),
    }
}
