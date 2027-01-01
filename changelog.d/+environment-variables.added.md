Environment-variable configuration for headless and Docker deployments (`NJMULE_CONFIG_DIR`,
`NJMULE_WEBUI_PASSWORD_FILE`, `NJMULE_WEBUI_PASSWORD`, `NJMULE_WEBUI_GUEST_PASSWORD_FILE`,
`NJMULE_WEBUI_GUEST_PASSWORD`, `NJMULE_WEBUI_NO_GUEST`, `NJMULE_WEBUI_PORT`, `NJMULE_WEBUI_LAN`,
`NJMULE_WEBUI_API`, `NJMULE_WEBUI_HOST`, `NJMULE_WEBUI_PROXY`, `NJMULE_WEBUI_API_TOKEN_FILE`,
`NJMULE_WEBUI_API_TOKEN` and `NJMULE_LOG_LEVEL`):
- Applies `NJMULE_WEBUI_*` only when running the engine (never interfering with `docker exec`
  subcommands such as `--remote`, `--exit`, `--api-token` or one-shot network commands), with CLI
  flags taking precedence over environment variables and saved settings.
- Supports pre-configured server API tokens (`32`–`128` URL-safe ASCII characters) via
  `NJMULE_WEBUI_API_TOKEN_FILE`, `NJMULE_WEBUI_API_TOKEN` or `/run/secrets/njmule_api_token` in
  Docker.
- Replaces the fixed `CMD` in the Docker image with `ENV NJMULE_CONFIG_DIR=/njmule` and
  `ENV NJMULE_WEBUI_LAN=true`, with automatic fallback to `/run/secrets/njmule_webui_password`,
  `/run/secrets/njmule_webui_guest_password` and `/run/secrets/njmule_api_token`, so containers
  can configure web interface options in `environment:` without overriding `command:` and run
  `docker exec njmule njmule --remote ...` without repeating `--config-dir`.
