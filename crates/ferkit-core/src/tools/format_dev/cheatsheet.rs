//! Offline Searchable Developer Cheatsheet (`cheatsheet`):
//! ASCII table, Git commands, Regex syntax, HTTP methods/headers, Chmod, Cron, and ANSI colors.

use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput};

/// Searchable offline developer cheatsheet for ASCII, Git, Regex, HTTP, Chmod, Cron, and ANSI.
pub struct CheatsheetTool;

impl Tool for CheatsheetTool {
    fn id(&self) -> &'static str {
        "cheatsheet"
    }

    fn name(&self) -> &'static str {
        "Offline Dev Cheatsheet"
    }

    fn summary(&self) -> &'static str {
        "Searchable offline reference for Git, Docker, Kubernetes, jq, Nginx, Vim, tmux, SQL, Markdown, Regex, HTTP, Chmod, Cron, ASCII & ANSI"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::FormatDev
    }

    fn accepts_empty_input(&self) -> bool {
        true
    }

    fn aliases(&self) -> &'static [&'static str] {
        &[
            "ascii-table-ref",
            "git-cheat",
            "regex-cheat",
            "ansi-codes",
            "ref",
        ]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "cheatsheet",
            "reference",
            "ascii",
            "git",
            "docker",
            "kubernetes",
            "k8s",
            "jq",
            "nginx",
            "vim",
            "tmux",
            "sql",
            "markdown",
            "regex",
            "http",
            "chmod",
            "cron",
            "ansi",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::select_opt(
            "topic",
            "Topic",
            "Reference topic (optional input filters matching lines)",
            vec![
                "git", "docker", "k8s", "jq", "nginx", "vim", "tmux", "sql", "markdown", "regex",
                "http", "chmod", "cron", "ascii", "ansi",
            ],
            "git",
        )]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("markdown"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let filter = input.try_to_text().unwrap_or_default();
        let query = filter.trim().to_ascii_lowercase();
        let topic = options.get_str("topic", "git");

        let full_text = match topic {
            "ascii" => build_ascii_table(),
            "git" => GIT_CHEAT.to_owned(),
            "docker" => DOCKER_CHEAT.to_owned(),
            "k8s" => K8S_CHEAT.to_owned(),
            "jq" => JQ_CHEAT.to_owned(),
            "nginx" => NGINX_CHEAT.to_owned(),
            "vim" => VIM_CHEAT.to_owned(),
            "tmux" => TMUX_CHEAT.to_owned(),
            "sql" => SQL_CHEAT.to_owned(),
            "markdown" => MARKDOWN_CHEAT.to_owned(),
            "regex" => REGEX_CHEAT.to_owned(),
            "http" => HTTP_CHEAT.to_owned(),
            "chmod" => CHMOD_CHEAT.to_owned(),
            "cron" => CRON_CHEAT.to_owned(),
            "ansi" => ANSI_CHEAT.to_owned(),
            other => {
                return Err(ToolError::InvalidOption {
                    key: "topic".to_owned(),
                    reason: format!("unsupported topic `{other}`"),
                });
            }
        };

        let rendered = if query.is_empty() {
            full_text
        } else {
            let matched: Vec<&str> = full_text
                .lines()
                .filter(|line| line.to_ascii_lowercase().contains(&query))
                .collect();
            if matched.is_empty() {
                format!("No lines in `{topic}` matched filter `{}`.", filter.trim())
            } else {
                matched.join("\n")
            }
        };

        Ok(ToolOutput::with_structured(
            rendered.clone(),
            json!({
                "topic": topic,
                "filter": filter.trim(),
                "lines": rendered.lines().count(),
            }),
        ))
    }
}

fn build_ascii_table() -> String {
    const CTRL_NAMES: [&str; 32] = [
        "NUL", "SOH", "STX", "ETX", "EOT", "ENQ", "ACK", "BEL", "BS", "TAB", "LF", "VT", "FF",
        "CR", "SO", "SI", "DLE", "DC1", "DC2", "DC3", "DC4", "NAK", "SYN", "ETB", "CAN", "EM",
        "SUB", "ESC", "FS", "GS", "RS", "US",
    ];
    let mut lines = vec![
        "DEC  HEX   OCT   BIN       CHAR  NAME".to_owned(),
        "---  ----  ----  --------  ----  ----------------".to_owned(),
    ];
    for code in 0u8..=127 {
        let (repr, name) = if code < 32 {
            (".", CTRL_NAMES[code as usize])
        } else if code == 32 {
            ("SPC", "Space")
        } else if code == 127 {
            ("DEL", "Delete")
        } else {
            ("", "")
        };
        let ch_str = if repr.is_empty() {
            (code as char).to_string()
        } else {
            repr.to_owned()
        };
        lines.push(format!(
            "{code:3}  0x{code:02X}  0{code:03o}  {code:08b}  {ch_str:<4}  {name}"
        ));
    }
    lines.join("\n")
}

const GIT_CHEAT: &str = "\
=== Git Everyday Cheatsheet ===
git status -sb                       Short branch & working tree status
git log --oneline --graph --all -20  Compact commit graph
git diff --staged                    Diff staged changes
git switch -c feat/name              Create & switch to a new branch
git commit --amend --no-edit         Fold staged edits into last commit
git rebase -i HEAD~5                 Interactive squash / reword last 5 commits
git cherry-pick <sha>                Apply a specific commit onto current branch
git stash push -u -m \"wip\"           Stash tracked + untracked files with message
git stash pop                        Re-apply and drop latest stash
git restore --staged <file>          Unstage a file without discarding edits
git reset --soft HEAD~1              Undo last commit, keep changes staged
git reflog -20                       Recover lost commits / detached HEAD
git bisect start && git bisect bad   Binary search for commit introducing a bug
git worktree add ../wt feat/branch   Check out another branch in a parallel folder
git clean -fdn                       Dry-run deleting untracked files/dirs";

const REGEX_CHEAT: &str = "\
=== Regular Expression Syntax ===
.            Any char except newline ((?s) includes newline)
^ / $        Start / end of string (or line with (?m))
\\b / \\B      Word boundary / non-word boundary
\\d \\w \\s    Digit [0-9], word [A-Za-z0-9_], whitespace
\\D \\W \\S    Negated digit, word, whitespace
[abc] [^a-z] Character class / negated range
* + ?        0+, 1+, 0-or-1 (append ? for lazy: *?, +?)
{n} {n,m}    Exact n, or between n and m repetitions
(abc)        Capturing group
(?:abc)      Non-capturing group
(?P<n>abc)   Named capturing group (Rust / Python)
a|b          Alternation (either a or b)
(?i) (?m)    Case-insensitive / multiline flags inline
\\1          Backreference (PCRE/JS; not in linear-time Rust regex)";

const HTTP_CHEAT: &str = "\
=== HTTP Methods, Status & Security Headers ===
GET / HEAD   Safe & idempotent read / headers-only probe
POST         Create resource / non-idempotent action
PUT / PATCH  Replace resource (idempotent) / partial update
DELETE       Remove resource (idempotent)
OPTIONS      CORS preflight / capability discovery
2xx          200 OK | 201 Created | 204 No Content | 206 Partial
3xx          301 Moved Perm | 302 Found | 304 Not Modified | 307/308 Preserve Method
4xx          400 Bad Req | 401 Unauth | 403 Forbidden | 404 Not Found | 409 Conflict | 429 Too Many
5xx          500 Server Err | 502 Bad Gateway | 503 Unavailable | 504 Gateway Timeout
HSTS         Strict-Transport-Security: max-age=63072000; includeSubDomains; preload
CSP          Content-Security-Policy: default-src 'self'; object-src 'none'
XCTO         X-Content-Type-Options: nosniff
Frame        X-Frame-Options: DENY
Referrer     Referrer-Policy: strict-origin-when-cross-origin
Cache        Cache-Control: public, max-age=31536000, immutable";

const CHMOD_CHEAT: &str = "\
=== Unix File Permissions (chmod) ===
0 (---)  No permission         4 (r--)  Read
1 (--x)  Execute               5 (r-x)  Read + Execute
2 (-w-)  Write                 6 (rw-)  Read + Write
3 (-wx)  Write + Execute       7 (rwx)  Read + Write + Execute

Common Octal Modes:
600  rw-------  Private key / secret file (~/.ssh/id_ed25519)
644  rw-r--r--  Standard readable file / config
700  rwx------  Private directory (~/.ssh)
755  rwxr-xr-x  Executable binary / public directory
1777 rwxrwxrwt  Sticky-bit shared directory (/tmp)
4755 rwsr-xr-x  SetUID executable
2755 rwxr-sr-x  SetGID directory / executable";

const CRON_CHEAT: &str = "\
=== 5-Field Cron Expression Reference ===
┌───────────── minute (0 - 59)
│ ┌───────────── hour (0 - 23)
│ │ ┌───────────── day of month (1 - 31)
│ │ │ ┌───────────── month (1 - 12 or JAN-DEC)
│ │ │ │ ┌───────────── day of week (0 - 6 or SUN-SAT; 7 = SUN)
* * * * *

Macros & Examples:
@hourly       0 * * * *      Every hour on minute 0
@daily        0 0 * * *      Every day at 00:00
@weekly       0 0 * * 0      Every Sunday at 00:00
@monthly      0 0 1 * *      1st of every month at 00:00
@yearly       0 0 1 1 *      January 1st at 00:00
*/5 * * * *                  Every 5 minutes
0 9-17 * * 1-5               Hourly 09:00-17:00 Mon-Fri
0 2 * * 0                    Weekly backup Sunday 02:00";

const ANSI_CHEAT: &str = "\
=== ANSI SGR Escape Codes (ESC = \\x1b or \\033) ===
\\x1b[0m       Reset all styles
\\x1b[1m       Bold / bright         \\x1b[2m   Dim / faint
\\x1b[3m       Italic                \\x1b[4m   Underline
\\x1b[7m       Inverse / reverse     \\x1b[9m   Strikethrough

Foreground (30-37) / Bright (90-97) / Background (40-47):
30 / 90 / 40   Black / Gray
31 / 91 / 41   Red
32 / 92 / 42   Green
33 / 93 / 43   Yellow
34 / 94 / 44   Blue
35 / 95 / 45   Magenta
36 / 96 / 46   Cyan
37 / 97 / 47   White

256-Color & TrueColor (24-bit):
\\x1b[38;5;<n>m           256-color foreground (0..255)
\\x1b[48;5;<n>m           256-color background (0..255)
\\x1b[38;2;<r>;<g>;<b>m   TrueColor RGB foreground
\\x1b[48;2;<r>;<g>;<b>m   TrueColor RGB background";

const DOCKER_CHEAT: &str = "\
=== Docker & Compose Everyday Cheatsheet ===
docker build -t app:dev .                    Build image from current Dockerfile
docker buildx build --platform linux/amd64,linux/arm64 -t app:multi .  Multi-arch build
docker run --rm -it -p 8080:80 -v $PWD:/app app:dev   Interactive run with port + bind mount
docker ps -a --format \"table {{.Names}}\\t{{.Status}}\\t{{.Ports}}\"   Compact container table
docker logs -f --tail 200 <container>        Stream last 200 log lines
docker exec -it <container> /bin/sh          Open shell in running container
docker inspect --format '{{json .NetworkSettings.Networks}}' <c>  Inspect container IPs
docker stats --no-stream                     Snapshot CPU / RAM / Net I/O
docker compose up -d --build                 Rebuild and start services detached
docker compose logs -f api worker            Tail specific compose services
docker system df                             Show disk usage by images/volumes/cache
docker system prune -af --volumes            Reclaim all unused images, containers & volumes";

const K8S_CHEAT: &str = "\
=== Kubernetes (kubectl) Cheatsheet ===
kubectl config get-contexts                  List kubeconfig contexts
kubectl config use-context <ctx>             Switch active cluster context
kubectl get pods -A -o wide                  List all pods across namespaces with node/IP
kubectl describe pod <pod> -n <ns>           Inspect events, probes & container statuses
kubectl logs -f deploy/<name> -c <ctr> --tail=100  Stream container logs
kubectl exec -it pod/<name> -- /bin/sh       Interactive shell inside a pod
kubectl port-forward svc/<svc> 8080:80       Tunnel local 8080 to cluster service
kubectl rollout status deploy/<name>         Watch deployment rollout progress
kubectl rollout undo deploy/<name>           Rollback deployment to previous revision
kubectl top pods -A --sort-by=memory         Rank pods by memory consumption
kubectl get events --sort-by=.lastTimestamp  Chronological cluster/namespace events
kubectl apply -f manifest.yaml --dry-run=server  Server-side validate manifest before apply";

const JQ_CHEAT: &str = "\
=== jq JSON Filter Cheatsheet ===
.                                            Pretty-print entire JSON document
.users[0].name                               Field + array index access
.items[] | {id, name}                        Project fields from each array element
.items | map(select(.active == true))        Filter array by predicate
.items | sort_by(.created_at) | reverse      Sort descending by field
.items | group_by(.role) | map({role: .[0].role, count: length})  Group & count
.a // \"fallback\"                             Default value when null or false
keys / keys_unsorted / length                Inspect object keys or collection length
to_entries | map(\"\\(.key)=\\(.value)\")       Transform object to key=value strings
. + {updated: true}                          Shallow merge object keys
jq -r '.items[].id'                          Raw string output (no JSON quotes)
jq -s 'add' a.json b.json                    Slurp multiple JSON inputs and combine";

const NGINX_CHEAT: &str = "\
=== Nginx Config & Operations Cheatsheet ===
nginx -t                                     Validate syntax & included config files
nginx -s reload                              Zero-downtime configuration reload
proxy_pass http://127.0.0.1:3000;            Reverse proxy upstream backend
proxy_set_header Host $host;                 Preserve original Host header
proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;  Client IP chain
proxy_http_version 1.1; proxy_set_header Upgrade $http_upgrade;  WebSocket proxying
try_files $uri $uri/ /index.html;            Single-Page App (SPA) fallback routing
client_max_body_size 50M;                    Allow uploads up to 50 MiB
gzip on; gzip_types text/plain application/json text/css application/javascript;
limit_req_zone $binary_remote_addr zone=api:10m rate=10r/s;  Rate limiting zone
add_header Strict-Transport-Security \"max-age=63072000\" always;  HSTS header";

const VIM_CHEAT: &str = "\
=== Vim / Neovim Cheatsheet ===
h j k l / w b e                              Move left/down/up/right / word forward/back/end
0 ^ $ / gg G / :42                           Line start/first-char/end / file top/bottom / line 42
f<c> t<c> ; ,                                Jump to / till char <c> on line, repeat next/prev
ci\" / di( / yi{ / va[                        Change/delete/yank/select inside/around delimiters
dd / yy / p P / u Ctrl-r                     Delete line / yank line / paste / undo / redo
/pattern / ?pattern / n N / *                Search forward / backward / next / word under cursor
:%s/old/new/gc                               Global search & replace with confirmation
v / V / Ctrl-v                               Char visual / line visual / block visual mode
qa ... q / @a / @@                           Record macro in register a / replay / repeat
:vsp / :sp / Ctrl-w w / Ctrl-w =             Vertical/horizontal split / switch / equalize";

const TMUX_CHEAT: &str = "\
=== tmux Terminal Multiplexer Cheatsheet (Default Prefix: Ctrl-b) ===
tmux new -s work                             Start named session 'work'
tmux ls / tmux attach -t work                List sessions / reattach to 'work'
Prefix d                                     Detach from current session
Prefix c / n / p / ,                         New window / next / previous / rename window
Prefix % / \"                                 Split pane vertically / horizontally
Prefix Arrow / o / z                         Move between panes / cycle / zoom pane fullscreen
Prefix x                                     Kill current pane (with confirmation)
Prefix [                                     Enter copy/scroll mode (q to exit)
Prefix :setw synchronize-panes on            Broadcast typing to all panes in window";

const SQL_CHEAT: &str = "\
=== SQL (PostgreSQL / MySQL / SQLite) Cheatsheet ===
SELECT col, COUNT(*) AS n FROM t WHERE x > 0 GROUP BY col HAVING COUNT(*) > 5 ORDER BY n DESC LIMIT 20;
INNER JOIN / LEFT JOIN / FULL OUTER JOIN     Combine tables on join predicate
WITH cte AS (SELECT ...) SELECT * FROM cte;  Common Table Expression (CTE)
ROW_NUMBER() OVER (PARTITION BY k ORDER BY ts DESC)  Window function ranking per group
COALESCE(a, b, 'default')                    Return first non-NULL expression
INSERT INTO t (k, v) VALUES ('a', 1) ON CONFLICT (k) DO UPDATE SET v = EXCLUDED.v;  Postgres upsert
CREATE INDEX CONCURRENTLY idx_t_col ON t (col);  Non-blocking index creation (Postgres)
EXPLAIN (ANALYZE, BUFFERS) SELECT ...;       Inspect real query plan, timing & I/O
BEGIN; ... COMMIT; / ROLLBACK;               Atomic transaction control";

const MARKDOWN_CHEAT: &str = "\
=== GitHub-Flavored Markdown (GFM) Cheatsheet ===
# H1  ## H2  ### H3                          Headings (levels 1-6)
**bold**  *italic*  ~~strike~~  `inline`     Emphasis and inline code
[label](https://example.com)                 Hyperlink
![alt text](image.png)                       Embedded image
```rust ... ```                              Fenced syntax-highlighted code block
- [x] Done  - [ ] Todo                       Interactive task list checkboxes
| Col A | Col B | / | --- | ---: |           Table with left/right alignment
> [!NOTE] / > [!WARNING] / > [!TIP]          GitHub callout / alert admonition blocks
<details><summary>Expand</summary>...</details>  Collapsible disclosure section";
