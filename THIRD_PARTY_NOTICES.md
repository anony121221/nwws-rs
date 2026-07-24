# Third-party notices

## tokio-xmpp

This repository includes a modified copy of `tokio-xmpp` 6.0.0 under
`vendor/tokio-xmpp`. The upstream project is maintained by the xmpp-rs
contributors and is available at https://gitlab.com/xmpp-rs/xmpp-rs.

`tokio-xmpp` is licensed under the Mozilla Public License 2.0 (MPL-2.0):
https://www.mozilla.org/MPL/2.0/

The local changes add the NWWS-OI multi-user-room presence flow and tolerate
NWWS-OI's nonstandard top-level MUC presence payload. Modified source remains
available in the vendored directory as required by MPL-2.0.