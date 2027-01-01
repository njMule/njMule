Server-assisted NAT traversal and extended source exchange (`ExtSX`):
- Wire codecs for same-server LowID hole punching (`0x60`/`0x61`/`0x62` + `0x9F` plain, token
  and HMAC-SHA256 proof keepalives), Lugdunum and foreign-server NAT callbacks
  (`0xA6`/`0xA7`/`0x37`), `PR_NAT` (`0xF1`) IPv4/IPv6 UDP rendezvous (`OP_NAT_WAKE` `0x46`),
  protocol `0xB2` failure (`0x04`) and handoff (`0x11`) frames, split-NAT address echo (`0xAB`),
  and buddy rendezvous IPv6 TLV extensions.
- `ServerNatCoordinator` implementing ordered path selection (`Ed2kServer` → `PrNat` →
  `Lugdunum` → `ForeignCallback` → `KadBuddy` → `DirectUdp`), 45 s/25 s timeouts, concurrency
  and rate limits, failure cooldowns and per-peer split TCP/UDP key-IP tracking.
- `ExtSX` LowID route tags (`EMULE_ADDRESS`, `EMULE_UDPPORTS`, `EMULE_BUDDYIP`,
  `EMULE_SERVINGBUDDYIPV6`, `EMULE_BUDDYUDP`, relay-safe `EMULE_SERVINGBUDDYID`), trailing
  `MOD_BUDDY_OFFER` records, `MOD_MISC_EXTXS_SKIPTAGS` advertisement in `Hello`, and over-TCP
  Kad buddy claiming (`OP_BUDDYCLAIM` `0xBD`).
