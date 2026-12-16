use super::panels::*;
use crate::local_store::{Error, Secret, Store};
use gpui::{AnyElement, AppContext, Context, Entity, Window, div, prelude::*, px};
use serde::de::DeserializeOwned;
use std::{path::PathBuf, rc::Rc};
use woven_text_input::TextInput;
use woven_ui::tokens::Theme;

const FORM: f32 = 380.;
pub(super) struct Lock {
    secret: Entity<TextInput>,
    repeat: Entity<TextInput>,
    busy: bool,
    protect: bool,
    attempt: Rc<()>,
    problem: Option<Error>,
}
pub(super) trait Locked: Sized + 'static {
    type Data: DeserializeOwned + Default + Send + 'static;
    fn lock(&mut self) -> &mut Lock;
    fn validate(_data: &Self::Data) -> Result<(), Error> {
        Ok(())
    }
    fn ready(
        &mut self,
        profile: String,
        store: Store,
        data: Self::Data,
        cx: &mut Context<Self>,
    ) -> Result<(), Error>;
}
impl Lock {
    pub(super) fn attempt(&self) -> std::rc::Weak<()> {
        Rc::downgrade(&self.attempt)
    }
    pub fn new(cx: &mut gpui::App) -> Self {
        let secure = |label| {
            move |cx: &mut Context<TextInput>| TextInput::new(label, cx).spoken(label).secure(true)
        };
        Self {
            secret: cx.new(secure("Passphrase")),
            repeat: cx.new(secure("Repeat passphrase")),
            busy: false,
            protect: false,
            attempt: Rc::new(()),
            problem: None,
        }
    }
    pub fn show<V: Locked>(
        &self,
        t: &'static Theme,
        profile: &str,
        path: PathBuf,
        purpose: &'static str,
        summary: &'static str,
        cx: &Context<V>,
    ) -> AnyElement {
        let create = matches!(path.try_exists(), Ok(false));
        let profile = profile.to_string();
        let explanation = if create {
            "Use at least 12 characters. Your data is encrypted on this device. If you forget your passphrase, you can’t recover it."
        } else {
            "Enter your passphrase to unlock this profile’s local data."
        };
        panel(t).child(heading(format!("{purpose} · {}",if create{"Off"}else{"Locked"})))
            .child(note(t,summary)).child(note(t,explanation))
            .when(!self.busy,|el|el.child(div().max_w(px(FORM)).child(field(t,"store-passphrase","Passphrase",&self.secret)))
                .when(create,|el|el.child(div().max_w(px(FORM)).child(field(t,"store-repeat","Repeat passphrase",&self.repeat)))))
            .when(create && can_protect() && !self.busy,|el|el
                .child(line().max_w(px(FORM)).child(title("Also require this Mac’s Keychain"))
                    .child(setting_switch(t,"store-keychain","Also require this Mac’s Keychain",self.protect).on_change(cx.listener(|me,on:&bool,_,cx|{me.lock().protect=*on;cx.notify();}))))
                .when(self.protect,|el|el.child(note(t,"Both your passphrase and this Keychain entry will be required. Losing either makes the file unreadable."))))
            .children(self.problem.map(|e|note(t,e)))
            .child(line().child(woven_ui::settings::primary_action("store-unlock",t,if self.busy{"Unlocking…"}else if create{"Create and enable"}else{"Unlock"},None).disabled(self.busy)
                .on_press(cx.listener(move|v,_,window,cx|Self::start(v,profile.clone(),path.clone(),purpose,create,window,cx)))))
            .into_any_element()
    }
    fn start<V: Locked>(
        v: &mut V,
        profile: String,
        path: PathBuf,
        purpose: &str,
        create: bool,
        window: &Window,
        cx: &mut Context<V>,
    ) {
        let lock = v.lock();
        if lock.busy || lock.secret.read(cx).composing() || lock.repeat.read(cx).composing() {
            return;
        }
        let pass = Secret::new(lock.secret.read(cx).text().as_bytes().to_vec());
        let matched = !create || lock.repeat.read(cx).text().as_bytes() == pass.as_slice();
        fill(&lock.secret, "", window, cx);
        fill(&lock.repeat, "", window, cx);
        lock.problem = None;
        if !matched {
            lock.problem = Some("The two passphrases didn’t match.");
            cx.notify();
            return;
        }
        if create && std::str::from_utf8(&pass).map_or(true, |s| s.trim().chars().count() < 12) {
            lock.problem = Some("Enter at least 12 characters.");
            cx.notify();
            return;
        }
        lock.busy = true;
        lock.attempt = Rc::new(());
        let attempt = lock.attempt.clone();
        let protect = lock.protect && can_protect();
        let binding = format!("{}.local.v1/{purpose}/{profile}", crate::product::PRODUCT);
        let file = path.clone();
        let job = cx.background_spawn(async move { Store::device(&file, create, protect) });
        cx.spawn(async move |view, cx| {
            let mut created = None;
            let result = async {
                let device = if let Some(id) = job.await? {
                    if !can_protect() {
                        return Err("Unlock this item on the Mac that created it.");
                    }
                    let slug: String = id.iter().map(|b| format!("{b:02x}")).collect();
                    let item = format!("{}.local-unlock.{slug}", crate::product::PRODUCT);
                    let key = if create {
                        let mut key = Secret::new(vec![0; 32]);
                        getrandom::fill(&mut key).map_err(|_| "Couldn’t generate a secure key.")?;
                        cx.update(|cx| cx.write_credentials(&item, &binding, &key))
                            .await
                            .map_err(|_| "Keychain couldn’t store the second key.")?;
                        created = Some(item);
                        key
                    } else {
                        let (user, key) = cx
                            .update(|cx| cx.read_credentials(&item))
                            .await
                            .ok()
                            .flatten()
                            .ok_or("Keychain didn’t unlock this file.")?;
                        let key = Secret::new(key);
                        if user != binding {
                            return Err("This key belongs to a different profile.");
                        }
                        key
                    };
                    Some((id, key))
                } else {
                    None
                };
                cx.background_spawn(async move {
                    let pair = Store::open::<V::Data>(path, binding, pass, create, device)?;
                    V::validate(&pair.1)?;
                    Ok(pair)
                })
                .await
            }
            .await;
            let success = view
                .update(cx, |v, cx| {
                    if !Rc::ptr_eq(&v.lock().attempt, &attempt) {
                        return false;
                    }
                    v.lock().busy = false;
                    let result = result.and_then(|(store, data)| v.ready(profile, store, data, cx));
                    v.lock().problem = result.err();
                    cx.notify();
                    result.is_ok()
                })
                .unwrap_or(false);
            if !success && let Some(item) = created {
                _ = cx.update(|cx| cx.delete_credentials(&item)).await;
            }
        })
        .detach();
        cx.notify();
    }
}

fn can_protect() -> bool {
    cfg!(target_os = "macos") && !crate::agents::personal::private_test()
}
