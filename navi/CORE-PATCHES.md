# Core patches

Every edit NAVI makes to an upstream-owned (Paperclip) file. Keep each one
generic, list it here, and offer it upstream. Remove an entry once upstream
ships the change and it arrives through a `paperclip-main` sync.

| File | Change | Reason | Upstream PR |
|---|---|---|---|
| `.gitattributes` | Adds `*.sql text eol=lf`. | Native Windows startup blocker. With `core.autocrlf=true`, SQL checks out as CRLF. Startup (`server/src/index.ts:408-456`, before listen at `1161`) reads migration SQL raw (`packages/db/src/client.ts:762-763`) and SHA-256-hashes it (`1051-1053`, `1146`, `1503`). The CRLF hashes miss the fixed overlap-guard hashes (`16-21`), so `1098-1107` throws, and they would also miss hashes journaled by LF checkouts. Plugin migration checksums (`server/src/services/plugin-database.ts:482-492`) have the same sensitivity. Index content is unchanged; only working-tree line endings change. | _TODO: upstream PR link_ |
