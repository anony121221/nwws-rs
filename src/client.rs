//! Async NWWS-OI live-feed client.

use crate::{make_nickname, product_from_stanza, NwwsProduct, XMPP_DOMAIN, XMPP_ROOM};
use futures_util::StreamExt;
use std::error::Error;
use std::fmt::{Display, Formatter};
use tokio_xmpp::parsers::jid::Jid;
use tokio_xmpp::parsers::presence::Type as PresenceType;
use tokio_xmpp::parsers::stanza::Stanza;
use tokio_xmpp::{Client as XmppClient, Event as XmppEvent};

/// High-level events emitted while driving an NWWS-OI connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiveEvent {
    /// Authentication succeeded and the client requested entry to the NWWS room.
    Authenticated,
    /// The server confirmed that the client joined the NWWS room.
    RoomJoined,
    /// A normalized NWWS text product was received.
    Product(NwwsProduct),
    /// An XMPP message did not contain a recognized NWWS payload.
    UnrecognizedMessage,
    /// The XMPP connection ended.
    Disconnected(String),
}

/// Error returned while configuring or operating the live client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveError {
    message: String,
}

impl LiveError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl Display for LiveError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl Error for LiveError {}

/// A small async wrapper around the NWWS-OI XMPP session.
///
/// Call [`LiveClient::next_event`] repeatedly. Recreate the client after a
/// [`LiveEvent::Disconnected`] event if the application wants to reconnect.
pub struct LiveClient {
    xmpp: XmppClient,
    password: String,
    room_jid: String,
    online: bool,
    room_ready: bool,
}

impl LiveClient {
    /// Configure a client using an NWWS-OI username and password.
    ///
    /// The username may be either the account name or a complete JID.
    pub fn new(
        username: impl Into<String>,
        password: impl Into<String>,
    ) -> Result<Self, LiveError> {
        let username = username.into();
        let password = password.into();
        let jid_text = if username.contains('@') {
            username.clone()
        } else {
            format!("{username}@{XMPP_DOMAIN}")
        };
        let jid: Jid = jid_text
            .parse()
            .map_err(|error| LiveError::new(format!("invalid NWWS JID: {error}")))?;
        let room_jid = format!("{XMPP_ROOM}/{}", make_nickname(&username));
        room_jid
            .parse::<Jid>()
            .map_err(|error| LiveError::new(format!("invalid NWWS room JID: {error}")))?;

        Ok(Self {
            xmpp: XmppClient::new(jid, password.clone()),
            password,
            room_jid,
            online: false,
            room_ready: false,
        })
    }

    /// Whether the server has confirmed entry into the NWWS multi-user room.
    pub fn room_ready(&self) -> bool {
        self.room_ready
    }

    /// Wait for and translate the next XMPP event.
    pub async fn next_event(&mut self) -> Option<Result<LiveEvent, LiveError>> {
        loop {
            let event = self.xmpp.next().await?;
            match event {
                XmppEvent::Online { .. } => {
                    if !self.online {
                        self.online = true;
                        if let Err(error) = self
                            .xmpp
                            .send_muc_join(self.room_jid.clone(), self.password.clone())
                            .await
                        {
                            return Some(Err(LiveError::new(format!(
                                "NWWS room join failed: {error}"
                            ))));
                        }
                    }
                    return Some(Ok(LiveEvent::Authenticated));
                }
                XmppEvent::Disconnected(error) => {
                    self.online = false;
                    self.room_ready = false;
                    return Some(Ok(LiveEvent::Disconnected(error.to_string())));
                }
                XmppEvent::Stanza(stanza) => {
                    if let Stanza::Presence(presence) = &stanza {
                        let from_self = presence
                            .from
                            .as_ref()
                            .is_some_and(|from| from.to_string() == self.room_jid);
                        if from_self && presence.type_ == PresenceType::Error {
                            return Some(Err(LiveError::new(
                                "NWWS room rejected the join request",
                            )));
                        }
                        if from_self && presence.type_ == PresenceType::None && !self.room_ready {
                            self.room_ready = true;
                            return Some(Ok(LiveEvent::RoomJoined));
                        }
                    }

                    if let Some(product) = product_from_stanza(&stanza) {
                        return Some(Ok(LiveEvent::Product(product)));
                    }
                    if matches!(stanza, Stanza::Message(_)) {
                        return Some(Ok(LiveEvent::UnrecognizedMessage));
                    }
                }
            }
        }
    }
}
