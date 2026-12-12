//! `Exec`, streamed both ways: the first chunk names the machine and the
//! command, the next carries stdin, and the client's side closing is end
//! of input. Output chunks are stdout or stderr; the last carries the
//! exit code. Dropping the call (the timeout) makes boxd kill the
//! command.

use std::time::Duration;

use tonic::codegen::tokio_stream;

use super::call::timed_out;
use super::proto::{self, boxd_api_client::BoxdApiClient};
use super::{wire, GrpcBoxd};
use crate::cloud_hubs::boxd::{BoxdError, ExecOut};

const OP: &str = "Exec";

impl GrpcBoxd {
    /// Run `command` on `name` with `stdin`, all within `timeout`.
    pub(super) async fn exec_command(
        &self,
        name: &str,
        command: &str,
        stdin: Option<&[u8]>,
        timeout: Duration,
    ) -> Result<ExecOut, BoxdError> {
        let run = async {
            for attempt in 0..2 {
                match self.exec_once(name, command, stdin, timeout).await? {
                    Ok(answer) => return read_output(answer).await,
                    Err(status) if attempt == 0 => {
                        tracing::debug!(code = ?status.code(), "boxd Exec: token refused, retrying");
                        self.forget_token().await;
                    }
                    Err(status) => return Err(wire::status_error(OP, &status)),
                }
            }
            Err(BoxdError::Failed {
                op: OP,
                why: "boxd refused the key's token".into(),
            })
        };
        tokio::time::timeout(timeout, run)
            .await
            .map_err(|_| timed_out(OP, timeout))?
    }

    /// Open the call: its output stream, or the `UNAUTHENTICATED` status
    /// worth one retry. Any other refusal is an error.
    async fn exec_once(
        &self,
        name: &str,
        command: &str,
        stdin: Option<&[u8]>,
        timeout: Duration,
    ) -> Result<Result<tonic::Streaming<proto::ExecChunk>, tonic::Status>, BoxdError> {
        let channel = self.channel(OP, &self.endpoint_of(name))?;
        let chunks = wire::exec_chunks(name, command, stdin);
        let request = self.request(tokio_stream::iter(chunks), timeout).await?;
        match BoxdApiClient::new(channel).exec(request).await {
            Ok(answer) => Ok(Ok(answer.into_inner())),
            Err(status) if status.code() == tonic::Code::Unauthenticated => Ok(Err(status)),
            Err(status) => Err(wire::status_error(OP, &status)),
        }
    }
}

/// The command's output, to its last chunk.
async fn read_output(
    mut answer: tonic::Streaming<proto::ExecChunk>,
) -> Result<ExecOut, BoxdError> {
    let mut output = ExecOut::default();
    while let Some(chunk) = answer
        .message()
        .await
        .map_err(|status| wire::status_error(OP, &status))?
    {
        if chunk.is_stderr {
            output.stderr.extend_from_slice(&chunk.data);
        } else {
            output.stdout.extend_from_slice(&chunk.data);
        }
        output.exit_code = chunk.exit_code;
    }
    Ok(output)
}
