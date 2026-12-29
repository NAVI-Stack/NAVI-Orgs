# Core patches

Every edit NAVI makes to an upstream-owned (Paperclip) file. Keep each one
generic, list it here, and offer it upstream. Remove an entry once upstream
ships the change and it arrives through a `paperclip-main` sync.

| File | Change | Reason | Upstream PR |
|---|---|---|---|
| `.gitattributes` | Adds `*.sql text eol=lf`. | Native Windows startup blocker. With `core.autocrlf=true`, SQL checks out as CRLF. Startup (`server/src/index.ts:408-456`, before listen at `1161`) reads migration SQL raw (`packages/db/src/client.ts:762-763`) and SHA-256-hashes it (`1051-1053`, `1146`, `1503`). The CRLF hashes miss the fixed overlap-guard hashes (`16-21`), so `1098-1107` throws, and they would also miss hashes journaled by LF checkouts. Plugin migration checksums (`server/src/services/plugin-database.ts:482-492`) have the same sensitivity. Index content is unchanged; only working-tree line endings change. | _TODO: upstream PR link_ |
| `server/src/dev-runner-worktree.ts` | `isLinkedGitWorktreeCheckout` now checks that the `.git` file's `gitdir:` target ends in a `worktrees/<name>` path segment pair, not just that it starts with `gitdir:`. | Native Windows startup blocker. A git submodule checkout's `.git` file also starts with `gitdir:` (it points at `.git/modules/<name>` in the superproject, with no trailing `worktrees/<name>`), so the old check misidentified NAVI Orgs' submodule checkout as a linked worktree and required a `.paperclip/.env` that worktrees need but ordinary checkouts and submodules do not. The corrected check still matches every real linked worktree: plain (`.git/worktrees/<name>`), bare/`--separate-git-dir` (`repo.git/worktrees/<name>`), and worktrees created from a submodule checkout (`.git/modules/<name>/worktrees/<name>`). | _TODO: upstream PR link_ |
