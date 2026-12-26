# Rustman

Fast, local-first HTTP and API client built with Rust and GPUI. No account, no cloud sync — everything stays on your machine.

## Features

- HTTP/HTTPS requests with `GET`, `POST`, `PUT`, `PATCH`, `DELETE`, `HEAD`, and `OPTIONS`
- Request bodies: `form-data`, `x-www-form-urlencoded`, `raw` (JSON highlight & beautify), `binary`, and `GraphQL`
- Bidirectional URL and query parameters sync, headers, and inheritable Bearer authentication
- Local JSON collections, nested folders, drag-and-drop reordering, Markdown overview, and sequential folder/collection runner
- Global and collection variables with `{{variable}}` highlighting, autocomplete, and inline right sidebar
- Embedded JavaScript pre-request and post-response scripts with Postman-compatible `pm.*` API
- Import and export cURL commands, Rustman JSON, and Postman Collection v2.1 JSON (including scripts)
- Local request/response history and tabbed workspace with preview tabs

## Shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl + N` | New request tab |
| `Ctrl + O` | Import cURL / Collection |
| `Ctrl + F` | Search requests in sidebar |
| `Ctrl + Enter` | Send request / confirm import |
| `Ctrl + S` | Save request |
| `Ctrl + W` | Close active tab |
| `Ctrl + Tab` / `Ctrl + Shift + Tab` | Cycle open tabs |
| `Ctrl + =` / `Ctrl + -` / `Ctrl + 0` | Scale UI |
| `Esc` | Close modal / leave sidebar search |

## Build & Run

```bash
cargo run --release
```

To build the release binary:

```bash
cargo build --release
```

The compiled binary is written to `target/release/rustman`.

## Tests

```bash
cargo test
```
