## 2026-12-21T04:35:14Z — Bronnikov Aleksandr

phase: -
decision: Cloud status sends three GETs: /meta, /auth/me, /projects/<KEY>?counts=true
why: cloud §6.1 text and JSON need server_version, which only GET /meta carries; the §6.1 and api §17 request columns list two
evidence: measured: server/src/api/meta.rs:11 is the only HTTP source of server_version; auth.rs:281 and ProjectView carry none
result: open

