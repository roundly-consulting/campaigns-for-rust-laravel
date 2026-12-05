# Changelog

All notable changes to `campaigns-for-rust-laravel` are documented in this file. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## Unreleased

### Added

- The Rust twin of `campaigns-for-laravel` 2.1.0, on the same `campaigns` and
  `campaign_recipients` tables (schema pinned by the PHP twin's golden).
- `campaigns()` with `create()` (the builder: addresses, recipients, contacts, contact owners,
  model recipients with `meta`), `prepare`, `start`, `cancel`, `find`, `all`, per-campaign handles
  and `CampaignsFake` with the PHP twin's assertions.
- Compare-and-set status transitions, one job batch per start on the sending queue
  (`allow_failures` + a `finally` that ends the campaign), live progress from the recipients.
- In-memory (per context) and database stores, or your own through the provider.
- `SendCampaignEmail` and `SendCampaignNotification` (with `CampaignRoute`), or your own
  `ProcessesCampaignRecipient` job.
- Send defaults as options, `CAMPAIGNS_*` settings read as strictly as the PHP twin's, events for
  every transition and delivery, and the `campaigns:list` / `campaigns:cancel` commands.
