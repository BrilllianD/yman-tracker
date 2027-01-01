## 2027-01-01T18:04:52Z — claude-code

phase: -
decision: YMAN_TOKEN is sent only to an address the person named: YMAN_URL, a command-line flag, or an existing table for that url in credentials.toml
why: Otherwise any cloned repository's .yman.toml receives the token
evidence: measured: owner's answer on 2027-01-01; the cause is read at src/cloud/token.rs:21
result: open

