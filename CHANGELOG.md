# Changelog

All notable changes to `campaigns-for-rust-laravel` are documented in this file. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## Unreleased

### Changed

- `CampaignRecipient::for_model` documents that it takes a trashed model, as the PHP twin's
  `forModel()` does: the shipped jobs still deliver to its address and `model::<M>()` reads `None`.
  No behaviour change; tests pin it against the PHP behaviour.

### Fixed

- README: the enum helpers (`CampaignStatus::values()` and the rest) come through the crate's own
  `Helpers` re-export, so the extra `cargo add enums-for-rust-laravel` line is gone.

## 0.2.0 - 2026-12-17

### Changed

- Builds on Laravel Rust 0.4 (`laravel-rust = "0.4"`) and the 0.2 roundly crates (contacts, options,
  enums, toolkit).
- **Breaking:** `RecipientId` (the `ulid-keys` feature) is `laravel::str::Ulid` instead of the
  toolkit's removed `LowerUlid`. Keys still bind, store and print lower case, read all upper or all
  lower case, and a mixed-case spelling is still refused (`UnsupportedKey`).

## 0.1.0 - 2026-12-16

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
- Soft deletes on both models (`trash()`, `restore()`, `force_delete()`) with their events, and
  `CampaignRecipientRecord::campaign_with_trashed()`.
- `async_trait` and the enums `Helpers` trait re-exported at the crate root.

### Changed

- Builds on Laravel Rust 0.3 (`laravel-rust = "0.3"`); migrations take 0.3's `Transaction`.
- With `ulid-keys`, `RecipientId` is the toolkit's `LowerUlid`: `recipient_id` is bound and stored lower case, as
  PHP's `HasUlids` writes it (0.3 binds a plain `Ulid` upper case). A key reads in either case, never mixed.
- **Breaking:** `CampaignOwner` requires the toolkit's `SoftDeletable` (re-exported), and so does
  `recipient.model::<M>()`. A trashed host model is no recipient (`to_owner` skips it), names no
  recipient (the contact's own name is used) and `model::<M>()` reads `None`, as PHP's `SoftDeletes`
  scope hides it. Hosts add `impl SoftDeletable for User {}`, with `DELETED_AT` set for a soft-deleted model.

### Fixed

- A cancel during `start()` wins: nothing is queued, or the batch already out is cancelled; a cancel
  moves the status before it cancels the batch and retries when a start beat it.
- A failed `start()` (listener, recipients read, batch dispatch) moves the campaign back to Pending;
  a failed `prepare()` leaves nothing behind.
- The in-memory store saves recipients in linear time.
- Delivery jobs skip a recipient already processed and a campaign the store holds Canceled; an
  unknown channel, a notification with no message on the channel and a Slack URL outside
  `https://hooks.slack.com/` are recorded as failures, never as sent.
- `campaigns()`, the manager and the actions return `NoApplication` outside an application instead
  of panicking.
- Keys are read canonically (`"05"` is no integer key, ULIDs stored in lower case, UUIDs compared
  case-insensitively); a trashed contact is no recipient; long failure reasons are cut to fit the
  column; a Processing campaign whose batch already finished ends on the next read.
- A batch that fails to dispatch partway no longer completes the campaign: the batch's `finally`
  skips a cancelled batch and ends only a Processing campaign still on its own batch, so the start
  moves it back to Pending (and a restart under a new batch isn't ended by the old one).
- `save_if_status` keeps the stored batch id when the campaign in hand has none, in both stores:
  a cancel that read before the start recorded the batch no longer erases it, so the batch is
  cancelled too.
- `CampaignsFake`: a started campaign with nobody to send to ends Completed, as the real start
  does, and `assert_started`, `assert_cancelled` and `RecipientMatch::Uuid` match uuids in any case.
- README: the usage example implements `HasContacts` (the `CampaignOwner` supertrait), and
  `tests/readme.rs` compiles its impls as written.
