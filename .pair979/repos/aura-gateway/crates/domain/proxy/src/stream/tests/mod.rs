use super::*;
use futures_util::StreamExt;

mod lifecycle;
mod openai_chat;
mod responses_and_google;

fn bytes_stream(
    chunks: Vec<&'static str>,
) -> impl futures_util::Stream<Item = Result<bytes::Bytes, std::io::Error>> + Unpin {
    futures_util::stream::iter(
        chunks
            .into_iter()
            .map(|c| Ok(bytes::Bytes::from(c.to_string()))),
    )
}
