use super::*;
use crate::{
    agents::{
        files,
        picture::{Kind, Picture},
    },
    local_files::read_local_bytes,
    pastes::MOST_BYTES,
    woven2_settings::panels::{line, note, title},
};
use gpui::{PathPromptOptions, RenderImage};
use std::{io::Cursor, path::PathBuf, sync::Arc};
use woven_ui::{
    button::{Weight, button},
    tokens::Theme,
};

const INVALID: &str = "Choose a PNG or JPEG window image up to 5 MB.";
type Error = &'static str;

enum Source {
    Saved(PathBuf),
    #[cfg(target_os = "macos")]
    Window(Vec<u8>),
}

pub(super) enum Choice {
    Loading(gpui::Task<()>),
    Review {
        space: u64,
        picture: Picture,
        preview: Arc<RenderImage>,
    },
    Failed(Error),
}

fn prepare(data: &[u8]) -> Result<(Picture, Arc<RenderImage>), Error> {
    if data.len() > MOST_BYTES {
        return Err(INVALID);
    }
    let format = image::guess_format(data).map_err(|_| INVALID)?;
    if !matches!(format, image::ImageFormat::Png | image::ImageFormat::Jpeg) {
        return Err(INVALID);
    }
    let mut image = crate::agents::outputs::pixels::decode(data)
        .ok_or(INVALID)?
        .into_rgba8();
    for p in image.pixels_mut() {
        let alpha = u32::from(p[3]);
        if alpha != 255 {
            for c in &mut p.0[..3] {
                *c = ((u32::from(*c) * alpha + 255 * (255 - alpha) + 127) / 255) as u8;
            }
            p[3] = 255;
        }
    }
    let mut out = Cursor::new(Vec::new());
    image
        .write_to(&mut out, image::ImageFormat::Png)
        .map_err(|_| INVALID)?;
    let bytes = out.into_inner();
    if bytes.len() > MOST_BYTES {
        return Err("The window image exceeds 5 MB. Choose a smaller image.");
    }
    let preview = review::thumbnail(&bytes).ok_or(INVALID)?;
    Ok((
        Picture {
            bytes: bytes.into(),
            name: Some("Window image.png".into()),
            kind: Kind::Png,
        },
        preview,
    ))
}

impl Composer {
    fn window_scope(&self, cx: &App) -> Option<u64> {
        if !self.private()
            && !self.sending
            && self.menu == Some(Menu::WindowImage)
            && self.show_access(cx)
        {
            self.draft_owner(cx).ok().map(|owner| owner.read(cx).space)
        } else {
            None
        }
    }

    fn load_window_image(
        &mut self,
        source: impl Future<Output = Result<Option<Source>, Error>> + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(space) = self.window_scope(cx) else {
            return;
        };
        let version = self.version;
        let task = cx.spawn(async move |this, cx| {
            let result = match source.await {
                Ok(Some(choice)) => {
                    if !this
                        .update(cx, |v, cx| {
                            v.window_scope(cx) == Some(space) && v.version == version
                        })
                        .unwrap_or(false)
                    {
                        return;
                    }
                    cx.background_executor()
                        .spawn(async move {
                            let bytes = match choice {
                                Source::Saved(path) => {
                                    read_local_bytes(&path, &files::Never::here(None), MOST_BYTES)?
                                }
                                #[cfg(target_os = "macos")]
                                Source::Window(bytes) => bytes,
                            };
                            prepare(&bytes).map(Some)
                        })
                        .await
                }
                Ok(None) => Ok(None),
                Err(why) => Err(why),
            };
            _ = this.update(cx, |v, cx| {
                if v.version != version || v.window_scope(cx) != Some(space) {
                    return;
                }
                v.review.window_image = match result {
                    Ok(Some((picture, preview))) => Some(Choice::Review {
                        space,
                        picture,
                        preview,
                    }),
                    Ok(None) => None,
                    Err(message) => Some(Choice::Failed(message)),
                };
                cx.notify();
            });
        });
        self.review.window_image = Some(Choice::Loading(task));
        cx.notify();
    }

    fn saved_window_image(&mut self, cx: &mut Context<Self>) {
        if self.window_scope(cx).is_none() {
            return;
        }
        if agents::personal::private_test() {
            let path = (!cfg!(feature = "prod"))
                .then(|| std::env::var_os("BROWSER_LOCATE_FILE").map(PathBuf::from))
                .flatten();
            self.load_window_image(async move { Ok(path.map(Source::Saved)) }, cx);
            return;
        }
        let pick = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Review image".into()),
        });
        self.load_window_image(
            async move {
                let paths = pick.await.map_err(|_| INVALID)?.map_err(|_| INVALID)?;
                Ok(paths.and_then(|mut items| items.pop()).map(Source::Saved))
            },
            cx,
        );
    }
    pub(super) fn window_image_view(&self, t: &'static Theme, cx: &Context<Self>) -> AnyElement {
        let cancel = button("ask-window-cancel", t, "Cancel", Weight::Plain)
            .on_press(cx.listener(|me, _, _, cx| me.toggle(Menu::WindowImage, cx)));
        let mut page = div().flex().flex_none().flex_col().gap(px(7.)).child(
            line()
                .justify_between()
                .child(title("Window image"))
                .child(cancel),
        );
        let Some(here) = self.window_scope(cx) else {
            return page
                .child(note(t, "This draft is no longer available."))
                .into_any_element();
        };
        match &self.review.window_image {
            Some(Choice::Review {
                space,
                picture,
                preview,
            }) if *space == here => {
                let expected = Arc::downgrade(&picture.bytes);
                return page.child(gpui::img(preview.clone()).object_fit(gpui::ObjectFit::Contain).w_full().h(px(165.)))
                    .child(note(t,format!("{} KB · Check for private details before attaching. You can remove this image before sending.",picture.bytes.len().div_ceil(1024))))
                    .child(line().child(button("ask-window-attach",t,"Attach image",Weight::Quiet).on_press(cx.listener(move|v,_,_,cx|{
                        if v.window_scope(cx)!=Some(here){return;}
                        let Some(Choice::Review{picture,..})=&v.review.window_image else{return;};
                        if !expected.ptr_eq(&Arc::downgrade(&picture.bytes)){return;}
                        v.add_files(vec![Attachment::Image(picture.clone())],0,cx);
                    }))).child(button("ask-window-remove",t,"Remove",Weight::Plain).on_press(cx.listener(|v,_,_,cx|{v.review.window_image=None;cx.notify();}))))
                    .into_any_element();
            }
            Some(Choice::Review { .. }) => {
                return page
                    .child(note(t, "The Space changed. Choose an image again."))
                    .into_any_element();
            }
            Some(Choice::Loading(_task)) => {
                return page
                    .child(note(t, "Waiting for one image…"))
                    .into_any_element();
            }
            Some(Choice::Failed(why)) => page = page.child(note(t, *why)),
            None => {}
        }
        let actions = line().flex_wrap();
        #[cfg(target_os = "macos")]
        let actions = actions.child(
            button("ask-window-pick", t, "Choose a window…", Weight::Quiet).on_press(cx.listener(
                |v, _, _, cx| {
                    if v.window_scope(cx).is_none() {
                        return;
                    }
                    v.load_window_image(
                        async {
                            crate::window_picker::pick()
                                .await
                                .map(|result| result.map(Source::Window))
                        },
                        cx,
                    );
                },
            )),
        );
        page.child(note(t,"Preview a single image before sharing. Only the image is attached to this draft. The task gets no control or ongoing access to the app."))
            .child(actions.child(button("ask-window-file",t,"Choose saved image…",Weight::Plain).on_press(cx.listener(|v,_,_,cx|v.saved_window_image(cx)))))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preview_keeps_visible_pixels_and_drops_hidden_data() {
        let mut pixels = image::RgbaImage::new(2, 1);
        pixels.put_pixel(0, 0, image::Rgba([1, 2, 3, 255]));
        pixels.put_pixel(1, 0, image::Rgba([4, 5, 6, 0]));
        let mut data = Cursor::new(Vec::new());
        pixels.write_to(&mut data, image::ImageFormat::Png).unwrap();
        let mut bytes = data.into_inner();
        let private = b"hidden test window name";
        bytes.extend_from_slice(private);
        let (picture, _) = prepare(&bytes).unwrap();
        assert_eq!(picture.name.as_deref(), Some("Window image.png"));
        assert!(!picture.bytes.windows(private.len()).any(|s| s == private));
        let shown = image::load_from_memory(&picture.bytes)
            .unwrap()
            .into_rgba8();
        assert_eq!(shown.get_pixel(0, 0).0, [1, 2, 3, 255]);
        assert_eq!(shown.get_pixel(1, 0).0, [255; 4]);
    }

    #[test]
    fn malformed_unsupported_or_excessive_window_images_are_rejected() {
        for bytes in [
            b"".as_slice(),
            b"not an image",
            b"GIF89a",
            b"\x89PNG\r\n\x1a\n",
        ] {
            assert!(prepare(bytes).is_err());
        }
        assert!(prepare(&vec![0; MOST_BYTES + 1]).is_err());
    }
}
