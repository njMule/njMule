`.emulecollection` support (text and binary v1/v2 with 64-bit file sizes, optional 1024-bit RSA
author signing via `collectioncryptkey.dat` and SHA-1/SHA-256 signature verification):
- New REST endpoints `POST /api/v1/collections/inspect` and `POST /api/v1/collections/create`
  (with OpenAPI schemas `Collection`, `CollectionFile`, `CollectionSignature` and
  `CreatedCollection`).
- **Open collection** and **Create collection** dialogs wired into **Transfers** and **Shared
  Files**, showing author signature badges (valid/invalid/unsigned with key fingerprint), file
  selection with already-known indicators, and optional category creation named after the
  collection.
