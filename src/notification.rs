//! The notification `SendCampaignNotification` sends: [`CampaignNotification`], and the
//! on-demand notifiable it is routed to, [`CampaignRoute`] (the PHP `Notification::route()`).

use laravel::mail::Address;
use laravel::notification::{Notification, ReceivesMail, ReceivesSlack, ReceivesSms};
use laravel::slack::Route;
use laravel::sms::PhoneNumber;

use crate::campaign::Campaign;
use crate::recipient::CampaignRecipient;

/// A notification built for one recipient of one campaign (the PHP abstract
/// `CampaignNotification`). Write it as a `#[notification]` impl whose methods take
/// `&CampaignRoute`, and register it with `CampaignsServiceProvider::new().notification::<N>()`.
///
/// ```ignore
/// pub struct Newsletter { campaign: Campaign, recipient: CampaignRecipient }
///
/// impl CampaignNotification for Newsletter {
///     fn new(campaign: Campaign, recipient: CampaignRecipient) -> Self {
///         Self { campaign, recipient }
///     }
/// }
///
/// #[notification]
/// impl Newsletter {
///     fn sms(&self, _route: &CampaignRoute) -> String {
///         self.campaign.subject.clone()
///     }
/// }
/// ```
pub trait CampaignNotification: Notification<CampaignRoute> {
    /// The notification for `recipient` of `campaign`.
    fn new(campaign: Campaign, recipient: CampaignRecipient) -> Self;
}

/// An on-demand notifiable: one address on one channel (`mail`, `sms` / `vonage`, `slack`), the
/// channel the `campaigns.channel` option names. It answers only on that channel, like PHP's
/// `Notification::route($channel, $address)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CampaignRoute {
    /// The channel it is routed on.
    pub channel: String,
    /// The address on that channel.
    pub address: String,
    /// The recipient's name.
    pub name: String,
}

impl CampaignRoute {
    /// `address` on `channel`, for a recipient called `name`.
    pub fn new(channel: impl Into<String>, address: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            channel: channel.into(),
            address: address.into(),
            name: name.into(),
        }
    }

    fn on(&self, channels: &[&str]) -> bool {
        channels.contains(&self.channel.as_str())
    }
}

impl ReceivesMail for CampaignRoute {
    fn mail_address(&self) -> Option<Address> {
        let address = Address::new(&self.address);
        self.on(&["mail"]).then(|| {
            if self.name.is_empty() {
                address
            } else {
                address.with_name(&self.name)
            }
        })
    }
}

impl ReceivesSms for CampaignRoute {
    fn sms_number(&self) -> Option<PhoneNumber> {
        self.on(&["sms", "vonage"]).then(|| PhoneNumber::new(&self.address))
    }
}

impl ReceivesSlack for CampaignRoute {
    fn slack_route(&self) -> Option<Route> {
        self.on(&["slack"]).then(|| {
            if self.address.starts_with("https://") {
                Route::webhook(&self.address)
            } else {
                Route::channel(&self.address)
            }
        })
    }
}
