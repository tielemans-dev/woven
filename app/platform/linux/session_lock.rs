use futures_lite::{StreamExt, future::zip};
use gpui::{App, AsyncApp};
use std::collections::HashMap;
use zbus::{
    Connection, Proxy,
    zvariant::{OwnedObjectPath, OwnedValue},
};

const LOGIN: &str = "org.freedesktop.login1";
const SESSION: &str = "org.freedesktop.login1.Session";
const SAVER: &str = "org.freedesktop.ScreenSaver";

pub fn watch(cx: &mut App) {
    cx.spawn(async move |cx| {
        let _ = zip(desktop(cx), system(cx)).await;
    })
    .detach();
}

fn lock(cx: &AsyncApp) {
    cx.update(browser::woven2_settings::lock_private_stores);
}

async fn desktop(cx: &AsyncApp) -> zbus::Result<()> {
    let bus = Connection::session().await?;
    let bus = &bus;
    let screen = |name: &'static str, path: &'static str| async move {
        let proxy = Proxy::new(bus, name, path, name).await?;
        watch_true(cx, &proxy, "ActiveChanged").await
    };
    let _ = zip(
        screen(SAVER, "/org/freedesktop/ScreenSaver"),
        zip(
            screen(SAVER, "/ScreenSaver"),
            screen("org.gnome.ScreenSaver", "/org/gnome/ScreenSaver"),
        ),
    )
    .await;
    Ok(())
}

async fn watch_true(cx: &AsyncApp, proxy: &Proxy<'_>, signal: &'static str) -> zbus::Result<()> {
    let mut changes = proxy.receive_signal(signal).await?;
    while let Some(message) = changes.next().await {
        if matches!(message.body().deserialize::<bool>(), Ok(true)) {
            lock(cx);
        }
    }
    Ok(())
}

async fn system(cx: &AsyncApp) -> zbus::Result<()> {
    let bus = Connection::system().await?;
    let manager = Proxy::new(
        &bus,
        LOGIN,
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
    )
    .await?;
    let _ = zip(
        watch_true(cx, &manager, "PrepareForSleep"),
        session(cx, &bus, &manager),
    )
    .await;
    Ok(())
}

async fn session(cx: &AsyncApp, bus: &Connection, manager: &Proxy<'_>) -> zbus::Result<()> {
    let path: OwnedObjectPath = match manager
        .call("GetSessionByPID", &(std::process::id(),))
        .await
    {
        Ok(path) => path,
        Err(_) => {
            let current =
                Proxy::new(bus, LOGIN, "/org/freedesktop/login1/session/auto", SESSION).await?;
            let id: String = current.get_property("Id").await?;
            manager.call("GetSession", &(id,)).await?
        }
    };
    let user = Proxy::new(bus, LOGIN, path.clone(), SESSION).await?;
    let props = Proxy::new(bus, LOGIN, path, "org.freedesktop.DBus.Properties").await?;
    let _ = zip(
        async {
            let mut messages = user.receive_signal("Lock").await?;
            while messages.next().await.is_some() {
                lock(cx);
            }
            Ok::<_, zbus::Error>(())
        },
        async {
            let mut changes = props
                .receive_signal_with_args("PropertiesChanged", &[(0, SESSION)])
                .await?;
            while let Some(message) = changes.next().await {
                type Change = (String, HashMap<String, OwnedValue>, Vec<String>);
                if let Ok((name, values, _)) = message.body().deserialize::<Change>()
                    && name == SESSION
                    && locked(&values)
                {
                    lock(cx);
                }
            }
            Ok::<_, zbus::Error>(())
        },
    )
    .await;
    Ok(())
}

fn locked(values: &HashMap<String, OwnedValue>) -> bool {
    let state = |name: &str| values.get(name).and_then(|v| bool::try_from(v).ok());
    state("LockedHint") == Some(true) || state("Active") == Some(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unrelated_properties_resume_and_unlock_do_not_lock_the_vault() {
        let event =
            |name: &str, value: bool| HashMap::from([(name.to_owned(), OwnedValue::from(value))]);
        assert!(locked(&event("LockedHint", true)));
        assert!(locked(&event("Active", false)));
        assert!(!locked(&event("IdleHint", true)));
        assert!(!locked(&event("LockedHint", false)));
        assert!(!locked(&event("Active", true)));
    }
}
