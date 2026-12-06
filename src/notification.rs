//! The notification `SendCampaignNotification` sends: [`CampaignNotification`], and the
//! on-demand notifiable it is routed to, [`CampaignRoute`] (the PHP `Notification::route()`).

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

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

/// The channels [`CampaignRoute`] answers on.
pub(crate) const CHANNELS: [&str; 4] = ["mail", "sms", "vonage", "slack"];

/// The only URLs a Slack recipient route may post to: Slack's incoming webhooks.
pub(crate) const SLACK_WEBHOOKS: &str = "https://hooks.slack.com/";

/// Whether `address` is a URL that is not a Slack incoming webhook. Recipient addresses are often
/// user-entered (a contact value), so any other URL would make the worker POST wherever it points.
pub(crate) fn is_foreign_url(address: &str) -> bool {
    address.contains("://") && !address.starts_with(SLACK_WEBHOOKS)
}

/// An on-demand notifiable: one address on one channel (`mail`, `sms` / `vonage`, `slack`), the
/// channel the `campaigns.channel` option names. It answers only on that channel, like PHP's
/// `Notification::route($channel, $address)`. On Slack the address is a channel name or a
/// `https://hooks.slack.com/` webhook URL; any other URL gets no route.
#[derive(Clone)]
pub struct CampaignRoute {
    /// The channel it is routed on.
    pub channel: String,
    /// The address on that channel.
    pub address: String,
    /// The recipient's name.
    pub name: String,
    /// Set once the framework asked for, and got, the route on its channel: a message was built.
    answered: Arc<AtomicBool>,
}

impl fmt::Debug for CampaignRoute {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CampaignRoute")
            .field("channel", &self.channel)
            .field("address", &self.address)
            .field("name", &self.name)
            .field("answered", &self.was_answered())
            .finish()
    }
}

impl PartialEq for CampaignRoute {
    fn eq(&self, other: &Self) -> bool {
        (&self.channel, &self.address, &self.name) == (&other.channel, &other.address, &other.name)
    }
}

impl Eq for CampaignRoute {}

impl CampaignRoute {
    /// `address` on `channel`, for a recipient called `name`.
    pub fn new(channel: impl Into<String>, address: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            channel: channel.into(),
            address: address.into(),
            name: name.into(),
            answered: Arc::default(),
        }
    }

    /// Whether a notification sent to this route (or a clone of it) built a message for it:
    /// `false` when the notification has no message on the route's channel.
    pub fn was_answered(&self) -> bool {
        self.answered.load(Ordering::SeqCst)
    }

    fn on<T>(&self, channels: &[&str], route: impl FnOnce() -> Option<T>) -> Option<T> {
        let route = channels.contains(&self.channel.as_str()).then(route).flatten();
        if route.is_some() {
            self.answered.store(true, Ordering::SeqCst);
        }
        route
    }
}

impl ReceivesMail for CampaignRoute {
    fn mail_address(&self) -> Option<Address> {
        self.on(&["mail"], || {
            let address = Address::new(&self.address);
            Some(if self.name.is_empty() {
                address
            } else {
                address.with_name(&self.name)
            })
        })
    }
}

impl ReceivesSms for CampaignRoute {
    fn sms_number(&self) -> Option<PhoneNumber> {
        self.on(&["sms", "vonage"], || Some(PhoneNumber::new(&self.address)))
    }
}

impl ReceivesSlack for CampaignRoute {
    fn slack_route(&self) -> Option<Route> {
        self.on(&["slack"], || {
            if self.address.starts_with(SLACK_WEBHOOKS) {
                Some(Route::webhook(&self.address))
            } else if is_foreign_url(&self.address) {
                None
            } else {
                Some(Route::channel(&self.address))
            }
        })
    }
}
