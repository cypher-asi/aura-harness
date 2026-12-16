### aura-api deletes an upload

##### Added

- `DELETE /v1/uploads/{upload_id}/{name}` deletes one of the caller's own uploads from the private Blob store: 204 whether or not it was there, so a retry is safe. Only the caller's own key is named, so another user's upload with the same id and name is never touched. Errors as the other uploads routes: 401 before anything else, 400 `INVALID_UPLOAD`, 503 `UPLOADS_UNAVAILABLE`, 502 `BLOB_ERROR`, 504 `BLOB_TIMEOUT`.
