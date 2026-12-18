<!-- roundly-hero:start -->
<p align="center">
  <a href="https://roundly-consulting.com/open-source/docs/campaigns-for-rust-laravel?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=campaigns-for-rust-laravel">
    <img src="https://raw.githubusercontent.com/roundly-consulting/campaigns-for-rust-laravel/main/art/hero.png" alt="Campaigns for Rust Laravel — Roundly open source" width="100%">
  </a>
</p>
<!-- roundly-hero:end -->

<!-- roundly-badges:start -->
<p align="center">
  <a href="https://crates.io/crates/campaigns-for-rust-laravel"><img src="https://img.shields.io/crates/v/campaigns-for-rust-laravel?style=flat-square&label=release" alt="Latest release"></a>
  <a href="https://docs.rs/campaigns-for-rust-laravel"><img src="https://img.shields.io/docsrs/campaigns-for-rust-laravel?style=flat-square&label=docs.rs" alt="docs.rs"></a>
  <a href="https://github.com/roundly-consulting/campaigns-for-rust-laravel/actions/workflows/run-tests.yml"><img src="https://img.shields.io/github/actions/workflow/status/roundly-consulting/campaigns-for-rust-laravel/run-tests.yml?branch=main&style=flat-square&label=tests" alt="Tests"></a>
  <a href="https://github.com/roundly-consulting/campaigns-for-rust-laravel/actions/workflows/lint.yml"><img src="https://img.shields.io/github/actions/workflow/status/roundly-consulting/campaigns-for-rust-laravel/lint.yml?branch=main&style=flat-square&label=lint" alt="Lint"></a>
  <a href="https://donate.stripe.com/dRmeVe8FX5PF1Qd9pXcEw00"><img src="https://img.shields.io/badge/donate-support%20our%20open%20source-F24E29?style=flat-square&logo=stripe&logoColor=white" alt="Donate"></a>
  <a href="https://www.patreon.com/cw/roundly"><img src="https://img.shields.io/badge/patreon-become%20a%20patron-F96854?style=flat-square&logo=patreon&logoColor=white" alt="Patreon"></a>
  <a href="https://roundly-consulting.com/support-us?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=campaigns-for-rust-laravel#crypto"><img src="https://img.shields.io/badge/crypto-BTC%20%C2%B7%20ETH%20%C2%B7%20BNB%20%C2%B7%20SOL-F7931A?style=flat-square&logo=bitcoin&logoColor=white" alt="Crypto"></a>
</p>
<!-- roundly-badges:end -->

# Campaigns for Rust Laravel

Bulk email and notification campaigns for Laravel Rust: one queued delivery per recipient in a
single job batch, live progress, an event for every status change, and recipients from addresses,
contacts, contact owners or your own models. The Rust twin of
[campaigns-for-laravel](https://github.com/roundly-consulting/campaigns-for-laravel), on the same
tables.

## Installation

Requires Rust 1.99 and Laravel Rust 0.4. Campaigns build on
[contacts-for-rust-laravel](https://github.com/roundly-consulting/contacts-for-rust-laravel) and
[options-for-rust-laravel](https://github.com/roundly-consulting/options-for-rust-laravel), and
use your queue's batch tables.

```bash
cargo add campaigns-for-rust-laravel
cargo add contacts-for-rust-laravel
cargo add options-for-rust-laravel
```

Your app's `laravel-rust` database driver feature completes the build. The enum helpers
(`CampaignStatus::values()` and the rest) need no extra crate: `use campaigns_for_rust_laravel::Helpers;`.

```rust
Application::configure().with_providers(|providers| {
    providers.add(ContactsServiceProvider);
    providers.add(OptionsServiceProvider::new());
    providers.add(CampaignsServiceProvider::new().owner::<User>());
});
```

## Usage

```rust
use campaigns_for_rust_laravel::{CampaignOwner, SoftDeletable, campaigns};
use contacts_for_rust_laravel::HasContacts;

impl HasContacts for User {}
impl SoftDeletable for User {} // never soft-deleted; else DELETED_AT = Some("deleted_at")

impl CampaignOwner for User {
    fn campaign_name(&self) -> Option<String> {
        Some(self.name.clone())
    }
}

// With CAMPAIGNS_STORE=database: Ann gets the campaign at her primary email contact.
let campaign = campaigns()
    .await?
    .create("Spring sale", "<p>Everything is 20% off this week.</p>")
    .from_named("news@shop.test", "Shop")
    .to("bob@example.com")
    .to_owner(&ann)
    .await?
    .dispatch()
    .await?;

let progress = campaigns().await?.campaign(&campaign.uuid).await?.progress().await?;
// progress.status == Completed, progress.sent == 2, progress.percentage() == 100.0
```

<!-- roundly-docs:start -->
## Documentation

The full documentation (configuration, every feature and its API, and testing) lives on our
website: **[roundly-consulting.com/open-source/docs/campaigns-for-rust-laravel](https://roundly-consulting.com/open-source/docs/campaigns-for-rust-laravel?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=campaigns-for-rust-laravel)**

Release notes are in [CHANGELOG.md](CHANGELOG.md). To contribute, see the
[contributing guide](https://github.com/roundly-consulting/.github/blob/main/CONTRIBUTING.md).
<!-- roundly-docs:end -->

<!-- roundly-support:start -->
## Support our work

This crate is free and open source, built and maintained by
[Roundly Consulting](https://roundly-consulting.com/open-source?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=campaigns-for-rust-laravel).
If it saves you time, please consider supporting our open-source work — a one-time donation, a
monthly pledge on Patreon or a crypto donation helps fund maintenance, new features and new
packages.

<a href="https://donate.stripe.com/dRmeVe8FX5PF1Qd9pXcEw00"><img src="https://img.shields.io/badge/Donate-Support%20Roundly%20open%20source-F24E29?style=for-the-badge&logo=stripe&logoColor=white" alt="Donate to Roundly open source"></a>
<a href="https://www.patreon.com/cw/roundly"><img src="https://img.shields.io/badge/Patreon-Become%20a%20patron-F96854?style=for-the-badge&logo=patreon&logoColor=white" alt="Become a patron on Patreon"></a>
<a href="https://roundly-consulting.com/support-us?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=campaigns-for-rust-laravel#crypto"><img src="https://img.shields.io/badge/Crypto-BTC%20%C2%B7%20ETH%20%C2%B7%20BNB%20%C2%B7%20SOL-F7931A?style=for-the-badge&logo=bitcoin&logoColor=white" alt="Donate crypto: BTC, ETH, BNB or SOL"></a>
<!-- roundly-support:end -->

## License

The MIT License (MIT). See [LICENSE.md](LICENSE.md).
