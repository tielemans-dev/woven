# Share a fixed copy of a task

Use **Export text… → Save as…** for a local copy. No host is involved. To give someone a link instead, choose a text host you control. Woven has no default service for this.

## Create a link

1. Open a saved conversation in a regular profile. Select an excerpt if you want to share only part of it.
2. Open **••• → Export text…**. Review the filtered messages and edit the text. The filter can miss personal information. Files and tool activity are left out, but replies may quote them.
3. Choose **Create link…**. Enter the write folder, then the public folder if it differs. Use addresses without credentials. A folder address ends with a slash.
4. Choose **Review snapshot**. Check both destinations and the complete text. Enter the write token for this operation. Choose **Upload & create link**.
5. Woven checks the public copy before offering **Copy link**. You decide who gets it.

The host sees the text. Anyone with the link can read it. New messages and edits stay out of an existing snapshot. Repeat the review to create a different link. Keep the write token private. Woven discards it after each operation.

## Remove access

Open **Ask → + → More tools → Shared task links** in the same profile. Choose **Revoke…** and enter a valid token for the write host. Woven asks the host to delete that copy, then checks that the public address returns 404 or 410. Downloaded copies, caches and backups may remain.

An interrupted upload can leave a public file. A link marked **Unverified** or **Removal unconfirmed** stays on the list after restart. Check the host and use the removal action again. Woven never uploads the text again automatically. Archiving or deleting a task leaves its links on this list. Revoke them before deleting the profile, which removes the local controls.

## Try it locally

The [reference host](../tools/snapshot-host.py) uses the Python 3 standard library on macOS and Linux. Run it on a computer you control, using a new directory outside any public web root. For example, from the repository root, run

```sh
python3 -I tools/snapshot-host.py "$HOME/woven-snapshots"
```

It listens only on `127.0.0.1` and prints the folder address, normally `http://127.0.0.1:8745/snapshots/`. Use that as the write folder and leave the public folder blank. Read the token from the private `writer-token` file in the new directory. Its holder can create and remove snapshots. The same directory contains an unencrypted SQLite database. Keep the directory private and out of shared folders. Stop the process with Ctrl+C. Restarting it with the same directory restores the same links and token.

Loopback links only work on that computer. For access from another device, use your own HTTPS endpoint. An HTTPS reverse proxy can forward only the `/snapshots/` path to the loopback process. Disable access logs, caching, transformations, directory listings and request-body logging. Set connection and request limits. Keep the database and token files outside the served path. This example is for a small private installation.

## Use another host

Both folder addresses must use HTTPS, except for literal loopback addresses `127.0.0.1` and `[::1]`. Woven appends a random 32-character lowercase hexadecimal name ending in `.txt`. The two folders must map the same name to the same object. Redirects are rejected.

| Request | Host behavior |
| --- | --- |
| Authenticated PUT | Accept a bearer token, `If-None-Match: *` and at most 512 KiB of plain UTF-8 text. Create once, refuse overwrites and return 200, 201 or 204. |
| Anonymous GET | Serve the exact bytes with `Content-Type: text/plain; charset=utf-8`, without content encoding. Set `Cache-Control: no-store` and `X-Content-Type-Options: nosniff`. |
| Authenticated DELETE | Remove that file and make its public address return 404 or 410. |

Use a bearer token between 16 and 4096 characters. Scope it to the snapshot folder. Keep it separate from the public URL. A host that transforms text, redirects visitors to a sign-in page or returns a branded error page with HTTP 200 will fail verification.
