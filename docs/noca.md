# NOCA: what was run and what it proved

This file records the NVIDIA/NOCA run used to do the marketing work, with the exact
commands and outputs. NOCA is the NVIDIA Open Computer Agent
(https://github.com/NVIDIA/NOCA): a CLI, an agent sandbox, and three target
controllers (computer, browser, terminal) that speak authenticated HTTPS.

## What was installed

| Step | Command | Result |
| --- | --- | --- |
| CLI | `noca_0.0.2_darwin_arm64.tar.gz` from the v0.0.2 release | `noca 0.0.2 (commit: 0807956d52a0da2664259973ceb5d1e9122dd00f)` |
| Target | `noca vm add local --name local` | detected `macos-arm64`, downloaded and signature-verified `noca-controllers-macos-arm64-v0.0.2.tar.gz` (77.4 MiB), installed to `~/.noca/services/0.0.2` |

`noca vm add local` got as far as starting the services and then stopped:

```text
Error: launch service package in /Users/jony/.noca/services/0.0.2: remote command exited with status 1;
launch output: Port 8000 is occupied by an untracked or unhealthy service.
```

Port 8000 is held by the user's own `srv.py` (a small Python file server in
`/private/tmp/srvhttp`). It was left alone. NOCA's `run_macos.sh` hardcodes ports
8000/8001/8002 and refuses a foreign listener, so the three controllers were started
directly instead, which is the standalone path NOCA documents in
`docs/controllers.md` ("Each service can run independently ... and accepts direct
authenticated HTTPS requests").

## The three controllers

Started with the installed package's own credentials and TLS material:

```sh
export NOCA_SERVICE_AUTH_TOKEN_FILE="$HOME/.noca/services/0.0.2/service-auth-token"
export NOCA_SERVICE_TLS_CERT_FILE="$HOME/.noca/services/0.0.2/service-tls/server-cert.pem"
export NOCA_SERVICE_TLS_KEY_FILE="$HOME/.noca/services/0.0.2/service-tls/server-key.pem"
export NOCA_SERVICE_TLS_CA_FILE="$HOME/.noca/services/0.0.2/service-tls/ca.pem"
export COMPUTER_INTERACTION_HOST=127.0.0.1
export COMPUTER_INTERACTION_PORT=8100
```

| Controller | Port | Health |
| --- | --- | --- |
| computer | 8100 | `{"ok":true,"data":{"status":"live",...}}` |
| browser | 8001 | `{"status":"healthy","message":"Browser Use API is running","version":"1.0.0"}` |
| terminal | 8002 | `{"status":"healthy","message":"Terminal Use API is running",...}` |

## Computer use

`GET /health/ready` on 8100 reports which capabilities are available on this Mac:

| Component | Status |
| --- | --- |
| desktop_identity | ready |
| physical_input | ready |
| root_registry | ready |
| input_backend | unavailable |
| semantic_worker | unavailable |
| visual_adapter | unavailable |

The three unavailable components need macOS **Screen Recording** and **Accessibility**
granted to `~/.noca/services/0.0.2/computer_controller` in System Settings, which only
the logged-in user can do. Observation still worked:

```sh
curl --cacert "$CA" -H "Authorization: Bearer $TOK" \
  "https://127.0.0.1:8100/screenshot/?media_type=image/png&model_width=800"
```

returned a visual state whose artifact is a real screenshot:

```text
artifact_id: artifact_aF0mnStlsksnCQAAAAAAAAAlYJi4eU6d1cSivyD5l7RUolXz
media: image/png  bytes: 7346300  sha256: 736fe8844d20dc7a...
geometry: 2940 x 1912
backend: screencapturekit_cursor_composite
```

`GET /artifacts/<id>` returned the PNG: `PNG image data, 2940 x 1912, 8-bit/color RGBA`.
`GET /accessibility/roots` listed the desktop root (`macos-quartz`, 1470x956).

So: screen capture and window discovery work; clicking and typing need the two
permissions above.

## Browser use

The browser controller is a real Chrome driven over CDP. A session was created and
used to read and write pages:

```sh
POST /session/initiate                      -> {"session_id":"1798054725686422"}
POST /navigation/go_to_url                  -> {"result":"Navigated to https://github.com/srsjony/blood-anything"}
POST /state/get_current_state               -> title "GitHub - srsjony/blood-anything: ...", screenshot present
POST /interaction/input_text                -> filled the HN submit form
POST /interaction/click_element             -> submitted it
```

What it did, end to end, through NOCA's browser controller:

1. Opened https://github.com/srsjony/blood-anything and read the title back.
2. Opened https://news.ycombinator.com/submit, created the account `srsjony` (the
   username was free), and confirmed the logged-in submit form.
3. Filled the submit form and posted
   "blood-anything: port a function to blood, compare it, gate the result".
   HN accepted it and it appeared on /newest (item 51027896).
4. Posted a comment on the 300-comment "The Blood programming language" thread
   (item 51027908).

Both HN items were then auto-flagged `[dead]` by HN's spam filter for a brand-new
account. That is HN's decision, not a NOCA failure: the account, the form fill and
the submit all worked through the controller.

## Terminal use

```sh
POST https://127.0.0.1:8002/command/execute
  {"command":"echo noca-terminal-ok && uname -sm","timeout":20}
-> {"success":true,"output":"noca-terminal-ok\nDarwin arm64","return_code":0}
```

## What NOCA could not do here

- **`noca gateway start`** needs a Docker engine (`docker` on PATH and a running
  Linux container engine). This Mac has no Docker, Colima, Podman or Homebrew, and
  no sudo, so the gateway and its OpenShell sandbox were not started. The
  controllers run standalone instead, which NOCA supports and documents.
- **Computer input** (click/type) needs Screen Recording + Accessibility for
  `computer_controller`. Observation works without them.

## Files

- `~/.noca/services/0.0.2/` — the installed, signature-verified controllers
- `~/.noca/cache/services/noca-controllers-macos-arm64-v0.0.2.tar.gz` — the cached package
- `~/.blood-anything-accounts/hn.txt` — the HN account created (mode 600)
