// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]
//! The folder dialog of the desktop, opened through its portal on D-Bus.
//!
//! The portal answers with a signal, as long after the call as the user needs.

use std::collections::HashMap;
use std::ffi::OsString;
use std::future::poll_fn;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;
use std::pin::Pin;
use std::task::Poll;
use std::time::Duration;

use zbus::export::futures_core::Stream;
use zbus::message::Type;
use zbus::{
    block_on, Connection, Error, MatchRule, MessageStream, OwnedObjectPath, OwnedVariant, Variant,
};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
/// For the call that opens the dialog, not for the user. Long, because the call
/// may have to start the portal first.
const TIMEOUT: Duration = Duration::from_secs(30);

/// Asks for a folder and waits for the answer, so never call it on the thread of
/// the window. `None` means the user closed the dialog.
pub(crate) fn choose_folder(title: &str) -> zbus::Result<Option<PathBuf>> {
    block_on(async {
        let connection = zbus::connection::Builder::session()
            .method_timeout(TIMEOUT)
            .build()
            .await?;
        ask(&connection, title).await
    })
}

async fn ask(connection: &Connection, title: &str) -> zbus::Result<Option<PathBuf>> {
    // Both before the call: an answer can arrive before the call returns.
    let mut answers = signals(connection, "org.freedesktop.portal.Request", "Response").await?;
    let mut owners = signals(connection, "org.freedesktop.DBus", "NameOwnerChanged").await?;

    let options = HashMap::from([("directory", Variant::from(true))]);
    let request: OwnedObjectPath = connection
        .call_method(
            Some(PORTAL),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.portal.FileChooser"),
            "OpenFile",
            // No parent window: Slint does not tell its handle.
            &("", title, options),
        )
        .await?
        .body()
        .deserialize()?;

    // `poll_fn` waits for two streams at once without another crate.
    poll_fn(|context| {
        while let Poll::Ready(signal) = Pin::new(&mut answers).poll_next(context) {
            let signal = signal.ok_or_else(gone)??;
            if signal.header().path().map(|path| path.as_str()) == Some(request.as_str()) {
                let (code, results) = signal.body().deserialize()?;
                return Poll::Ready(chosen(code, results));
            }
        }
        while let Poll::Ready(signal) = Pin::new(&mut owners).poll_next(context) {
            let signal = signal.ok_or_else(gone)??;
            let body = signal.body();
            let (name, _, new_owner): (&str, &str, &str) = body.deserialize()?;
            // Without this, a crashed portal would leave us waiting for ever.
            if name == PORTAL && new_owner.is_empty() {
                return Poll::Ready(Err(gone()));
            }
        }
        Poll::Pending
    })
    .await
}

async fn signals(
    connection: &Connection,
    interface: &'static str,
    member: &'static str,
) -> zbus::Result<MessageStream> {
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface(interface)
        .member(member)
        .build()?;
    MessageStream::for_match_rule(rule, connection, None).await
}

fn gone() -> Error {
    Error::Failure("the folder dialog ended without an answer".to_owned())
}

/// Reads the answer. 0 is a choice, 1 is Cancel, and some desktops send 2 when
/// the dialog is closed by its window button.
fn chosen(code: u32, mut results: HashMap<String, OwnedVariant>) -> zbus::Result<Option<PathBuf>> {
    if code != 0 {
        return Ok(None);
    }
    let uris: Vec<String> = match results.remove("uris") {
        Some(uris) => uris.try_into()?,
        None => Vec::new(),
    };
    let uri = uris.first().ok_or_else(gone)?;
    local_path(uri)
        .map(Some)
        .ok_or_else(|| Error::Failure(format!("not a local folder: {uri}")))
}

/// The path in a `file://` address. `%C3%BC` stands for the bytes of `ü`.
fn local_path(uri: &str) -> Option<PathBuf> {
    let path = uri.strip_prefix("file://")?;
    // Something before the first slash would be another computer.
    if !path.starts_with('/') {
        return None;
    }
    let mut bytes = Vec::with_capacity(path.len());
    let mut rest = path.bytes();
    while let Some(byte) = rest.next() {
        bytes.push(if byte == b'%' {
            let mut digit = || char::from(rest.next()?).to_digit(16);
            u8::try_from(digit()? * 16 + digit()?).ok()?
        } else {
            byte
        });
    }
    Some(PathBuf::from(OsString::from_vec(bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixStream;
    use zbus::connection::Builder;
    use zbus::Guid;

    /// What the invented portal does once the dialog is open.
    #[derive(Clone, Copy)]
    enum Then {
        Answer(u32, &'static [&'static str]),
        Refuse,
        Crash,
    }

    struct Portal(Then);

    #[zbus::interface(name = "org.freedesktop.portal.FileChooser")]
    impl Portal {
        async fn open_file(
            &self,
            _parent: &str,
            title: &str,
            options: HashMap<String, OwnedVariant>,
            #[zbus(connection)] connection: &Connection,
        ) -> zbus::fdo::Result<OwnedObjectPath> {
            assert_eq!(title, "Add a folder");
            assert_eq!(options["directory"], OwnedVariant::from(true));
            let ours = OwnedObjectPath::try_from("/request/ours").unwrap();
            let respond = async |path: &str, code: u32, uris: &[&str]| {
                let results = HashMap::from([("uris", Variant::from(uris.to_vec()))]);
                let interface = "org.freedesktop.portal.Request";
                connection
                    .emit_signal(None::<&str>, path, interface, "Response", &(code, results))
                    .await
            };
            // All of it before the call returns, which is the hardest order.
            match self.0 {
                Then::Refuse => return Err(zbus::fdo::Error::Failed("no dialog".to_owned())),
                Then::Answer(code, uris) => {
                    respond("/request/other", 0, &["file:///wrong"]).await?;
                    respond(&ours, code, uris).await?;
                }
                Then::Crash => {
                    let bus = "org.freedesktop.DBus";
                    for change in [
                        ("org.example.Other", ":1.1", ""),
                        (PORTAL, "", ":1.2"),
                        (PORTAL, ":1.2", ""),
                    ] {
                        connection
                            .emit_signal(
                                None::<&str>,
                                "/org/freedesktop/DBus",
                                bus,
                                "NameOwnerChanged",
                                &change,
                            )
                            .await?;
                    }
                }
            }
            Ok(ours)
        }
    }

    /// Asks an invented portal over a pair of sockets, so no bus is needed.
    fn ask_portal(then: Then) -> zbus::Result<Option<PathBuf>> {
        let (ours, theirs) = UnixStream::pair().unwrap();
        // Both ends greet each other, so one of them needs its own thread.
        let portal = std::thread::spawn(move || {
            block_on(
                Builder::unix_stream(theirs)
                    .server(Guid::generate())
                    .p2p()
                    .serve_at("/org/freedesktop/portal/desktop", Portal(then))
                    .build(),
            )
            .unwrap()
        });
        let connection = block_on(Builder::unix_stream(ours).p2p().build()).unwrap();
        let _portal = portal.join().unwrap();
        block_on(ask(&connection, "Add a folder"))
    }

    #[test]
    fn the_chosen_folder_comes_back_with_spaces_and_umlauts() {
        let answer = Then::Answer(0, &["file:///home/a/Meine%20M%C3%BCsik"]);
        let folder = ask_portal(answer).unwrap();
        assert_eq!(folder, Some(PathBuf::from("/home/a/Meine Müsik")));
    }

    #[test]
    fn a_closed_dialog_is_no_error_and_no_folder() {
        for code in [1, 2] {
            assert_eq!(ask_portal(Then::Answer(code, &[])).unwrap(), None);
        }
    }

    #[test]
    fn a_portal_that_refuses_crashes_or_names_no_folder_is_an_error() {
        let elsewhere = Then::Answer(0, &["smb://server/music"]);
        for then in [Then::Refuse, Then::Crash, Then::Answer(0, &[]), elsewhere] {
            assert!(ask_portal(then).is_err());
        }
    }

    #[test]
    fn only_local_addresses_with_whole_escapes_are_paths() {
        assert_eq!(local_path("file:///a%25b"), Some(PathBuf::from("/a%b")));
        for wrong in ["/a", "file://server/a", "file:///a%2", "file:///a%zz"] {
            assert_eq!(local_path(wrong), None, "{wrong}");
        }
    }
}
