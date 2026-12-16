use std::collections::HashMap;

use futures_lite::{Stream, StreamExt};
use zbus::zvariant::Value;

const SERVER: &str = "org.freedesktop.Notifications";
const SERVER_PATH: &str = "/org/freedesktop/Notifications";
const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const PORTAL_NOTIFICATION: &str = "org.freedesktop.portal.Notification";
const OPEN: &str = "open";
const APP_ID: &str = include_str!("../../branding/id").trim_ascii();

#[derive(Clone)]
pub struct Desktop {
    connection: zbus::Connection,
    portal: bool,
    posted: std::rc::Rc<std::cell::RefCell<Vec<(u32, u64)>>>,
}

impl Desktop {
    pub async fn open(portal: bool) -> zbus::Result<(Desktop, impl Stream<Item = u64>)> {
        Desktop::on(zbus::Connection::session().await?, portal).await
    }

    pub async fn on(
        connection: zbus::Connection,
        portal: bool,
    ) -> zbus::Result<(Desktop, impl Stream<Item = u64>)> {
        let (interface, path) = match portal {
            true => (PORTAL_NOTIFICATION, PORTAL_PATH),
            false => (SERVER, SERVER_PATH),
        };
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface(interface)?
            .path(path)?
            .member("ActionInvoked")?
            .build();
        let signals = zbus::MessageStream::for_match_rule(rule, &connection, None).await?;
        let desktop = Desktop {
            connection,
            portal,
            posted: Default::default(),
        };
        let posted = desktop.posted.clone();
        let clicks = signals.filter_map(move |message| {
            let message = message.ok()?;
            let body = message.body();
            match portal {
                true => {
                    let (id, _, _): (String, String, Vec<zbus::zvariant::OwnedValue>) =
                        body.deserialize().ok()?;
                    id.strip_prefix("needs-you-")?.parse().ok()
                }
                false => {
                    let (server, _): (u32, String) = body.deserialize().ok()?;
                    let posted = posted.borrow();
                    (posted.iter())
                        .find(|(id, _)| *id == server)
                        .map(|(_, need)| *need)
                }
            }
        });
        Ok((desktop, clicks))
    }

    pub async fn notify(&self, id: u64, title: &str, body: &str) -> zbus::Result<()> {
        self.alert(id, title, body, false).await
    }

    pub async fn alert(&self, id: u64, title: &str, body: &str, sound: bool) -> zbus::Result<()> {
        if self.portal {
            let mut notification: HashMap<&str, Value> = HashMap::from([
                ("title", Value::from(title)),
                ("body", Value::from(body)),
                ("default-action", Value::from(OPEN)),
            ]);
            if !sound {
                notification.insert("sound", Value::from("silent"));
            }
            let name = format!("needs-you-{id}");
            self.connection
                .call_method(
                    Some(PORTAL),
                    PORTAL_PATH,
                    Some(PORTAL_NOTIFICATION),
                    "AddNotification",
                    &(name.as_str(), notification),
                )
                .await?;
            return Ok(());
        }
        let hints: HashMap<&str, Value> = HashMap::from([
            ("desktop-entry", Value::from(APP_ID)),
            ("suppress-sound", Value::from(!sound)),
            ("urgency", Value::from(1u8)),
        ]);
        let actions = vec!["default", "Open"];
        let reply = self
            .connection
            .call_method(
                Some(SERVER),
                SERVER_PATH,
                Some(SERVER),
                "Notify",
                &(
                    env!("APP_NAME"),
                    0u32,
                    APP_ID,
                    title,
                    body,
                    actions,
                    hints,
                    -1i32,
                ),
            )
            .await?;
        let server: u32 = reply.body().deserialize()?;
        let mut posted = self.posted.borrow_mut();
        posted.push((server, id));
        if posted.len() > 64 {
            posted.remove(0);
        }
        Ok(())
    }
}
